// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for all six `watch.*` engine commands (`watch.list`, `watch.add`, `watch.update`,
//! `watch.done`, `watch.remove`, `watch.events`).

use std::path::{Path, PathBuf};

use mailcraft_model::watch::{WatchAccount, WatchFolder, WatchMatchMode, WatchStatus};
use mailcraft_model::{Account, Address, Body, FolderKind, Id, Mailbox, Message};
use serde_json::{Value, json};

use crate::Session;
use crate::watch_store::{load_watch_sidecar, watch_file};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let mut p = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        p.push(format!("mc-wc-{tag}-{pid}-{nanos}"));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NOW: i64 = 1_750_000_000;

fn setup_session() -> (Session, Id, Id, Id) {
    let mut mb = Mailbox::default();
    let acct1 = mb.add_account(Account { email: "owner@example.org".into(), ..Default::default() });
    let inbox1 = mb.folder_of_kind(acct1, FolderKind::Inbox).unwrap();
    let acct2 = mb.add_account(Account { email: "other@example.org".into(), ..Default::default() });
    (Session::at(mb, NOW, 0), acct1, inbox1, acct2)
}

#[test]
fn watch_add_derives_slug_validates_and_runs_bounded_retroactive_scan() {
    let dir = TempDir::new("add");
    let mb_path = dir.path().join("mb.mailcraft");
    let (mut s, _acct1, inbox1, _acct2) = setup_session();
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    // Recent matching message + old matching message outside 7-day window
    let recent = s
        .mailbox
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 2026".into(),
            message_id: "inv-recent@acme.example".into(),
            body: Body { text: "Please pay $42".into(), html: None },
            date: NOW - 3600,
            received: NOW - 3600,
            ..Default::default()
        })
        .unwrap();
    let _old = s
        .mailbox
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Old Invoice".into(),
            message_id: "inv-old@acme.example".into(),
            date: NOW - 10 * 86_400,
            received: NOW - 10 * 86_400,
            ..Default::default()
        })
        .unwrap();

    // Default retroactive=true, notifyRetroactive=false (D5 A)
    let out = s
        .run(
            "watch.add",
            &json!({
                "label": "Acme Billing!",
                "fromContains": ["billing@acme.example"],
                "exportDir": "finance/acme"
            }),
        )
        .unwrap();
    assert_eq!(out["rule"]["id"], "acme-billing");
    assert_eq!(out["rule"]["label"], "Acme Billing!");
    assert_eq!(out["rule"]["status"], "active");
    assert_eq!(out["rule"]["matchMode"], "any");
    assert_eq!(out["rule"]["trackThreads"], true);
    assert_eq!(out["rule"]["exportDir"], "finance/acme");
    assert_eq!(out["retroactiveMatches"], 1);
    assert_eq!(out["notified"], 0);
    // Stored in watch.events, NOT in watch_outbox when notifyRetroactive is false
    assert_eq!(s.watch_state().events.len(), 1);
    assert_eq!(s.watch_state().events[0].message_id, recent);
    assert!(s.take_watch_outbox().is_empty(), "notifyRetroactive=false must not push to outbox");
    // Persisted to sidecar
    assert!(watch_file(&mb_path).is_file());
    let (loaded, warn) = load_watch_sidecar(&mb_path);
    assert!(warn.is_none());
    assert_eq!(loaded.rules.len(), 1);
    assert_eq!(loaded.events.len(), 1);

    // Explicit notifyRetroactive=true pushes to watch_outbox
    let out2 = s
        .run(
            "watch.add",
            &json!({
                "id": "acme-notify",
                "label": "Acme Notify",
                "subjectContains": ["Invoice"],
                "retroactive": true,
                "retroactiveWindowDays": 30,
                "retroactiveLimit": 10,
                "notifyRetroactive": true
            }),
        )
        .unwrap();
    assert_eq!(out2["retroactiveMatches"], 2);
    assert_eq!(out2["notified"], 2);
    assert_eq!(s.take_watch_outbox().len(), 2);

    // retroactive=false scans nothing
    let out3 = s
        .run(
            "watch.add",
            &json!({
                "id": "acme-no-retro",
                "label": "No Retro",
                "subjectContains": ["Invoice"],
                "retroactive": false
            }),
        )
        .unwrap();
    assert_eq!(out3["retroactiveMatches"], 0);
    assert!(s.take_watch_outbox().is_empty());

    // Bounds validation on retroactiveLimit & retroactiveWindowDays
    assert!(s.run("watch.add", &json!({"label": "Bad1", "fromContains": ["x"], "retroactiveLimit": 0})).is_err());
    assert!(s.run("watch.add", &json!({"label": "Bad2", "fromContains": ["x"], "retroactiveLimit": 501})).is_err());
    assert!(s.run("watch.add", &json!({"label": "Bad3", "fromContains": ["x"], "retroactiveWindowDays": 0})).is_err());
    assert!(s.run("watch.add", &json!({"label": "Bad4", "fromContains": ["x"], "retroactiveWindowDays": 366})).is_err());
}

