// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mailcraft_model::watch::{MatchReason, WatchEvent};
use mailcraft_net::webhook::{BackoffPolicy, MAX_ATTEMPTS, WebhookConfig, WebhookSecret};

use crate::watch_webhook::{WatchWebhookWorker, WatchWebhookWorkerConfig};
use crate::{SecretError, SecretStore, webhook_secret_key};

struct CountingStore {
    entries: Mutex<HashMap<String, String>>,
    reads: Arc<AtomicUsize>,
    on_get: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl CountingStore {
    fn with_entry(key: String, val: &str, reads: Arc<AtomicUsize>, on_get: Option<Arc<dyn Fn() + Send + Sync>>) -> Arc<Self> {
        let mut map = HashMap::new();
        map.insert(key, val.to_string());
        Arc::new(Self { entries: Mutex::new(map), reads, on_get })
    }
}

impl SecretStore for CountingStore {
    fn get(&self, key: &str) -> Option<String> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(ref hook) = self.on_get {
            hook();
        }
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

struct ScriptedServer {
    port: u16,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl ScriptedServer {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(usize, &mut TcpStream) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let hits_c = hits.clone();
        let stop_c = stop.clone();
        let handler = Arc::new(handler);
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        let mut buf = Vec::new();
                        let mut tmp = [0u8; 4096];
                        let mut ok_req = false;
                        while let Ok(n) = stream.read(&mut tmp) {
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                ok_req = true;
                                break;
                            }
                        }
                        if ok_req {
                            let idx = hits_c.fetch_add(1, Ordering::SeqCst);
                            handler(idx, &mut stream);
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { port, hits, stop, handle: Some(handle) }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/watch", self.port)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

impl Drop for ScriptedServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn event_seq(seq: u64) -> WatchEvent {
    WatchEvent {
        seq,
        rule_id: "r2-rule".into(),
        matched_at: 1_733_241_600,
        match_reason: MatchReason::Pattern,
        message_id: seq,
        account: 1,
        folder: 2,
        rfc_message_id: format!("<r2-{seq}@example.org>"),
        from: "sender@example.org".into(),
        to: "owner@example.org".into(),
        subject: format!("Subject-{seq}"),
        date: "2026-12-03T12:00:00Z".into(),
        received: "2026-12-03T12:00:01Z".into(),
        snippet: "hello".into(),
        attachments: vec![],
        export_md: None,
        export_eml: None,
        export_pending: false,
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
fn sec_p5_1_mark_data_removed_race_during_pop_blocks_secret_and_delivery() {
    let server = ScriptedServer::start(|_idx, stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
    });
    let url = server.url();
    let key = webhook_secret_key(&url).unwrap();
    let secret_reads = Arc::new(AtomicUsize::new(0));
    let store = CountingStore::with_entry(key, "whsec_race_secret_1", secret_reads.clone(), None);

    let (popped_tx, popped_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(Mutex::new(release_rx));
    let pop_hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = popped_tx.send(());
        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(2));
    });

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url, allow_remote_https: false },
        secret_override: None,
        opening: 1,
        offline: false,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(2),
        },
    };
    let worker = Arc::new(WatchWebhookWorker::start_with_pop_hook(cfg, Some(store), pop_hook).unwrap());
    assert!(worker.enqueue(1, event_seq(1)));

    // Wait until worker_loop has popped the item inside state.lock() and is about to clear delivery_cancel.
    popped_rx.recv_timeout(Duration::from_secs(2)).expect("worker must pop item");

    // Trigger mark_data_removed() on another thread while worker holds state.lock().
    let worker_c = worker.clone();
    let wipe_thread = thread::spawn(move || {
        worker_c.mark_data_removed();
    });
    // Give wipe_thread time to store shutdown_cancel/delivery_cancel and block on state.lock().
    thread::sleep(Duration::from_millis(40));
    let _ = release_tx.send(());
    wipe_thread.join().unwrap();

    // After mark_data_removed() returns, worker must NOT read SecretStore or deliver HTTP attempt #1.
    thread::sleep(Duration::from_millis(150));
    assert_eq!(secret_reads.load(Ordering::SeqCst), 0, "must not read SecretStore after mark_data_removed race");
    assert_eq!(server.hits(), 0, "must not deliver HTTP after mark_data_removed race");
    assert_eq!(worker.stats().sent, 0);
    assert_eq!(worker.stats().failed, 0);
}

