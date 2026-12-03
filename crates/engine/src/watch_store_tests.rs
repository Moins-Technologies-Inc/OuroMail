// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for `<mailbox>.watch.json` sidecar persistence, safety guards, and Session lifecycle.

use std::path::{Path, PathBuf};

use mailcraft_model::watch::{MatchReason, WatchEvent, WatchRule, WatchState, WatchStatus};
use mailcraft_model::{Account, Address, FlagStatus, FolderKind, Mailbox, Message};
use serde_json::json;

use crate::Session;
use crate::watch_store::{MAX_WATCH_FILE_BYTES, load_watch_sidecar, save_watch_sidecar, watch_file};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let mut p = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        p.push(format!("mc-ws-{tag}-{pid}-{nanos}"));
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

fn sample_rule(id: &str) -> WatchRule {
    WatchRule {
        id: id.into(),
        label: format!("Rule {id}"),
        status: WatchStatus::Active,
        from_contains: vec!["billing@acme.example".into()],
        track_threads: true,
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
        ..Default::default()
    }
}

#[test]
fn sidecar_missing_returns_empty_and_roundtrips_atomically() {
    let dir = TempDir::new("rt");
    let mb_path = dir.path().join("mail.mailcraft");
    assert_eq!(watch_file(&mb_path), dir.path().join("mail.mailcraft.watch.json"));

    let (empty, warn) = load_watch_sidecar(&mb_path);
    assert!(warn.is_none());
    assert!(empty.rules.is_empty());
    assert!(empty.events.is_empty());

    let mut state = WatchState::new();
    state.add_rule(sample_rule("invoices")).unwrap();
    state.events.push_back(WatchEvent {
        seq: 1,
        rule_id: "invoices".into(),
        matched_at: 1_700_000_100,
        match_reason: MatchReason::Pattern,
        subject: "Invoice #1".into(),
        ..Default::default()
    });
    state.next_seq = 2;

    save_watch_sidecar(&mb_path, &state).unwrap();
    assert!(watch_file(&mb_path).is_file());

    let (loaded, warn2) = load_watch_sidecar(&mb_path);
    assert!(warn2.is_none(), "unexpected warning: {warn2:?}");
    assert_eq!(loaded, state);
}

#[test]
fn sidecar_corrupt_json_is_renamed_aside_without_crashing() {
    let dir = TempDir::new("corrupt");
    let mb_path = dir.path().join("mail.mailcraft");
    let sidecar = watch_file(&mb_path);
    std::fs::write(&sidecar, b"{ not valid json !!!").unwrap();

    let (state, warn) = load_watch_sidecar(&mb_path);
    assert!(state.rules.is_empty());
    assert!(warn.is_some(), "corrupt sidecar must report a warning");
    assert!(!sidecar.exists(), "corrupt sidecar must be renamed aside");
    let damaged: Vec<_> =
        std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".watch.json.damaged-")).collect();
    assert_eq!(damaged.len(), 1, "expected one .damaged-<ts> backup");
}

#[test]
fn sidecar_oversized_file_is_refused_and_renamed_aside() {
    let dir = TempDir::new("oversized");
    let mb_path = dir.path().join("mail.mailcraft");
    let sidecar = watch_file(&mb_path);
    // Valid JSON padded with spaces beyond MAX_WATCH_FILE_BYTES so only the size cap rejects it.
    let mut big_state = WatchState::new();
    big_state.add_rule(sample_rule("too-big")).unwrap();
    let mut bytes = serde_json::to_vec(&big_state).unwrap();
    let target_len = usize::try_from(MAX_WATCH_FILE_BYTES + 1).unwrap();
    bytes.resize(target_len, b' ');
    std::fs::write(&sidecar, &bytes).unwrap();

    let (state, warn) = load_watch_sidecar(&mb_path);
    assert!(state.rules.is_empty(), "oversized valid JSON sidecar must not be loaded");
    let msg = warn.expect("oversized sidecar must report a warning");
    assert!(msg.contains("16 MiB"), "warning must mention size cap: {msg}");
    assert!(!sidecar.exists(), "oversized sidecar must be renamed aside");
}

