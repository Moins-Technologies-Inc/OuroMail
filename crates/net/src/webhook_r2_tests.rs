// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mailcraft_model::untrusted::wrap_text;
use mailcraft_model::watch::{MatchReason, WatchEvent};
use serde_json::Value;

use crate::http;
use crate::webhook::{
    BackoffPolicy, CancellableStream, DeliveryError, MAX_ATTEMPTS, MAX_URL_BYTES, MAX_WEBHOOK_BODY_BYTES, WebhookConfig, WebhookSecret,
    build_webhook_body, deliver_once, deliver_with_backoff, is_valid_delivery_id, sign_payload, validate_webhook_url, verify_signature,
};

#[derive(Clone, Debug)]
struct CapturedReq {
    request_line: String,
    headers: HashMap<String, String>,
}

fn read_http_head(stream: &mut TcpStream) -> Option<CapturedReq> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        match stream.read(&mut tmp) {
            Ok(0) => return None,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => return None,
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?.to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Some(CapturedReq { request_line, headers })
}

struct SimpleServer {
    port: u16,
    hits: Arc<AtomicUsize>,
    captured: Arc<Mutex<Vec<CapturedReq>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl SimpleServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let hits_c = hits.clone();
        let captured_c = captured.clone();
        let stop_c = stop.clone();
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        if let Some(req) = read_http_head(&mut stream) {
                            captured_c.lock().unwrap().push(req);
                            hits_c.fetch_add(1, Ordering::SeqCst);
                        }
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { port, hits, captured, stop, handle: Some(handle) }
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    fn captured(&self) -> Vec<CapturedReq> {
        self.captured.lock().unwrap().clone()
    }
}

impl Drop for SimpleServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn base_event() -> WatchEvent {
    WatchEvent {
        seq: 1,
        rule_id: "rule-r2".into(),
        matched_at: 1_733_241_600,
        match_reason: MatchReason::Pattern,
        message_id: 10,
        account: 1,
        folder: 2,
        rfc_message_id: "<r2@example.org>".into(),
        from: "alice@example.org".into(),
        to: "bob@example.org".into(),
        subject: "Subject".into(),
        date: "2026-12-03T12:00:00Z".into(),
        received: "2026-12-03T12:00:01Z".into(),
        snippet: "Snippet".into(),
        attachments: vec!["a.pdf".into()],
        export_md: None,
        export_eml: None,
        export_pending: false,
    }
}

#[test]
fn sec_p5_2_verify_signature_rejects_plus_malleability_and_uppercase_hex() {
    let secret = WebhookSecret::new(b"whsec_r2_strict_hex_key").unwrap();
    let delivery_id = "0123456789abcdef0123456789abcdef";
    let body = br#"{"version":1,"event":"watch.match"}"#;

    // Find a deterministic timestamp whose HMAC-SHA256 tag contains a byte < 0x10 (leading '0' nibble).
    let (ts, sig, hex_part, zero_byte_idx) = (1_733_241_600i64..1_733_242_000)
        .find_map(|candidate_ts| {
            let s = sign_payload(&secret, candidate_ts, delivery_id, body);
            let h = s.strip_prefix("sha256=").unwrap().to_string();
            let pos = (0..32).find(|&i| h.as_bytes()[i * 2] == b'0')?;
            Some((candidate_ts, s, h, pos))
        })
        .expect("must find tag with leading zero nibble");

    assert!(verify_signature(&secret, ts, delivery_id, body, &sig));

    // SEC-P5-2: replacing leading '0' with '+' in a hex byte pair ("+a") must be rejected.
    let mut plus_bytes = hex_part.as_bytes().to_vec();
    plus_bytes[zero_byte_idx * 2] = b'+';
    let plus_sig = format!("sha256={}", String::from_utf8(plus_bytes).unwrap());
    assert_ne!(plus_sig, sig);
    assert!(!verify_signature(&secret, ts, delivery_id, body, &plus_sig), "must reject +x hex malleability");

    // SEC-P5-2: uppercase hex must be rejected.
    let upper_sig = format!("sha256={}", hex_part.to_ascii_uppercase());
    assert_ne!(upper_sig, sig);
    assert!(!verify_signature(&secret, ts, delivery_id, body, &upper_sig), "must reject uppercase hex");

    // Even a single uppercase hex digit must be rejected.
    if let Some(letter_pos) = hex_part.bytes().position(|b| matches!(b, b'a'..=b'f')) {
        let mut mixed = hex_part.as_bytes().to_vec();
        mixed[letter_pos] = mixed[letter_pos].to_ascii_uppercase();
        let mixed_sig = format!("sha256={}", String::from_utf8(mixed).unwrap());
        assert!(!verify_signature(&secret, ts, delivery_id, body, &mixed_sig), "must reject mixed-case hex");
    }
}

