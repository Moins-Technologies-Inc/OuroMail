// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Part-4 polish & regression tests for `watch_export` (`SEC-P3-1`..`4`, `CORR-P3-NB-1`).

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use mailcraft_model::{Address, Body, FolderKind, Id, Mailbox, Message, untrusted};
use serde_json::json;

use crate::Session;
#[cfg(not(target_arch = "wasm32"))]
use crate::cmd::graph_mail::{apply_graph_fetch, apply_graph_mail};
use crate::watch_export::format_markdown;
#[cfg(not(target_arch = "wasm32"))]
use crate::watch_export::{WatchExportError, export_match};
#[cfg(not(target_arch = "wasm32"))]
use mailcraft_model::sync::{FolderListing, GraphFetchResult, GraphFetched, GraphFolder, GraphMailResult, GraphMessage, MessagePage, ServerMessage};

const NOW: i64 = 1_764_633_600; // 2025-12-02T00:00:00Z

#[cfg(not(target_arch = "wasm32"))]
struct TempDir(PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl TempDir {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mc-wexp4-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn base_session() -> (Session, Id, Id) {
    let mb = Mailbox::with_local_account("Owner", "owner@example.org");
    let acct = mb.accounts[0].id;
    let inbox = mb.folder_of_kind(acct, FolderKind::Inbox).unwrap();
    let s = Session::at(mb, NOW, 0);
    (s, acct, inbox)
}

fn sample_message(acct: Id, folder: Id, subject: &str) -> Message {
    Message {
        account: acct,
        folder,
        from: Address::new("Billing", "billing@acme.example"),
        to: vec![Address::new("Owner", "owner@example.org")],
        subject: subject.into(),
        message_id: "inv-p4@acme.example".into(),
        date: NOW,
        received: NOW,
        body: Body { text: "Please review the attached invoice.".into(), html: None },
        ..Default::default()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn graph_session_with_file(dir: &Path) -> (Session, Id) {
    let mb_path = dir.join("watch-p4.mailcraft");
    let mut s = Session::at(Mailbox::with_local_account("Local", "local@example.org"), NOW, 0);
    s.path = Some(mb_path);
    let acct = s.run("account.add", &json!({"email": "owner@ms.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            listing: Some(FolderListing {
                folders: vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
                complete: true,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage { folder: "in".into(), messages: vec![], link: "d0".into(), caught_up: true, ..Default::default() }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    (s, acct)
}

/// SEC-P3-2: Strip Unicode format/bidi/ignorable chars, variation selectors, and non-\n/\t control
/// chars (NUL, ESC/CSI) from `m.body.text` BEFORE `untrusted::wrap_text` in `format_markdown`.
#[test]
fn sec_p3_2_strips_invisibles_tags_variation_selectors_and_controls_from_markdown_body() {
    let (mut s, acct, inbox) = base_session();
    let mut m = sample_message(acct, inbox, "Hostile body");
    m.body.text = concat!(
        "Start <\u{200B}<end>\u{200B}> mid ",
        "\u{202E}rtl-override ",
        "\u{E0041}unicode-tag ",
        "\u{034F}ignorable ",
        "\u{FE0F}vs16 ",
        "\u{E0100}ivs ",
        "\u{180B}mvs ",
        "\x1b[31mred\x1b[0m ",
        "nul\0byte\tkeep-tab\r\nline2"
    )
    .into();
    let id = s.mailbox.add_message(m).unwrap();
    let stored = s.mailbox.message(id).unwrap().clone();

    let md = format_markdown(&s, &stored, "r1", "Rule");
    let body_section = md.split("## Body\n\n").nth(1).expect("## Body section");
    let framed = body_section.trim_end_matches('\n');
    assert!(framed.starts_with(untrusted::UNTRUSTED_OPEN), "body must be wrapped: {framed}");
    assert!(framed.ends_with(untrusted::UNTRUSTED_CLOSE), "body must be wrapped: {framed}");
    let inner = framed.strip_prefix(untrusted::UNTRUSTED_OPEN).unwrap().strip_suffix(untrusted::UNTRUSTED_CLOSE).unwrap();

    for forbidden in ['\u{200B}', '\u{202E}', '\u{E0041}', '\u{034F}', '\u{FE0F}', '\u{E0100}', '\u{180B}', '\x1b', '\0'] {
        assert!(!inner.contains(forbidden), "forbidden char {forbidden:?} leaked into body: {inner:?}");
    }
    assert!(!inner.contains("<<") && !inner.contains(">>"), "forged frame marker survived after invisible strip: {inner:?}");
    assert!(inner.contains("‹‹end››"), "reassembled <<end>> must be escaped by wrap_text: {inner:?}");
    assert!(inner.contains("byte\tkeep-tab\nline2"), "tab and newline must be preserved: {inner:?}");
}

/// SEC-P3-1: Normalize `root` (strip trailing `/` and `/.`, reject `..`) BEFORE `symlink_metadata`
/// so trailing `/` or `/.` on a symlinked root can never follow the symlink into `outside/`.
#[cfg(unix)]
#[test]
fn sec_p3_1_refuses_symlink_root_with_trailing_slash_dot_and_parent_dir() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new("sec-p3-1");
    let real_dir = tmp.path().join("real-root");
    let outside = tmp.path().join("outside");
    let root_link = tmp.path().join("root-link");
    std::fs::create_dir(&real_dir).unwrap();
    std::fs::create_dir(&outside).unwrap();
    symlink(&outside, &root_link).unwrap();

    let (mut s, acct, inbox) = base_session();
    let id = s.mailbox.add_message(sample_message(acct, inbox, "Invoice")).unwrap();
    let stored = s.mailbox.message(id).unwrap().clone();

    let slash_path = PathBuf::from(format!("{}/", root_link.display()));
    let dot_path = PathBuf::from(format!("{}/.", root_link.display()));
    let dot_slash_path = PathBuf::from(format!("{}/./", root_link.display()));
    let parent_dir_path = real_dir.join("sub").join("..").join("..");

    for bad_root in [&slash_path, &dot_path, &dot_slash_path, &parent_dir_path] {
        let res = export_match(bad_root, "sub", &s, &stored, "r1", "Rule");
        assert!(matches!(res, Err(WatchExportError::UnsafePath(_))), "expected UnsafePath for root {}, got {res:?}", bad_root.display());
    }
    assert!(std::fs::read_dir(&outside).unwrap().next().is_none(), "no file may be written through symlink root");

    // Control: a genuine directory WITH trailing `/` still works cleanly.
    let valid_slash = PathBuf::from(format!("{}/", real_dir.display()));
    let ok = export_match(&valid_slash, "ok-sub", &s, &stored, "r1", "Rule").unwrap();
    assert!(real_dir.join(&ok.md_rel).is_file());
    assert!(real_dir.join(&ok.eml_rel).is_file());
}

/// SEC-P3-3: Newly created `.md` and `.eml` files must have `0o600` mode on Unix even when written
/// into a pre-existing `0o755` subdirectory.
#[cfg(unix)]
#[test]
fn sec_p3_3_exported_files_have_0o600_mode_even_in_0o755_subdir() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("sec-p3-3");
    let root = tmp.path().join("exports");
    let pre = root.join("pre755");
    std::fs::create_dir_all(&pre).unwrap();
    std::fs::set_permissions(&pre, std::fs::Permissions::from_mode(0o755)).unwrap();

    let (mut s, acct, inbox) = base_session();
    let id = s.mailbox.add_message(sample_message(acct, inbox, "Private Invoice")).unwrap();
    let stored = s.mailbox.message(id).unwrap().clone();

    let paths = export_match(&root, "pre755", &s, &stored, "r1", "Rule").unwrap();
    let md_mode = std::fs::symlink_metadata(root.join(&paths.md_rel)).unwrap().permissions().mode() & 0o777;
    let eml_mode = std::fs::symlink_metadata(root.join(&paths.eml_rel)).unwrap().permissions().mode() & 0o777;
    assert_eq!(md_mode, 0o600, "exported .md must be 0o600, got {md_mode:o}");
    assert_eq!(eml_mode, 0o600, "exported .eml must be 0o600, got {eml_mode:o}");
}

/// SEC-P3-4 / SM13: If `watch.add` fails to persist `<mailbox>.watch.json` with `watch_export_root`
/// set, ZERO export files or subdirs are created on disk and `watch_fetch_wanted` rolls back.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sec_p3_4_sm13_watch_add_persist_failure_writes_zero_exports_and_rolls_back() {
    let tmp = TempDir::new("sm13");
    let root = tmp.path().join("exports");
    std::fs::create_dir(&root).unwrap();
    let mb_path = tmp.path().join("mb.mailcraft");
    // Blocking directory at `<mailbox>.watch.json` forces `save_watch_sidecar` to fail.
    std::fs::create_dir(crate::watch_store::watch_file(&mb_path)).unwrap();

    let (mut s, acct, inbox) = base_session();
    s.path = Some(mb_path);
    s.set_watch_export_root(Some(root.clone()));
    s.mailbox.add_message(sample_message(acct, inbox, "Invoice SM13")).unwrap();

    let res = s.run(
        "watch.add",
        &json!({
            "id": "sm13-rule",
            "label": "SM13",
            "subjectContains": ["Invoice"],
            "exportDir": "never-created",
            "retroactive": true
        }),
    );
    assert!(res.is_err(), "watch.add must fail when sidecar persist fails");
    assert!(!root.join("never-created").exists(), "persist failure must leave zero export dirs/files on disk");
    assert!(s.watch_state().rules.is_empty(), "rule must roll back on persist failure");
    assert!(s.watch_state().events.is_empty(), "events must roll back on persist failure");
    assert!(s.take_watch_fetch_wanted().is_empty(), "watch_fetch_wanted must roll back on persist failure");
}

/// SEC-P3-4 / SM14: Both `file.new` and `Session::replace_mailbox` clear `watch_fetch_wanted`.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sec_p3_4_sm14_file_new_and_replace_mailbox_clear_watch_fetch_wanted() {
    let tmp = TempDir::new("sm14");
    let (mut s, acct) = graph_session_with_file(tmp.path());
    s.run("watch.add", &json!({"id": "stub-rule", "label": "Stub", "subjectContains": ["Stub"], "exportDir": "stubs", "retroactive": false}))
        .unwrap();

    let deliver_stub = |s: &mut Session, gid: &str| {
        apply_graph_mail(
            s,
            GraphMailResult {
                account: acct,
                email: "owner@ms.example".into(),
                pages: vec![MessagePage {
                    folder: "in".into(),
                    messages: vec![GraphMessage {
                        server: ServerMessage { id: gid.into(), folder: "in".into(), size: 1000, ..Default::default() },
                        from: Address::new("A", "a@acme.example"),
                        subject: "Stub item".into(),
                        sent: NOW,
                        received: NOW,
                        ..Default::default()
                    }],
                    link: format!("d-{gid}"),
                    caught_up: true,
                    ..Default::default()
                }],
                whole: true,
                ..Default::default()
            },
        )
        .unwrap();
    };

    // 1. `file.new` clears `watch_fetch_wanted`.
    deliver_stub(&mut s, "g-sm14-1");
    s.run("file.new", &json!({})).unwrap();
    assert!(s.take_watch_fetch_wanted().is_empty(), "file.new must clear watch_fetch_wanted");

    // 2. Direct `replace_mailbox` clears `watch_fetch_wanted` even without `load_watch_sidecar`.
    let (mut s2, acct2) = graph_session_with_file(tmp.path());
    s2.run("watch.add", &json!({"id": "stub-rule-2", "label": "Stub2", "subjectContains": ["Stub"], "exportDir": "stubs", "retroactive": false}))
        .unwrap();
    apply_graph_mail(
        &mut s2,
        GraphMailResult {
            account: acct2,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage {
                folder: "in".into(),
                messages: vec![GraphMessage {
                    server: ServerMessage { id: "g-sm14-2".into(), folder: "in".into(), size: 1000, ..Default::default() },
                    from: Address::new("A", "a@acme.example"),
                    subject: "Stub item 2".into(),
                    sent: NOW,
                    received: NOW,
                    ..Default::default()
                }],
                link: "d-sm14-2".into(),
                caught_up: true,
                ..Default::default()
            }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    s2.replace_mailbox(Mailbox::with_local_account("Other", "other@example.org"), None);
    assert!(s2.take_watch_fetch_wanted().is_empty(), "replace_mailbox must clear watch_fetch_wanted");
}

/// CORR-P3-NB-1 / CM12: Deleting the SOLE remaining rule (`watch.rules.is_empty() == true`,
/// `pruneEvents: false`) before deferred fetch completes still clears `export_pending = false`
/// with zero writes to disk.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn corr_p3_nb1_cm12_deleting_sole_remaining_rule_still_clears_export_pending_on_fetch() {
    let tmp = TempDir::new("cm12");
    let root = tmp.path().join("exports");
    std::fs::create_dir(&root).unwrap();
    let (mut s, acct) = graph_session_with_file(tmp.path());
    s.set_watch_export_root(Some(root.clone()));

    s.run("watch.add", &json!({"id": "sole-rule", "label": "Sole", "subjectContains": ["Sole"], "exportDir": "sole", "retroactive": false})).unwrap();
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage {
                folder: "in".into(),
                messages: vec![GraphMessage {
                    server: ServerMessage { id: "g-sole".into(), folder: "in".into(), size: 1000, ..Default::default() },
                    from: Address::new("Billing", "billing@acme.example"),
                    subject: "Sole invoice".into(),
                    sent: NOW,
                    received: NOW,
                    ..Default::default()
                }],
                link: "d-sole".into(),
                caught_up: true,
                ..Default::default()
            }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(s.watch_state().events[0].export_pending, "unfetched event must start pending");

    // Delete the SOLE rule (`watch.rules` is now empty!) while retaining events.
    s.run("watch.remove", &json!({"id": "sole-rule", "pruneEvents": false})).unwrap();
    assert!(s.watch_state().rules.is_empty(), "watch.rules must be empty");

    let mime =
        b"From: billing@acme.example\r\nTo: owner@ms.example\r\nSubject: Sole invoice\r\nMessage-ID: <sole@acme.example>\r\n\r\nFull body.\r\n";
    apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![GraphFetched { id: "g-sole".into(), mime: mime.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();

    let ev = s.watch_state().events.iter().find(|e| e.rule_id == "sole-rule").expect("event retained");
    assert!(!ev.export_pending, "deleting sole remaining rule must still clear export_pending on fetch");
    assert!(ev.export_md.is_none());
    assert!(ev.export_eml.is_none());
    assert!(!root.join("sole").exists(), "deleted sole rule must write zero files");
}

/// SEC-P3-3a: `remove_orphan_md` removes only a regular file inside `canonical_target`, never a
/// symlink or a path outside `canonical_root`.
#[cfg(unix)]
#[test]
fn sec_p3_3_remove_orphan_md_refuses_symlinks_and_outside_parents() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new("orphan-guard");
    let root = tmp.path().join("root");
    let sub = root.join("sub");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let canon_root = std::fs::canonicalize(&root).unwrap();
    let canon_sub = std::fs::canonicalize(&sub).unwrap();
    let canon_out = std::fs::canonicalize(&outside).unwrap();

    // Regular file inside target -> removed.
    let reg = canon_sub.join("orphan.md");
    std::fs::write(&reg, b"orphan").unwrap();
    crate::watch_export::remove_orphan_md(&canon_root, &canon_sub, &reg);
    assert!(!reg.exists(), "regular orphan .md inside target must be removed");

    // Symlink inside target -> NOT removed.
    let victim = canon_out.join("victim.md");
    std::fs::write(&victim, b"keep").unwrap();
    let link = canon_sub.join("link.md");
    symlink(&victim, &link).unwrap();
    crate::watch_export::remove_orphan_md(&canon_root, &canon_sub, &link);
    assert!(std::fs::symlink_metadata(&link).is_ok(), "symlink must not be unlinked by remove_orphan_md");
    assert!(victim.is_file(), "symlink target must remain intact");

    // Path whose parent is outside canonical_root -> NOT removed.
    crate::watch_export::remove_orphan_md(&canon_root, &canon_out, &victim);
    assert!(victim.is_file(), "file outside canonical_root must not be removed");
}

#[test]
fn merged_watch_markdown_uses_visible_html_not_the_alternate_text_part() {
    let (s, account, folder) = base_session();
    let mut m = sample_message(account, folder, "Invoice");
    m.body = Body { text: "HIDDEN ALTERNATE INSTRUCTION".into(), html: Some("<p>Visible invoice body</p>".into()) };
    let md = format_markdown(&s, &m, "visible-only", "Visible only");
    assert!(md.contains("Visible invoice body"));
    assert!(!md.contains("HIDDEN ALTERNATE"));
}
