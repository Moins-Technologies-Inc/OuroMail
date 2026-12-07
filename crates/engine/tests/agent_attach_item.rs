// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, security review N4: Attach Item attaches a message whole, as Forward as Attachment
//! does, and its Subject names the file. One an agent's command brought in is read whole first, as
//! Forward as Attachment reads it (its Subject, text, link addresses and recipient lines).
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";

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

fn eml(from: &str, subject: &str, body: &str) -> String {
    format!(
        "From: {from}\r\nTo: x@a.example\r\nSubject: {subject}\r\nMessage-ID: <k6@a.example>\r\nDate: Mon, 16 Jun 2025 09:00:00 +0000\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n"
    )
}

fn brought(s: &mut Session, raw: &str, by_agent: bool) -> u64 {
    let inbox = s.mailbox.inbox().expect("Inbox");
    let p = json!({"name": "m.eml", "data": b64(raw.as_bytes()), "folder": inbox});
    let r = if by_agent { as_agent(s, "file.import", &p) } else { s.run("file.import", &p) };
    r.expect("imported")["ids"][0].as_u64().expect("an id")
}

fn attached(s: &Session) -> usize {
    s.compose.as_ref().map_or(0, |c| c.attachments.len())
}

fn refused(r: &Result<Value, CmdError>) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains("`compose.attachItem`") && why.contains("won't write this"))
}

/// k6 of the security review: a look-alike in the Subject (the file's name), the text or the
/// From line of an agent's message stops Attach Item, and nothing is attached.
#[test]
fn attach_item_reads_an_agents_message() {
    for (label, raw) in [
        ("Subject", eml("Sam Lee <sam@a.example>", LOOK, "Hi")),
        ("text", eml("Sam Lee <sam@a.example>", "Plan", LOOK)),
        ("From", eml("\"P\u{0430}yPal Billing\" <billing@paypal.example>", "Plan", "Hi")),
    ] {
        let mut s = session();
        let m = brought(&mut s, &raw, true);
        as_agent(&mut s, "mail.new", &json!({"subject": "Notes", "body": "See attached"})).expect("opened");
        let r = as_agent(&mut s, "compose.attachItem", &json!({"id": m}));
        assert!(refused(&r), "{label}: {r:?}");
        assert_eq!(attached(&s), 0, "{label}: nothing attached");
        // As Forward as Attachment refuses the same message.
        let r = as_agent(&mut s, "mail.forwardAsAttachment", &json!({"id": m}));
        assert!(r.is_err(), "{label}: Forward as Attachment: {r:?}");
    }
}

/// An ordinary message an agent brought in is attached.
#[test]
fn attach_item_attaches_an_ordinary_agents_message() {
    let mut s = session();
    let m = brought(&mut s, &eml("Sam Lee <sam@a.example>", "Plan", "Hi"), true);
    as_agent(&mut s, "mail.new", &json!({"subject": "Notes", "body": "See attached"})).expect("opened");
    as_agent(&mut s, "compose.attachItem", &json!({"id": m})).unwrap_or_else(|e| panic!("attached: {e:?}"));
    assert_eq!(attached(&s), 1);
}

/// What the owner brought in is attached as before, and the owner attaches anything.
#[test]
fn attach_item_reads_nothing_of_the_owners() {
    let mut s = session();
    let m = brought(&mut s, &eml("Sam Lee <sam@a.example>", LOOK, LOOK), false);
    as_agent(&mut s, "mail.new", &json!({"subject": "Notes", "body": "See attached"})).expect("opened");
    as_agent(&mut s, "compose.attachItem", &json!({"id": m})).unwrap_or_else(|e| panic!("the owner's import is attached: {e:?}"));
    assert_eq!(attached(&s), 1);

    let mut s = session();
    let m = brought(&mut s, &eml("Sam Lee <sam@a.example>", LOOK, LOOK), true);
    s.run("mail.new", &json!({"subject": "Notes", "body": "See attached"})).expect("opened");
    s.run("compose.attachItem", &json!({"id": m})).unwrap_or_else(|e| panic!("the owner attaches it: {e:?}"));
    assert_eq!(attached(&s), 1);
}

/// With `agent` set and no gate (a host that runs the command itself), it is read too.
#[test]
fn attach_item_is_read_without_the_gate() {
    let mut s = session();
    let m = brought(&mut s, &eml("Sam Lee <sam@a.example>", LOOK, "Hi"), true);
    as_agent(&mut s, "mail.new", &json!({"subject": "Notes", "body": "See attached"})).expect("opened");
    s.agent = Some(Vec::new());
    let r = s.run("compose.attachItem", &json!({"id": m}));
    s.agent = None;
    assert!(refused(&r), "{r:?}");
    assert_eq!(attached(&s), 0);
}
