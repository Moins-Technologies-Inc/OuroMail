// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! G2 (OuroMail #5, owner option a): the Subject and text of a message an agent's command opens
//! (Task Status Report, Forward Contact, Email Calendar, a reply or forward, a new message) are
//! read as `compose.set` reads the same text written into an empty message, refused in its words
//! named for the agent's command, and nothing is opened. Left out: the quoted original (the HTML
//! one is kept beside the text; a plain-text one is in the text, from the opening line MailCraft
//! writes above it in a reply or forward; and a reply's or forward's Subject as made from the
//! original's) and the signature (its paragraphs are marked). A draft opened again as the mailbox
//! holds it is not a message the command writes. The owner's commands are not read.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
const LOOK_PART: &str = "paypa\u{0261}";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

fn refusal(v: Verdict) -> Option<String> {
    match v {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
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

/// What `compose.set`'s gate says of `field` = `text` in an empty message, named for `id`.
fn set_verdict(id: &str, field: &str, text: &str) -> Option<String> {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "", "body": ""})).unwrap();
    refusal(agent::check(&s, "compose.set", &json!({ field: text }), &[])).map(|why| why.replace("`compose.set`", &format!("`{id}`")))
}

/// The refusal the agent's `id` must get for the message `opened` the owner's run of it opened:
/// `compose.set`'s for its Subject, else for its text without the signature's paragraphs.
fn expected(id: &str, opened: &mailcraft_engine::Compose) -> String {
    let text: Vec<String> = opened.body.text().paragraphs().iter().filter(|p| !p.signature).map(|p| p.text()).collect();
    set_verdict(id, "subject", &opened.subject)
        .or_else(|| set_verdict(id, "body", &text.join("\n")))
        .unwrap_or_else(|| panic!("{id}: compose.set refuses what it opens (control)"))
}

