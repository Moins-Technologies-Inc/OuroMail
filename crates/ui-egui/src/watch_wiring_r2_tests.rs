// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round-2 security and lifecycle regression tests (`SEC-P6-1`, `SEC-P6-2`: `SM02`, `SM05`, `SM08`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_engine::agent::Class;
use mailcraft_host::{SecretError, SecretStore, WEBHOOK_SECRET_PREFIX};
use mailcraft_model::sync::{FolderListing, GraphFetchResult, GraphFolder, GraphMailResult, GraphMessage, MessagePage, ServerMessage, Tokens};
use mailcraft_model::watch::WatchEvent;
use mailcraft_model::{Address, FolderKind, Mailbox};
use serde_json::json;

use crate::control::{ControlRequest, Outcome, handle, inspect};
use crate::data_removal::{DataWipe, WipeReport};
use crate::graph_fetch::GraphFetchJob;
use crate::watch_wiring::WatchWebhookSink;
use crate::{MailApp, Services, UiState};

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

/// A keyring that refuses to delete keys (simulating a locked/stuck store).
#[derive(Clone, Default)]
struct StuckStore(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for StuckStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(key.to_string(), secret.to_string());
        Ok(())
    }
    fn delete(&self, _key: &str) {}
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
    fn enqueue(&self, _opening: u64, _event: WatchEvent) {}
    fn set_opening(&self, _opening: u64) {}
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

/// SEC-P6-1 (`P01`): `ui.rememberSignIn {"value": false}` (agent-reachable with `Class::Accounts`)
/// must leave active, remembered (`watch_webhook_secret_keys`), and legacy (`remembered_keys`)
/// `watch-webhook-hmac:*` secrets intact in `Services::secrets` while still forgetting mail
/// account credentials; only `ui.removeAllData` (`Access::Never`) may delete `watch-webhook-hmac:*`
/// entries, and `ui.inspect` must never expose `watchWebhookSecretKeys` or any origin/secret.
#[test]
fn p01_remember_sign_in_false_preserves_watch_webhook_hmac_secrets_while_remove_all_data_deletes_them() {
    let store = MemStore::default();
    let active_key = format!("{WEBHOOK_SECRET_PREFIX}http://127.0.0.1:9191");
    let older_key = format!("{WEBHOOK_SECRET_PREFIX}https://hooks.older.example:443");
    let legacy_key = format!("{WEBHOOK_SECRET_PREFIX}https://hooks.legacy.example:8443");
    store.set(&active_key, "active-hmac-secret").unwrap();
    store.set(&older_key, "older-hmac-secret").unwrap();
    store.set(&legacy_key, "legacy-hmac-secret").unwrap();

    let sink = Arc::new(RecordingSink::with_secret_key(&active_key));
    let services = Services {
        data_wipe: Some(Box::new(NoopWipe)),
        secrets: Some(Arc::new(store.clone())),
        watch_webhook: Some(sink.clone()),
        ..Services::default()
    };

    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("A", "a@example.org"), NOW, 0), services);
    app.autosave = false;
    assert!(
        !app.ui.remembered_keys.contains(&active_key),
        "SEC-P6-1: register_watch_webhook_secret_key must keep watch-webhook-hmac:* out of remembered_keys"
    );
    assert!(
        app.ui.watch_webhook_secret_keys.contains(&active_key),
        "register_watch_webhook_secret_key must record active key in dedicated watch_webhook_secret_keys"
    );

    let acct_id = app
        .execute(
            "account.add",
            json!({
                "email": "ada@example.org",
                "incoming": {"host": "imap.example.org", "port": 993, "security": "tls"},
                "outgoing": {"host": "smtp.example.org", "port": 465, "security": "tls"}
            }),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let acct = app.session.mailbox.account(acct_id).unwrap().clone();
    let mail_pw_key = MailApp::secret_key("password", &acct);
    store.set(&mail_pw_key, "mail-account-password").unwrap();
    app.index_secret_key(mail_pw_key.clone());
    app.ui.watch_webhook_secret_keys.push(older_key.clone());
    app.ui.remembered_keys.push(legacy_key.clone());

    let ctx = egui::Context::default();
    let inspected_before = serde_json::to_string(&inspect(&mut app, &ctx)).unwrap();
    assert!(!inspected_before.contains("watchWebhookSecretKeys"), "ui.inspect must redact watchWebhookSecretKeys");
    assert!(!inspected_before.contains(WEBHOOK_SECRET_PREFIX), "ui.inspect must not leak watch-webhook-hmac:*");
    assert!(!inspected_before.contains("hooks.older.example"), "ui.inspect must not leak remembered webhook origins");
    assert!(!inspected_before.contains("hooks.legacy.example"), "ui.inspect must not leak legacy webhook origins");

    // Agent with Class::Accounts invokes ui.rememberSignIn {"value": false}.
    let (req, _rx) = ControlRequest::new("ui.rememberSignIn", json!({"value": false}));
    let req = req.from_agent(vec![Class::Accounts]);
    match handle(&mut app, &ctx, &req) {
        Outcome::Done(resp) => {
            assert_eq!(resp["ok"], true, "ui.rememberSignIn with Class::Accounts should succeed: {resp}");
            assert_eq!(resp["result"]["value"], false);
        }
        _ => panic!("ui.rememberSignIn should finish synchronously"),
    }

    assert!(store.get(&mail_pw_key).is_none(), "ui.rememberSignIn false must still forget mail account passwords");
    assert_eq!(
        store.get(&active_key).as_deref(),
        Some("active-hmac-secret"),
        "SEC-P6-1: ui.rememberSignIn false must NOT delete active watch-webhook-hmac:* secret"
    );
    assert_eq!(
        store.get(&older_key).as_deref(),
        Some("older-hmac-secret"),
        "SEC-P6-1: ui.rememberSignIn false must NOT delete remembered watch-webhook-hmac:* secret"
    );
    assert_eq!(
        store.get(&legacy_key).as_deref(),
        Some("legacy-hmac-secret"),
        "SEC-P6-1: ui.rememberSignIn false must NOT delete legacy watch-webhook-hmac:* secret"
    );

    // Only ui.removeAllData (Access::Never) deletes all watch-webhook-hmac:* entries.
    app.execute("ui.removeAllData", json!({})).unwrap();
    assert!(store.get(&active_key).is_none(), "ui.removeAllData must delete active watch-webhook-hmac:* secret");
    assert!(store.get(&older_key).is_none(), "ui.removeAllData must delete remembered watch-webhook-hmac:* secret");
    assert!(store.get(&legacy_key).is_none(), "ui.removeAllData must delete legacy watch-webhook-hmac:* secret");
    assert!(app.ui.watch_webhook_secret_keys.is_empty(), "watch_webhook_secret_keys must be empty after full removal");
}

