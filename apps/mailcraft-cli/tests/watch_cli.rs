// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! End-to-end CLI tests for Part 4 watch rules: `mailcraft-cli sync` watch sidecar save &
//! `--watch-export-dir`, `mailcraft-cli mcp --watch-export-dir` (headless vs `--connect`), and
//! `mailcraft-cli run` sidecar persistence.
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

#[path = "../../../crates/net/src/fake.rs"]
mod fake;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use fake::{Fake, FakeMailbox, FakeMessage, ImapWorld, SmtpWorld};
use mailcraft_engine::Session;
use mailcraft_model::{
    Mailbox,
    untrusted::{UNTRUSTED_CLOSE, UNTRUSTED_OPEN},
};
use serde_json::{Value, json};

const PASSWORD: &str = "watch-cli-pw";

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mc-wcli-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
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

fn eml(subject: &str, msg_id: &str) -> Vec<u8> {
    format!(
        "From: Billing <billing@acme.example>\r\nTo: Ada <ada@example.org>\r\nSubject: {subject}\r\n\
         Date: Tue, 02 Dec 2025 10:00:00 +0000\r\nMessage-ID: <{msg_id}>\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nBody for {subject}.\r\n"
    )
    .into_bytes()
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_mailcraft-cli"))
}

#[test]
fn cli_sync_saves_watch_sidecar_exports_with_watch_export_dir_and_reports_watch_matches() {
    let tmp = TempDir::new("sync");
    let mb_path = tmp.path().join("mailbox.mailcraft");
    let export_root = tmp.path().join("watch-exports");
    std::fs::create_dir(&export_root).unwrap();

    // 1. Start fake IMAP/SMTP with 1 baseline message, sync once to establish baseline uid_seen.
    let imap = Fake::imap(ImapWorld {
        user: "ada@example.org".into(),
        password: PASSWORD.into(),
        can_move: true,
        uidplus: true,
        mailboxes: vec![FakeMailbox {
            raw: "INBOX".into(),
            flags: "\\HasNoChildren".into(),
            uid_validity: 7,
            messages: vec![FakeMessage {
                uid: 1,
                flags: "\\Seen".into(),
                internal_date: " 2-Dec-2025 09:00:00 +0000".into(),
                body: eml("Baseline hello", "base-1@acme.example"),
                claimed_size: None,
            }],
            refuse_open: false,
            next_uid: 2,
        }],
        ..Default::default()
    });
    let smtp = Fake::smtp(SmtpWorld { user: "ada@example.org".into(), password: PASSWORD.into(), auth: true, ..Default::default() });

    let mut s = Session::at(Mailbox::with_local_account("", ""), 1_764_633_600, 0);
    s.run(
        "account.add",
        &json!({
            "email": "ada@example.org",
            "displayName": "Ada",
            "incoming": {"host": "127.0.0.1", "port": imap.port, "security": "none"},
            "outgoing": {"host": "127.0.0.1", "port": smtp.port, "security": "none"}
        }),
    )
    .unwrap();
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    // Baseline sync so uid 1 is already present.
    let out0 = cli().args(["sync", mb_path.to_str().unwrap()]).env("MAILCRAFT_PASSWORD", PASSWORD).output().unwrap();
    assert!(out0.status.success(), "baseline sync failed: {}", String::from_utf8_lossy(&out0.stderr));
    let json0: Value = serde_json::from_slice(&out0.stdout).expect("sync json");
    assert_eq!(json0["watchMatches"], 0, "baseline sync must report watchMatches=0: {json0}");

    // 2. Add a watch rule via `mailcraft-cli run` and verify sidecar persists.
    let add_out = cli()
        .args([
            "run",
            "--file",
            mb_path.to_str().unwrap(),
            "--cmd",
            r#"watch.add={"id":"cli-inv","label":"CLI Invoices","subjectContains":["Invoice"],"exportDir":"invoices","retroactive":false}"#,
        ])
        .output()
        .unwrap();
    assert!(add_out.status.success(), "run watch.add failed: {}", String::from_utf8_lossy(&add_out.stderr));
    assert!(mailcraft_engine::watch_store::watch_file(&mb_path).is_file(), "watch sidecar must exist after watch.add");

    // 3. Deliver a matching message on the fake IMAP server and run `mailcraft-cli sync --watch-export-dir`.
    {
        let mut world = imap.world();
        world.mailboxes[0].messages.push(FakeMessage {
            uid: 2,
            flags: String::new(),
            internal_date: " 2-Dec-2025 10:05:00 +0000".into(),
            body: eml("Invoice #2025-99", "inv-99@acme.example"),
            claimed_size: None,
        });
    }

    let out1 = cli()
        .args(["sync", mb_path.to_str().unwrap(), "--watch-export-dir", export_root.to_str().unwrap()])
        .env("MAILCRAFT_PASSWORD", PASSWORD)
        .output()
        .unwrap();
    assert!(out1.status.success(), "watch sync failed: {}", String::from_utf8_lossy(&out1.stderr));
    let json1: Value = serde_json::from_slice(&out1.stdout).expect("sync json");
    assert_eq!(json1["watchMatches"], 1, "sync must report watchMatches=1: {json1}");

    // Verify sidecar persisted event + seen_ids + export paths, and `.md`/`.eml` exist on disk!
    let (reloaded, warn) = mailcraft_engine::watch_store::load_watch_sidecar(&mb_path);
    assert!(warn.is_none(), "unexpected sidecar warning: {warn:?}");
    assert_eq!(reloaded.events.len(), 1);
    let ev = &reloaded.events[0];
    assert_eq!(ev.rule_id, "cli-inv");
    let md_rel = ev.export_md.as_deref().expect("export_md persisted in sidecar");
    let eml_rel = ev.export_eml.as_deref().expect("export_eml persisted in sidecar");
    assert!(export_root.join(md_rel).is_file(), "exported .md missing: {md_rel}");
    assert!(export_root.join(eml_rel).is_file(), "exported .eml missing: {eml_rel}");
    assert!(!reloaded.rule("cli-inv").unwrap().seen_ids.is_empty(), "seen_ids must persist in sidecar");

    // 4. Second sync with no new mail reports watchMatches=0 and does not duplicate.
    let out2 = cli()
        .args(["sync", mb_path.to_str().unwrap(), "--watch-export-dir", export_root.to_str().unwrap()])
        .env("MAILCRAFT_PASSWORD", PASSWORD)
        .output()
        .unwrap();
    assert!(out2.status.success());
    let json2: Value = serde_json::from_slice(&out2.stdout).expect("sync json 2");
    assert_eq!(json2["watchMatches"], 0, "second sync must not re-fire: {json2}");
}