#[test]
fn sec_p5_1_shutdown_race_during_pop_blocks_secret_and_joins_fast() {
    let server = ScriptedServer::start(|_idx, stream| {
        thread::sleep(Duration::from_secs(3));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
    });
    let url = server.url();
    let key = webhook_secret_key(&url).unwrap();
    let secret_reads = Arc::new(AtomicUsize::new(0));
    let store = CountingStore::with_entry(key, "whsec_race_shutdown", secret_reads.clone(), None);

    let (popped_tx, popped_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(Mutex::new(release_rx));
    let pop_hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = popped_tx.send(());
        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(2));
    });

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url, allow_remote_https: false },
        secret_override: None,
        opening: 1,
        offline: false,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(4),
        },
    };
    let mut worker = WatchWebhookWorker::start_with_pop_hook(cfg, Some(store), pop_hook).unwrap();
    assert!(worker.enqueue(1, event_seq(2)));
    popped_rx.recv_timeout(Duration::from_secs(2)).expect("worker must pop item");

    let releaser = thread::spawn(move || {
        thread::sleep(Duration::from_millis(40));
        let _ = release_tx.send(());
    });
    let started = Instant::now();
    worker.shutdown();
    let elapsed = started.elapsed();
    releaser.join().unwrap();

    assert!(elapsed < Duration::from_secs(1), "shutdown stalled for {elapsed:?}");
    assert_eq!(secret_reads.load(Ordering::SeqCst), 0, "must not read SecretStore after shutdown race");
    assert_eq!(server.hits(), 0, "must not deliver HTTP after shutdown race");
    assert_eq!(worker.stats().failed, 0);
}

#[test]
fn sec_p5_1_mark_data_removed_mid_secret_lookup_blocks_http_delivery() {
    let server = ScriptedServer::start(|_idx, stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
    });
    let url = server.url();
    let key = webhook_secret_key(&url).unwrap();
    let secret_reads = Arc::new(AtomicUsize::new(0));
    let (in_get_tx, in_get_rx) = mpsc::channel::<()>();
    let (wiped_tx, wiped_rx) = mpsc::channel::<()>();
    let wiped_rx = Arc::new(Mutex::new(wiped_rx));
    let on_get: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = in_get_tx.send(());
        let _ = wiped_rx.lock().unwrap().recv_timeout(Duration::from_secs(2));
    });
    let store = CountingStore::with_entry(key, "whsec_mid_lookup", secret_reads.clone(), Some(on_get));

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url, allow_remote_https: false },
        secret_override: None,
        opening: 1,
        offline: false,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(2),
        },
    };
    let mut worker = WatchWebhookWorker::start(cfg, Some(store)).unwrap();
    assert!(worker.enqueue(1, event_seq(3)));
    in_get_rx.recv_timeout(Duration::from_secs(2)).expect("worker must enter SecretStore::get");
    worker.mark_data_removed();
    let _ = wiped_tx.send(());
    thread::sleep(Duration::from_millis(120));
    assert_eq!(server.hits(), 0, "must not deliver HTTP if mark_data_removed ran during secret lookup");
    assert_eq!(worker.stats().sent, 0);
    assert_eq!(worker.stats().failed, 0);
    worker.shutdown();
}

#[test]
fn sec_p5_3_and_corr_nb1_inflight_opening_cancel_is_fast_and_not_failed() {
    // Kills P5SM14 (in-flight opening cancel) and P5CM17 (cancelled delivery must not increment failed).
    let (in_flight_tx, in_flight_rx) = mpsc::channel::<()>();
    let in_flight_tx = Arc::new(Mutex::new(Some(in_flight_tx)));
    let server = ScriptedServer::start(move |idx, stream| {
        if idx == 0 {
            if let Some(tx) = in_flight_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            // Hold connection open without replying until client cancels or 4.5s passes.
            let _ = stream.set_read_timeout(Some(Duration::from_millis(4500)));
            let mut sink = [0u8; 64];
            let _ = stream.read(&mut sink);
        } else {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: server.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"whsec_opening_cancel").unwrap()),
        opening: 1,
        offline: false,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(4),
        },
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(1, event_seq(10)));
    in_flight_rx.recv_timeout(Duration::from_secs(2)).expect("attempt #1 must be in-flight");

    let started = Instant::now();
    worker.set_opening(2);
    assert!(worker.enqueue(2, event_seq(20)));
    assert!(wait_until(Duration::from_millis(1500), || worker.stats().sent == 1), "opening-2 event must deliver promptly after in-flight cancel");
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_millis(1500), "in-flight opening cancel took too long: {elapsed:?}");
    let st = worker.stats();
    assert_eq!(st.sent, 1);
    assert_eq!(st.failed, 0, "cancelled in-flight delivery must not increment failed");
    assert_eq!(st.last_error_kind, None);
    worker.shutdown();
}