/// A session whose stored task, contact and event hold `title`, written by an agent with every
/// grant (as the security review's T6 did). Returns the session and the params of the three
/// commands that open a message from them.
fn stored(title: &str, notes: &str) -> (Session, Vec<(&'static str, Value)>) {
    let mut s = session();
    let all = Class::ALL.to_vec();
    let task = as_agent(&mut s, "tasks.new", &json!({"title": title, "notes": notes}), &all).unwrap()["id"].clone();
    let contact = as_agent(&mut s, "people.new", &json!({"displayName": title, "email": "sam@example.org"}), &all).unwrap()["id"].clone();
    as_agent(&mut s, "calendar.new", &json!({"title": title}), &all).unwrap();
    let commands =
        vec![("tasks.statusReport", json!({"id": task})), ("people.forward", json!({"id": contact})), ("calendar.email", json!({"detail": "full"}))];
    (s, commands)
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

fn holds(s: &Session, part: &str) -> bool {
    s.compose.iter().chain(s.composing.iter()).any(|c| c.subject.contains(part) || c.body.plain().contains(part))
}

/// The security review's T6: text an agent stored in a task, a contact or an event reaches a new
/// message the agent's command opens. Refused in `compose.set`'s words, nothing opened, through
/// the gate and on a direct run, with no grant and with every class.
#[test]
fn agent_stored_text_in_a_message_an_agents_command_opens_is_read() {
    let mut rows = 0;
    for (id, p) in stored(LOOK, LOOK).1 {
        let mut owner = stored(LOOK, LOOK).0;
        owner.run(id, &p).unwrap_or_else(|e| panic!("{id}: the owner's run opens it: {e:?}"));
        let words = expected(id, owner.compose.as_ref().expect("opened"));
        for allow in [Vec::new(), Class::ALL.to_vec()] {
            for gate in [true, false] {
                let mut s = stored(LOOK, LOOK).0;
                let (undo, label) = (s.can_undo(), s.undo_label());
                let gated = gate && matches!(agent::check(&s, id, &p, &allow), Verdict::Run);
                if gate && !gated {
                    continue;
                }
                let r = if gated { as_agent(&mut s, id, &p, &allow) } else { direct(&mut s, id, &p, &allow) };
                match r {
                    Err(CmdError::Params(why)) => assert_eq!(why, words, "{id} (allow {}, gate {gate})", allow.len()),
                    other => panic!("{id} (allow {}, gate {gate}): refused, got {other:?}", allow.len()),
                }
                assert_eq!(open_count(&s), 0, "{id}: nothing opened");
                assert!(!holds(&s, LOOK_PART), "{id}: nothing of it held");
                assert_eq!((s.can_undo(), s.undo_label()), (undo, label), "{id}: no step left behind");
                rows += 1;
            }
        }
    }
    assert!(rows >= 8, "rows run: {rows}");
}

/// Ordinary titles open as before (Latin, accented, CJK), with no grant.
#[test]
fn ordinary_stored_text_still_opens() {
    for title in ["Quarterly report", "Caf\u{e9} menu f\u{fc}r Zo\u{eb}", "\u{6771}\u{4eac}\u{306e}\u{4f1a}\u{8b70}"] {
        let (mut s, commands) = stored(title, "Bring the slides");
        for (id, p) in commands {
            let before = open_count(&s);
            direct(&mut s, id, &p, &[]).unwrap_or_else(|e| panic!("{id} {title:?}: {e:?}"));
            assert_eq!(open_count(&s), before + 1, "{id} {title:?}: opened");
        }
    }
}

/// The owner's commands open what they open, look-alikes and all.
#[test]
fn the_owners_commands_are_not_read() {
    let (mut s, commands) = stored(LOOK, LOOK);
    for (id, p) in commands {
        s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e:?}"));
    }
    assert_eq!(open_count(&s), 3);
    assert!(holds(&s, LOOK_PART));
}

/// A message from a sender, in plain text or HTML, holding a look-alike in its Subject and text.
fn received(s: &mut Session, html: bool) -> u64 {
    let (kind, text) = if html { ("text/html", format!("<p>Hello,</p><p>{LOOK}</p>")) } else { ("text/plain", format!("Hello,\r\n{LOOK}\r\nSam")) };
    let raw = format!(
        "From: Sam Lee <sam@a.example>\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: {LOOK}\r\nMessage-ID: <q{html}@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: {kind}; charset=utf-8\r\n\r\n{text}\r\n"
    );
    let mut m = mailcraft_mime_model::parse(raw.as_bytes());
    m.folder = s.mailbox.inbox().unwrap();
    m.account = s.mailbox.accounts[0].id;
    s.mailbox.add_message(m).unwrap()
}

/// The quoted original is the sender's: a reply or forward the agent opens, quoting a look-alike
/// in plain text or in HTML, with a Subject made from the original's, opens; the look-alike is
/// only in the quote and the Subject.
#[test]
fn the_quoted_original_is_not_read() {
    let mut rows = 0;
    for html in [false, true] {
        for id in ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment", "mail.replyAndDelete"] {
            let mut s = session();
            let m = received(&mut s, html);
            as_agent(&mut s, id, &json!({"id": m}), &[]).unwrap_or_else(|e| panic!("{id} (html {html}): opens: {e:?}"));
            let c = s.compose.as_ref().expect("opened");
            assert!(c.subject.contains(LOOK_PART), "{id}: the Subject is made from the original's");
            if !html && id != "mail.forwardAsAttachment" {
                assert!(c.body.plain().contains(LOOK_PART) && c.quote.is_none(), "{id}: the plain original is quoted in the text");
            }
            rows += 1;
        }
    }
    assert_eq!(rows, 10);
}

/// The plain-text opening line counts as a quote only in a reply or forward MailCraft opened:
/// in any other message it is the agent's text like any other.
#[test]
fn an_opening_line_in_other_text_is_no_quote() {
    let notes = format!("See below.\n\n-----Original Message-----\n{LOOK}");
    let (mut s, commands) = stored("Quarterly report", &notes);
    let (id, p) = commands.into_iter().next().expect("tasks.statusReport");
    let r = direct(&mut s, id, &p, &[]);
    assert!(matches!(r, Err(CmdError::Params(_))), "{id}: {r:?}");
    assert_eq!(open_count(&s), 0);
}