/// SEC-P6-1 redaction check: even if a stuck keyring leaves a `watch-webhook-hmac:*` key behind
/// after `ui.removeAllData`, `ui.inspect` must still leak zero origins or key names.
#[test]
fn p01_stuck_keyring_after_remove_all_data_never_leaks_watch_webhook_secret_keys_in_inspect() {
    let store = StuckStore::default();
    let stuck_key = format!("{WEBHOOK_SECRET_PREFIX}https://hooks.stuck-tenant.example:443");
    store.set(&stuck_key, "stuck-secret").unwrap();

    let sink = Arc::new(RecordingSink::with_secret_key(&stuck_key));
    let services = Services { data_wipe: Some(Box::new(NoopWipe)), secrets: Some(Arc::new(store)), watch_webhook: Some(sink), ..Services::default() };
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("A", "a@example.org"), NOW, 0), services);
    app.autosave = false;

    let res = app.execute("ui.removeAllData", json!({})).unwrap();
    assert!(!res["failed"].as_array().unwrap().is_empty(), "stuck keyring failure should be reported");
    assert!(app.ui.watch_webhook_secret_keys.contains(&stuck_key));

    let ctx = egui::Context::default();
    let inspected = serde_json::to_string(&inspect(&mut app, &ctx)).unwrap();
    assert!(!inspected.contains("watchWebhookSecretKeys"));
    assert!(!inspected.contains("hooks.stuck-tenant.example"));
    assert!(!inspected.contains(WEBHOOK_SECRET_PREFIX));
}

