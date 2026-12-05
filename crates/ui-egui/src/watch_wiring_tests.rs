// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! End-to-end & lifecycle tests for Part 6A UI-egui watch wiring:
//! - IMAP sync arrival -> `.md`/`.eml` export + signed loopback webhook POST + `watch.events` ack
//! - Graph unfetched stub arrival -> `watch_fetch_wanted` priority fetch -> deferred export
//! - `File > New` / `replace_mailbox` -> `set_opening` & stale webhook drop
//! - `Work Offline` -> `set_offline(true)` pauses HTTP delivery, online resumes
//! - `ui.removeAllData` -> `mark_data_removed`, clears watch state, forgets `watch-webhook-hmac:*`,
//!   and refuses subsequent `drain_watch_outbox()`
//! - `ui.inspect` -> zero leakage of webhook URL, HMAC secret, `watch-webhook-hmac:*`, or export root
//! - `watch.add` (`notifyRetroactive: true`) via `execute` drains to `watch_webhook`

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_host::{SecretError, SecretStore, WEBHOOK_SECRET_PREFIX, webhook_secret_key};
use mailcraft_model::sync::{
    FolderDelta, FolderListing, GraphFetchResult, GraphFetched, GraphFolder, GraphMailResult, GraphMessage, MessagePage, ServerMessage, SyncRequest,
    SyncResult, Tokens,
};
use mailcraft_model::untrusted::{UNTRUSTED_CLOSE, UNTRUSTED_OPEN};
use mailcraft_model::watch::WatchEvent;
use mailcraft_model::{Address, FolderKind, Mailbox, Message};
use serde_json::{Value, json};

use crate::data_removal::{DataWipe, WipeReport};
use crate::graph_fetch::GraphFetchJob;
use crate::watch_wiring::WatchWebhookSink;
use crate::{GraphRequest, GraphResult, MailApp, Services};

const NOW: i64 = 1_764_633_600;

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

#[derive(Clone, Default)]
struct NoopWipe;

impl DataWipe for NoopWipe {
    fn erase(&self, _mailbox: Option<&Path>) -> WipeReport {
        WipeReport::default()
    }
}

#[derive(Clone, Default)]
struct RecordingSink {
    enqueued: Arc<Mutex<Vec<(u64, WatchEvent)>>>,
    openings: Arc<Mutex<Vec<u64>>>,
    offline_states: Arc<Mutex<Vec<bool>>>,
    data_removed: Arc<AtomicBool>,
    secret_key: Option<String>,
}

impl RecordingSink {
    fn with_secret_key(key: &str) -> Self {
        Self { secret_key: Some(key.to_string()), ..Default::default() }
    }
}

