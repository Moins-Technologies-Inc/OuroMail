// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mailcraft_model::watch::{MatchReason, WatchEvent};
use mailcraft_net::webhook::{BackoffPolicy, MAX_ATTEMPTS, WebhookConfig, WebhookSecret, verify_signature};
use serde_json::Value;

use crate::watch_webhook::{MAX_WEBHOOK_QUEUE, WatchWebhookWorker, WatchWebhookWorkerConfig};
use crate::{SecretError, SecretStore, webhook_secret_key};

#[derive(Default)]
struct MemStore {
    entries: Mutex<HashMap<String, String>>,
}

impl MemStore {
    fn with_entry(key: String, val: &str) -> Arc<Self> {
        let store = Arc::new(Self::default());
        store.entries.lock().unwrap().insert(key, val.to_string());
        store
    }
}

impl SecretStore for MemStore {
    fn get(&self, key: &str) -> Option<String> {
        self.entries.lock().unwrap().get(key).cloned()
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.entries.lock().unwrap().insert(key.to_string(), secret.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) {
        self.entries.lock().unwrap().remove(key);
    }
}

#[derive(Clone, Debug)]
struct ReceivedWebhook {
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct TestWebhookReceiver {
    port: u16,
    hits: Arc<AtomicUsize>,
    received: Arc<Mutex<Vec<ReceivedWebhook>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestWebhookReceiver {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let received = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let hits_c = hits.clone();
        let received_c = received.clone();
        let stop_c = stop.clone();
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        if let Some(req) = read_req(&mut stream) {
                            received_c.lock().unwrap().push(req);
                            hits_c.fetch_add(1, Ordering::SeqCst);
                        }
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { port, hits, received, stop, handle: Some(handle) }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/watch", self.port)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    fn received(&self) -> Vec<ReceivedWebhook> {
        self.received.lock().unwrap().clone()
    }
}

impl Drop for TestWebhookReceiver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_req(stream: &mut TcpStream) -> Option<ReceivedWebhook> {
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
    let mut headers = HashMap::new();
    for line in head.split("\r\n").skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let content_len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let start = header_end + 4;
    while buf.len() < start + content_len {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    Some(ReceivedWebhook { headers, body: buf[start..buf.len().min(start + content_len)].to_vec() })
}

fn event_with_seq(seq: u64) -> WatchEvent {
    WatchEvent {
        seq,
        rule_id: "billing".into(),
        matched_at: 1_733_241_600,
        match_reason: MatchReason::Pattern,
        message_id: seq,
        account: 1,
        folder: 2,
        rfc_message_id: format!("<m-{seq}@example.org>"),
        from: "sender@example.org".into(),
        to: "owner@example.org".into(),
        subject: format!("TopSecretSubject-{seq}"),
        date: "2026-12-03T12:00:00Z".into(),
        received: "2026-12-03T12:00:01Z".into(),
        snippet: "hello".into(),
        attachments: vec![],
        export_md: None,
        export_eml: None,
        export_pending: false,
    }
}

fn fast_backoff() -> BackoffPolicy {
    BackoffPolicy {
        max_attempts: MAX_ATTEMPTS,
        base_delays: [Duration::ZERO, Duration::from_millis(5), Duration::from_millis(5), Duration::from_millis(5), Duration::from_millis(5)],
        max_jitter: Duration::from_millis(1),
        request_patience: Duration::from_secs(2),
    }
}

fn wait_until(timeout: Duration, cond: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    cond()
}

#[test]
fn worker_delivers_signed_webhook_from_secret_store() {
    let receiver = TestWebhookReceiver::start();
    let url = receiver.url();
    let key = webhook_secret_key(&url).unwrap();
    let secret_text = "whsec_keyring_secret_value_01";
    let store = MemStore::with_entry(key, secret_text);

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url, allow_remote_https: false },
        secret_override: None,
        opening: 1,
        offline: false,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, Some(store)).unwrap();
    assert!(worker.enqueue(1, event_with_seq(7)));
    assert!(wait_until(Duration::from_secs(3), || worker.stats().sent == 1));
    assert_eq!(receiver.hits(), 1);
    let rec = &receiver.received()[0];
    let ts: i64 = rec.headers.get("x-ouromail-timestamp").unwrap().parse().unwrap();
    let deliv = rec.headers.get("x-ouromail-delivery").unwrap();
    let sig = rec.headers.get("x-ouromail-signature-256").unwrap();
    let secret = WebhookSecret::new(secret_text.as_bytes()).unwrap();
    assert!(verify_signature(&secret, ts, deliv, &rec.body, sig));
    let payload: Value = serde_json::from_slice(&rec.body).unwrap();
    assert_eq!(payload["seq"], 7);
    assert_eq!(worker.stats().failed, 0);
    worker.shutdown();
}

#[test]
fn worker_fails_closed_when_secret_missing_or_empty() {
    let receiver = TestWebhookReceiver::start();
    let url = receiver.url();
    let key = webhook_secret_key(&url).unwrap();

    let empty_store = Arc::new(MemStore::default());
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: url.clone(), allow_remote_https: false },
        secret_override: None,
        opening: 1,
        offline: false,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, Some(empty_store)).unwrap();
    assert!(worker.enqueue(1, event_with_seq(1)));
    assert!(wait_until(Duration::from_secs(2), || worker.stats().failed == 1));
    assert_eq!(worker.stats().sent, 0);
    assert_eq!(worker.stats().last_error_kind, Some("missing_secret"));
    assert_eq!(receiver.hits(), 0, "must never send unsigned webhook when secret missing");
    worker.shutdown();

    let ws_store = MemStore::with_entry(key, "   \t\n  ");
    let cfg2 = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url, allow_remote_https: false },
        secret_override: None,
        opening: 1,
        offline: false,
        backoff: fast_backoff(),
    };
    let mut worker2 = WatchWebhookWorker::start(cfg2, Some(ws_store)).unwrap();
    assert!(worker2.enqueue(1, event_with_seq(2)));
    assert!(wait_until(Duration::from_secs(2), || worker2.stats().failed == 1));
    assert_eq!(worker2.stats().last_error_kind, Some("missing_secret"));
    assert_eq!(receiver.hits(), 0, "must never send unsigned webhook when secret is whitespace");
    worker2.shutdown();
}