#[test]
fn watch_list_filters_by_status_and_reports_exact_summary_fields() {
    let (mut s, acct1, inbox1, _acct2) = setup_session();
    s.run(
        "watch.add",
        &json!({
            "id": "r-active",
            "label": "Active Rule",
            "account": acct1,
            "folder": "inbox",
            "fromContains": ["a@example.org"],
            "subjectContains": ["Alert"],
            "matchMode": "all",
            "trackThreads": true,
            "exportDir": "alerts",
            "retroactive": false
        }),
    )
    .unwrap();
    s.run(
        "watch.add",
        &json!({
            "id": "r-done",
            "label": "Done Rule",
            "account": "owner@example.org",
            "folder": inbox1,
            "fromContains": ["b@example.org"],
            "retroactive": false
        }),
    )
    .unwrap();
    s.run("watch.done", &json!({"id": "r-done"})).unwrap();

    let all = s.run("watch.list", &json!({})).unwrap();
    assert_eq!(all["rules"].as_array().unwrap().len(), 2);
    let active = s.run("watch.list", &json!({"status": "active"})).unwrap();
    assert_eq!(active["rules"].as_array().unwrap().len(), 1);
    let r = &active["rules"][0];
    for key in [
        "id",
        "label",
        "status",
        "account",
        "folder",
        "fromContains",
        "subjectContains",
        "matchMode",
        "trackThreads",
        "exportDir",
        "matchCount",
        "seenCount",
        "trackedThreadsCount",
        "createdAt",
        "updatedAt",
    ] {
        assert!(r.get(key).is_some(), "missing summary key `{key}` in {r}");
    }
    assert_eq!(r["id"], "r-active");
    assert_eq!(r["matchMode"], "all");

    let done = s.run("watch.list", &json!({"status": "done"})).unwrap();
    assert_eq!(done["rules"].as_array().unwrap().len(), 1);
    assert_eq!(done["rules"][0]["id"], "r-done");

    assert!(s.run("watch.list", &json!({"status": "bogus"})).is_err());
}

#[test]
fn watch_update_is_partial_clears_nulls_and_is_atomic_on_error() {
    let dir = TempDir::new("upd");
    let mb_path = dir.path().join("mb.mailcraft");
    let (mut s, acct1, _inbox1, _acct2) = setup_session();
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();
    s.run(
        "watch.add",
        &json!({
            "id": "upd-1",
            "label": "Original",
            "account": acct1,
            "folder": "inbox",
            "fromContains": ["a@example.org"],
            "exportDir": "orig/dir",
            "retroactive": false
        }),
    )
    .unwrap();

    // Advance clock to test updatedAt
    s.clock.now = Some(NOW + 500);

    // Atomic error: valid label change paired with invalid exportDir must NOT mutate label or updatedAt!
    assert!(s.run("watch.update", &json!({"id": "upd-1", "label": "Should Not Apply", "exportDir": "../bad"})).is_err());
    let rule = s.watch_state().rule("upd-1").unwrap();
    assert_eq!(rule.label, "Original");
    assert_eq!(rule.export_dir.as_deref(), Some("orig/dir"));
    assert_eq!(rule.updated_at, NOW);

    // Atomic error: clearing fromContains when subjectContains is already empty must fail atomically
    assert!(s.run("watch.update", &json!({"id": "upd-1", "label": "Should Not Apply", "fromContains": []})).is_err());
    assert_eq!(s.watch_state().rule("upd-1").unwrap().label, "Original");

    // Valid partial update clearing optional fields via JSON null
    let out = s
        .run(
            "watch.update",
            &json!({
                "id": "upd-1",
                "label": "Updated",
                "status": "done",
                "account": null,
                "folder": null,
                "exportDir": null,
                "subjectContains": ["Urgent"],
                "matchMode": "all",
                "trackThreads": false
            }),
        )
        .unwrap();
    assert_eq!(out["rule"]["label"], "Updated");
    assert_eq!(out["rule"]["status"], "done");
    assert_eq!(out["rule"]["updatedAt"], NOW + 500);
    let r = s.watch_state().rule("upd-1").unwrap();
    assert_eq!(r.status, WatchStatus::Done);
    assert_eq!(r.account, None);
    assert_eq!(r.folder, None);
    assert_eq!(r.export_dir, None);
    assert_eq!(r.match_mode, WatchMatchMode::All);
    assert!(!r.track_threads);
    assert_eq!(r.subject_contains, vec!["Urgent".to_string()]);

    // Persisted to sidecar
    let (loaded, _) = load_watch_sidecar(&mb_path);
    assert_eq!(loaded.rule("upd-1").unwrap().label, "Updated");
    assert_eq!(loaded.rule("upd-1").unwrap().export_dir, None);
}

