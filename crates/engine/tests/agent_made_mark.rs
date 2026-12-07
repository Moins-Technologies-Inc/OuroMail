// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, owner decision 1: the mark itself ([`Message::agent_made`]). Set on every message
//! each route brings in for an agent's command and on nothing else; never by the owner's runs of
//! the same routes, nor by anything a message file says; kept by a save and a reopen (one file,
//! and the form with a content folder), by Undo and Redo, by a move or a copy, and by a draft
//! saved over a draft so brought in. A message made from one is not marked (round 3, decision 2:
//! `agent_made_derivatives.rs`, `agent_made_sources.rs`); a mark that isn't `true` or `false` in a
//! file reads as marked; nothing handed to a server carries it.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::{FolderKind, Message};
use mailcraft_engine::{CmdError, Session, agent::Class, sample};
use mailcraft_pst::test_writer::{self as w, FileSpec, FolderSpec, Layout, MessageSpec};
use mailcraft_pst::{Encryption, Format};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
const SAM: &str = "Sam Lee <sam@a.example>";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// The run with `agent` set (every class: `file.open` is asked about at the gate).
fn agent_run(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    s.agent = Some(Class::ALL.to_vec());
    let r = s.run(id, p);
    s.agent = None;
    r
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            out.push(if i <= chunk.len() { T[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn eml(from: &str, subject: &str, extra: &str, tag: &str) -> String {
    format!(
        "From: {from}\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: {subject}\r\nMessage-ID: <{tag}@a.example>\r\n{extra}\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello,\r\nSam\r\n"
    )
}

fn pst(subject: &str) -> Vec<u8> {
    let message = MessageSpec {
        class: "IPM.Note".into(),
        subject: subject.into(),
        body: format!("Hello,\r\n{subject}"),
        read: true,
        delivered: 134_067_498_000_000_000,
        ..Default::default()
    };
    w::build(&FileSpec {
        layout: Layout::new(Format::Unicode, Encryption::Permute),
        password: None,
        password_ansi: false,
        name: "Personal Folders".into(),
        folders: vec![FolderSpec { name: "Inbox".into(), class: Some("IPF.Note".into()), messages: vec![message], children: vec![] }],
        named: vec![],
        named_strings: vec![],
    })
}

fn mailbox_file(raw: &str) -> Vec<u8> {
    let mut s = session();
    s.run("file.import", &json!({"name": "in.eml", "data": b64(raw.as_bytes())})).unwrap();
    mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")
}

fn routes() -> Vec<(&'static str, &'static str, Value)> {
    let raw = eml(SAM, LOOK, "", "m1");
    let mbox = format!("From sam@a.example Mon Jun 16 09:00:00 2025\n{raw}");
    vec![
        ("eml", "file.import", json!({"name": "in.eml", "data": b64(raw.as_bytes())})),
        ("mbox", "file.import", json!({"name": "in.mbox", "data": b64(mbox.as_bytes())})),
        ("opened", "file.import", json!({"name": "in.eml", "data": b64(raw.as_bytes()), "opened": true})),
        ("tree", "file.importFolderTree", json!({"name": "Old mail", "entries": [{"path": "Mail/Inbox", "data": b64(mbox.as_bytes())}]})),
        ("pst", "file.importPst", json!({"name": "old.pst", "data": b64(&pst(LOOK))})),
        ("mailbox", "file.open", json!({"name": "made.mailcraft", "data": b64(&mailbox_file(&raw))})),
    ]
}

fn marked(s: &Session) -> Vec<u64> {
    s.mailbox.messages.values().filter(|m| m.agent_made).map(|m| m.id).collect()
}

fn the_look_alike(s: &Session) -> &Message {
    s.mailbox.messages.values().find(|m| m.subject == LOOK).map(|m| &**m).expect("brought in")
}

/// What each route brings in for an agent is marked; what was there before is not (a mailbox
/// opened is brought in whole).
#[test]
fn each_route_marks_what_it_brings_in_for_an_agent() {
    for (label, id, p) in routes() {
        let mut s = session();
        let before: Vec<u64> = s.mailbox.messages.keys().copied().collect();
        agent_run(&mut s, id, &p).unwrap_or_else(|e| panic!("{label}: {e:?}"));
        assert!(the_look_alike(&s).agent_made, "{label}: the message brought in is the agent's");
        for m in s.mailbox.messages.values() {
            let brought = id == "file.open" || !before.contains(&m.id);
            assert_eq!(m.agent_made, brought, "{label}: message {} ({:?})", m.id, m.subject);
        }
    }
}

/// The owner's runs of the same routes mark nothing.
#[test]
fn nothing_the_owner_brings_in_is_marked() {
    for (label, id, p) in routes() {
        let mut s = session();
        s.run(id, &p).unwrap_or_else(|e| panic!("{label}: {e:?}"));
        assert!(marked(&s).is_empty(), "{label}: {:?}", marked(&s));
    }
}

/// A message file can't say it is the agent's, nor that it isn't: the mark is no header.
#[test]
fn a_message_file_cannot_mark_itself() {
    let raw = eml(SAM, LOOK, "X-Agent-Made: true\r\nagentMade: true\r\n", "h1");
    let mut s = session();
    s.run("file.import", &json!({"name": "in.eml", "data": b64(raw.as_bytes())})).unwrap();
    assert!(marked(&s).is_empty());
    let mut s = session();
    agent_run(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(raw.as_bytes())})).unwrap();
    assert_eq!(marked(&s).len(), 1);
}

/// A directory of the test's own, removed with what is in it when the test ends.
struct Temp(std::path::PathBuf);

impl Temp {
    fn new(tag: &str) -> Temp {
        for attempt in 0..100 {
            let dir = std::env::temp_dir().join(format!("ac5-{tag}-{}-{attempt}", std::process::id()));
            if std::fs::create_dir(&dir).is_ok() {
                return Temp(dir);
            }
        }
        panic!("no free directory for the test");
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Kept by a save and a reopen: as one self-contained file (and its bytes), and in the form with
/// a content folder. Written only when set, so a mailbox without agent mail is as it was.
#[test]
fn the_mark_is_kept_by_a_save_and_a_reopen() {
    let mut s = session();
    let bytes = mailcraft_engine::io::write_mailbox(&s.mailbox).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("agentMade"), "nothing written for a mailbox without agent mail");
    agent_run(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(eml(SAM, LOOK, "", "s1").as_bytes())})).unwrap();
    let bytes = mailcraft_engine::io::write_mailbox(&s.mailbox).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("\"agentMade\":true"));
    let read = mailcraft_engine::io::read_mailbox(&bytes).unwrap();
    assert!(read.messages.values().any(|m| m.subject == LOOK && m.agent_made), "one file, read back");

    let dir = Temp::new("mark");
    let one = dir.0.join("one.mailcraft");
    s.run("file.saveAs", &json!({"path": one.to_string_lossy()})).unwrap();
    let kept = dir.0.join("kept.mailcraft");
    s.run("file.save", &json!({"path": kept.to_string_lossy()})).unwrap();
    for path in [&one, &kept] {
        let mut again = session();
        again.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
        assert!(the_look_alike(&again).agent_made, "{path:?}: opened again by the owner");
        assert_eq!(marked(&again).len(), 1, "{path:?}");
    }
}

