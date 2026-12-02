// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! End-to-end desktop host wiring tests for Outlook roaming signature import:
//! `MailApp` -> `Services::outlook_signatures` -> `Host::run_job` -> `mailcraft_host::outlook_signatures`
//! -> Part 2 loopback `StandIn`, plus Work Offline, MFU-S2 concurrent re-sign-in stamp guard,
//! live `SignInRefused`, and exit cleanup. Zero live network; synthetic `example.org` data only.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_host::outlook_signatures::{
    FetchedOutlookSignatures, OutlookSignaturesJob, OutlookSignaturesOutcome, OutlookSignaturesResult, run_with,
};
use mailcraft_host::{Platform, SecretError, SecretStore};
use mailcraft_model::sync::Tokens;
use mailcraft_model::{Account, Id, Mailbox, OAuth};
use mailcraft_net::oauth::OutlookSignatureAuth;
use mailcraft_net::outlook_signatures::standin::{OWNER, StandIn, StoredSignature, TOKEN};
use mailcraft_ui_egui::{MailApp, Services};
use serde_json::json;

const NOW: i64 = 1_791_993_600;

#[derive(Clone, Default)]
struct MemStore(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for MemStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

impl MemStore {
    fn values(&self) -> Vec<String> {
        self.0.lock().unwrap().values().cloned().collect()
    }
}

struct TestPlatform(Arc<MemStore>);

impl Platform for TestPlatform {
    fn secrets(&self) -> Option<Arc<dyn SecretStore>> {
        Some(self.0.clone())
    }
}

fn setup_app(store: Arc<MemStore>) -> (MailApp, Id) {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    app.ui.remember_sign_in = true;
    app.services.secrets = Some(store);
    let acct = app.execute("account.add", json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    app.seed_graph_token(
        acct,
        Tokens {
            access: "init-access".into(),
            refresh: "rt-1".into(),
            expires_at: mailcraft_time::now() + 3_600,
            email: OWNER.into(),
            ..Default::default()
        },
    );
    (app, acct)
}

#[test]
fn end_to_end_standin_fetch_persists_rotated_token_and_delivers_review() {
    let server = StandIn::start().unwrap();
    {
        let mut st = server.state();
        st.add_signature(StoredSignature::synthetic("Work", "<p>Ada Lovelace</p>", "Ada Lovelace"));
        st.add_signature(StoredSignature::synthetic("Reply Short", "<p>Best, Ada</p>", "Best, Ada"));
        st.new_default = Some("Work".into());
        st.reply_default = Some("Reply Short".into());
    }
    let _route = server.route();
    let base_url = server.url();

    let store = Arc::new(MemStore::default());
    let host = Arc::new(mailcraft_host::init(Arc::new(TestPlatform(store.clone()))).unwrap());
    let (mut app, acct) = setup_app(store.clone());

    let host_clone = host.clone();
    app.services.outlook_signatures = Some(Box::new(move |job: OutlookSignaturesJob| {
        let base = base_url.clone();
        host_clone.run_job(
            "outlook-signatures",
            move |_platform| {
                let _guard = mailcraft_net::outlook_signatures::standin::route(&base);
                run_with(job, &|_, refresh| {
                    assert_eq!(refresh, "rt-1");
                    Ok(OutlookSignatureAuth::Ready(Tokens {
                        access: TOKEN.into(),
                        refresh: "rt-rotated-2".into(),
                        expires_at: mailcraft_time::now() + 3_600,
                        email: OWNER.into(),
                        ..Default::default()
                    }))
                })
            },
            || {},
        )
    }));

    assert!(app.start_outlook_signatures_fetch(acct));
    assert!(app.outlook_signatures_busy());

    let deadline = Instant::now() + Duration::from_secs(10);
    while app.outlook_signatures_busy() && Instant::now() < deadline {
        app.poll_outlook_signatures();
        std::thread::sleep(Duration::from_millis(10));
    }
    app.poll_outlook_signatures();

    assert!(!app.outlook_signatures_busy());
    assert!(app.outlook_signatures_phase_is_review(), "review must be delivered after StandIn fetch");
    assert_eq!(app.session_refresh_token(acct), Some("rt-rotated-2"), "rotated refresh token persisted in session");
    assert!(store.values().iter().any(|v| v == "rt-rotated-2"), "rotated refresh token persisted in credential store");

    assert!(app.commit_outlook_signatures_import());
    let names: Vec<String> = app.session.mailbox.signatures.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, vec!["Work".to_string(), "Reply Short".to_string()]);
}

#[test]
fn work_offline_blocks_fetch_with_zero_http_requests() {
    let server = StandIn::start().unwrap();
    let _route = server.route();
    let store = Arc::new(MemStore::default());
    let (mut app, acct) = setup_app(store);

    let launches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let launches_c = launches.clone();
    app.services.outlook_signatures = Some(Box::new(move |_| {
        launches_c.fetch_add(1, Ordering::SeqCst);
        channel().1
    }));

    app.execute("sync.offline", json!({"value": true})).unwrap();
    assert!(!app.start_outlook_signatures_fetch(acct));
    assert_eq!(launches.load(Ordering::SeqCst), 0);
    assert_eq!(server.requests().len(), 0);
    assert!(app.outlook_signatures_error_message().is_some_and(|m| m.contains("offline")));
}

#[test]
fn mfu_s2_concurrent_resign_in_stamp_blocks_stale_token_overwrite_and_stale_sign_in_refused() {
    let store = Arc::new(MemStore::default());
    let (mut app, acct) = setup_app(store.clone());

    let txs: Arc<Mutex<Vec<std::sync::mpsc::Sender<OutlookSignaturesResult>>>> = Arc::default();
    let txs_c = txs.clone();
    app.services.outlook_signatures = Some(Box::new(move |_| {
        let (tx, rx) = channel();
        txs_c.lock().unwrap().push(tx);
        rx
    }));

    // Case A: stale Fetched carrying old rotated token must NOT overwrite fresh re-sign-in token.
    assert!(app.start_outlook_signatures_fetch(acct));
    app.seed_graph_token(
        acct,
        Tokens {
            access: "fresh-access".into(),
            refresh: "rt-fresh-new".into(),
            expires_at: mailcraft_time::now() + 3_600,
            email: OWNER.into(),
            ..Default::default()
        },
    );
    let tx_a = txs.lock().unwrap().pop().unwrap();
    tx_a.send(OutlookSignaturesResult {
        account: acct,
        tokens: Some(Tokens { access: "stale-acc".into(), refresh: "rt-stale-rotated".into(), email: OWNER.into(), ..Default::default() }),
        outcome: OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures::default()),
    })
    .unwrap();
    app.poll_outlook_signatures();
    assert_eq!(app.session_refresh_token(acct), Some("rt-fresh-new"));
    assert!(!store.values().iter().any(|v| v == "rt-stale-rotated"));

    // Case B: stale SignInRefused must NOT wipe fresh re-sign-in or graph_tokens.
    app.forget_outlook_signatures();
    assert!(app.start_outlook_signatures_fetch(acct));
    app.seed_graph_token(
        acct,
        Tokens {
            access: "fresh-access-2".into(),
            refresh: "rt-fresh-newest".into(),
            expires_at: mailcraft_time::now() + 3_600,
            email: OWNER.into(),
            ..Default::default()
        },
    );
    let tx_b = txs.lock().unwrap().pop().unwrap();
    tx_b.send(OutlookSignaturesResult { account: acct, tokens: None, outcome: OutlookSignaturesOutcome::SignInRefused }).unwrap();
    app.poll_outlook_signatures();
    assert_eq!(app.session_refresh_token(acct), Some("rt-fresh-newest"), "MFU-S2: stale SignInRefused must never wipe fresh sign-in");
    assert!(app.has_graph_token(acct), "MFU-S2: stale SignInRefused must never wipe fresh graph_tokens");
}