#[cfg(unix)]
#[test]
fn sidecar_symlink_is_refused_without_reading_target() {
    let dir = TempDir::new("symlink");
    let mb_path = dir.path().join("mail.mailcraft");
    let target = dir.path().join("secret.json");
    let mut secret_state = WatchState::new();
    secret_state.add_rule(sample_rule("leaked")).unwrap();
    std::fs::write(&target, serde_json::to_vec(&secret_state).unwrap()).unwrap();

    let sidecar = watch_file(&mb_path);
    std::os::unix::fs::symlink(&target, &sidecar).unwrap();

    let (state, warn) = load_watch_sidecar(&mb_path);
    assert!(state.rules.is_empty(), "symlink sidecar must never be followed or loaded");
    assert!(warn.is_some(), "symlink sidecar must report a warning");
    assert!(target.exists(), "symlink target must never be moved or deleted");
}

#[cfg(unix)]
#[test]
fn sidecar_fifo_is_refused_nonblocking() {
    let dir = TempDir::new("fifo");
    let mb_path = dir.path().join("mail.mailcraft");
    let sidecar = watch_file(&mb_path);
    let status = std::process::Command::new("mkfifo").arg(&sidecar).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    let (state, warn) = load_watch_sidecar(&mb_path);
    assert!(state.rules.is_empty());
    assert!(warn.is_some(), "FIFO sidecar must be refused without blocking");
}

#[test]
fn session_open_reloads_sidecar_and_clears_outbox_across_mailboxes() {
    let dir = TempDir::new("cross");
    let path_a = dir.path().join("a.mailcraft");
    let path_b = dir.path().join("b.mailcraft");

    let mut sa = Session::at(Mailbox::with_local_account("A", "a@example.org"), 1_700_000_000, 0);
    sa.run("file.save", &json!({"path": path_a.to_string_lossy()})).unwrap();
    sa.run(
        "watch.add",
        &json!({
            "id": "rule-a",
            "label": "Rule A",
            "fromContains": ["alpha@example.org"],
            "retroactive": false
        }),
    )
    .unwrap();
    assert!(watch_file(&path_a).is_file());

    let mut sb = Session::at(Mailbox::with_local_account("B", "b@example.org"), 1_700_000_000, 0);
    sb.run("file.save", &json!({"path": path_b.to_string_lossy()})).unwrap();
    sb.run(
        "watch.add",
        &json!({
            "id": "rule-b",
            "label": "Rule B",
            "fromContains": ["beta@example.org"],
            "retroactive": false
        }),
    )
    .unwrap();

    // Put a pending event in sa's watch_outbox before switching to Mailbox B via file.open.
    let inbox_a = sa.mailbox.folder_of_kind(sa.mailbox.accounts[0].id, FolderKind::Inbox).unwrap();
    let msg_a = sa
        .mailbox
        .add_message(Message {
            folder: inbox_a,
            from: Address::new("Alpha", "alpha@example.org"),
            subject: "Alert A".into(),
            message_id: "a1@example.org".into(),
            date: 1_700_000_000,
            received: 1_700_000_000,
            ..Default::default()
        })
        .unwrap();
    let matched = sa.evaluate_watches_for(&[msg_a], false);
    assert_eq!(matched.len(), 1);
    assert!(!sa.watch_outbox.is_empty());

    // Open Mailbox B in the same Session: outbox MUST clear and watch rules MUST switch to B!
    sa.run("file.open", &json!({"path": path_b.to_string_lossy()})).unwrap();
    assert!(sa.take_watch_outbox().is_empty(), "watch_outbox must clear on File > Open");
    assert!(sa.watch_state().rule("rule-a").is_none(), "Mailbox A watch rule leaked into Mailbox B");
    assert!(sa.watch_state().rule("rule-b").is_some(), "Mailbox B watch sidecar not loaded on File > Open");

    // File > New clears watch state and outbox too.
    sa.run("file.new", &json!({})).unwrap();
    assert!(sa.watch_state().rules.is_empty());
    assert!(sa.take_watch_outbox().is_empty());
}

