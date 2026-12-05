// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! [`resulting_line_refusal`] on its own: every message being written is read, the current one
//! and those put aside, its Subject and its body each, and a message the command opened is not.

use serde_json::json;

use super::resulting_lines::resulting_line_refusal;
use crate::{Compose, Session, sample};

const PRIOR: &str = "Invoice from paypal.com";
const ATTACK: &str = "Invoice from paypa\u{0261}.com";

/// A message being written, numbered `id`, with this Subject and body.
fn written(id: u64, subject: &str, body: &str) -> Compose {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": subject, "body": body})).unwrap();
    let mut c = s.compose.take().unwrap();
    c.id = id;
    c
}

fn with(c: &Compose, subject: &str, body: &str) -> Compose {
    let other = written(c.id, subject, body);
    let mut c = c.clone();
    (c.subject, c.body) = (other.subject, other.body);
    c
}

/// What `compose.set` says of the same change, named for `compose.type`.
fn set_words(field: &str, prior: &str, next: &str) -> String {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({ field: prior })).unwrap();
    match crate::agent::check(&s, "compose.set", &json!({ field: next }), &[]) {
        crate::agent::Verdict::Refuse(why) => why.replace("`compose.set`", "`compose.type`"),
        other => panic!("compose.set refuses it (control), got {other:?}"),
    }
}

#[test]
fn the_current_messages_subject_and_body_are_each_read() {
    let was = written(1, PRIOR, PRIOR);
    let subject = with(&was, ATTACK, PRIOR);
    let body = with(&was, PRIOR, ATTACK);
    assert_eq!(resulting_line_refusal("compose.type", (Some(&was), &[]), (Some(&subject), &[])), Some(set_words("subject", PRIOR, ATTACK)));
    assert_eq!(resulting_line_refusal("compose.type", (Some(&was), &[]), (Some(&body), &[])), Some(set_words("body", PRIOR, ATTACK)));
    assert_eq!(resulting_line_refusal("compose.type", (Some(&was), &[]), (Some(&was), &[])), None, "nothing changed");
}

#[test]
fn a_message_put_aside_is_read_too() {
    let current = written(1, "Lunch", "Lunch on friday");
    let aside = written(2, PRIOR, PRIOR);
    for changed in [with(&aside, ATTACK, PRIOR), with(&aside, PRIOR, ATTACK)] {
        let got =
            resulting_line_refusal("compose.type", (Some(&current), std::slice::from_ref(&aside)), (Some(&current), std::slice::from_ref(&changed)));
        assert!(got.is_some(), "the message put aside is read");
    }
    // Made current by the command, and changed: read against what it held while put aside.
    let changed = with(&aside, PRIOR, ATTACK);
    let got =
        resulting_line_refusal("compose.type", (Some(&current), std::slice::from_ref(&aside)), (Some(&changed), std::slice::from_ref(&current)));
    assert_eq!(got, Some(set_words("body", PRIOR, ATTACK)));
}

#[test]
fn ordinary_changes_and_new_messages_are_let_through() {
    let was = written(1, "Lunch tomorow", "Lunch tomorow at noon");
    let fixed = with(&was, "Lunch tomorrow", "Lunch tomorrow at noon");
    assert_eq!(resulting_line_refusal("compose.type", (Some(&was), &[]), (Some(&fixed), &[])), None);
    // A message the command opened has no text of its own to compare with.
    let new = written(2, ATTACK, ATTACK);
    assert_eq!(resulting_line_refusal("mail.new", (Some(&was), &[]), (Some(&new), std::slice::from_ref(&was))), None);
}

/// `proof.change` reads its own words (and asks the owner when they need a yes): not read again.
#[test]
fn proof_change_is_left_to_its_own_check() {
    let was = written(1, PRIOR, PRIOR);
    let changed = with(&was, ATTACK, ATTACK);
    assert_eq!(resulting_line_refusal("proof.change", (Some(&was), &[]), (Some(&changed), &[])), None);
    assert!(resulting_line_refusal("compose.type", (Some(&was), &[]), (Some(&changed), &[])).is_some(), "control");
}
