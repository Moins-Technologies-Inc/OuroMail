// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 3, owner decision 2: what a message written from an agent's message keeps
//! of it ([`Message::agent_sources`]: the numbers of the messages an agent's command brought in
//! that it was made from, directly or through another message made from them). Kept in the
//! mailbox file, written only when there is one, never handed to a server, and read leniently: a
//! value that can't be read makes the message read whole, never unread.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::Message;
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

const OWNERS_LINE: &str = "Acme \u{5e9}\u{5dc}\u{5d5}\u{5dd} ";
const SAM: &str = "Sam Lee <sam@a.example>";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    match agent::check(s, id, p, &[]) {
        Verdict::Run => {}
        other => panic!("{id}: the gate lets it run ({other:?})"),
    }
    s.agent = Some(Vec::new());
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

fn agents_message(s: &mut Session, tag: &str) -> u64 {
    let raw = format!(
        "From: {SAM}\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Plan {tag}\r\nMessage-ID: <{tag}@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello,\r\nSam\r\n"
    );
    as_agent(s, "file.import", &json!({"name": "in.eml", "data": b64(raw.as_bytes())})).expect("imported")["ids"][0].as_u64().expect("an id")
}

fn owners_draft(s: &mut Session, command: &str, m: u64) -> u64 {
    s.run(command, &json!({"id": m})).unwrap_or_else(|e| panic!("the owner's {command}: {e:?}"));
    s.run("compose.type", &json!({"text": OWNERS_LINE})).expect("typed");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    d
}

fn sources(s: &Session, id: u64) -> Vec<u64> {
    s.mailbox.message(id).map(|m| m.agent_sources.clone()).expect("the message")
}

/// A reply, a Reply All or a forward the owner writes from an agent's message keeps its number;
/// the agent's message itself keeps none, and neither does anything else.
#[test]
fn a_message_made_from_an_agents_message_keeps_its_number() {
    for command in ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment"] {
        let mut s = session();
        let m = agents_message(&mut s, "a");
        let d = owners_draft(&mut s, command, m);
        assert_eq!(sources(&s, d), vec![m], "{command}");
        assert!(sources(&s, m).is_empty(), "{command}: the agent's message itself has none");
        assert!(s.mailbox.messages.values().filter(|x| x.id != d).all(|x| x.agent_sources.is_empty()), "{command}: nothing else");
    }
}

/// An agent's own reply keeps it the same way: it is neither marked nor let off the read.
#[test]
fn an_agents_own_reply_keeps_the_number_too() {
    let mut s = session();
    let m = agents_message(&mut s, "b");
    as_agent(&mut s, "mail.reply", &json!({"id": m})).expect("opened");
    let d = as_agent(&mut s, "compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    assert_eq!(sources(&s, d), vec![m]);
    assert!(s.mailbox.message(d).is_some_and(|x| !x.agent_made), "what the agent wrote itself is no import");
}

/// From draft to draft and through a message made from one: every agent's message behind it.
#[test]
fn the_numbers_are_kept_through_messages_made_from_messages() {
    let mut s = session();
    let (one, two) = (agents_message(&mut s, "c1"), agents_message(&mut s, "c2"));
    let d = owners_draft(&mut s, "mail.reply", one);
    // Opened and saved again.
    s.run("mail.editDraft", &json!({"id": d})).expect("opened again");
    s.run("compose.type", &json!({"text": "More. "})).expect("typed");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    assert_eq!(sources(&s, d), vec![one], "saved again");
    // Forwarded as attachments beside another of the agent's messages.
    s.run("mail.forwardAsAttachment", &json!({"ids": [d, two]})).expect("forwarded");
    let both = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    assert_eq!(sources(&s, both), vec![one, two], "a forward of both");
    // A mailbox with nothing of an agent's writes nothing of this.
    let plain = mailcraft_engine::io::write_mailbox(&session().mailbox).expect("written");
    assert!(!String::from_utf8_lossy(&plain).contains("agentSources"));
}

/// A message being written that lost what it knew when it opened (a host that kept it in a stored
/// form and put it back) still keeps the numbers: they are worked out again when it is saved.
#[test]
fn the_numbers_are_worked_out_again_when_it_is_saved() {
    let mut s = session();
    let m = agents_message(&mut s, "f");
    s.run("mail.reply", &json!({"id": m})).expect("the owner's reply");
    assert_eq!(s.compose.as_ref().map(|c| c.agent_sources.clone()), Some(vec![m]), "known from when it opened");
    s.compose.as_mut().expect("open").agent_sources.clear();
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    assert_eq!(sources(&s, d), vec![m]);
}

/// Kept by a save and a reopen; never handed to a server.
#[test]
fn the_numbers_are_kept_in_the_mailbox_file_and_from_servers() {
    let mut s = session();
    let m = agents_message(&mut s, "d");
    let d = owners_draft(&mut s, "mail.reply", m);
    let bytes = mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written");
    assert!(String::from_utf8_lossy(&bytes).contains(&format!("\"agentSources\":[{m}]")));
    let read = mailcraft_engine::io::read_mailbox(&bytes).expect("read");
    assert_eq!(read.message(d).map(|x| x.agent_sources.clone()), Some(vec![m]));

    let kept: Message = s.mailbox.message(d).cloned().expect("the draft");
    let sent = kept.for_server();
    assert!(sent.agent_sources.is_empty(), "this computer's alone");
    assert!(!serde_json::to_string(&sent).expect("written").contains("agentSources"));
}

/// A value that isn't a list of numbers doesn't stop the mailbox being read, and the message
/// reads whole (the owner's line too): it errs toward reading.
#[test]
fn numbers_that_cannot_be_read_make_the_message_read_whole() {
    let mut s = session();
    let m = agents_message(&mut s, "e");
    let d = owners_draft(&mut s, "mail.reply", m);
    let text = String::from_utf8(mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")).expect("text");
    let written = format!("\"agentSources\":[{m}]");
    assert_eq!(text.matches(&written).count(), 1);
    // (The last: the number of a message no agent brought in, here the draft's own.)
    let own = format!("[{d}]");
    for odd in ["null", "\"x\"", "7", "{}", "[\"x\"]", "[null]", "[-1]", "[1.5]", own.as_str()] {
        let bytes = text.replace(&written, &format!("\"agentSources\":{odd}"));
        let mailbox = mailcraft_engine::io::read_mailbox(bytes.as_bytes()).unwrap_or_else(|e| panic!("{odd}: the mailbox is read: {e:?}"));
        let mut again = Session::at(mailbox, 1_750_000_000, 0);
        again.prefs.proof.check_spelling = false;
        let r = as_agent(&mut again, "mail.editDraft", &json!({"id": d}));
        assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("won't write this")), "{odd}: read whole: {r:?}");
    }
    // As written, the owner's line stays out of the read.
    let mailbox = mailcraft_engine::io::read_mailbox(text.as_bytes()).expect("read");
    let mut again = Session::at(mailbox, 1_750_000_000, 0);
    again.prefs.proof.check_spelling = false;
    as_agent(&mut again, "mail.editDraft", &json!({"id": d})).unwrap_or_else(|e| panic!("as written, it opens: {e:?}"));
}