#[test]
fn edit_undo_never_rewinds_watch_rules_seen_ids_or_events() {
    let mut mb = Mailbox::default();
    let acct = mb.add_account(Account { email: "owner@example.org".into(), ..Default::default() });
    let inbox = mb.folder_of_kind(acct, FolderKind::Inbox).unwrap();
    let m1 = mb
        .add_message(Message {
            folder: inbox,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 1".into(),
            message_id: "undo-m1@acme.example".into(),
            date: 1_700_000_000,
            received: 1_700_000_000,
            ..Default::default()
        })
        .unwrap();

    let mut s = Session::at(mb, 1_700_000_000, 0);
    s.run("mail.flag", &json!({"id": m1})).unwrap();
    s.run(
        "watch.add",
        &json!({
            "id": "undo-watch",
            "label": "Undo Watch",
            "fromContains": ["billing@acme.example"],
            "retroactive": true
        }),
    )
    .unwrap();
    assert_eq!(s.watch_state().rules.len(), 1);
    assert_eq!(s.watch_state().events.len(), 1);
    assert_eq!(s.watch_state().rule("undo-watch").unwrap().seen_ids.len(), 1);

    // Undo the mailbox flag edit: watch rules, seen_ids, and events MUST survive completely intact!
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.mailbox.message(m1).unwrap().flag, FlagStatus::None);
    assert_eq!(s.watch_state().rules.len(), 1, "edit.undo must never rewind watch rules");
    assert_eq!(s.watch_state().events.len(), 1, "edit.undo must never rewind watch events");
    assert_eq!(s.watch_state().rule("undo-watch").unwrap().seen_ids.len(), 1, "edit.undo must never rewind seen_ids");

    // Re-evaluating the same message still dedups (zero duplicate events).
    assert!(s.evaluate_watches_for(&[m1], false).is_empty());
}

#[test]
fn sec5_failed_sidecar_persist_rolls_back_watch_state_outbox_and_dirty_flag() {
    let dir = TempDir::new("rollback");
    let mb_path = dir.path().join("mb.mailcraft");
    let sidecar = watch_file(&mb_path);

    let mut s = Session::at(Mailbox::with_local_account("Owner", "owner@example.org"), 1_700_000_000, 0);
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();
    let inbox = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, FolderKind::Inbox).unwrap();
    s.mailbox
        .add_message(Message {
            folder: inbox,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 1".into(),
            message_id: "rb-1@acme.example".into(),
            date: 1_700_000_000,
            received: 1_700_000_000,
            ..Default::default()
        })
        .unwrap();

    // Block sidecar persistence by placing a directory at `<mailbox>.watch.json`.
    std::fs::create_dir(&sidecar).unwrap();
    let add_params = json!({
        "id": "rb-rule",
        "label": "Rollback Rule",
        "fromContains": ["billing@acme.example"],
        "retroactive": true,
        "notifyRetroactive": true
    });
    assert!(s.run("watch.add", &add_params).is_err(), "watch.add must fail when sidecar path is a directory");
    assert!(s.watch_state().rules.is_empty(), "failed watch.add must roll back in-memory rule");
    assert!(s.watch_state().events.is_empty(), "failed watch.add must roll back retroactive events");
    assert!(s.take_watch_outbox().is_empty(), "failed watch.add must roll back watch_outbox");
    assert!(!s.watch_dirty, "failed watch.add must restore watch_dirty");

    // Allow watch.add to succeed, then block sidecar again and test update / done / remove / events(ack).
    std::fs::remove_dir(&sidecar).unwrap();
    s.run("watch.add", &add_params).unwrap();
    assert_eq!(s.watch_state().rules.len(), 1);
    assert_eq!(s.watch_state().events.len(), 1);
    assert_eq!(s.watch_outbox.len(), 1);

    std::fs::remove_file(&sidecar).unwrap();
    std::fs::create_dir(&sidecar).unwrap();

    assert!(s.run("watch.update", &json!({"id": "rb-rule", "label": "Changed"})).is_err());
    assert_eq!(s.watch_state().rule("rb-rule").unwrap().label, "Rollback Rule");

    assert!(s.run("watch.done", &json!({"id": "rb-rule"})).is_err());
    assert_eq!(s.watch_state().rule("rb-rule").unwrap().status, WatchStatus::Active);

    assert!(s.run("watch.remove", &json!({"id": "rb-rule", "pruneEvents": true})).is_err());
    assert!(s.watch_state().rule("rb-rule").is_some(), "failed watch.remove must restore rule");
    assert_eq!(s.watch_state().events.len(), 1, "failed watch.remove must restore pruned events");
    assert_eq!(s.watch_outbox.len(), 1, "failed watch.remove must restore outbox");

    assert!(s.run("watch.events", &json!({"ackUpTo": 1})).is_err());
    assert_eq!(s.watch_state().events.len(), 1, "failed watch.events ack must restore events");
    assert!(!s.watch_dirty, "failed watch.events ack must restore watch_dirty");
}