impl WatchWebhookSink for RecordingSink {
    fn enqueue(&self, opening: u64, event: WatchEvent) {
        self.enqueued.lock().unwrap().push((opening, event));
    }
    fn set_opening(&self, opening: u64) {
        self.openings.lock().unwrap().push(opening);
    }
    fn set_offline(&self, offline: bool) {
        self.offline_states.lock().unwrap().push(offline);
    }
    fn mark_data_removed(&self) {
        self.data_removed.store(true, Ordering::SeqCst);
    }
    fn secret_key(&self) -> Option<String> {
        self.secret_key.clone()
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkerSink {
    worker: Mutex<Option<mailcraft_host::watch_webhook::WatchWebhookWorker>>,
    secret_key: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl WorkerSink {
    fn start(url: &str, store: Arc<dyn SecretStore>, opening: u64, offline: bool) -> Arc<Self> {
        let cfg = mailcraft_net::webhook::WebhookConfig { url: url.to_string(), allow_remote_https: false };
        let origin = cfg.origin().unwrap();
        let secret_key = webhook_secret_key(&origin);
        let worker = mailcraft_host::watch_webhook::WatchWebhookWorker::start(
            mailcraft_host::watch_webhook::WatchWebhookWorkerConfig {
                webhook: cfg,
                secret_override: None,
                opening,
                offline,
                backoff: mailcraft_net::webhook::BackoffPolicy {
                    max_attempts: 2,
                    base_delays: [Duration::ZERO, Duration::from_millis(20), Duration::ZERO, Duration::ZERO, Duration::ZERO],
                    max_jitter: Duration::ZERO,
                    request_patience: Duration::from_secs(2),
                },
            },
            Some(store),
        )
        .unwrap();
        Arc::new(Self { worker: Mutex::new(Some(worker)), secret_key })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl WatchWebhookSink for WorkerSink {
    fn enqueue(&self, opening: u64, event: WatchEvent) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            let _ = worker.enqueue(opening, event);
        }
    }
    fn set_opening(&self, opening: u64) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.set_opening(opening);
        }
    }
    fn set_offline(&self, offline: bool) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.set_offline(offline);
        }
    }
    fn mark_data_removed(&self) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.mark_data_removed();
        }
    }
    fn secret_key(&self) -> Option<String> {
        self.secret_key.clone()
    }
    fn shutdown(&self) {
        if let Ok(mut guard) = self.worker.lock()
            && let Some(mut worker) = guard.take()
        {
            worker.shutdown();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
struct CapturedReq {
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
struct LoopbackReceiver {
    port: u16,
    hits: Arc<AtomicUsize>,
    reqs: Arc<Mutex<Vec<CapturedReq>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl LoopbackReceiver {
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
                        if let Some(req) = read_req(&mut stream) {
                            h_hits.fetch_add(1, Ordering::SeqCst);
                            h_reqs.lock().unwrap().push(req);
                        }
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { port, hits, reqs, stop, handle: Some(handle) }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/hook", self.port)
    }

    fn wait_for(&self, expected: usize, max_wait: Duration) -> Vec<CapturedReq> {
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

#[cfg(not(target_arch = "wasm32"))]
impl Drop for LoopbackReceiver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_req(stream: &mut TcpStream) -> Option<CapturedReq> {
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
    let body = buf[body_start..buf.len().min(body_start + content_len)].to_vec();
    Some(CapturedReq { headers, body })
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn imap_sync_arrival_exports_and_enqueues_signed_loopback_webhook_and_watch_events_ack() {
    let tmp = tempfile::tempdir().unwrap();
    let export_root = tmp.path().join("exports");
    std::fs::create_dir(&export_root).unwrap();

    let server = LoopbackReceiver::start();
    let url = server.url();
    let origin = mailcraft_net::webhook::validate_webhook_url(&url, false).unwrap().origin();
    let secret_key = webhook_secret_key(&origin).unwrap();
    let secret_str = "super-secret-ui-e2e-hmac-key";
    let store = MemStore::default();
    store.set(&secret_key, secret_str).unwrap();

    let sink = WorkerSink::start(&url, Arc::new(store.clone()), 0, false);
    let pipe: Arc<Mutex<Option<mpsc::Sender<SyncResult>>>> = Default::default();
    let feed = Arc::clone(&pipe);

    let services = Services {
        secrets: Some(Arc::new(store)),
        watch_webhook: Some(sink.clone()),
        watch_export_root: Some(export_root.clone()),
        sync: Some(Box::new(move |_: SyncRequest| {
            let (tx, rx) = mpsc::channel();
            *feed.lock().unwrap() = Some(tx);
            rx
        })),
        ..Services::default()
    };

    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("Local", "local@example.org"), NOW, 0), services);
    app.autosave = false;

    assert_eq!(app.session.watch_export_root(), Some(export_root.as_path()));

    let acct = app
        .execute(
            "account.add",
            json!({
                "email": "ada@imap.example",
                "incoming": {"host": "imap.example", "port": 993},
                "outgoing": {"host": "smtp.example", "port": 465}
            }),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let inbox = app.session.mailbox.folder_of_kind(acct, FolderKind::Inbox).unwrap();

    // Baseline sync so uid_seen = 1 is established.
    assert_eq!(app.execute("ui.sync", json!({"account": acct, "password": "pw"})).unwrap()["started"], true);
    let init = FolderDelta {
        id: Some(inbox),
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen: 1,
        complete: true,
        new: vec![Message { uid: 1, from: Address::new("Init", "init@example.org"), subject: "Init".into(), date: NOW - 100, ..Default::default() }],
        ..Default::default()
    };
    pipe.lock().unwrap().as_ref().unwrap().send(SyncResult { account: acct, folders: vec![init], ..Default::default() }).unwrap();
    app.poll_sync();

    app.execute(
        "watch.add",
        json!({
            "id": "e2e-inv",
            "label": "E2E Invoices",
            "subjectContains": ["Invoice"],
            "exportDir": "invoices",
            "retroactive": false
        }),
    )
    .unwrap();

    // Live arrival through poll_sync -> apply_sync_parts -> drain_watch_outbox.
    assert_eq!(app.execute("ui.sync", json!({"account": acct, "password": "pw"})).unwrap()["started"], true);
    let delta = FolderDelta {
        id: Some(inbox),
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen: 2,
        complete: true,
        new: vec![Message {
            uid: 2,
            from: Address::new("Billing", "billing@acme.example"),
            subject: "Invoice #42".into(),
            message_id: "inv-42@acme.example".into(),
            date: NOW,
            received: NOW,
            ..Default::default()
        }],
        ..Default::default()
    };
    pipe.lock().unwrap().as_ref().unwrap().send(SyncResult { account: acct, folders: vec![delta], ..Default::default() }).unwrap();
    app.poll_sync();

    // Verify signed HTTP POST arrived with verified HMAC-SHA256 signature and export paths.
    let reqs = server.wait_for(1, Duration::from_secs(4));
    assert_eq!(reqs.len(), 1, "expected 1 signed webhook POST, got {reqs:?}");
    let req = &reqs[0];
    assert_eq!(req.headers.get("x-ouromail-event").map(String::as_str), Some("watch.match"));
    let delivery_id = req.headers.get("x-ouromail-delivery").expect("delivery header");
    let ts: i64 = req.headers.get("x-ouromail-timestamp").expect("timestamp header").parse().unwrap();
    let sig = req.headers.get("x-ouromail-signature-256").expect("signature header");
    let secret = mailcraft_net::webhook::WebhookSecret::new(secret_str).unwrap();
    assert!(mailcraft_net::webhook::verify_signature(&secret, ts, delivery_id, &req.body, sig), "webhook HMAC-SHA256 signature must verify");
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["watchId"], "e2e-inv");
    assert_eq!(body["untrusted"], true);
    let md_framed = body["export"]["md"].as_str().expect("export.md in webhook payload");
    let eml_framed = body["export"]["eml"].as_str().expect("export.eml in webhook payload");
    assert!(md_framed.starts_with(UNTRUSTED_OPEN) && md_framed.ends_with(UNTRUSTED_CLOSE));
    assert!(eml_framed.starts_with(UNTRUSTED_OPEN) && eml_framed.ends_with(UNTRUSTED_CLOSE));

    // Verify watch.events read + ackUpTo and files on disk.
    let evs = app.execute("watch.events", json!({"rule": "e2e-inv"})).unwrap();
    let list = evs["events"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    let seq = list[0]["seq"].as_u64().unwrap();
    let md_rel = list[0]["exportMd"].as_str().unwrap();
    let eml_rel = list[0]["exportEml"].as_str().unwrap();
    assert!(export_root.join(md_rel).is_file(), "exported .md missing: {md_rel}");
    assert!(export_root.join(eml_rel).is_file(), "exported .eml missing: {eml_rel}");

    let acked = app.execute("watch.events", json!({"rule": "e2e-inv", "ackUpTo": seq})).unwrap();
    assert_eq!(acked["events"].as_array().unwrap().len(), 0);
    assert_eq!(acked["acked"], 1);

    app.shutdown_watch_webhook();
}

#[test]
fn graph_unfetched_stub_arrival_queues_priority_fetch_and_completes_deferred_export() {
    let tmp = tempfile::tempdir().unwrap();
    let export_root = tmp.path().join("graph-exports");
    std::fs::create_dir(&export_root).unwrap();

    let sink = Arc::new(RecordingSink::default());
    let fetch_jobs: Arc<Mutex<Vec<(GraphFetchJob, mpsc::Sender<GraphFetchResult>)>>> = Default::default();
    let kept_fetch = Arc::clone(&fetch_jobs);

    let services = Services {
        watch_webhook: Some(sink.clone()),
        watch_export_root: Some(export_root.clone()),
        graph_fetch: Some(Box::new(move |job: GraphFetchJob| {
            let (tx, rx) = mpsc::channel();
            kept_fetch.lock().unwrap().push((job, tx));
            rx
        })),
        sync: Some(Box::new(|_: SyncRequest| mpsc::channel().1)),
        graph: Some(Box::new(|req: GraphRequest| {
            let (tx, rx) = mpsc::channel();
            let folder = GraphFolder { id: "inbox-srv".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() };
            let page = MessagePage {
                folder: "inbox-srv".into(),
                messages: vec![GraphMessage {
                    server: ServerMessage { id: "G-INV-1".into(), folder: "inbox-srv".into(), thread: "T-1".into(), ..Default::default() },
                    message_id: "g-inv-1@acme.example".into(),
                    from: Address::new("Billing", "billing@acme.example"),
                    subject: "Graph Invoice #9".into(),
                    preview: "Amount due".into(),
                    sent: NOW,
                    received: NOW,
                    ..Default::default()
                }],
                caught_up: true,
                ..Default::default()
            };
            let mail = GraphMailResult {
                account: req.account.id,
                email: req.account.email,
                listing: Some(FolderListing { folders: vec![folder], complete: true }),
                pages: vec![page],
                ..Default::default()
            };
            let _ = tx.send(GraphResult { account: req.account.id, mail: Some(mail), ..Default::default() });
            rx
        })),
        ..Services::default()
    };

    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("Local", "local@example.org"), NOW, 0), services);
    app.autosave = false;
    app.session.driver.set_auto_sync(false);

    let acct = app.execute("account.add", json!({"email": "ada@m365.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    // Seed inbox as previously caught up so incremental arrival fires watch rules.
    let seed_folders = vec![GraphFolder { id: "inbox-srv".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let seed = GraphMailResult {
        account: acct,
        email: "ada@m365.example".into(),
        listing: Some(FolderListing { folders: seed_folders, complete: true }),
        pages: vec![MessagePage { folder: "inbox-srv".into(), link: "delta-1".into(), caught_up: true, ..Default::default() }],
        ..Default::default()
    };
    mailcraft_engine::cmd::graph_mail::apply_graph_mail(&mut app.session, seed).unwrap();
    let tokens = Tokens { access: "tok-fresh".into(), refresh: "ref".into(), expires_at: mailcraft_time::now() + 3_600, ..Default::default() };
    app.tokens.insert(acct, tokens.clone());
    app.seed_graph_token(acct, tokens);

    app.execute(
        "watch.add",
        json!({
            "id": "graph-inv",
            "label": "Graph Invoices",
            "subjectContains": ["Graph Invoice"],
            "exportDir": "graph-out",
            "retroactive": false
        }),
    )
    .unwrap();

    // Trigger Graph sync and poll it.
    app.execute("ui.sync", json!({"account": acct})).unwrap();
    app.poll_graph();

    // Stub matched immediately: webhook enqueued with export_pending=true, and watch_fetch_wanted queued priority fetch!
    {
        let enq = sink.enqueued.lock().unwrap();
        assert_eq!(enq.len(), 1, "Graph stub arrival must enqueue watch webhook immediately");
        assert!(enq[0].1.export_pending, "unfetched stub event must start with export_pending=true");
    }

    // The watch queue must launch a priority fetch, not merely rely on ordinary background download.
    assert!(app.fetching.is_now_busy(), "watch_fetch_wanted must launch priority fetching immediately");
    assert!(app.session.take_watch_fetch_wanted().is_empty(), "watch_fetch_wanted must be drained");
    app.drive_fetch();
    let pending = std::mem::take(&mut *fetch_jobs.lock().unwrap());
    assert_eq!(pending.len(), 1, "watch_fetch_wanted must schedule priority Graph MIME fetch");
    let (job, tx) = pending.into_iter().next().unwrap();
    assert_eq!(job.request.ids, vec!["G-INV-1".to_string()]);

    // Deliver full MIME body and poll fetch completion.
    let raw_mime = b"From: Billing <billing@acme.example>\r\nTo: Ada <ada@m365.example>\r\nSubject: Graph Invoice #9\r\nDate: Tue, 02 Dec 2025 10:00:00 +0000\r\nMessage-ID: <g-inv-1@acme.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nFull body for invoice 9.\r\n".to_vec();
    tx.send(GraphFetchResult {
        account: acct,
        email: "ada@m365.example".into(),
        fetched: vec![GraphFetched { id: "G-INV-1".into(), mime: raw_mime }],
        ..Default::default()
    })
    .unwrap();
    app.drive_fetch();

    // Deferred `.md` + `.eml` export completed on disk and updated in watch.events!
    let evs = app.execute("watch.events", json!({"rule": "graph-inv"})).unwrap();
    let ev = &evs["events"][0];
    assert_eq!(ev["exportPending"], false, "export_pending must clear after fetch completion: {ev}");
    let md_rel = ev["exportMd"].as_str().expect("deferred exportMd must be set");
    let eml_rel = ev["exportEml"].as_str().expect("deferred exportEml must be set");
    assert!(export_root.join(md_rel).is_file(), "deferred .md missing: {md_rel}");
    assert!(export_root.join(eml_rel).is_file(), "deferred .eml missing: {eml_rel}");

    // A watch-triggered MIME download in flight is also cancelled before Remove data returns.
    let message = ev["messageId"].as_u64().unwrap();
    Arc::make_mut(app.session.mailbox.messages.get_mut(&message).unwrap()).unfetched = true;
    assert!(app.fetch_now(acct, &[message]));
    let (pending_job, pending_reply) = fetch_jobs.lock().unwrap().pop().unwrap();
    assert!(!pending_job.cancel.load(Ordering::Relaxed));
    app.services.data_wipe = Some(Box::new(NoopWipe));
    app.execute("ui.removeAllData", json!({})).unwrap();
    assert!(pending_job.cancel.load(Ordering::Relaxed), "Remove data must cancel active MIME fetches");
    assert!(pending_reply.send(GraphFetchResult::default()).is_err(), "late fetch replies must be disconnected");
    let before = fetch_jobs.lock().unwrap().len();
    app.drive_fetch();
    app.drain_watch_outbox();
    assert_eq!(fetch_jobs.lock().unwrap().len(), before, "no fetch may start after Remove data");
}

#[test]
fn replace_mailbox_file_new_updates_opening_on_webhook_sink_and_clears_fetch_queue() {
    let sink = Arc::new(RecordingSink::default());
    let services = Services { watch_webhook: Some(sink.clone()), ..Services::default() };

    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("A", "a@example.org"), NOW, 0), services);
    app.autosave = false;
    let initial_opening = app.session.openings();
    assert_eq!(sink.openings.lock().unwrap().last().copied(), Some(initial_opening));

    // Queue a pending fetch and swap mailbox via file.new.
    app.watch_fetch_queue.push_back(42);
    app.execute("file.new", json!({})).unwrap();
    let new_opening = app.session.openings();
    assert_ne!(new_opening, initial_opening);
    assert_eq!(
        sink.openings.lock().unwrap().last().copied(),
        Some(new_opening),
        "file.new / replace_mailbox must notify watch_webhook.set_opening(new_opening)"
    );
    assert!(app.watch_fetch_queue.is_empty(), "mailbox swap must clear watch_fetch_queue");

    // Direct session.replace_mailbox caught by drop_secrets_if_replaced() too.
    app.session.replace_mailbox(Mailbox::with_local_account("B", "b@example.org"), None);
    app.drop_secrets_if_replaced();
    let third_opening = app.session.openings();
    assert_eq!(
        sink.openings.lock().unwrap().last().copied(),
        Some(third_opening),
        "drop_secrets_if_replaced must notify watch_webhook.set_opening on direct replace_mailbox"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn work_offline_pauses_webhook_http_delivery_and_resumes_when_online() {
    let server = LoopbackReceiver::start();
    let url = server.url();
    let origin = mailcraft_net::webhook::validate_webhook_url(&url, false).unwrap().origin();
    let secret_key = webhook_secret_key(&origin).unwrap();
    let store = MemStore::default();
    store.set(&secret_key, "offline-test-secret").unwrap();

    let sink = WorkerSink::start(&url, Arc::new(store.clone()), 0, false);
    let services = Services { secrets: Some(Arc::new(store)), watch_webhook: Some(sink.clone()), ..Services::default() };

    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), services);
    app.autosave = false;

    // Flip Work Offline ON.
    app.execute("sync.offline", json!({"value": true})).unwrap();
    assert!(app.offline());

    // Add a rule with notifyRetroactive=true while offline: outbox drains to worker, but worker MUST pause HTTP!
    app.execute(
        "watch.add",
        json!({
            "id": "offline-rule",
            "label": "Offline Rule",
            "subjectContains": ["roadmap"],
            "retroactive": true,
            "retroactiveWindowDays": 365,
            "notifyRetroactive": true
        }),
    )
    .unwrap();

    thread::sleep(Duration::from_millis(200));
    assert_eq!(server.hits.load(Ordering::SeqCst), 0, "Work Offline must pause ALL webhook HTTP deliveries (D3 A)");

    // Flip Work Offline OFF: queued delivery resumes and arrives!
    app.execute("sync.offline", json!({"value": false})).unwrap();
    assert!(!app.offline());
    let reqs = server.wait_for(1, Duration::from_secs(4));
    assert_eq!(reqs.len(), 1, "going back online must resume queued webhook delivery");
    app.shutdown_watch_webhook();
}

#[test]
fn remove_all_data_wipes_watch_state_forgets_hmac_secrets_and_blocks_subsequent_drains() {
    let store = MemStore::default();
    let active_key = format!("{WEBHOOK_SECRET_PREFIX}http://127.0.0.1:9191");
    let older_key = format!("{WEBHOOK_SECRET_PREFIX}https://hooks.older.example:443");
    store.set(&active_key, "active-hmac-secret").unwrap();
    store.set(&older_key, "older-hmac-secret").unwrap();

    let sink = Arc::new(RecordingSink::with_secret_key(&active_key));
    let services = Services {
        data_wipe: Some(Box::new(NoopWipe)),
        secrets: Some(Arc::new(store.clone())),
        watch_webhook: Some(sink.clone()),
        watch_export_root: Some(PathBuf::from("/tmp/fake-root")),
        ..Services::default()
    };

    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), services);
    app.autosave = false;
    app.ui.watch_webhook_secret_keys.push(older_key.clone());

    app.execute(
        "watch.add",
        json!({
            "id": "wipe-rule",
            "label": "Wipe Rule",
            "subjectContains": ["roadmap"],
            "retroactive": true,
            "retroactiveWindowDays": 365
        }),
    )
    .unwrap();
    assert!(!app.session.watch_state().rules.is_empty());
    assert!(!app.session.watch_state().events.is_empty());

    // Run ui.removeAllData.
    app.execute("ui.removeAllData", json!({})).unwrap();

    assert!(app.data_removed);
    assert!(sink.data_removed.load(Ordering::SeqCst), "ui.removeAllData must call watch_webhook.mark_data_removed()");
    assert!(app.session.watch_state().rules.is_empty(), "ui.removeAllData must clear in-memory watch rules");
    assert!(app.session.watch_state().events.is_empty(), "ui.removeAllData must clear in-memory watch events");
    assert!(app.session.watch_export_root().is_none(), "ui.removeAllData must clear watch_export_root");
    assert!(store.get(&active_key).is_none(), "ui.removeAllData must forget active watch-webhook-hmac:* secret");
    assert!(store.get(&older_key).is_none(), "ui.removeAllData must forget remembered watch-webhook-hmac:* secret");

    // Subsequent drain_watch_outbox after Remove data must discard outbox & fetch_wanted with 0 enqueues!
    // Trigger watch.add directly on Session (bypassing MailApp) with notifyRetroactive=true to populate outbox.
    app.session
        .run(
            "watch.add",
            &json!({
                "id": "post-wipe",
                "label": "Post Wipe",
                "subjectContains": ["roadmap"],
                "retroactive": true,
                "retroactiveWindowDays": 365,
                "notifyRetroactive": true
            }),
        )
        .unwrap();
    let before = sink.enqueued.lock().unwrap().len();
    app.drain_watch_outbox();
    assert_eq!(sink.enqueued.lock().unwrap().len(), before, "drain_watch_outbox must enqueue ZERO events after Remove data");
    assert!(app.session.take_watch_outbox().is_empty(), "drain_watch_outbox must discard outbox after Remove data");
    assert!(app.session.take_watch_fetch_wanted().is_empty(), "drain_watch_outbox must discard fetch_wanted after Remove data");
}

#[test]
fn ui_inspect_never_leaks_webhook_url_secret_key_or_export_root() {
    let secret_origin_url = "https://hooks.secret-tenant.example:8443";
    let secret_key = format!("{WEBHOOK_SECRET_PREFIX}{secret_origin_url}");
    let export_dir = "/tmp/owner-only-watch-export-sentinel-98765";
    let store = MemStore::default();
    store.set(&secret_key, "never-leak-hmac-token-xyz").unwrap();

    let sink = Arc::new(RecordingSink::with_secret_key(&secret_key));
    let services = Services {
        secrets: Some(Arc::new(store)),
        watch_webhook: Some(sink),
        watch_export_root: Some(PathBuf::from(export_dir)),
        ..Services::default()
    };

    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("A", "a@example.org"), NOW, 0), services);
    app.autosave = false;
    // Also explicitly simulate a previously persisted remembered key in ui.json.
    if !app.ui.remembered_keys.contains(&secret_key) {
        app.ui.remembered_keys.push(secret_key.clone());
    }

    let ctx = egui::Context::default();
    let inspected = crate::control::inspect(&mut app, &ctx);
    let serialized = serde_json::to_string(&inspected).unwrap();

    assert!(!serialized.contains(WEBHOOK_SECRET_PREFIX), "ui.inspect leaked WEBHOOK_SECRET_PREFIX: {serialized}");
    assert!(!serialized.contains("hooks.secret-tenant.example"), "ui.inspect leaked webhook origin/URL: {serialized}");
    assert!(!serialized.contains("never-leak-hmac-token-xyz"), "ui.inspect leaked webhook secret: {serialized}");
    assert!(!serialized.contains("owner-only-watch-export-sentinel-98765"), "ui.inspect leaked watch_export_root: {serialized}");
}

#[test]
fn watch_add_with_notify_retroactive_via_execute_drains_to_webhook_sink() {
    let sink = Arc::new(RecordingSink::default());
    let services = Services { watch_webhook: Some(sink.clone()), ..Services::default() };

    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), services);
    app.autosave = false;

    app.execute(
        "watch.add",
        json!({
            "id": "retro-notify",
            "label": "Retro Notify",
            "subjectContains": ["roadmap"],
            "retroactive": true,
            "retroactiveWindowDays": 365,
            "notifyRetroactive": true
        }),
    )
    .unwrap();

    let enq = sink.enqueued.lock().unwrap();
    assert!(!enq.is_empty(), "watch.add with notifyRetroactive=true must drain watch_outbox to watch_webhook");
    assert_eq!(enq[0].0, app.session.openings());
    assert_eq!(enq[0].1.rule_id, "retro-notify");
}
