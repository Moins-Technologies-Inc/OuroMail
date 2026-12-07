// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 4: a message an agent's command opened that was made from one which can't be
//! read in (it is in neither the mailbox nor the mailbox from before the command) is refused, not
//! opened with that message unread: it errs toward reading, as a source that is gone does.

use serde_json::json;

use super::agent_made::agent_made_refusal;
use crate::Session;

fn session() -> Session {
    let mut s = Session::at(crate::sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// A reply to a message of the sample mailbox's Inbox, open.
fn with_a_reply_open() -> Session {
    let mut s = session();
    let inbox = s.mailbox.inbox().expect("an Inbox");
    let id = s.mailbox.messages.values().find(|m| m.folder == inbox).map(|m| m.id).expect("a message");
    s.run("mail.reply", &json!({"id": id})).expect("a reply");
    s
}

#[test]
fn a_message_made_from_one_that_cannot_be_read_in_is_refused() {
    let s = with_a_reply_open();
    let c = s.compose.clone().expect("opened");
    assert!(c.source.is_some(), "it answers a message");
    let why = agent_made_refusal("mail.reply", &|_| None, &c).expect("refused");
    assert!(why.contains("`mail.reply`") && why.contains("won't write this"), "{why}");
}

#[test]
fn a_message_made_from_one_that_is_read_in_is_judged_by_it() {
    let s = with_a_reply_open();
    let c = s.compose.clone().expect("opened");
    // The owner's own mail, read in: nothing of an agent's is behind it.
    assert_eq!(agent_made_refusal("mail.reply", &|m| s.loaded_message(m).ok(), &c), None);
}

#[test]
fn a_new_message_made_from_no_other_asks_for_none() {
    let mut s = session();
    s.run("mail.new", &json!({})).expect("a new message");
    let c = s.compose.clone().expect("opened");
    assert_eq!(agent_made_refusal("mail.new", &|_| None, &c), None);
}