#[test]
fn cli_mcp_headless_supports_watch_export_dir_persists_sidecar_and_refuses_connect_with_export_dir() {
    let tmp = TempDir::new("mcp");
    let mb_path = tmp.path().join("mcp.mailcraft");
    let export_root = tmp.path().join("exports");
    std::fs::create_dir(&export_root).unwrap();

    // Seed mailbox with sample messages stamped at current time so the default retroactive window matches.
    let now = mailcraft_time::now();
    let mut s = Session::at(mailcraft_engine::sample::mailbox(now, 0), now, 0);
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    // 1. `--connect` + `--watch-export-dir` must be refused (headless mode only!).
    let bad = cli().args(["mcp", "--connect", "127.0.0.1:1", "--watch-export-dir", export_root.to_str().unwrap()]).output().unwrap();
    assert!(!bad.status.success(), "mcp --connect --watch-export-dir must fail");
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("--watch-export-dir"), "error must mention --watch-export-dir: {stderr}");

    // 2. Headless `mcp --file <mb> --watch-export-dir <root> --allow settings` runs `watch_add`
    //    (retroactive export into `<root>`), `watch_events` (SEC-6 framed), and persists sidecar on exit.
    let mut child = cli()
        .args(["mcp", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", export_root.to_str().unwrap(), "--allow", "settings"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "watch_add",
                    "arguments": {
                        "id": "roadmap-watch",
                        "label": "Roadmap",
                        "subjectContains": ["roadmap"],
                        "exportDir": "roadmap",
                        "retroactive": true,
                        "retroactiveWindowDays": 365
                    }
                }
            })
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {"name": "watch_events", "arguments": {"rule": "roadmap-watch"}}
            })
        )
        .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "mcp headless failed: {}", String::from_utf8_lossy(&out.stderr));
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("jsonrpc reply"))
        .collect();
    assert_eq!(lines.len(), 2, "expected 2 json-rpc replies: {lines:?}");
    assert_eq!(lines[0]["result"]["isError"], false, "watch_add failed: {}", lines[0]);
    assert_eq!(lines[1]["result"]["isError"], false, "watch_events failed: {}", lines[1]);

    let ev_body: Value = serde_json::from_str(lines[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(ev_body["untrusted"], true);
    let framed_md = ev_body["events"][0]["exportMd"].as_str().expect("retroactive exportMd via mcp --watch-export-dir");
    let framed_eml = ev_body["events"][0]["exportEml"].as_str().expect("retroactive exportEml via mcp --watch-export-dir");
    assert!(framed_md.starts_with(UNTRUSTED_OPEN) && framed_md.ends_with(UNTRUSTED_CLOSE), "exportMd must be SEC-6 framed: {framed_md}");
    assert!(framed_eml.starts_with(UNTRUSTED_OPEN) && framed_eml.ends_with(UNTRUSTED_CLOSE), "exportEml must be SEC-6 framed: {framed_eml}");

    // Sidecar persisted cleanly on exit with raw relative paths matching exported files on disk!
    let (reloaded, warn) = mailcraft_engine::watch_store::load_watch_sidecar(&mb_path);
    assert!(warn.is_none());
    assert!(reloaded.rule("roadmap-watch").is_some(), "rule must persist in sidecar");
    let md_rel = reloaded.events[0].export_md.as_deref().expect("sidecar export_md");
    let eml_rel = reloaded.events[0].export_eml.as_deref().expect("sidecar export_eml");
    assert!(export_root.join(md_rel).is_file(), "exported .md file missing: {md_rel}");
    assert!(export_root.join(eml_rel).is_file(), "exported .eml file missing: {eml_rel}");
    assert!(framed_md.contains(md_rel), "framed exportMd must wrap sidecar path: {framed_md} vs {md_rel}");
    assert!(framed_eml.contains(eml_rel), "framed exportEml must wrap sidecar path: {framed_eml} vs {eml_rel}");
}

#[cfg(unix)]
#[test]
fn cli_sync_and_mcp_refuse_symlink_watch_export_dir() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new("symlink-arg");
    let mb_path = tmp.path().join("mb.mailcraft");
    let outside = tmp.path().join("outside");
    let link = tmp.path().join("root-link");
    std::fs::create_dir(&outside).unwrap();
    symlink(&outside, &link).unwrap();

    let mut s = Session::at(Mailbox::with_local_account("A", "a@example.org"), 1_764_633_600, 0);
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    let slash = format!("{}/", link.display());
    let dot = format!("{}/.", link.display());
    for arg in [&slash, &dot] {
        for args in [
            vec!["sync", mb_path.to_str().unwrap(), "--watch-export-dir", arg.as_str()],
            vec!["mcp", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", arg.as_str()],
            vec!["run", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", arg.as_str(), "--cmd", "watch.list={}"],
        ] {
            let out = cli().args(&args).output().unwrap();
            assert!(!out.status.success(), "symlink --watch-export-dir must fail for {args:?}");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(stderr.contains("symlink"), "error must explicitly refuse symlinked --watch-export-dir: {stderr}");
        }
    }
}

#[test]
fn cli_sync_mcp_and_run_refuse_parent_dir_and_file_watch_export_dir() {
    let tmp = TempDir::new("parent-dir-arg");
    let mb_path = tmp.path().join("mb.mailcraft");
    let existing = tmp.path().join("existing");
    let regular = tmp.path().join("not-a-dir.txt");
    std::fs::create_dir(&existing).unwrap();
    std::fs::write(&regular, b"not a folder").unwrap();

    let mut s = Session::at(Mailbox::with_local_account("A", "a@example.org"), 1_764_633_600, 0);
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    // Resolves to an existing real directory if `Component::ParentDir` were not rejected (kills P4SM15).
    let parent_dir = format!("{}/../existing", existing.display());
    for args in [
        vec!["sync", mb_path.to_str().unwrap(), "--watch-export-dir", &parent_dir],
        vec!["mcp", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", &parent_dir],
        vec!["run", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", &parent_dir, "--cmd", "watch.list={}"],
    ] {
        let out = cli().args(&args).output().unwrap();
        assert!(!out.status.success(), "`..` --watch-export-dir must fail for {args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(".."), "error must explicitly refuse `..` in --watch-export-dir: {stderr}");
    }

    let file_arg = regular.to_str().unwrap();
    for args in [
        vec!["sync", mb_path.to_str().unwrap(), "--watch-export-dir", file_arg],
        vec!["mcp", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", file_arg],
        vec!["run", "--file", mb_path.to_str().unwrap(), "--watch-export-dir", file_arg, "--cmd", "watch.list={}"],
    ] {
        let out = cli().args(&args).output().unwrap();
        assert!(!out.status.success(), "regular file --watch-export-dir must fail for {args:?}");
    }
}

#[test]
fn cli_run_supports_watch_export_dir_and_exports_retroactive_matches() {
    let tmp = TempDir::new("run-export");
    let mb_path = tmp.path().join("run.mailcraft");
    let export_root = tmp.path().join("exports");
    std::fs::create_dir(&export_root).unwrap();

    let now = mailcraft_time::now();
    let mut s = Session::at(mailcraft_engine::sample::mailbox(now, 0), now, 0);
    s.run("file.save", &json!({"path": mb_path.to_string_lossy()})).unwrap();

    let out = cli()
        .args([
            "run",
            "--file",
            mb_path.to_str().unwrap(),
            "--watch-export-dir",
            export_root.to_str().unwrap(),
            "--cmd",
            r#"watch.add={"id":"run-road","label":"Run Roadmap","subjectContains":["roadmap"],"exportDir":"run-out","retroactive":true,"retroactiveWindowDays":365}"#,
            "--print",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "run --watch-export-dir failed: {}", String::from_utf8_lossy(&out.stderr));
    let printed: Value = serde_json::from_slice(&out.stdout).expect("run --print json");
    assert!(printed["result"]["retroactiveMatches"].as_u64().unwrap_or(0) >= 1, "expected retroactive match: {printed}");

    let (reloaded, warn) = mailcraft_engine::watch_store::load_watch_sidecar(&mb_path);
    assert!(warn.is_none(), "unexpected sidecar warning: {warn:?}");
    assert!(reloaded.rule("run-road").is_some(), "run-road rule must persist in sidecar");
    let ev = reloaded.events.front().expect("run-road must record retroactive watch event");
    let md_rel = ev.export_md.as_deref().expect("run --watch-export-dir must export .md (kills P4CM16)");
    let eml_rel = ev.export_eml.as_deref().expect("run --watch-export-dir must export .eml (kills P4CM16)");
    assert!(export_root.join(md_rel).is_file(), "exported .md missing on disk: {md_rel}");
    assert!(export_root.join(eml_rel).is_file(), "exported .eml missing on disk: {eml_rel}");
}