#[test]
fn live_sign_in_refused_marks_account_needing_reauth() {
    let store = Arc::new(MemStore::default());
    let (mut app, acct) = setup_app(store);
    let txs: Arc<Mutex<Vec<std::sync::mpsc::Sender<OutlookSignaturesResult>>>> = Arc::default();
    let txs_c = txs.clone();
    app.services.outlook_signatures = Some(Box::new(move |_| {
        let (tx, rx) = channel();
        txs_c.lock().unwrap().push(tx);
        rx
    }));

    assert!(app.start_outlook_signatures_fetch(acct));
    let tx = txs.lock().unwrap().pop().unwrap();
    tx.send(OutlookSignaturesResult { account: acct, tokens: None, outcome: OutlookSignaturesOutcome::SignInRefused }).unwrap();
    app.poll_outlook_signatures();

    assert!(app.session_refresh_token(acct).is_none(), "live SignInRefused must clear refused session tokens");
    assert!(!app.has_graph_token(acct), "live SignInRefused must clear refused graph tokens");
    assert!(app.outlook_signatures_error_message().is_some());
}

#[test]
fn app_exit_forgets_and_cancels_in_flight_job() {
    let store = Arc::new(MemStore::default());
    let (mut app, acct) = setup_app(store);
    let cancel_holder: Arc<Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>> = Arc::default();
    let cancel_c = cancel_holder.clone();
    app.services.outlook_signatures = Some(Box::new(move |job| {
        *cancel_c.lock().unwrap() = Some(job.cancel);
        channel().1
    }));

    assert!(app.start_outlook_signatures_fetch(acct));
    let flag = cancel_holder.lock().unwrap().clone().unwrap();
    assert!(!flag.load(Ordering::Acquire));

    app.forget_outlook_signatures();
    assert!(flag.load(Ordering::Acquire));
    assert!(!app.outlook_signatures_busy());
}
#[test]
fn nb_corr_2_service_wakes_egui_context_on_host_and_none_fallback() {
    let store = Arc::new(MemStore::default());
    let host = Arc::new(mailcraft_host::init(Arc::new(TestPlatform(store))).unwrap());

    let make_cancelled_job = || OutlookSignaturesJob {
        account: Account { id: 1, email: OWNER.into(), ..Default::default() },
        oauth: OAuth::default(),
        refresh: "rt-cancelled".into(),
        cancel: Arc::new(AtomicBool::new(true)),
    };

    for (label, maybe_host) in [("Some(host)", Some(host)), ("None", None)] {
        let ctx = egui::Context::default();
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_c = wakes.clone();
        ctx.set_request_repaint_callback(move |_| {
            wakes_c.fetch_add(1, Ordering::SeqCst);
        });
        let svc = super::service(maybe_host, ctx);
        let rx = svc(make_cancelled_job());
        let res = rx.recv_timeout(Duration::from_secs(5)).expect("cancelled job completes without network");
        assert_eq!(res.outcome, OutlookSignaturesOutcome::Cancelled, "{label}: expected Cancelled");
        // Allow wake callback (invoked right after sending result) to execute.
        let deadline = Instant::now() + Duration::from_secs(2);
        while wakes.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(wakes.load(Ordering::SeqCst) >= 1, "NB-CORR-2: service({label}) must invoke ctx.request_repaint()");
    }
}