#[cfg(unix)]
#[test]
fn sec7_sm08_direct_read_regular_file_capped_refuses_symlink() {
    let dir = TempDir::new("sm08");
    let target = dir.path().join("target.json");
    let link = dir.path().join("link.watch.json");
    std::fs::write(&target, b"{}").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let res = crate::io::read_regular_file_capped(&link, MAX_WATCH_FILE_BYTES, true);
    assert!(res.is_err(), "SM08: read_regular_file_capped(no_follow=true) must refuse symlink via O_NOFOLLOW");
}

#[test]
fn sec7_sm11_save_watch_sidecar_enforces_16mib_write_cap() {
    let dir = TempDir::new("sm11");
    let mb_path = dir.path().join("huge.mailcraft");
    let sidecar = watch_file(&mb_path);

    let mut state = WatchState::new();
    let mut rule = sample_rule("huge");
    let pad = "a".repeat(1000);
    for i in 0..18_000u32 {
        rule.seen_ids.push_back(format!("k-{i:05}-{pad}"));
    }
    state.rules.push(rule);

    let err = save_watch_sidecar(&mb_path, &state).expect_err("SM11: >16 MiB sidecar save must be refused");
    assert!(err.contains("16 MiB"), "expected 16 MiB error message, got: {err}");
    assert!(!sidecar.exists(), "oversized sidecar must not be written");
}

#[cfg(unix)]
#[test]
fn sec7_sidecar_permissions_0600_nonregular_not_renamed_and_dangling_symlink_preserved() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = TempDir::new("sec7-unix");
    let mb_path = dir.path().join("perm.mailcraft");
    let sidecar = watch_file(&mb_path);

    // 1. Saved sidecar has strict 0o600 permissions.
    let mut state = WatchState::new();
    state.add_rule(sample_rule("perm")).unwrap();
    save_watch_sidecar(&mb_path, &state).unwrap();
    let mode = std::fs::symlink_metadata(&sidecar).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "saved watch sidecar must be 0o600, got {mode:o}");

    // 2. Symlink at sidecar path is refused WITHOUT renaming it aside.
    std::fs::remove_file(&sidecar).unwrap();
    let target = dir.path().join("secret.json");
    std::fs::write(&target, b"{}").unwrap();
    std::os::unix::fs::symlink(&target, &sidecar).unwrap();
    let (loaded, warn) = load_watch_sidecar(&mb_path);
    assert!(loaded.rules.is_empty());
    assert!(warn.is_some());
    assert!(std::fs::symlink_metadata(&sidecar).is_ok_and(|m| m.file_type().is_symlink()), "symlink sidecar must not be renamed aside");
    std::fs::remove_file(&sidecar).unwrap();

    // 3. FIFO at sidecar path is refused WITHOUT renaming it aside.
    assert!(std::process::Command::new("mkfifo").arg(&sidecar).status().unwrap().success());
    let (loaded_fifo, warn_fifo) = load_watch_sidecar(&mb_path);
    assert!(loaded_fifo.rules.is_empty());
    assert!(warn_fifo.is_some());
    assert!(std::fs::symlink_metadata(&sidecar).is_ok(), "FIFO sidecar must not be renamed aside");
    std::fs::remove_file(&sidecar).unwrap();

    // 4. rename_aside uses symlink_metadata so pre-existing dangling symlinks are NEVER clobbered.
    let ts = mailcraft_time::now().max(0);
    let nonexistent = dir.path().join("does-not-exist-target");
    let mut pre_links = Vec::new();
    for delta in -1..=2 {
        let link = dir.path().join(format!("perm.mailcraft.watch.json.damaged-{}", ts + delta));
        std::os::unix::fs::symlink(&nonexistent, &link).unwrap();
        pre_links.push(link);
    }
    std::fs::write(&sidecar, b"{ corrupt json").unwrap();
    let (loaded_corrupt, warn_corrupt) = load_watch_sidecar(&mb_path);
    assert!(loaded_corrupt.rules.is_empty());
    assert!(warn_corrupt.is_some());
    assert!(!sidecar.exists(), "corrupt regular sidecar must be renamed aside");
    for link in &pre_links {
        assert!(
            std::fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink()),
            "dangling symlink {link:?} was overwritten by rename_aside!"
        );
    }
    let moved_regular: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.contains(".watch.json.damaged-") && e.file_type().is_ok_and(|ft| ft.is_file())
        })
        .collect();
    assert_eq!(moved_regular.len(), 1, "corrupt regular file should move to next free .damaged-<ts>-1 slot");
}
