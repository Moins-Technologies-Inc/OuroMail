// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, decision 2: a template's message is read by its spans only while it holds what the
//! template wrote; changed after that, it is read whole.

use serde_json::json;

use super::template_spans::template_refusal;
use crate::Session;

fn hebrew() -> Session {
    let mut s = Session::at(crate::sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.interface_language = mailcraft_i18n::Lang::Hebrew;
    s
}

#[test]
fn a_template_message_is_read_by_its_spans_while_it_is_as_written() {
    let mut s = hebrew();
    let task = s.run("tasks.new", &json!({"title": "Quarterly report"})).unwrap()["id"].clone();
    s.run("tasks.statusReport", &json!({"id": task})).unwrap();
    let c = s.compose.clone().expect("opened");
    assert!(c.template.is_some(), "declared");
    assert_eq!(template_refusal("tasks.statusReport", &c), Some(None), "only its spans are read");
    let mut subject = c.clone();
    subject.subject.push_str(" \u{5d0}");
    assert_eq!(template_refusal("tasks.statusReport", &subject), None, "Subject changed: read whole");
    let mut text = c.clone();
    text.body = mailcraft_model::RichBody::from_plain(&format!("{}\nmore", c.body.plain()));
    assert_eq!(template_refusal("tasks.statusReport", &text), None, "text changed: read whole");
    let mut none = c;
    none.template = None;
    assert_eq!(template_refusal("tasks.statusReport", &none), None, "no template: read whole");
}

fn english() -> Session {
    let mut s = Session::at(crate::sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// The message `id` opened is the template's still, and the To line it holds is the one the
/// template declared.
fn declares_its_to_line(s: &Session, id: &str) {
    let c = s.compose.clone().expect("opened");
    assert!(c.to.contains("Sam Lee"), "{id}: the name is on the To line ({:?})", c.to);
    let declared = c.template.as_deref().map(|t| t.recipients().to_vec());
    assert_eq!(declared, Some(vec![c.to.clone()]), "{id}: the To line is declared as written");
    assert_eq!(template_refusal(id, &c), Some(None), "{id}: read as the template's");
}

#[test]
fn peoples_email_declares_the_to_line_it_writes() {
    let mut s = english();
    let c = s.run("people.new", &json!({"displayName": "Sam Lee", "email": "sam@example.org"})).unwrap()["id"].clone();
    s.run("people.email", &json!({"id": c})).unwrap();
    declares_its_to_line(&s, "people.email");
}

#[test]
fn contact_attendees_declares_the_to_line_it_writes() {
    let mut s = english();
    let e = s.run("calendar.new", &json!({"title": "Sync", "attendees": "\"Sam Lee\" <sam@a.example>"})).unwrap()["id"].clone();
    s.run("calendar.contactAttendees", &json!({"id": e})).unwrap();
    declares_its_to_line(&s, "calendar.contactAttendees");
}

#[test]
fn reply_by_email_declares_the_to_line_it_writes() {
    let mut s = english();
    let e = s.run("calendar.new", &json!({"title": "Sync"})).unwrap()["id"].as_u64().unwrap();
    s.mailbox.event_mut(e).unwrap().organizer = Some(mailcraft_model::Address::new("Sam Lee", "sam@a.example"));
    s.run("calendar.respondEmail", &json!({"id": e})).unwrap();
    declares_its_to_line(&s, "calendar.respondEmail");
}

/// A recipient line the template didn't declare (another line, or other words on its own) makes
/// the message no longer the template's: it is read whole.
#[test]
fn a_template_message_with_a_recipient_line_it_did_not_declare_is_read_whole() {
    let mut s = english();
    let c = s.run("people.new", &json!({"displayName": "Sam Lee", "email": "sam@example.org"})).unwrap()["id"].clone();
    s.run("people.email", &json!({"id": c})).unwrap();
    let c = s.compose.clone().expect("opened");
    let mut cc = c.clone();
    cc.cc = "lin@example.org".into();
    assert_eq!(template_refusal("people.email", &cc), None, "a Cc line it didn't write");
    let mut to = c.clone();
    to.to = "Lin <lin@example.org>".into();
    assert_eq!(template_refusal("people.email", &to), None, "another To line");
    let mut none = c;
    none.to.clear();
    assert_eq!(template_refusal("people.email", &none), None, "the To line gone");
}

/// Read whole, a new message has its recipient lines read, each of them; a reply's (the
/// original's) and those of a message made again (that message's) are not.
#[test]
fn a_new_message_read_whole_has_each_recipient_line_read() {
    use super::opened_messages::opened_message_refusal;
    use crate::{Compose, ComposeMode};
    let s = english();
    let look = "\"P\u{0430}yPal Billing\" <billing@paypal.example>";
    let read = |c: &Compose| opened_message_refusal("people.email", &s.mailbox, &|m| s.loaded_message(m).ok(), (None, &[]), (Some(c), &[]));
    let own = s.mailbox.messages.values().find(|m| !m.agent_made).map(|m| m.id).expect("a message of the sample's own");
    let new = || Compose { id: 9, ..Default::default() };
    assert_eq!(new().mode, ComposeMode::New);
    for (line, c) in
        [("To", Compose { to: look.into(), ..new() }), ("Cc", Compose { cc: look.into(), ..new() }), ("Bcc", Compose { bcc: look.into(), ..new() })]
    {
        assert!(read(&c).is_some_and(|why| why.contains("`people.email`") && why.contains("won't write this")), "{line}");
    }
    assert_eq!(read(&Compose { to: "Sam Lee <sam@a.example>".into(), cc: "lin@example.org".into(), ..new() }), None, "ordinary lines");
    assert_eq!(read(&Compose { mode: ComposeMode::Reply, source: Some(own), to: look.into(), ..new() }), None, "a reply's are the sender's");
    assert_eq!(read(&Compose { reopened_from: Some(own), to: look.into(), ..new() }), None, "a message made again keeps its own");
    assert_eq!(read(&Compose { mode: ComposeMode::Draft, draft: Some(own), to: look.into(), ..new() }), None, "a draft opened again keeps its own");
}