#[test]
fn sec_p5_3_inflight_mark_data_removed_cancels_active_io_promptly() {
    // Kills P5SM15 (in-flight mark_data_removed delivery_cancel).
    let (in_flight_tx, in_flight_rx) = mpsc::channel::<()>();
    let in_flight_tx = Arc::new(Mutex::new(Some(in_flight_tx)));
    let client_closed = Arc::new(AtomicBool::new(false));
    let client_closed_c = client_closed.clone();

    let server = ScriptedServer::start(move |_idx, stream| {
        if let Some(tx) = in_flight_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
        let _ = stream.set_read_timeout(Some(Duration::from_millis(4500)));
        let mut sink = [0u8; 64];
        match stream.read(&mut sink) {
            Ok(0) => client_closed_c.store(true, Ordering::SeqCst),
            Err(ref e) if !matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {
                client_closed_c.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
    });

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: server.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"whsec_wipe_inflight").unwrap()),
        opening: 1,
        offline: false,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10), Duration::from_millis(10)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(4),
        },
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(1, event_seq(30)));
    in_flight_rx.recv_timeout(Duration::from_secs(2)).expect("attempt #1 must be in-flight");

    let started = Instant::now();
    // Call mark_data_removed() WITHOUT calling shutdown() yet so P5SM15 cannot be masked by shutdown().
    worker.mark_data_removed();
    assert!(
        wait_until(Duration::from_millis(1500), || client_closed.load(Ordering::SeqCst)),
        "mark_data_removed must cancel active HTTP I/O promptly (elapsed {:?})",
        started.elapsed()
    );
    assert!(started.elapsed() < Duration::from_millis(1500));
    assert_eq!(worker.stats().failed, 0);
    worker.shutdown();
}

#[test]
fn sec_p5_3_offline_pauses_retry_backoff_until_online() {
    // Kills P5SM17 (offline pause during retry backoff).
    let (hit0_tx, hit0_rx) = mpsc::channel::<()>();
    let (offline_set_tx, offline_set_rx) = mpsc::channel::<()>();
    let hit0_tx = Arc::new(Mutex::new(Some(hit0_tx)));
    let offline_set_rx = Arc::new(Mutex::new(offline_set_rx));

    let server = ScriptedServer::start(move |idx, stream| {
        if idx == 0 {
            if let Some(tx) = hit0_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let _ = offline_set_rx.lock().unwrap().recv_timeout(Duration::from_secs(2));
            let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        } else {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });

    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: server.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"whsec_offline_backoff").unwrap()),
        opening: 1,
        offline: false,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(80), Duration::from_millis(80), Duration::from_millis(80), Duration::from_millis(80)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(2),
        },
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(1, event_seq(40)));
    hit0_rx.recv_timeout(Duration::from_secs(2)).expect("attempt #1 must arrive");

    // Switch offline before 503 response is sent so worker enters backoff while offline.
    worker.set_offline(true);
    let _ = offline_set_tx.send(());

    // Sleep well past the 80ms backoff delay; attempt #2 MUST NOT fire while offline.
    thread::sleep(Duration::from_millis(320));
    assert_eq!(server.hits(), 1, "retry backoff must remain paused while offline");
    assert_eq!(worker.stats().sent, 0);

    // Go back online and confirm retry completes.
    worker.set_offline(false);
    assert!(wait_until(Duration::from_secs(2), || worker.stats().sent == 1));
    assert_eq!(server.hits(), 2);
    worker.shutdown();
}

#[test]
fn corr_nb1_set_opening_same_opening_retains_queued_events() {
    // Kills P5CM18 (set_opening(same_opening) must retain queued items).
    let server = ScriptedServer::start(|_idx, stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
    });
    let cfg = WatchWebhookWorkerConfig {
        webhook: WebhookConfig { url: server.url(), allow_remote_https: false },
        secret_override: Some(WebhookSecret::new(b"whsec_same_opening").unwrap()),
        opening: 7,
        offline: true,
        backoff: BackoffPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delays: [Duration::ZERO, Duration::from_millis(5), Duration::from_millis(5), Duration::from_millis(5), Duration::from_millis(5)],
            max_jitter: Duration::ZERO,
            request_patience: Duration::from_secs(2),
        },
    };
    let mut worker = WatchWebhookWorker::start(cfg, None).unwrap();
    assert!(worker.enqueue(7, event_seq(70)));
    assert!(worker.enqueue(7, event_seq(71)));
    assert_eq!(worker.stats().queued, 2);

    worker.set_opening(7);
    assert_eq!(worker.stats().queued, 2, "set_opening with same opening must not drop queued items");

    worker.set_offline(false);
    assert!(wait_until(Duration::from_secs(3), || worker.stats().sent == 2));
    assert_eq!(server.hits(), 2);
    worker.shutdown();
}