/// An import undone and redone brings the same, marked, messages back.
#[test]
fn undo_and_redo_keep_the_mark() {
    let mut s = session();
    agent_run(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(eml(SAM, LOOK, "", "u1").as_bytes())})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.mailbox.messages.values().all(|m| m.subject != LOOK), "undone");
    s.run("edit.redo", &json!({})).unwrap();
    assert!(the_look_alike(&s).agent_made, "redone");
}

/// A move keeps it; a copy is the agent's too.
#[test]
fn a_move_or_a_copy_keeps_the_mark() {
    let mut s = session();
    let r = agent_run(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(eml(SAM, LOOK, "", "v1").as_bytes())})).unwrap();
    let id = r["ids"][0].clone();
    let account = s.mailbox.accounts[0].id;
    let archive = s.mailbox.folder_of_kind(account, FolderKind::Deleted).expect("Deleted Items");
    s.run("mail.copy", &json!({"id": id, "folder": archive})).unwrap();
    s.run("mail.move", &json!({"id": id, "folder": archive})).unwrap();
    let copies: Vec<&std::sync::Arc<Message>> = s.mailbox.messages.values().filter(|m| m.subject == LOOK).collect();
    assert_eq!(copies.len(), 2);
    assert!(copies.iter().all(|m| m.agent_made && m.folder == archive));
}

