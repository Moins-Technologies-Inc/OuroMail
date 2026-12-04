// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for `mailcraft-cli`.

use super::*;

fn strings(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_string()).collect()
}

/// A session of the command line (and of the MCP server it runs) has the system's
/// authorities for mail handed in, as the window's has (#30): read, whether any were found.
#[test]
fn a_session_has_the_systems_authorities_for_mail() {
    assert!(sample().trust_anchors_read().is_some());
    assert!(trusting(Session::empty()).trust_anchors_read().is_some());
    assert!(Session::empty().trust_anchors_read().is_none(), "the engine reads none itself");
}

#[test]
fn options_are_checked_and_positionals_found() {
    let specs = [value("--folder"), flag("--print")];
    assert_eq!(positionals("x", &strings(&["a.mailcraft", "--folder", "Inbox", "b.eml", "--print"]), &specs).unwrap(), ["a.mailcraft", "b.eml"]);
    assert!(positionals("x", &strings(&["--nope"]), &specs).unwrap_err().contains("unknown option --nope"));
    assert!(positionals("x", &strings(&["--folder"]), &specs).unwrap_err().contains("needs a value"));
}

#[test]
fn cmd_values_parse() {
    assert_eq!(parse_cmd("mail.markAllRead").unwrap(), ("mail.markAllRead".to_string(), json!({})));
    assert_eq!(parse_cmd(r#"view.search={"query":"a=b"}"#).unwrap(), ("view.search".to_string(), json!({"query": "a=b"})));
    assert!(parse_cmd("x={nope").is_err());
}

#[test]
fn exports_go_by_extension() {
    assert_eq!(export_command("out.MBOX", None).unwrap().0, "file.exportFolder");
    assert_eq!(export_command("cal.ics", None).unwrap().0, "file.exportCalendar");
    assert_eq!(export_command("m.eml", Some(4)).unwrap().1["id"], 4);
    assert!(export_command("m.eml", None).is_err());
    assert!(export_command("x.docx", None).is_err());
}

#[test]
fn a_scripted_run_changes_the_sample() {
    let dir = std::env::temp_dir().join(format!("mailcraft-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out.mailcraft").to_string_lossy().to_string();
    run(&strings(&["run", "--sample", "--cmd", "mail.markAllRead", "--cmd", r#"folder.new={"name":"From the CLI","parent":null}"#, "--save", &out]))
        .unwrap();
    let s = open(&out).unwrap();
    assert!(s.mailbox.folders.iter().any(|f| f.name == "From the CLI"));
    assert_eq!(s.mailbox.unread_count(s.view.folder), 0);
    // Out as .mbox and back in through `convert`.
    let mbox = dir.join("inbox.mbox").to_string_lossy().to_string();
    run(&strings(&["export", &out, &mbox, "--folder", "Inbox"])).unwrap();
    let back = dir.join("back.mailcraft").to_string_lossy().to_string();
    run(&strings(&["convert", &mbox, &back])).unwrap();
    assert_eq!(open(&back).unwrap().mailbox.messages.len(), 13);
    assert!(run(&strings(&["frobnicate"])).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mailbox_kept_with_its_content_folder_opens_exports_and_converts() {
    let dir = std::env::temp_dir().join(format!("mailcraft-cli-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_string_lossy().to_string();
    let long: String = (0..200).map(|i| format!("Line {i} of a long message about the quarter's figures.\r\n")).collect();
    let eml = file("long.eml");
    std::fs::write(&eml, format!("From: Ada <ada@example.org>\r\nTo: avery@example.org\r\nSubject: Figures\r\n\r\n{long}")).unwrap();

    // A mailbox that is worked on (`import` saves it in place) keeps its content beside it.
    let kept = file("kept.mailcraft");
    run(&strings(&["import", &kept, &eml])).unwrap();
    assert!(std::path::Path::new(&format!("{kept}.blobs")).is_dir());
    assert!(!String::from_utf8_lossy(&std::fs::read(&kept).unwrap()).contains("Line 150 of a long message"));
    let s = open(&kept).unwrap();
    let wrote = long.replace("\r\n", "\n");
    let text = |s: &Session| s.mailbox.messages.values().next().unwrap().body.text.replace("\r\n", "\n");
    assert!(text(&s).trim_end() == wrote.trim_end());
    // Again into the same mailbox: the first message's content is found, not written again.
    run(&strings(&["import", &kept, &eml])).unwrap();
    assert_eq!(open(&kept).unwrap().mailbox.messages.len(), 2);
    assert_eq!(std::fs::read_dir(format!("{kept}.blobs")).unwrap().count(), 1);

    // Exported or converted, a mailbox is one file with everything in it.
    let (one, two) = (file("one.mailcraft"), file("two.mailcraft"));
    run(&strings(&["export", &kept, &one])).unwrap();
    run(&strings(&["convert", &kept, &two])).unwrap();
    for single in [&one, &two] {
        assert!(!std::path::Path::new(&format!("{single}.blobs")).exists());
        assert!(std::fs::read_to_string(single).unwrap().contains("Line 150 of a long message"));
        let s = open(single).unwrap();
        assert!(s.mailbox.messages.len() == 2 && text(&s).trim_end() == wrote.trim_end());
    }
    // And it is read wherever a mailbox is.
    run(&strings(&["info", &kept])).unwrap();
    run(&strings(&["list", &one])).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A JMAP account (M6): `sync` makes no run of one yet. As the only account with a server, or
/// named, it is refused with its reason before anything is asked of a server, and the mailbox
/// file is left as it was.
#[test]
fn sync_makes_no_run_of_a_jmap_account_yet() {
    let dir = std::env::temp_dir().join(format!("mailcraft-cli-jmap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("jmap.mailcraft").to_string_lossy().to_string();
    let mut mb = Mailbox::with_local_account("Ada Lovelace", "ada@example.org");
    let server = mailcraft_model::JmapServer { session: "https://jmap.example/.well-known/jmap".into(), bearer: true };
    let jmap = mailcraft_model::Account {
        email: "ada@jmap.example".into(),
        kind: mailcraft_model::AccountKind::Jmap,
        jmap: Some(server),
        ..Default::default()
    };
    mb.add_account(jmap);
    let bytes = mailcraft_engine::io::write_mailbox(&mb).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let refusal = |args: &[&str]| run(&strings(args)).unwrap_err().to_string();
    let (alone, named) = (refusal(&["sync", &path]), refusal(&["sync", &path, "--account", "ada@jmap.example"]));
    let reason = "ada@jmap.example is a JMAP account, and this version doesn't send and receive with one yet";
    assert!(alone.contains(reason) && named.contains(reason), "{alone} / {named}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finish_sync_persists_dirty_watch_sidecar_and_fails_loudly_on_error() {
    let dir = std::env::temp_dir().join(format!("mailcraft-cli-finish-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.mailcraft");
    let path_str = path.to_string_lossy().to_string();

    let mut s = Session::at(Mailbox::with_local_account("A", "a@example.org"), 1_764_633_600, 0);
    s.run("file.save", &json!({"path": &path_str})).unwrap();
    s.run("watch.add", &json!({"id": "r1", "label": "R1", "subjectContains": ["Inv"], "retroactive": false})).unwrap();

    // Mark watch state dirty without saving and block `<mailbox>.watch.json` with a directory
    // so `finish_sync`'s own `save_watch_if_dirty()` must fail with its explicit message.
    let sidecar = mailcraft_engine::watch_store::watch_file(&path);
    std::fs::remove_file(&sidecar).unwrap();
    std::fs::create_dir(&sidecar).unwrap();
    s.watch_state_mut().dropped_events = 1;
    // Trigger dirty flag through a second save_watch_if_dirty failure check: use run("watch.done")? No, rollback resets dirty.
    // Instead simulate a post-sync dirty sidecar via `evaluate_watches_for` on a matching message.
    let acct = s.mailbox.accounts[0].id;
    let inbox = s.mailbox.folder_of_kind(acct, mailcraft_model::FolderKind::Inbox).unwrap();
    let mid = s
        .mailbox
        .add_message(mailcraft_model::Message {
            account: acct,
            folder: inbox,
            from: mailcraft_model::Address::new("B", "b@example.org"),
            subject: "Inv #1".into(),
            date: 1_764_633_600,
            received: 1_764_633_600,
            ..Default::default()
        })
        .unwrap();
    let _ = s.evaluate_watches_for(&[mid], false);
    let err = finish_sync(&mut s, &path_str, json!({"new": 1}), None).unwrap_err().to_string();
    assert!(err.contains("could not save watch rules sidecar"), "expected explicit sidecar error from finish_sync, got: {err}");

    // Unblock sidecar and verify `finish_sync` saves it and attaches `watchMatches`.
    std::fs::remove_dir(&sidecar).unwrap();
    let out = finish_sync(&mut s, &path_str, json!({"new": 1}), None).unwrap();
    assert_eq!(out["watchMatches"], 0); // outbox was drained on the earlier attempt
    assert!(sidecar.is_file(), "finish_sync must persist <mailbox>.watch.json");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SM17: `finish_sync` must pause/skip webhook delivery (0 HTTP hits, `webhookSent == 0`,
/// `webhookFailed == 0`) whenever `s.prefs.offline` is `true`.
#[test]
fn sm17_finish_sync_skips_webhook_delivery_when_prefs_offline_is_true() {
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (h_hits, h_stop) = (Arc::clone(&hits), Arc::clone(&stop));
    let server = std::thread::spawn(move || {
        while !h_stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((_stream, _)) => {
                    h_hits.fetch_add(1, Ordering::SeqCst);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break,
            }
        }
    });

    let dir = std::env::temp_dir().join(format!("mailcraft-cli-sm17-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("offline.mailcraft");
    let path_str = path.to_string_lossy().to_string();

    let mut s = Session::at(Mailbox::with_local_account("A", "a@example.org"), 1_764_633_600, 0);
    s.run("file.save", &json!({"path": &path_str})).unwrap();
    s.run("watch.add", &json!({"id": "off-r", "label": "Off", "subjectContains": ["Alert"], "retroactive": false})).unwrap();
    let acct = s.mailbox.accounts[0].id;
    let inbox = s.mailbox.folder_of_kind(acct, mailcraft_model::FolderKind::Inbox).unwrap();
    let mid = s
        .mailbox
        .add_message(mailcraft_model::Message {
            account: acct,
            folder: inbox,
            from: mailcraft_model::Address::new("B", "b@example.org"),
            subject: "Alert #1".into(),
            date: 1_764_633_600,
            received: 1_764_633_600,
            ..Default::default()
        })
        .unwrap();
    let _ = s.evaluate_watches_for(&[mid], false);
    s.prefs.offline = true;

    let wh = CliWatchWebhook {
        config: mailcraft_net::webhook::WebhookConfig { url: format!("http://127.0.0.1:{port}/hook"), allow_remote_https: false },
        secret: Some(mailcraft_net::webhook::WebhookSecret::new("offline-hmac-secret").unwrap()),
    };
    let out = finish_sync(&mut s, &path_str, json!({"new": 1}), Some(&wh)).unwrap();
    stop.store(true, Ordering::SeqCst);
    let _ = server.join();

    assert_eq!(out["watchMatches"], 1);
    assert_eq!(out["webhookSent"], 0);
    assert_eq!(out["webhookFailed"], 0);
    assert_eq!(hits.load(Ordering::SeqCst), 0, "SM17: CLI finish_sync must send 0 HTTP requests while s.prefs.offline is true");
    let _ = std::fs::remove_dir_all(&dir);
}