#[test]
fn watch_done_and_remove_with_optional_prune_events() {
    let dir = TempDir::new("rem");
    let mb_path = dir.path().join("mb.mailcraft");
    let (mut s, _acct1, inbox1, _acct2) = setup_session();
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();
    s.mailbox
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 1".into(),
            message_id: "m1@acme.example".into(),
            date: NOW - 10,
            received: NOW - 10,
            ..Default::default()
        })
        .unwrap();

    s.run("watch.add", &json!({"id": "r1", "label": "R1", "fromContains": ["billing@acme.example"]})).unwrap();
    s.run("watch.add", &json!({"id": "r2", "label": "R2", "subjectContains": ["Invoice"]})).unwrap();
    assert_eq!(s.watch_state().events.len(), 2);

    s.clock.now = Some(NOW + 42);
    let done = s.run("watch.done", &json!({"id": "r1"})).unwrap();
    assert_eq!(done["rule"]["status"], "done");
    assert_eq!(done["rule"]["updatedAt"], NOW + 42);

    // Default pruneEvents=false keeps r1's event
    let rem1 = s.run("watch.remove", &json!({"id": "r1"})).unwrap();
    assert_eq!(rem1["removed"], true);
    assert_eq!(rem1["prunedEvents"], 0);
    assert!(s.watch_state().rule("r1").is_none());
    assert_eq!(s.watch_state().events.len(), 2);

    // pruneEvents=true removes r2's event
    let rem2 = s.run("watch.remove", &json!({"id": "r2", "pruneEvents": true})).unwrap();
    assert_eq!(rem2["prunedEvents"], 1);
    assert_eq!(s.watch_state().events.len(), 1);
    assert_eq!(s.watch_state().events[0].rule_id, "r1");

    // Removing unknown rule fails
    assert!(s.run("watch.remove", &json!({"id": "missing"})).is_err());
    assert!(s.run("watch.done", &json!({"id": "missing"})).is_err());
}

