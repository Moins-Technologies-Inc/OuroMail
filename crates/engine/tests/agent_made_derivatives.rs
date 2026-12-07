// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 3, owner decision 2: the mark is only on what an agent's command brought
//! in. A message written from such a message (a reply, a forward, a message sent again, by the
//! owner or by an agent) is not marked, so what the owner typed in it keeps the exclusions of any
//! draft of the owner's. It remembers the agent's message it was made from, and whenever it opens
//! for an agent's command that message is read whole again: the quoted original stays read, in
//! the owner's draft and in an agent's alike.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
/// A line the owner may type and an agent may not: a Latin name beside Hebrew words.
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

fn eml(from: &str, subject: &str, body: &str) -> String {
    format!(
        "From: {from}\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: {subject}\r\nMessage-ID: <d2@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n"
    )
}

/// A message from Sam with `subject`, brought in by an agent.
fn agents_message(s: &mut Session, subject: &str) -> u64 {
    let p = json!({"name": "in.eml", "data": b64(eml(SAM, subject, "Hello,\r\nSee you\r\nSam").as_bytes())});
    as_agent(s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id")
}

/// The owner's `command` on message `m`, a line typed in it, saved to Drafts and closed.
fn owners_draft(s: &mut Session, command: &str, m: u64) -> u64 {
    s.run(command, &json!({"id": m})).unwrap_or_else(|e| panic!("the owner's {command}: {e:?}"));
    s.run("compose.type", &json!({"text": OWNERS_LINE})).expect("typed");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    d
}

fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

fn marked(s: &Session, id: u64) -> bool {
    s.mailbox.message(id).is_some_and(|m| m.agent_made)
}

const OWNERS: [&str; 3] = ["mail.reply", "mail.replyAll", "mail.forward"];

/// The owner's reply to (or forward of) a message an agent brought in is the owner's: not marked,
/// and it opens for an agent with the line the owner typed, as any draft of the owner's does.
#[test]
fn the_owners_reply_to_an_agents_message_is_not_marked() {
    for command in OWNERS {
        let mut s = session();
        let m = agents_message(&mut s, "Plan");
        let d = owners_draft(&mut s, command, m);
        assert!(marked(&s, m), "{command}: the message brought in stays the agent's");
        assert!(!marked(&s, d), "{command}: the owner's draft is not marked");
        as_agent(&mut s, "mail.editDraft", &json!({"id": d})).unwrap_or_else(|e| panic!("{command}: the owner's draft opens for an agent: {e:?}"));
        assert!(s.compose.as_ref().is_some_and(|c| c.body.plain().contains(OWNERS_LINE.trim())), "{command}: with the owner's line");
    }
}

/// The original quoted in it is still the agent's: a look-alike in the message brought in stops
/// an agent's Open Draft, forward and reply of the owner's draft.
#[test]
fn the_quoted_original_is_still_read_in_the_owners_draft() {
    for command in OWNERS {
        for id in ["mail.editDraft", "mail.forward", "mail.forwardAsAttachment"] {
            let mut s = session();
            let m = agents_message(&mut s, LOOK);
            let d = owners_draft(&mut s, command, m);
            assert!(!marked(&s, d), "{command}: not marked");
            let r = as_agent(&mut s, id, &json!({"id": d}));
            assert!(refused(&r, id), "{command} then {id}: {r:?}");
            assert_eq!(open_count(&s), 0, "{command} then {id}: nothing opened");
        }
    }
}

/// So is one the owner opened again and saved again: what it was made from is kept from draft to
/// draft.
#[test]
fn a_draft_saved_again_still_knows_what_it_was_made_from() {
    let mut s = session();
    let m = agents_message(&mut s, LOOK);
    let d = owners_draft(&mut s, "mail.reply", m);
    s.run("mail.editDraft", &json!({"id": d})).expect("the owner opens it again");
    s.run("compose.type", &json!({"text": "More. "})).expect("typed");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    assert!(!marked(&s, d));
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
    assert!(refused(&r, "mail.editDraft"), "{r:?}");
}

/// A message the owner sends again from an agent's (Resend), saved as a draft, is the owner's
/// too, and the agent's message it repeats is still read.
#[test]
fn the_owners_resend_of_an_agents_message_is_not_marked_and_still_read() {
    for (subject, opens) in [("Plan", true), (LOOK, false)] {
        let mut s = session();
        let me = format!("Avery Quinn <{}>", s.mailbox.accounts[0].email);
        let p = json!({"name": "s.eml", "data": b64(eml(&me, subject, "Hello").as_bytes())});
        let m = as_agent(&mut s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
        let d = owners_draft(&mut s, "mail.resend", m);
        assert!(!marked(&s, d), "{subject:?}: the owner's message is not marked");
        let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
        assert_eq!(r.is_ok(), opens, "{subject:?}: {r:?}");
    }
}

/// When the agent's message is no longer there to read, the draft made from it is read whole
/// instead, the owner's line included: nothing made from an agent's message opens unread.
#[test]
fn a_draft_whose_original_is_gone_is_read_whole() {
    let mut s = session();
    let m = agents_message(&mut s, LOOK);
    let d = owners_draft(&mut s, "mail.reply", m);
    s.mailbox.remove_message(m).expect("gone for good");
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
    assert!(refused(&r, "mail.editDraft"), "the look-alike is in the draft's Subject and quote: {r:?}");

    let mut s = session();
    let m = agents_message(&mut s, "Plan");
    let d = owners_draft(&mut s, "mail.reply", m);
    s.mailbox.remove_message(m).expect("gone for good");
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
    assert!(refused(&r, "mail.editDraft"), "read whole, the owner's line is read too: {r:?}");
}

/// The agent's message deleted for good while the owner's reply to it is still being written:
/// the reply knew what it was made from when it opened, so the draft saved afterwards is read
/// whole in the place of the message that is gone.
#[test]
fn a_message_deleted_while_its_reply_is_written_is_still_known() {
    let mut s = session();
    let m = agents_message(&mut s, LOOK);
    s.run("mail.reply", &json!({"id": m})).expect("the owner's reply");
    s.mailbox.remove_message(m).expect("gone for good");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    assert!(!marked(&s, d));
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
    assert!(refused(&r, "mail.editDraft"), "{r:?}");
}

/// The other direction: what an agent itself writes from a message an agent brought in doesn't
/// get out of the read by being saved. The agent's message is read whole each time its draft
/// opens for an agent, here after the message changed under it.
#[test]
fn an_agents_own_reply_keeps_reading_the_agents_message() {
    for command in OWNERS {
        let mut s = session();
        let m = agents_message(&mut s, "Plan");
        as_agent(&mut s, command, &json!({"id": m})).unwrap_or_else(|e| panic!("{command}: an ordinary message opens: {e:?}"));
        let d = as_agent(&mut s, "compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
        as_agent(&mut s, "compose.close", &json!({"discard": true})).expect("closed");
        as_agent(&mut s, "mail.editDraft", &json!({"id": d})).unwrap_or_else(|e| panic!("{command}: its own draft opens: {e:?}"));
        as_agent(&mut s, "compose.close", &json!({"discard": true})).expect("closed");
        // (No command changes a message brought in; the test does, to show the read is of the
        // agent's message itself each time, not of what the draft kept of it.)
        s.mailbox.message_mut(m).expect("there").subject = LOOK.to_string();
        let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
        assert!(refused(&r, "mail.editDraft"), "{command}: {r:?}");
        assert_eq!(open_count(&s), 0, "{command}: nothing opened");
    }
}

/// An agent's own draft made from a look-alike message can't come to be: the reply is refused
/// before anything opens, so there is nothing to save.
#[test]
fn an_agent_cannot_make_a_draft_from_a_look_alike_message() {
    for command in OWNERS {
        let mut s = session();
        let m = agents_message(&mut s, LOOK);
        let drafts_before = s.mailbox.messages.values().filter(|x| x.draft).count();
        let r = as_agent(&mut s, command, &json!({"id": m}));
        assert!(refused(&r, command), "{command}: {r:?}");
        assert_eq!(s.mailbox.messages.values().filter(|x| x.draft).count(), drafts_before, "{command}: no draft was made");
    }
}

/// A draft an agent brought in, opened and saved again by the owner, is still that draft: it
/// stays marked (it is what the agent brought in, not a reply to it).
#[test]
fn a_draft_an_agent_brought_in_stays_marked_when_saved_again() {
    let mut s = session();
    let drafts = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, mailcraft_engine::model::FolderKind::Drafts).expect("Drafts");
    let p = json!({"name": "d.eml", "data": b64(eml(SAM, "Plan", "Hello").as_bytes()), "folder": drafts});
    let d = as_agent(&mut s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
    s.run("mail.editDraft", &json!({"id": d})).expect("opened");
    s.run("compose.type", &json!({"text": "More "})).expect("typed");
    let saved = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    assert!(marked(&s, saved), "saved over the agent's draft");
}