/// The owner's signature is the owner's: one holding a look-alike, put in a new message, reply or
/// Task Status Report the agent opens, is not read.
#[test]
fn the_signature_is_not_read() {
    let mut s = session();
    s.run("signature.set", &json!({"name": "Work", "text": format!("Avery Quinn\n{LOOK}"), "default": true})).unwrap();
    let m = received(&mut s, false);
    let task = s.run("tasks.new", &json!({"title": "Quarterly report"})).unwrap()["id"].clone();
    for (id, p) in [
        ("mail.new", json!({"subject": "Lunch", "body": "See you at noon"})),
        ("mail.reply", json!({"id": m})),
        ("tasks.statusReport", json!({"id": task})),
    ] {
        let before = open_count(&s);
        as_agent(&mut s, id, &p, &[]).unwrap_or_else(|e| panic!("{id}: opens with the owner's signature: {e:?}"));
        assert_eq!(open_count(&s), before + 1);
        let c = s.compose.as_ref().expect("opened");
        assert!(c.signature.as_ref().is_some_and(|x| x.name == "Work"), "{id}: the signature went in");
    }
}

/// A message the owner sent, in HTML with a look-alike link address, that an agent's Resend opens
/// as a new message: its link address is read, and it doesn't open; ordinary ones do. The
/// owner's Resend opens it.
#[test]
fn a_resent_messages_text_and_links_are_read() {
    let sent = |s: &mut Session, html: &str| {
        let account = s.mailbox.accounts[0].id;
        let from = s.mailbox.accounts[0].email.clone();
        let raw = format!(
            "From: Avery Quinn <{from}>\r\nTo: Sam Lee <sam@a.example>\r\nSubject: Payment\r\nMessage-ID: <sent@lumen.example>\r\n\
             Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"
        );
        let mut m = mailcraft_mime_model::parse(raw.as_bytes());
        m.folder = s.mailbox.folder_of_kind(account, mailcraft_engine::model::FolderKind::Sent).expect("Sent");
        m.account = account;
        s.mailbox.add_message(m).unwrap()
    };
    let look = "<p>Pay here: <a href=\"https://paypa\u{0261}.com/login\">our site</a></p>";
    let mut s = session();
    let m = sent(&mut s, look);
    let r = as_agent(&mut s, "mail.resend", &json!({"id": m}), &[]);
    assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("`mail.resend`")), "{r:?}");
    assert_eq!(open_count(&s), 0);
    s.run("mail.resend", &json!({"id": m})).expect("the owner's Resend opens it");
    let mut s = session();
    let m = sent(&mut s, "<p>See <a href=\"https://example.org/plan\">the plan</a>.</p>");
    as_agent(&mut s, "mail.resend", &json!({"id": m}), &[]).expect("an ordinary message is resent");
    assert_eq!(open_count(&s), 1);
}

/// A draft the mailbox holds, opened again as it is, is that draft's text: not read.
#[test]
fn a_draft_opened_again_is_not_read() {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": LOOK, "body": LOOK})).unwrap();
    let d = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].clone();
    s.run("compose.close", &json!({"discard": true})).unwrap();
    assert_eq!(open_count(&s), 0);
    as_agent(&mut s, "mail.editDraft", &json!({"id": d}), &[]).unwrap_or_else(|e| panic!("opens the draft: {e:?}"));
    assert!(holds(&s, LOOK_PART));
}

/// The owner is really writing (a change of their own), so an agent's new message opens behind
/// theirs (`Session::open_compose`): it is read all the same (security review S4, probe E1):
/// refused, nothing put aside, the owner's message as it was.
#[test]
fn a_message_opened_behind_the_owners_is_read() {
    let all = Class::ALL.to_vec();
    for allow in [Vec::new(), all.clone()] {
        let mut s = session();
        let task = as_agent(&mut s, "tasks.new", &json!({"title": LOOK, "notes": LOOK}), &all).unwrap()["id"].clone();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.set", &json!({"subject": "Mine", "body": "Owner text"})).unwrap();
        assert!(s.compose.as_ref().is_some_and(|c| c.owner_changed), "the owner is writing");
        let mine = s.compose.clone();
        let r = as_agent(&mut s, "tasks.statusReport", &json!({"id": task}), &allow);
        assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("`tasks.statusReport`")), "allow {}: {r:?}", allow.len());
        assert!(s.composing.is_empty(), "nothing put aside");
        assert_eq!(s.compose, mine, "the owner's message as it was");
        assert!(!holds(&s, LOOK_PART));
    }
}
