// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for desktop owner-only watch CLI flag validation and `DesktopWatchWebhook` adapter.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mailcraft_host::{SecretError, SecretStore, webhook_secret_key};
use mailcraft_model::watch::{MatchReason, WatchEvent};
use mailcraft_net::webhook::{BackoffPolicy, WebhookConfig, WebhookSecret, verify_signature};
use mailcraft_ui_egui::watch_wiring::WatchWebhookSink;

use super::*;

#[derive(Clone, Default)]
struct MemStore(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for MemStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(key.to_string(), secret.to_string());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

struct MiniServer {
    port: u16,
    hits: Arc<AtomicUsize>,
    reqs: Arc<Mutex<Vec<(HashMap<String, String>, Vec<u8>)>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MiniServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (h_hits, h_reqs, h_stop) = (Arc::clone(&hits), Arc::clone(&reqs), Arc::clone(&stop));
        let handle = thread::spawn(move || {
            while !h_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        if let Some(req) = read_http(&mut stream) {
                            h_hits.fetch_add(1, Ordering::SeqCst);
                            h_reqs.lock().unwrap().push(req);
                        }
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
        });
        Self { port, hits, reqs, stop, handle: Some(handle) }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/desktop-hook", self.port)
    }

    fn wait_for(&self, expected: usize, max_wait: Duration) -> Vec<(HashMap<String, String>, Vec<u8>)> {
        let deadline = Instant::now() + max_wait;
        while Instant::now() < deadline {
            if self.hits.load(Ordering::SeqCst) >= expected {
                return self.reqs.lock().unwrap().clone();
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.reqs.lock().unwrap().clone()
    }
}

impl Drop for MiniServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http(stream: &mut TcpStream) -> Option<(HashMap<String, String>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut headers = HashMap::new();
    for line in head.split("\r\n").skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let content_len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let body_start = head_end + 4;
    while buf.len() < body_start + content_len {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    Some((headers, buf[body_start..buf.len().min(body_start + content_len)].to_vec()))
}

fn sample_event(seq: u64) -> WatchEvent {
    WatchEvent {
        seq,
        rule_id: "desktop-rule".into(),
        matched_at: 1_764_633_600,
        match_reason: MatchReason::Pattern,
        message_id: 7,
        account: 1,
        folder: 2,
        rfc_message_id: "msg-7@example.org".into(),
        from: "Billing <billing@acme.example>".into(),
        to: "Ada <ada@example.org>".into(),
        subject: "Desktop Webhook Test".into(),
        date: "2025-12-02T10:00:00Z".into(),
        received: "2025-12-02T10:00:00Z".into(),
        snippet: "Hello".into(),
        attachments: vec![],
        export_md: None,
        export_eml: None,
        export_pending: false,
    }
}

fn fast_backoff() -> BackoffPolicy {
    BackoffPolicy {
        max_attempts: 2,
        base_delays: [Duration::ZERO, Duration::from_millis(20), Duration::ZERO, Duration::ZERO, Duration::ZERO],
        max_jitter: Duration::ZERO,
        request_patience: Duration::from_secs(2),
    }
}

#[cfg(unix)]
#[test]
fn desktop_flags_refuse_symlink_export_dir_including_trailing_slash_and_dot() {
    use std::os::unix::fs::symlink;

    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    let link = tmp.path().join("link");
    std::fs::create_dir(&real).unwrap();
    symlink(&real, &link).unwrap();

    for raw in [link.display().to_string(), format!("{}/", link.display()), format!("{}/.", link.display())] {
        let err = parse_watch_cli_flags(Some(&raw), None, false).expect_err(&format!("must refuse symlink {raw}"));
        assert!(err.contains("symlink"), "error must mention symlink: {err}");
    }
}

#[test]
fn desktop_flags_refuse_parent_dir_regular_file_and_empty_export_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let existing = tmp.path().join("existing");
    let regular = tmp.path().join("plain.txt");
    std::fs::create_dir(&existing).unwrap();
    std::fs::write(&regular, b"hello").unwrap();

    let with_parent = format!("{}/../existing", existing.display());
    assert!(parse_watch_cli_flags(Some(&with_parent), None, false).is_err(), "must refuse ParentDir");
    assert!(parse_watch_cli_flags(Some(regular.to_str().unwrap()), None, false).is_err(), "must refuse regular file");
    assert!(parse_watch_cli_flags(Some("   "), None, false).is_err(), "must refuse blank export dir");

    let ok = parse_watch_cli_flags(Some(existing.to_str().unwrap()), None, false).unwrap();
    assert_eq!(ok.export_dir, Some(std::fs::canonicalize(&existing).unwrap()));
}

#[test]
fn desktop_flags_validate_webhook_url_and_enforce_remote_https_opt_in() {
    // Loopback http allowed by default.
    let ok = parse_watch_cli_flags(None, Some("http://127.0.0.1:8787/hook"), false).unwrap();
    assert_eq!(ok.webhook, Some(WebhookConfig { url: "http://127.0.0.1:8787/hook".into(), allow_remote_https: false }));

    // Remote https refused without opt-in flag.
    assert!(
        parse_watch_cli_flags(None, Some("https://hooks.example.com/watch"), false).is_err(),
        "remote https must be refused without --watch-webhook-allow-remote-https"
    );

    // Remote http refused even WITH opt-in flag.
    assert!(
        parse_watch_cli_flags(None, Some("http://hooks.example.com/watch"), true).is_err(),
        "remote http must be refused even with --watch-webhook-allow-remote-https"
    );

    // Remote https accepted WITH opt-in flag.
    let remote = parse_watch_cli_flags(None, Some("https://hooks.example.com/watch"), true).unwrap();
    assert_eq!(remote.webhook, Some(WebhookConfig { url: "https://hooks.example.com/watch".into(), allow_remote_https: true }));
}

#[test]
fn desktop_adapter_signs_from_keyring_falls_back_to_env_and_fails_closed_without_secret() {
    // 1. Keyring secret takes precedence and signs validly; secret_key() exposes origin key.
    let server = MiniServer::start();
    let url = server.url();
    let cfg = WebhookConfig { url: url.clone(), allow_remote_https: false };
    let origin = cfg.origin().unwrap();
    let expected_key = webhook_secret_key(&origin).unwrap();

    let store = MemStore::default();
    store.set(&expected_key, "keyring-hmac-secret").unwrap();
    let adapter = DesktopWatchWebhook::start_with_env_and_backoff(
        cfg.clone(),
        Some(Arc::new(store)),
        Some("env-fallback-secret".into()),
        0,
        false,
        fast_backoff(),
    )
    .unwrap();
    assert_eq!(adapter.secret_key().as_deref(), Some(expected_key.as_str()));
    adapter.enqueue(0, sample_event(1));
    let reqs = server.wait_for(1, Duration::from_secs(4));
    assert_eq!(reqs.len(), 1);
    let (hdrs, body) = &reqs[0];
    let ts: i64 = hdrs["x-ouromail-timestamp"].parse().unwrap();
    let did = &hdrs["x-ouromail-delivery"];
    let sig = &hdrs["x-ouromail-signature-256"];
    assert!(verify_signature(&WebhookSecret::new("keyring-hmac-secret").unwrap(), ts, did, body, sig));
    adapter.shutdown();

    // 2. Env fallback works when keyring has no entry.
    let server2 = MiniServer::start();
    let cfg2 = WebhookConfig { url: server2.url(), allow_remote_https: false };
    let empty_store = MemStore::default();
    let adapter2 = DesktopWatchWebhook::start_with_env_and_backoff(
        cfg2,
        Some(Arc::new(empty_store)),
        Some("  env-only-hmac-secret  ".into()),
        0,
        false,
        fast_backoff(),
    )
    .unwrap();
    adapter2.enqueue(0, sample_event(2));
    let reqs2 = server2.wait_for(1, Duration::from_secs(4));
    assert_eq!(reqs2.len(), 1);
    let (hdrs2, body2) = &reqs2[0];
    let ts2: i64 = hdrs2["x-ouromail-timestamp"].parse().unwrap();
    assert!(verify_signature(
        &WebhookSecret::new("env-only-hmac-secret").unwrap(),
        ts2,
        &hdrs2["x-ouromail-delivery"],
        body2,
        &hdrs2["x-ouromail-signature-256"]
    ));
    adapter2.shutdown();

    // 3. Missing secret (neither keyring nor env) fails closed: ZERO HTTP requests!
    let server3 = MiniServer::start();
    let cfg3 = WebhookConfig { url: server3.url(), allow_remote_https: false };
    let adapter3 =
        DesktopWatchWebhook::start_with_env_and_backoff(cfg3, Some(Arc::new(MemStore::default())), Some("   ".into()), 0, false, fast_backoff())
            .unwrap();
    adapter3.enqueue(0, sample_event(3));
    thread::sleep(Duration::from_millis(200));
    assert_eq!(server3.hits.load(Ordering::SeqCst), 0, "missing secret must send 0 HTTP requests (fail closed)");
    adapter3.shutdown();
}

#[test]
fn desktop_services_install_owner_export_root_and_webhook_sink() {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    let flags = parse_watch_cli_flags(root.to_str(), Some("http://127.0.0.1:9/watch"), false).unwrap();
    let ctx = egui::Context::default();
    let (dialog, _launcher) = crate::file_dialogs::hook(&ctx);
    let services = crate::services(dialog, ctx, None, None, &flags);
    assert_eq!(services.watch_export_root.as_ref(), Some(&root));
    let sink = services.watch_webhook.as_ref().expect("desktop must install configured worker");
    assert!(sink.secret_key().unwrap().starts_with(mailcraft_host::WEBHOOK_SECRET_PREFIX));
    sink.shutdown();
}

/// SM12: `DesktopWatchWebhook::mark_data_removed()` must clear and zeroize `FallbackSecret`
/// immediately and prevent any subsequent HTTP deliveries.
#[test]
fn sm12_mark_data_removed_clears_fallback_secret_and_stops_delivery() {
    let server = MiniServer::start();
    let cfg = WebhookConfig { url: server.url(), allow_remote_https: false };
    let adapter = DesktopWatchWebhook::start_with_env_and_backoff(
        cfg,
        Some(Arc::new(MemStore::default())),
        Some("fallback-secret-to-wipe".into()),
        0,
        false,
        fast_backoff(),
    )
    .unwrap();
    let key = adapter.secret_key().expect("origin-bound secret key");
    assert_eq!(adapter.fallback.get_for(&key).as_deref(), Some("fallback-secret-to-wipe"));

    adapter.mark_data_removed();

    assert!(adapter.fallback.get_for(&key).is_none(), "SM12: mark_data_removed must clear FallbackSecret immediately");
    adapter.enqueue(0, sample_event(12));
    thread::sleep(Duration::from_millis(150));
    assert_eq!(server.hits.load(Ordering::SeqCst), 0, "no HTTP delivery may run after mark_data_removed");
    adapter.shutdown();
}

/// SM13: A whitespace-only keyring entry must NOT be returned; `EnvFallbackStore::get` must fall
/// back cleanly to `OUROMAIL_WATCH_WEBHOOK_SECRET`, or fail closed (0 HTTP hits) when env is blank.
#[test]
fn sm13_whitespace_only_keyring_entry_falls_back_to_env_or_fails_closed() {
    // Case A: whitespace-only keyring entry + valid env fallback -> delivers signed with env secret.
    let server_ok = MiniServer::start();
    let cfg_ok = WebhookConfig { url: server_ok.url(), allow_remote_https: false };
    let origin_ok = cfg_ok.origin().unwrap();
    let key_ok = webhook_secret_key(&origin_ok).unwrap();
    let store_ok = MemStore::default();
    store_ok.set(&key_ok, "   \t\r\n  ").unwrap();

    let adapter_ok = DesktopWatchWebhook::start_with_env_and_backoff(
        cfg_ok,
        Some(Arc::new(store_ok)),
        Some("env-after-blank-keyring".into()),
        0,
        false,
        fast_backoff(),
    )
    .unwrap();
    adapter_ok.enqueue(0, sample_event(13));
    let reqs = server_ok.wait_for(1, Duration::from_secs(4));
    assert_eq!(reqs.len(), 1, "SM13: whitespace-only keyring must fall back to valid env secret");
    let (hdrs, body) = &reqs[0];
    let ts: i64 = hdrs["x-ouromail-timestamp"].parse().unwrap();
    assert!(verify_signature(
        &WebhookSecret::new("env-after-blank-keyring").unwrap(),
        ts,
        &hdrs["x-ouromail-delivery"],
        body,
        &hdrs["x-ouromail-signature-256"],
    ));
    adapter_ok.shutdown();

    // Case B: whitespace-only keyring entry + blank env -> fails closed with 0 HTTP hits.
    let server_fail = MiniServer::start();
    let cfg_fail = WebhookConfig { url: server_fail.url(), allow_remote_https: false };
    let origin_fail = cfg_fail.origin().unwrap();
    let key_fail = webhook_secret_key(&origin_fail).unwrap();
    let store_fail = MemStore::default();
    store_fail.set(&key_fail, "   \t  ").unwrap();

    let adapter_fail =
        DesktopWatchWebhook::start_with_env_and_backoff(cfg_fail, Some(Arc::new(store_fail)), Some("   ".into()), 0, false, fast_backoff()).unwrap();
    adapter_fail.enqueue(0, sample_event(14));
    thread::sleep(Duration::from_millis(200));
    assert_eq!(server_fail.hits.load(Ordering::SeqCst), 0, "SM13: whitespace-only keyring + blank env must fail closed with 0 HTTP hits");
    adapter_fail.shutdown();
}

/// CORR-NB-3: `DesktopWatchWebhook::shutdown` joins promptly (< 1s) both while paused offline
/// with queued events and while sleeping mid-backoff.
#[test]
fn corr_nb3_shutdown_joins_promptly_while_offline_or_mid_backoff() {
    // 1. Offline with queued event: shutdown must not block waiting for online.
    let server_off = MiniServer::start();
    let cfg_off = WebhookConfig { url: server_off.url(), allow_remote_https: false };
    let adapter_off = DesktopWatchWebhook::start_with_env_and_backoff(
        cfg_off,
        Some(Arc::new(MemStore::default())),
        Some("shutdown-offline-secret".into()),
        0,
        true,
        fast_backoff(),
    )
    .unwrap();
    adapter_off.enqueue(0, sample_event(20));
    thread::sleep(Duration::from_millis(50));
    let t0 = Instant::now();
    adapter_off.shutdown();
    assert!(t0.elapsed() < Duration::from_secs(1), "shutdown while offline took {:?}", t0.elapsed());
    assert_eq!(server_off.hits.load(Ordering::SeqCst), 0);

    // 2. Mid-30s-backoff against a closed loopback port: shutdown must cancel backoff and join < 1s.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = listener.local_addr().unwrap().port();
    drop(listener);
    let long_backoff = BackoffPolicy {
        max_attempts: 4,
        base_delays: [Duration::ZERO, Duration::from_secs(30), Duration::from_secs(30), Duration::from_secs(30), Duration::from_secs(30)],
        max_jitter: Duration::ZERO,
        request_patience: Duration::from_secs(2),
    };
    let cfg_bo = WebhookConfig { url: format!("http://127.0.0.1:{closed_port}/closed"), allow_remote_https: false };
    let adapter_bo = DesktopWatchWebhook::start_with_env_and_backoff(
        cfg_bo,
        Some(Arc::new(MemStore::default())),
        Some("shutdown-backoff-secret".into()),
        0,
        false,
        long_backoff,
    )
    .unwrap();
    adapter_bo.enqueue(0, sample_event(21));
    thread::sleep(Duration::from_millis(120));
    let t1 = Instant::now();
    adapter_bo.shutdown();
    assert!(t1.elapsed() < Duration::from_secs(1), "shutdown mid-backoff took {:?}", t1.elapsed());
}
