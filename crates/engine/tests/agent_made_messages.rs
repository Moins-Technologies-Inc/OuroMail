// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, owner decision 1: every message an agent's command brings in (`file.import`, its
//! `opened` form too, `file.importFolderTree`, `file.importPst`, `file.open`) is the agent's, and
//! wherever it opens for an agent (Open Draft, Resend, a reply or forward of it) it is read whole:
//! its Subject, text and link addresses, with no draft, quoted-original or `RE:`/`FW:` exclusion
//! (security review S1, S2, S3; correctness review B1). What the owner brings in or writes keeps
//! those exclusions.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::FolderKind;
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use mailcraft_pst::test_writer::{self as w, FileSpec, FolderSpec, Layout, MessageSpec};
use mailcraft_pst::{Encryption, Format};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
const LOOK_PART: &str = "paypa\u{0261}";
const LOOK_URL: &str = "https://paypa\u{0261}.com/login";
const SAM: &str = "Sam Lee <sam@a.example>";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// Gate (with `allow`), then the run with `agent` set.
fn as_agent(s: &mut Session, id: &str, p: &Value, allow: &[Class]) -> Result<Value, CmdError> {
    match agent::check(s, id, p, allow) {
        Verdict::Run => {}
        other => panic!("{id}: the gate lets it run ({other:?})"),
    }
    direct(s, id, p, allow)
}

/// The run with `agent` set, without the gate.
fn direct(s: &mut Session, id: &str, p: &Value, allow: &[Class]) -> Result<Value, CmdError> {
    s.agent = Some(allow.to_vec());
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

fn eml(from: &str, subject: &str, kind: &str, body: &str, tag: &str) -> String {
    format!(
        "From: {from}\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: {subject}\r\nMessage-ID: <{tag}@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: {kind}; charset=utf-8\r\n\r\n{body}\r\n"
    )
}

fn own(s: &Session) -> String {
    format!("Avery Quinn <{}>", s.mailbox.accounts[0].email)
}

fn drafts(s: &Session) -> u64 {
    s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, FolderKind::Drafts).expect("Drafts")
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

fn holds(s: &Session, part: &str) -> bool {
    s.compose.iter().chain(s.composing.iter()).any(|c| c.subject.contains(part) || c.body.plain().contains(part))
}

/// Refused as `compose.set` refuses, named for `id`.
fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

fn first_id(r: &Value) -> u64 {
    r["ids"][0].as_u64().expect("an id")
}

/// A message holding a look-alike in its Subject, its text or a link address only.
fn shapes() -> Vec<(&'static str, &'static str, &'static str, String)> {
    vec![
        ("look-alike Subject", LOOK, "text/plain", "Hello,\r\nSee you\r\nSam".to_string()),
        ("look-alike text", "Plan", "text/plain", format!("Hello,\r\n{LOOK}\r\nSam")),
        ("look-alike link", "Plan", "text/html", format!("<p>Pay here: <a href=\"{LOOK_URL}\">our site</a></p>")),
    ]
}

/// S1 and B1: an agent with no grant imports a draft it wrote and opens it again: read whole,
/// refused in `compose.set`'s words for `mail.editDraft`, nothing opened.
#[test]
fn an_agent_imported_draft_opened_again_is_read() {
    let mut rows = 0;
    for (label, subject, kind, body) in shapes() {
        for allow in [Vec::new(), Class::ALL.to_vec()] {
            let mut s = session();
            let folder = drafts(&s);
            let p = json!({"name": "d.eml", "data": b64(eml(SAM, subject, kind, &body, "d1").as_bytes()), "folder": folder});
            let id = first_id(&as_agent(&mut s, "file.import", &p, &allow).expect("imported"));
            assert!(s.mailbox.message(id).is_some_and(|m| m.draft), "{label}: a draft");
            let r = as_agent(&mut s, "mail.editDraft", &json!({"id": id}), &allow);
            assert!(refused(&r, "mail.editDraft"), "{label} (allow {}): {r:?}", allow.len());
            assert_eq!(open_count(&s), 0, "{label}: nothing opened");
            rows += 1;
        }
    }
    assert_eq!(rows, 6);
}

/// The owner's own drafts stay the owner's: one written here and one the owner imported open for
/// an agent as they are, look-alikes and all.
#[test]
fn the_owners_own_drafts_still_open_for_an_agent() {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": LOOK, "body": LOOK})).unwrap();
    let d = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].clone();
    s.run("compose.close", &json!({"discard": true})).unwrap();
    as_agent(&mut s, "mail.editDraft", &json!({"id": d}), &[]).unwrap_or_else(|e| panic!("the owner's draft opens: {e:?}"));
    assert!(holds(&s, LOOK_PART));

    let mut s = session();
    let folder = drafts(&s);
    let p = json!({"name": "d.eml", "data": b64(eml(SAM, LOOK, "text/plain", LOOK, "d2").as_bytes()), "folder": folder});
    let id = first_id(&s.run("file.import", &p).expect("the owner imports it"));
    as_agent(&mut s, "mail.editDraft", &json!({"id": id}), &[]).unwrap_or_else(|e| panic!("a draft the owner imported opens: {e:?}"));
    assert!(holds(&s, LOOK_PART));
}