#[test]
fn watch_events_cursor_filter_limit_ack_and_exact_camelcase_keys() {
    let dir = TempDir::new("evs");
    let mb_path = dir.path().join("mb.mailcraft");
    let (mut s, _acct1, inbox1, _acct2) = setup_session();
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    for i in 1..=3 {
        s.mailbox
            .add_message(Message {
                folder: inbox1,
                from: Address::new("Acme", "billing@acme.example"),
                subject: format!("Invoice {i}"),
                message_id: format!("ev-{i}@acme.example"),
                date: NOW - (10 * i),
                received: NOW - (10 * i),
                ..Default::default()
            })
            .unwrap();
    }
    s.run("watch.add", &json!({"id": "r1", "label": "R1", "fromContains": ["billing@acme.example"]})).unwrap();
    s.run("watch.add", &json!({"id": "r2", "label": "R2", "subjectContains": ["Invoice 1"]})).unwrap();

    let evs = s.run("watch.events", &json!({"limit": 2})).unwrap();
    assert_eq!(evs["events"].as_array().unwrap().len(), 2);
    assert_eq!(evs["nextCursor"], 2);
    assert_eq!(evs["droppedEvents"], 0);
    assert_eq!(evs["acked"], 0);

    // Verify ALL 18 camelCase keys are explicitly present
    let e0 = &evs["events"][0];
    for key in [
        "seq",
        "ruleId",
        "matchedAt",
        "matchReason",
        "messageId",
        "account",
        "folder",
        "rfcMessageId",
        "from",
        "to",
        "subject",
        "date",
        "received",
        "snippet",
        "attachments",
        "exportMd",
        "exportEml",
        "exportPending",
    ] {
        assert!(e0.get(key).is_some(), "missing WatchEvent key `{key}` in {e0}");
    }

    // Filter by ruleId + since
    let by_rule = s.run("watch.events", &json!({"ruleId": "r2"})).unwrap();
    assert_eq!(by_rule["events"].as_array().unwrap().len(), 1);
    assert_eq!(by_rule["events"][0]["ruleId"], "r2");

    let since2 = s.run("watch.events", &json!({"since": 2})).unwrap();
    assert_eq!(since2["events"].as_array().unwrap().len(), 2);
    assert_eq!(since2["events"][0]["seq"], 3);

    // Ack up to seq 2 via ackUpTo (removes seq <= 2 and persists sidecar)
    let acked = s.run("watch.events", &json!({"ackUpTo": 2})).unwrap();
    assert_eq!(acked["acked"], 2);
    assert_eq!(acked["events"].as_array().unwrap().len(), 2);
    assert_eq!(acked["events"][0]["seq"], 3);
    let (loaded, _) = load_watch_sidecar(&mb_path);
    assert_eq!(loaded.events.len(), 2);
    assert_eq!(loaded.events[0].seq, 3);

    // Ack remaining via alias `ack`
    let acked2 = s.run("watch.events", &json!({"ack": 4})).unwrap();
    assert_eq!(acked2["acked"], 2);
    assert!(acked2["events"].as_array().unwrap().is_empty());
    assert_eq!(acked2["nextCursor"], 4);

    // Account/folder object & typed validation checks
    let _ = WatchAccount::AccountId(1);
    let _ = WatchFolder::Kind(FolderKind::Inbox);
}

#[test]
fn watch_commands_handle_hostile_params_cleanly() {
    let (mut s, _, _, _) = setup_session();
    let payloads: Vec<Value> = vec![
        json!(null),
        json!([]),
        json!("str"),
        json!(123),
        json!({"unknown": 1}),
        json!({"id": 123, "label": null, "fromContains": [1, null, true]}),
        json!({"label": "\0\r\n", "fromContains": ["ok"], "exportDir": "../evil"}),
        json!({"since": -1, "limit": -5, "ack": "nope"}),
        json!({"rule": "a", "ruleId": "b"}),
        json!({"ack": 1, "ackUpTo": 2}),
    ];
    for id in ["watch.list", "watch.add", "watch.update", "watch.done", "watch.remove", "watch.events"] {
        for p in &payloads {
            let _ = s.run(id, p);
        }
    }
}

#[test]
fn corr_nb2_over_range_ack_clamps_next_cursor_to_last_issued_seq() {
    let (mut s, _acct1, inbox1, _acct2) = setup_session();
    for i in 1..=5 {
        s.mailbox
            .add_message(Message {
                folder: inbox1,
                from: Address::new("Acme", "billing@acme.example"),
                subject: format!("Invoice {i}"),
                message_id: format!("nb2-{i}@acme.example"),
                date: NOW - i,
                received: NOW - i,
                ..Default::default()
            })
            .unwrap();
    }
    s.run("watch.add", &json!({"id": "r-nb2", "label": "NB2", "fromContains": ["billing@acme.example"]})).unwrap();
    assert_eq!(s.watch_state().next_seq, 6);

    // Over-range ackUpTo=9999 must ack all 5 and clamp nextCursor to 5 (next_seq - 1), NOT 9999!
    let acked = s.run("watch.events", &json!({"ackUpTo": 9999})).unwrap();
    assert_eq!(acked["acked"], 5);
    assert!(acked["events"].as_array().unwrap().is_empty());
    assert_eq!(acked["nextCursor"], 5, "CORR-NB-2: over-range ackUpTo must clamp nextCursor to 5");

    // Newly emitted event seq=6 MUST be visible when polling with since=nextCursor (5)
    let m6 = s
        .mailbox
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 6".into(),
            message_id: "nb2-6@acme.example".into(),
            date: NOW + 10,
            received: NOW + 10,
            ..Default::default()
        })
        .unwrap();
    s.evaluate_watches_for(&[m6], false);
    let polled = s.run("watch.events", &json!({"since": acked["nextCursor"]})).unwrap();
    let evs = polled["events"].as_array().unwrap();
    assert_eq!(evs.len(), 1, "future event seq=6 must not be skipped after over-range ack");
    assert_eq!(evs[0]["seq"], 6);
}
