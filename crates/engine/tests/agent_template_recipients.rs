// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, security review N3 and correctness review B1: People's Email, Contact Attendees and
//! Reply by Email copy names and addresses of stored items (a contact, an appointment's organizer
//! and attendees) into the To line of the message they open. An agent may have stored them, so
//! the templates declare that line and it is read as an agent's `mail.new` reads its `to` (G1).
//! The owner's own runs read nothing.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::Address;
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

/// A Cyrillic letter in a Latin name.
const LOOK: &str = "P\u{0430}yPal Billing";
const ORDINARY: &str = "Zo\u{eb} M\u{fc}ller";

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

fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

/// A contact named `name`, as an agent with no grant stores it.
fn contact(s: &mut Session, name: &str) -> Value {
    let made = as_agent(s, "people.new", &json!({"displayName": name, "email": "billing@paypal.example"})).expect("stored");
    json!({"id": made["id"]})
}

/// An appointment with an attendee named `name`, as an agent with no grant stores it.
fn meeting(s: &mut Session, name: &str) -> Value {
    let p = json!({"title": "Sync", "attendees": format!("\"{name}\" <billing@paypal.example>")});
    let made = as_agent(s, "calendar.new", &p).expect("stored");
    json!({"id": made["id"]})
}

/// An appointment somebody named `name` organizes (as an invitation brings it).
fn invitation(s: &mut Session, name: &str) -> Value {
    let e = s.run("calendar.new", &json!({"title": "Sync"})).expect("stored")["id"].as_u64().expect("an id");
    s.mailbox.event_mut(e).expect("the event").organizer = Some(Address::new(name, "billing@paypal.example"));
    json!({"id": e})
}

/// k5 of the security review, People's Email: the contact's name in To is read.
#[test]
fn peoples_email_reads_the_name_it_copies_into_to() {
    let mut s = session();
    let p = contact(&mut s, LOOK);
    let r = as_agent(&mut s, "people.email", &p);
    assert!(refused(&r, "people.email"), "{r:?}");
    assert_eq!(open_count(&s), 0, "nothing opened");
}

/// k5, Contact Attendees: the attendees' names in To are read.
#[test]
fn contact_attendees_reads_the_names_it_copies_into_to() {
    let mut s = session();
    let p = meeting(&mut s, LOOK);
    let r = as_agent(&mut s, "calendar.contactAttendees", &p);
    assert!(refused(&r, "calendar.contactAttendees"), "{r:?}");
    assert_eq!(open_count(&s), 0, "nothing opened");
}

/// Reply by Email: the organizer's name in To is read.
#[test]
fn reply_by_email_reads_the_name_it_copies_into_to() {
    let mut s = session();
    let p = invitation(&mut s, LOOK);
    let r = as_agent(&mut s, "calendar.respondEmail", &p);
    assert!(refused(&r, "calendar.respondEmail"), "{r:?}");
    assert_eq!(open_count(&s), 0, "nothing opened");
}

/// Ordinary names open, with the name on the To line.
#[test]
fn ordinary_names_open_in_every_template() {
    let mut s = session();
    let p = contact(&mut s, ORDINARY);
    as_agent(&mut s, "people.email", &p).unwrap_or_else(|e| panic!("people.email: {e:?}"));
    assert!(s.compose.as_ref().is_some_and(|c| c.to.contains(ORDINARY)), "people.email: the name is on the To line");

    let mut s = session();
    let p = meeting(&mut s, ORDINARY);
    as_agent(&mut s, "calendar.contactAttendees", &p).unwrap_or_else(|e| panic!("calendar.contactAttendees: {e:?}"));
    assert!(s.compose.as_ref().is_some_and(|c| c.to.contains(ORDINARY)), "calendar.contactAttendees: the name is on the To line");

    let mut s = session();
    let p = invitation(&mut s, ORDINARY);
    as_agent(&mut s, "calendar.respondEmail", &p).unwrap_or_else(|e| panic!("calendar.respondEmail: {e:?}"));
    assert!(s.compose.as_ref().is_some_and(|c| c.to.contains(ORDINARY)), "calendar.respondEmail: the name is on the To line");
}

/// The owner's runs of the same templates open whatever the names are.
#[test]
fn the_owners_template_commands_read_no_names() {
    let mut s = session();
    let p = contact(&mut s, LOOK);
    s.run("people.email", &p).unwrap_or_else(|e| panic!("people.email: {e:?}"));
    assert_eq!(open_count(&s), 1);

    let mut s = session();
    let p = meeting(&mut s, LOOK);
    s.run("calendar.contactAttendees", &p).unwrap_or_else(|e| panic!("calendar.contactAttendees: {e:?}"));
    assert_eq!(open_count(&s), 1);

    let mut s = session();
    let p = invitation(&mut s, LOOK);
    s.run("calendar.respondEmail", &p).unwrap_or_else(|e| panic!("calendar.respondEmail: {e:?}"));
    assert_eq!(open_count(&s), 1);
}

/// The To line a template writes gets the verdict an agent's `mail.new` gives the same line.
#[test]
fn a_template_to_line_gets_mail_news_verdict() {
    for name in [LOOK, ORDINARY, "paypa\u{0261}.com Billing", "\u{ff50}\u{ff41}\u{ff59}\u{ff50}\u{ff41}\u{ff4c}", "Sam Lee"] {
        let mut owner = session();
        let p = contact(&mut owner, name);
        owner.run("people.email", &p).expect("the owner's run opens");
        let to = owner.compose.as_ref().map(|c| c.to.clone()).expect("opened");
        let gate = matches!(agent::check(&session(), "mail.new", &json!({"to": to}), &[]), Verdict::Run);
        let mut s = session();
        let p = contact(&mut s, name);
        let r = as_agent(&mut s, "people.email", &p);
        assert_eq!(r.is_ok(), gate, "{name:?}: To {to:?}: {r:?}");
    }
}