#[test]
fn sec_p5_2_verify_signature_rejects_dot_collision_and_invalid_delivery_ids() {
    let secret = WebhookSecret::new(b"whsec_r2_domain_sep_key").unwrap();
    let ts = 1_733_241_600i64;

    // SEC-P5-2: dot domain-separation collision ("a" + "b.c" vs "a.b" + "c").
    let sig = sign_payload(&secret, ts, "a", b"b.c");
    assert!(verify_signature(&secret, ts, "a", b"b.c", &sig));
    assert!(!verify_signature(&secret, ts, "a.b", b"c", &sig), "must reject dot-bearing delivery_id collision");

    let too_long = "a".repeat(129);
    for bad_id in ["", "a.b", "has space", "id\r\nX-Evil:1", "id\n", "id\t", "id/slash", "id:colon", too_long.as_str()] {
        let s = sign_payload(&secret, ts, bad_id, b"{}");
        assert!(!verify_signature(&secret, ts, bad_id, b"{}", &s), "verify_signature must reject {bad_id:?}");
    }

    let max_valid = "a".repeat(128);
    for ok_id in ["a", "AZaz09-_", max_valid.as_str()] {
        let s = sign_payload(&secret, ts, ok_id, b"{}");
        assert!(verify_signature(&secret, ts, ok_id, b"{}", &s), "verify_signature should accept {ok_id:?}");
    }
}

#[test]
fn sec_p5_2_deliver_once_rejects_invalid_delivery_ids_before_dialing() {
    let server = SimpleServer::start();
    let target = validate_webhook_url(&format!("http://127.0.0.1:{}/hook", server.port), false).unwrap();
    let secret = WebhookSecret::new(b"whsec_r2_deliver_id_key").unwrap();
    let cancel = AtomicBool::new(false);
    let too_long = "z".repeat(129);

    for bad_id in ["", "a.b", "id\r\nX-Injected:1", "id\n", "has space", too_long.as_str()] {
        assert!(!is_valid_delivery_id(bad_id), "is_valid_delivery_id must reject {bad_id:?}");
        let res = deliver_once(&target, &secret, bad_id, 1_733_241_600, b"{}", Duration::from_secs(2), &cancel);
        assert_eq!(res, Err(DeliveryError::InvalidDeliveryId), "deliver_once must reject invalid delivery_id {bad_id:?}");
    }
    assert!(!DeliveryError::InvalidDeliveryId.is_retryable());
    assert_eq!(DeliveryError::InvalidDeliveryId.kind(), "invalid_delivery_id");
    assert_eq!(server.hits(), 0, "invalid delivery_id must be rejected before dialing");
}

struct MockFlakyStream {
    read_calls: Arc<AtomicUsize>,
    flush_calls: Arc<AtomicUsize>,
    fail_flushes: usize,
    cancel_on_first_read: Option<Arc<AtomicBool>>,
}

impl Read for MockFlakyStream {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.read_calls.fetch_add(1, Ordering::SeqCst);
        if n == 0
            && let Some(ref flag) = self.cancel_on_first_read
        {
            flag.store(true, Ordering::SeqCst);
        }
        Err(std::io::Error::from(ErrorKind::WouldBlock))
    }
}

impl Write for MockFlakyStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let idx = self.flush_calls.fetch_add(1, Ordering::SeqCst);
        if idx < self.fail_flushes { Err(std::io::Error::from(ErrorKind::WouldBlock)) } else { Ok(()) }
    }
}