/// S2: the mark of a quoted original (`<div id="mailcraft-quote">`) in a message an agent
/// imported hides nothing from Resend; the owner's own message keeps its quote out of the read.
#[test]
fn a_quote_mark_in_an_agent_imported_message_hides_nothing() {
    let quoted = format!("<p>Hi Sam,</p><div id=\"mailcraft-quote\"><p>{LOOK}</p><p><a href=\"{LOOK_URL}\">pay here</a></p></div>");
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        let mut s = session();
        let me = own(&s);
        let p = json!({"name": "sent.eml", "data": b64(eml(&me, "Payment", "text/html", &quoted, "rs1").as_bytes())});
        let id = first_id(&as_agent(&mut s, "file.import", &p, &allow).expect("imported"));
        let r = as_agent(&mut s, "mail.resend", &json!({"id": id}), &allow);
        assert!(refused(&r, "mail.resend"), "allow {}: {r:?}", allow.len());
        assert_eq!(open_count(&s), 0);
    }
    let mut s = session();
    let me = own(&s);
    let p = json!({"name": "sent.eml", "data": b64(eml(&me, "Payment", "text/html", &quoted, "rs2").as_bytes())});
    let id = first_id(&s.run("file.import", &p).expect("the owner imports it"));
    as_agent(&mut s, "mail.resend", &json!({"id": id}), &[]).unwrap_or_else(|e| panic!("the owner's own message is resent: {e:?}"));
    assert!(s.compose.as_ref().and_then(|c| c.quote.as_ref()).is_some_and(|q| q.text.contains(LOOK_PART)), "its quote is kept");
}

const ANSWERS: [&str; 5] = ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment", "mail.replyAndDelete"];

/// S3: a reply or forward of a message an agent imported reads that message whole: its Subject
/// (no `RE:`/`FW:` exclusion), its text (no quoted-original exclusion) and its link addresses.
#[test]
fn a_reply_or_forward_of_an_agent_imported_message_reads_it_whole() {
    let mut rows = 0;
    for (label, subject, kind, body) in shapes() {
        for id in ANSWERS {
            let mut s = session();
            let p = json!({"name": "in.eml", "data": b64(eml(SAM, subject, kind, &body, "r1").as_bytes())});
            let m = first_id(&as_agent(&mut s, "file.import", &p, &[]).expect("imported"));
            let r = as_agent(&mut s, id, &json!({"id": m}), &[]);
            assert!(refused(&r, id), "{label} {id}: {r:?}");
            assert_eq!(open_count(&s), 0, "{label} {id}: nothing opened");
            rows += 1;
        }
    }
    assert_eq!(rows, 15);
}

/// A message the owner imported is the sender's as any other: an agent's reply or forward keeps
/// the `RE:`/`FW:` Subject and the quoted original out of the read.
#[test]
fn a_reply_to_a_message_the_owner_imported_keeps_the_exclusions() {
    for id in ANSWERS {
        let mut s = session();
        let p = json!({"name": "in.eml", "data": b64(eml(SAM, LOOK, "text/plain", &format!("Hello,\r\n{LOOK}"), "o1").as_bytes())});
        let m = first_id(&s.run("file.import", &p).expect("the owner imports it"));
        as_agent(&mut s, id, &json!({"id": m}), &[]).unwrap_or_else(|e| panic!("{id}: opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{id}");
    }
}

/// A .pst file holding one message in its Inbox.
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

/// A mailbox file holding the look-alike message, which its owner imported.
fn mailbox_file(raw: &str) -> Vec<u8> {
    let mut s = session();
    s.run("file.import", &json!({"name": "in.eml", "data": b64(raw.as_bytes())})).unwrap();
    mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")
}

/// Every route a message comes in by, with its params (data handed over, never a path).
fn routes() -> Vec<(&'static str, &'static str, Value)> {
    let raw = eml(SAM, LOOK, "text/plain", "Hello,\r\nSee you\r\nSam", "b1");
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

/// Each route, run for an agent, brings in a message an agent's Forward reads whole; run by the
/// owner, the Forward keeps the owner's exclusions and opens.
#[test]
fn every_route_that_brings_mail_in_marks_it_for_the_agent_only() {
    let mut rows = 0;
    for (label, id, p) in routes() {
        for by_agent in [true, false] {
            let mut s = session();
            let r = if by_agent { direct(&mut s, id, &p, &Class::ALL) } else { s.run(id, &p) };
            r.unwrap_or_else(|e| panic!("{label}: {id} (agent {by_agent}): {e:?}"));
            let m = s.mailbox.messages.values().find(|m| m.subject == LOOK).map(|m| m.id).unwrap_or_else(|| panic!("{label}: brought in"));
            let r = as_agent(&mut s, "mail.forward", &json!({"id": m}), &[]);
            if by_agent {
                assert!(refused(&r, "mail.forward"), "{label}: {r:?}");
                assert_eq!(open_count(&s), 0, "{label}");
            } else {
                r.unwrap_or_else(|e| panic!("{label}: the owner's import, forwarded: {e:?}"));
                assert_eq!(open_count(&s), 1, "{label}");
            }
            rows += 1;
        }
    }
    assert_eq!(rows, 12);
}
