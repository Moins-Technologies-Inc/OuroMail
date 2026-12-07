// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 4 (security review R3-T1, its tests k11, k12 and k14): every one is read,
//! not only the first. Every address of a recipient line of a message an agent's command brought
//! in; every agent-made message behind a draft of the owner's; every message an agent forwards
//! together.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::FolderKind;
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

/// A Cyrillic letter in a Latin name.
const LOOK_NAME: &str = "\"P\u{0430}yPal Billing\" <billing@paypal.example>";
/// A look-alike letter in a host, in a message's text.
const LOOK_TEXT: &str = "Pay at paypa\u{0261}.com";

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

fn me(s: &Session) -> String {
    format!("Avery Quinn <{}>", s.mailbox.accounts[0].email)
}

/// A message file with the header lines `head` and the text `text`.
fn eml(head: &str, text: &str, tag: &str) -> String {
    format!(
        "{head}Subject: Plan\r\nMessage-ID: <{tag}@a.example>\r\nDate: Mon, 16 Jun 2025 09:00:00 +0000\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n"
    )
}

/// The message an agent's command brought into the folder of `kind`.
fn brought(s: &mut Session, kind: FolderKind, raw: &str) -> u64 {
    let folder = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, kind).expect("folder");
    let p = json!({"name": "m.eml", "data": b64(raw.as_bytes()), "folder": folder});
    as_agent(s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id")
}

fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

/// The recipient line `header` of an agent-made message holding `line`, opened by `command`.
fn opened_with_line(command: &str, header: &str, kind: FolderKind, line: &str) -> (Session, Result<Value, CmdError>) {
    let mut s = session();
    let me = me(&s);
    let head = if header == "To" {
        format!("From: {me}\r\nTo: {line}\r\n")
    } else {
        format!("From: Sam Lee <sam@a.example>\r\nTo: {me}\r\n{header}: {line}\r\n")
    };
    let m = brought(&mut s, kind, &eml(&head, "See you", "k11"));
    let r = as_agent(&mut s, command, &json!({"id": m}));
    (s, r)
}

const LINES: [(&str, &str, FolderKind); 3] =
    [("mail.editDraft", "To", FolderKind::Drafts), ("mail.replyAll", "Cc", FolderKind::Inbox), ("mail.reply", "Reply-To", FolderKind::Inbox)];

/// k11: the look-alike is the second address of the line.
#[test]
fn the_second_address_of_an_agent_made_line_is_read() {
    for (command, header, kind) in LINES {
        let (s, r) = opened_with_line(command, header, kind, &format!("ok@a.example, {LOOK_NAME}"));
        assert!(refused(&r, command), "{command} {header}: {r:?}");
        assert_eq!(open_count(&s), 0, "{command} {header}: nothing opened");
    }
}

/// The same lines with two ordinary addresses open.
#[test]
fn two_ordinary_addresses_on_an_agent_made_line_open() {
    for (command, header, kind) in LINES {
        let (s, r) = opened_with_line(command, header, kind, "ok@a.example, \"Zo\u{eb} M\u{fc}ller\" <zoe@a.example>");
        r.unwrap_or_else(|e| panic!("{command} {header}: opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{command} {header}");
    }
}

/// The owner's forward of the two agent-made messages with the texts `first` and `second`, saved
/// as a draft and closed: the session, the two messages and the draft.
fn owners_forward_of_two(first: &str, second: &str) -> (Session, [u64; 2], u64) {
    let mut s = session();
    let head = format!("From: Sam Lee <sam@a.example>\r\nTo: {}\r\n", me(&s));
    let a = brought(&mut s, FolderKind::Inbox, &eml(&head, first, "k12a"));
    let b = brought(&mut s, FolderKind::Inbox, &eml(&head, second, "k12b"));
    s.run("mail.forward", &json!({"ids": [a, b]})).expect("the owner's forward");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    (s, [a, b], d)
}

/// k12: the owner forwards two agent-made messages together, the look-alike one second; an agent
/// opening the owner's draft has both read.
#[test]
fn every_agent_made_message_behind_a_draft_is_read() {
    for (first, second) in [("Hello", LOOK_TEXT), (LOOK_TEXT, "Hello")] {
        let (mut s, [a, b], d) = owners_forward_of_two(first, second);
        let sources = s.mailbox.message(d).map(|m| m.agent_sources.clone()).unwrap_or_default();
        assert!(sources.contains(&a) && sources.contains(&b), "the draft keeps both numbers: {sources:?}");
        let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
        assert!(refused(&r, "mail.editDraft"), "{first:?} then {second:?}: {r:?}");
        assert_eq!(open_count(&s), 0, "nothing opened");
    }
}

/// The same draft made from two ordinary agent-made messages opens.
#[test]
fn a_draft_made_from_two_ordinary_agent_made_messages_opens() {
    let (mut s, _, d) = owners_forward_of_two("Hello", "See you on Friday");
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
    r.unwrap_or_else(|e| panic!("opens: {e:?}"));
    assert_eq!(open_count(&s), 1);
}

/// k14: an agent forwards two agent-made messages at once; both are read, whichever comes first.
#[test]
fn every_message_an_agent_forwards_together_is_read() {
    for command in ["mail.forward", "mail.forwardAsAttachment"] {
        for look_first in [false, true] {
            let mut s = session();
            let head = format!("From: Sam Lee <sam@a.example>\r\nTo: {}\r\n", me(&s));
            let a = brought(&mut s, FolderKind::Inbox, &eml(&head, "Hello", "k14a"));
            let b = brought(&mut s, FolderKind::Inbox, &eml(&head, LOOK_TEXT, "k14b"));
            let ids = if look_first { [b, a] } else { [a, b] };
            let r = as_agent(&mut s, command, &json!({"ids": ids}));
            assert!(refused(&r, command), "{command}, the look-alike first: {look_first}: {r:?}");
            assert_eq!(open_count(&s), 0, "{command}: nothing opened");
        }
    }
}

/// Two ordinary agent-made messages forwarded together open.
#[test]
fn two_ordinary_agent_made_messages_are_forwarded_together() {
    for command in ["mail.forward", "mail.forwardAsAttachment"] {
        let mut s = session();
        let head = format!("From: Sam Lee <sam@a.example>\r\nTo: {}\r\n", me(&s));
        let a = brought(&mut s, FolderKind::Inbox, &eml(&head, "Hello", "k14c"));
        let b = brought(&mut s, FolderKind::Inbox, &eml(&head, "See you on Friday", "k14d"));
        let r = as_agent(&mut s, command, &json!({"ids": [a, b]}));
        r.unwrap_or_else(|e| panic!("{command}: opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{command}");
    }
}