#[test]
fn corr_nb2_cancellable_stream_cancel_is_connection_aborted_and_flush_retries_wouldblock() {
    let cancel = Arc::new(AtomicBool::new(true));
    let read_calls = Arc::new(AtomicUsize::new(0));
    let flush_calls = Arc::new(AtomicUsize::new(0));
    let mock = MockFlakyStream { read_calls: read_calls.clone(), flush_calls: flush_calls.clone(), fail_flushes: 0, cancel_on_first_read: None };
    let mut stream = CancellableStream::new_for_test(mock, &cancel, Instant::now().checked_add(Duration::from_secs(2)));
    let mut buf = [0u8; 8];
    let err = stream.read(&mut buf).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ConnectionAborted, "cancelled read must return ConnectionAborted, got {:?}", err.kind());
    assert_ne!(err.kind(), ErrorKind::Interrupted);

    // Verify http::read_reply stops immediately on cancel rather than spinning 1000 Interrupted retries.
    let cancel2 = Arc::new(AtomicBool::new(false));
    let read_calls2 = Arc::new(AtomicUsize::new(0));
    let mock2 = MockFlakyStream {
        read_calls: read_calls2.clone(),
        flush_calls: Arc::new(AtomicUsize::new(0)),
        fail_flushes: 0,
        cancel_on_first_read: Some(cancel2.clone()),
    };
    let mut stream2 = CancellableStream::new_for_test(mock2, &cancel2, Instant::now().checked_add(Duration::from_secs(2)));
    let res = http::read_reply(&mut stream2, Instant::now(), Duration::from_secs(2), 4096);
    assert!(res.is_err());
    assert_eq!(read_calls2.load(Ordering::SeqCst), 1);

    // Verify CancellableStream::flush retries WouldBlock until deadline and succeeds.
    let cancel3 = Arc::new(AtomicBool::new(false));
    let flush_calls3 = Arc::new(AtomicUsize::new(0));
    let mock3 =
        MockFlakyStream { read_calls: Arc::new(AtomicUsize::new(0)), flush_calls: flush_calls3.clone(), fail_flushes: 2, cancel_on_first_read: None };
    let mut stream3 = CancellableStream::new_for_test(mock3, &cancel3, Instant::now().checked_add(Duration::from_secs(2)));
    stream3.flush().expect("flush must retry WouldBlock up to deadline");
    assert_eq!(flush_calls3.load(Ordering::SeqCst), 3);
}

#[test]
fn sec_p5_3_validate_webhook_url_blocks_backslash_space_free_crlf_and_overlong() {
    // P5SM02: backslash in path (must not rely on space or hostname chars).
    assert!(validate_webhook_url("http://127.0.0.1:8080/hook\\evil", false).is_err());
    assert!(validate_webhook_url("https://hooks.example.org/a\\b", true).is_err());

    // P5SM03: space-free CR/LF injection in path.
    assert!(validate_webhook_url("http://127.0.0.1:8080/hook\r\nX-Evil:1", false).is_err());
    assert!(validate_webhook_url("http://127.0.0.1:8080/hook\nX-Evil:1", false).is_err());
    assert!(validate_webhook_url("http://127.0.0.1:8080/hook\rX-Evil:1", false).is_err());

    // P5SM18: MAX_URL_BYTES exact boundary (2000 ok, 2001 err).
    let prefix = "http://127.0.0.1:8080/";
    let exact_max = format!("{prefix}{}", "a".repeat(MAX_URL_BYTES - prefix.len()));
    assert_eq!(exact_max.len(), MAX_URL_BYTES);
    assert!(validate_webhook_url(&exact_max, false).is_ok());
    let over_max = format!("{exact_max}b");
    assert_eq!(over_max.len(), MAX_URL_BYTES + 1);
    assert!(validate_webhook_url(&over_max, false).is_err());
}