#[test]
fn worker_pauses_while_offline_and_resumes_when_online() {
    let receiver = TestWebhookReceiver::start();
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: receiver.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"offline-test-secret").unwrap()),
        opening: 1,
        offline: true,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(1, event_with_seq(11)));
    thread::sleep(Duration::from_millis(150));
    assert_eq!(receiver.hits(), 0, "must not deliver while Work Offline is enabled");
    assert_eq!(worker.stats().sent, 0);
    assert_eq!(worker.stats().queued, 1);

    worker.set_offline(false);
    assert!(wait_until(Duration::from_secs(3), || worker.stats().sent == 1));
    assert_eq!(receiver.hits(), 1);
    worker.shutdown();
}

#[test]
fn worker_drops_queued_events_on_opening_change() {
    let receiver = TestWebhookReceiver::start();
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: receiver.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"opening-test-secret").unwrap()),
        opening: 1,
        offline: true,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(1, event_with_seq(101)));
    assert!(worker.enqueue(1, event_with_seq(102)));
    assert_eq!(worker.stats().queued, 2);

    worker.set_opening(2);
    assert_eq!(worker.stats().queued, 0);
    assert!(!worker.enqueue(1, event_with_seq(103)));
    assert!(worker.enqueue(2, event_with_seq(201)));
    worker.set_offline(false);
    assert!(wait_until(Duration::from_secs(3), || worker.stats().sent == 1));
    thread::sleep(Duration::from_millis(80));
    assert_eq!(receiver.hits(), 1);
    let payload: Value = serde_json::from_slice(&receiver.received()[0].body).unwrap();
    assert_eq!(payload["seq"], 201);
    worker.shutdown();
}

#[test]
fn worker_mark_data_removed_cancels_clears_and_refuses_future_enqueues() {
    let receiver = TestWebhookReceiver::start();
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: receiver.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"wipe-test-secret").unwrap()),
        opening: 1,
        offline: true,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(1, event_with_seq(50)));
    assert_eq!(worker.stats().queued, 1);

    worker.mark_data_removed();
    assert_eq!(worker.stats().queued, 0);
    assert!(!worker.enqueue(1, event_with_seq(51)));
    worker.set_offline(false);
    thread::sleep(Duration::from_millis(120));
    assert_eq!(receiver.hits(), 0);
    assert_eq!(worker.stats().sent, 0);
    worker.shutdown();
}

#[test]
fn worker_enforces_max_webhook_queue_256_by_dropping_oldest() {
    assert_eq!(MAX_WEBHOOK_QUEUE, 256);
    let receiver = TestWebhookReceiver::start();
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: receiver.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"queue-bound-secret").unwrap()),
        opening: 1,
        offline: true,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    for seq in 1..=300u64 {
        assert!(worker.enqueue(1, event_with_seq(seq)));
    }
    let st = worker.stats();
    assert_eq!(st.queued, 256);
    assert_eq!(st.dropped, 44);

    worker.set_offline(false);
    assert!(wait_until(Duration::from_secs(10), || worker.stats().sent == 256));
    let recs = receiver.received();
    assert_eq!(recs.len(), 256);
    let first: Value = serde_json::from_slice(&recs[0].body).unwrap();
    let last: Value = serde_json::from_slice(&recs[255].body).unwrap();
    assert_eq!(first["seq"], 45);
    assert_eq!(last["seq"], 300);
    worker.shutdown();
}

#[test]
fn worker_debug_redacts_secret_and_email_subject() {
    let secret_text = "whsec_NEVER_PRINT_THIS_SECRET_42";
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: "http://127.0.0.1:9999/hook".into(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(secret_text.as_bytes()).unwrap()),
        opening: 1,
        offline: true,
        backoff: fast_backoff(),
    };
    let cfg_dbg = format!("{cfg:?}");
    assert!(!cfg_dbg.contains(secret_text), "config Debug leaked secret: {cfg_dbg}");

    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    let mut ev = event_with_seq(9);
    ev.subject = "PRIVATE_EMAIL_SUBJECT_TOKEN_999".into();
    let _ = worker.enqueue(1, ev);
    let worker_dbg = format!("{worker:?}");
    assert!(!worker_dbg.contains(secret_text), "worker Debug leaked secret: {worker_dbg}");
    assert!(!worker_dbg.contains("PRIVATE_EMAIL_SUBJECT_TOKEN_999"), "worker Debug leaked subject: {worker_dbg}");
    worker.shutdown();
}

#[test]
fn worker_shutdown_and_drop_join_cleanly() {
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: "http://127.0.0.1:9999/hook".into(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"shutdown-secret").unwrap()),
        opening: 1,
        offline: true,
        backoff: fast_backoff(),
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    worker.shutdown();
    worker.shutdown();
    assert!(!worker.enqueue(1, event_with_seq(1)));
    drop(worker);
}