/// A draft the agent brought in, opened and saved again by the owner, stays the agent's: it is
/// that draft still. A message the owner made again from one (Resend) and saved as a draft is the
/// owner's (round 3, decision 2; `agent_made_derivatives.rs` has what is still read of it). What
/// the agent writes itself is no import.
#[test]
fn a_draft_saved_over_an_agents_draft_is_the_agents_and_one_made_from_it_is_not() {
    let mut s = session();
    let drafts = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, FolderKind::Drafts).expect("Drafts");
    let p = json!({"name": "d.eml", "data": b64(eml(SAM, "Plan", "", "d1").as_bytes()), "folder": drafts});
    let d = agent_run(&mut s, "file.import", &p).unwrap()["ids"][0].clone();
    s.run("mail.editDraft", &json!({"id": d})).unwrap();
    s.run("compose.type", &json!({"text": "More "})).unwrap();
    let saved = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().expect("saved");
    assert!(s.mailbox.message(saved).is_some_and(|m| m.agent_made), "saved over the agent's draft");
    s.run("compose.close", &json!({"discard": true})).unwrap();

    let me = format!("Avery Quinn <{}>", s.mailbox.accounts[0].email);
    let inbox = s.mailbox.inbox().expect("Inbox");
    let p = json!({"name": "s.eml", "data": b64(eml(&me, "Payment", "", "s2").as_bytes()), "folder": inbox});
    let sent = agent_run(&mut s, "file.import", &p).unwrap()["ids"][0].clone();
    s.run("mail.resend", &json!({"id": sent})).unwrap();
    let saved = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().expect("saved");
    assert!(s.mailbox.message(saved).is_some_and(|m| !m.agent_made), "made from the agent's message by the owner: the owner's");
    s.run("compose.close", &json!({"discard": true})).unwrap();

    agent_run(&mut s, "mail.new", &json!({"subject": "Lunch", "body": "See you"})).unwrap();
    let own = agent_run(&mut s, "compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().expect("saved");
    assert!(s.mailbox.message(own).is_some_and(|m| !m.agent_made), "the agent's own writing, saved, is no import");
}

/// A mark that is neither `true` nor `false` in a mailbox file (written by hand, by another
/// program, or damaged) doesn't stop the mailbox being read, and reads as marked: it errs toward
/// reading. `false` is the only thing that says "not the agent's".
#[test]
fn a_mark_that_is_neither_true_nor_false_reads_as_marked() {
    let mut s = session();
    agent_run(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(eml(SAM, LOOK, "", "t1").as_bytes())})).unwrap();
    let text = String::from_utf8(mailcraft_engine::io::write_mailbox(&s.mailbox).unwrap()).expect("text");
    assert_eq!(text.matches("\"agentMade\":true").count(), 1);
    for odd in ["null", "\"yes\"", "\"false\"", "1", "0", "[]", "{}", "[false]"] {
        let bytes = text.replace("\"agentMade\":true", &format!("\"agentMade\":{odd}"));
        let read = mailcraft_engine::io::read_mailbox(bytes.as_bytes()).unwrap_or_else(|e| panic!("{odd}: the mailbox is read: {e:?}"));
        assert_eq!(read.messages.len(), s.mailbox.messages.len(), "{odd}: every message");
        let marked: Vec<&str> = read.messages.values().filter(|m| m.agent_made).map(|m| m.subject.as_str()).collect();
        assert_eq!(marked, [LOOK], "{odd}: read as marked");
    }
    let bytes = text.replace("\"agentMade\":true", "\"agentMade\":false");
    let read = mailcraft_engine::io::read_mailbox(bytes.as_bytes()).expect("read");
    assert!(read.messages.values().all(|m| !m.agent_made), "false says it is not the agent's");
}

/// What is handed to a server carries no mark: it is this computer's alone
/// ([`Message::for_server`]), so no request and no answer of `sync.request` holds it.
#[test]
fn a_message_handed_to_a_server_carries_no_mark() {
    let mut s = session();
    agent_run(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(eml(SAM, LOOK, "", "f1").as_bytes())})).unwrap();
    let kept: Message = the_look_alike(&s).clone();
    assert!(kept.agent_made);
    assert!(serde_json::to_string(&kept).expect("written").contains("\"agentMade\":true"), "kept here");
    let handed = kept.for_server();
    assert!(!handed.agent_made, "not handed over");
    assert!(!serde_json::to_string(&handed).expect("written").contains("agentMade"));
}