#[test]
fn corr_nb1_match_reasons_tier3_fallback_host_header_and_query_only_wire() {
    let delivery_id = "0123456789abcdef0123456789abcdef";
    let ts = 1_733_241_600i64;

    // P5CM03: all three MatchReason wire strings.
    for (reason, expected) in [(MatchReason::Pattern, "pattern"), (MatchReason::Thread, "thread"), (MatchReason::Retroactive, "retroactive")] {
        let mut ev = base_event();
        ev.match_reason = reason;
        let raw = build_webhook_body(&ev, delivery_id, ts).unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["matchReason"], expected);
    }

    // P5CM04: Tier-3 minimal fallback (Tier-1 and Tier-2 exceed 64 KiB, Tier-3 fits <= 64 KiB).
    let mut tier3_ev = base_event();
    tier3_ev.subject = "S".repeat(62_500);
    tier3_ev.snippet = "N".repeat(2_000);
    tier3_ev.attachments = (0..16).map(|i| format!("att-{i:02}-{}", "x".repeat(120))).collect();
    let raw = build_webhook_body(&tier3_ev, delivery_id, ts).expect("Tier-3 minimal fallback must succeed under 64 KiB");
    assert!(raw.len() <= MAX_WEBHOOK_BODY_BYTES, "len={}", raw.len());
    let v: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(v["message"]["snippet"], wrap_text(""));
    assert_eq!(v["message"]["attachments"].as_array().unwrap().len(), 0);

    // P5CM05: Host header omits default :80/:443 and preserves non-default ports.
    for (url, remote, expected_host) in [
        ("http://127.0.0.1/h", false, "127.0.0.1"),
        ("http://127.0.0.1:80/h", false, "127.0.0.1"),
        ("http://127.0.0.1:8080/h", false, "127.0.0.1:8080"),
        ("https://127.0.0.1/h", false, "127.0.0.1"),
        ("https://127.0.0.1:443/h", false, "127.0.0.1"),
        ("https://[::1]/h", false, "[::1]"),
        ("https://[::1]:8443/h", false, "[::1]:8443"),
        ("https://hooks.example.org/h", true, "hooks.example.org"),
        ("https://hooks.example.org:8443/h", true, "hooks.example.org:8443"),
    ] {
        let parsed = validate_webhook_url(url, remote).unwrap();
        assert_eq!(parsed.host_header(), expected_host, "host_header mismatch for {url}");
    }

    // P5CM06: query-only URL normalizes to "/?x=1" and sends "POST /?x=1 HTTP/1.1" on the wire.
    let q_parsed = validate_webhook_url("http://127.0.0.1:8080?x=1", false).unwrap();
    assert_eq!(q_parsed.path_and_query(), "/?x=1");

    let server = SimpleServer::start();
    let wire_target = validate_webhook_url(&format!("http://127.0.0.1:{}?x=1", server.port), false).unwrap();
    let secret = WebhookSecret::new(b"whsec_r2_query_wire").unwrap();
    let cancel = AtomicBool::new(false);
    deliver_once(&wire_target, &secret, delivery_id, ts, b"{}", Duration::from_secs(2), &cancel).unwrap();
    let reqs = server.captured();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].request_line, "POST /?x=1 HTTP/1.1");
    assert_eq!(reqs[0].headers.get("host").map(String::as_str), Some(format!("127.0.0.1:{}", server.port).as_str()));
}

#[test]
fn sec_p5_5_webhook_secret_constant_time_eq_and_policy_shape() {
    let a1 = WebhookSecret::new(b"secret-alpha-01").unwrap();
    let a2 = WebhookSecret::new(b"secret-alpha-01").unwrap();
    let b1 = WebhookSecret::new(b"secret-alpha-02").unwrap();
    let c1 = WebhookSecret::new(b"short").unwrap();
    assert_eq!(a1, a2);
    assert_ne!(a1, b1);
    assert_ne!(a1, c1);
    // CORR-P5-NB-3: Duration::MAX patience/delay must not overflow Instant arithmetic.
    let cancel_now = AtomicBool::new(true);
    let max_policy = BackoffPolicy {
        max_attempts: MAX_ATTEMPTS,
        base_delays: [Duration::MAX; MAX_ATTEMPTS],
        max_jitter: Duration::MAX,
        request_patience: Duration::MAX,
    };
    let cfg = WebhookConfig { url: "http://127.0.0.1:1/hook".into(), allow_remote_https: false };
    assert_eq!(deliver_with_backoff(&cfg, &a1, &base_event(), &max_policy, &cancel_now), Err(DeliveryError::Cancelled));

    // Also exercise CancellableStream with None deadline (checked_add overflow) + cancel on write.
    let mock = MockFlakyStream {
        read_calls: Arc::new(AtomicUsize::new(0)),
        flush_calls: Arc::new(AtomicUsize::new(0)),
        fail_flushes: 0,
        cancel_on_first_read: None,
    };
    let mut s = CancellableStream::new_for_test(mock, &cancel_now, None);
    let err = s.write(b"abc").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ConnectionAborted);
}