/// SM02: `ui.removeAllData` must clear `services.watch_export_root` as well as
/// `session.watch_export_root()`, ensuring no export is written after data removal.
#[test]
fn sm02_remove_all_data_clears_services_watch_export_root_and_writes_no_export() {
    let dir = std::env::temp_dir().join(format!("mailcraft-sm02-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let services = Services { data_wipe: Some(Box::new(NoopWipe)), watch_export_root: Some(dir.clone()), ..Services::default() };
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), services);
    app.autosave = false;
    assert_eq!(app.services.watch_export_root.as_deref(), Some(dir.as_path()));
    assert_eq!(app.session.watch_export_root(), Some(dir.as_path()));

    app.execute("ui.removeAllData", json!({})).unwrap();

    assert!(app.services.watch_export_root.is_none(), "SM02: ui.removeAllData must clear services.watch_export_root");
    assert!(app.session.watch_export_root().is_none(), "ui.removeAllData must clear session.watch_export_root");

    // Triggering a rule after removal must write zero export files to the former export root.
    app.session
        .run(
            "watch.add",
            &json!({
                "id": "after-wipe",
                "label": "After Wipe",
                "subjectContains": ["roadmap"],
                "exportDir": "should-not-exist",
                "retroactive": true,
                "retroactiveWindowDays": 365
            }),
        )
        .unwrap();
    assert!(!dir.join("should-not-exist").exists(), "SM02: no export may be written after Remove data");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SM05: `apply_prefs` startup restoration of `Work Offline` must synchronize
/// `watch_webhook.set_offline(true)`.
#[test]
fn sm05_apply_prefs_syncs_startup_work_offline_to_watch_webhook_sink() {
    let sink = Arc::new(RecordingSink::default());
    let services = Services { watch_webhook: Some(sink.clone()), ..Services::default() };
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("A", "a@example.org"), NOW, 0), services);
    app.autosave = false;
    assert_eq!(sink.offline_states.lock().unwrap().last().copied(), Some(false));

    let mut ui = UiState::default();
    ui.options.offline = true;
    app.apply_prefs(ui);

    assert!(app.offline(), "apply_prefs must restore Work Offline");
    assert_eq!(
        sink.offline_states.lock().unwrap().last().copied(),
        Some(true),
        "SM05: apply_prefs must propagate startup Work Offline=true to watch_webhook.set_offline(true)"
    );
}

/// SM08: top-level `if self.data_removed { return; }` guard in `drive_fetch` must independently
/// block fetches even when tokens and unfetched messages remain present.
#[test]
fn sm08_drive_fetch_data_removed_guard_blocks_fetches_independently_of_tokens() {
    let fetch_jobs: Arc<Mutex<Vec<GraphFetchJob>>> = Arc::new(Mutex::new(Vec::new()));
    let jobs_ref = Arc::clone(&fetch_jobs);
    let services = Services {
        graph_fetch: Some(Box::new(move |job: GraphFetchJob| {
            let (_tx, rx) = mpsc::channel::<GraphFetchResult>();
            jobs_ref.lock().unwrap().push(job);
            rx
        })),
        ..Services::default()
    };

    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("Local", "local@example.org"), NOW, 0), services);
    app.autosave = false;
    app.session.driver.set_auto_sync(false);

    let acct = app.execute("account.add", json!({"email": "ada@m365.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let folder = GraphFolder { id: "inbox-srv".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() };
    let msg = GraphMessage {
        server: ServerMessage { id: "G-SM08-1".into(), folder: "inbox-srv".into(), thread: "T-SM08".into(), ..Default::default() },
        message_id: "g-sm08-1@acme.example".into(),
        from: Address::new("Billing", "billing@acme.example"),
        subject: "SM08 Unfetched".into(),
        preview: "Snippet".into(),
        sent: NOW,
        received: NOW,
        ..Default::default()
    };
    let page = MessagePage { folder: "inbox-srv".into(), messages: vec![msg], caught_up: true, ..Default::default() };
    let mail = GraphMailResult {
        account: acct,
        email: "ada@m365.example".into(),
        listing: Some(FolderListing { folders: vec![folder], complete: true }),
        pages: vec![page],
        ..Default::default()
    };
    mailcraft_engine::cmd::graph_mail::apply_graph_mail(&mut app.session, mail).unwrap();
    let mid = *app.session.mailbox.messages.keys().next().expect("unfetched Graph stub message");
    assert!(app.session.mailbox.message(mid).unwrap().unfetched);

    // Keep valid tokens in place so only the data_removed guard in drive_fetch blocks the fetch.
    let tokens = Tokens { access: "tok-sm08".into(), refresh: "ref".into(), expires_at: mailcraft_time::now() + 3_600, ..Default::default() };
    app.tokens.insert(acct, tokens.clone());
    app.seed_graph_token(acct, tokens);
    app.session.sel.messages = vec![mid];
    app.session.driver.fetch.opened = None;

    app.data_removed = true;
    app.drive_fetch();
    assert!(fetch_jobs.lock().unwrap().is_empty(), "SM08: drive_fetch must start 0 fetches when data_removed is true");
    assert!(!app.fetching.is_now_busy(), "SM08: fetching must remain idle when data_removed is true");

    // Non-vacuous control: with data_removed=false, the exact same state dispatches a fetch job.
    app.data_removed = false;
    app.drive_fetch();
    assert!(!fetch_jobs.lock().unwrap().is_empty(), "control: drive_fetch must start a fetch when data_removed is false");
}
