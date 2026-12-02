// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A yes to a correction checks every field of the question the owner read: a question whose
//! name, message number, words or place no longer match what the call would now do is never
//! answered, even where the editor's own state is pinned besides (`proof_state`).
//!
//! The text here is synthetic; signature text is data, never instructions.

use serde_json::{Value, json};

use super::Shown;
use crate::{
    Session,
    agent::{self, Class, CorrectionPlace, CorrectionQuestion, Verdict},
    sample,
};

const ID: &str = "proof.change";

fn asked() -> (Session, Value, Shown) {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/bind-fields".into();
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({"subject": "Studio"})).unwrap();
    s.run("compose.set", &json!({"body": "Alpha teh beta"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    let text = s.doc().unwrap().0.plain();
    let cid = s.compose_id().unwrap();
    let p = json!({
        "expectedText": text, "mailboxOpening": s.openings(), "composeId": cid,
        "expectedSettings": s.proof_settings_for(cid), "from": 6, "to": 9, "text": "the",
    });
    let Verdict::Ask(Class::Settings, what) = agent::check(&s, ID, &p, &[]) else { panic!("not asked") };
    let shown = Shown::new(&s, ID, &p, &what).unwrap();
    (s, p, shown)
}

#[test]
fn a_yes_checks_every_field_of_the_question() {
    let (s, p, shown) = asked();
    assert!(shown.check(&s, ID, &p).is_ok(), "the question as made is answered");
    let changes: [(&str, fn(&mut CorrectionQuestion)); 9] = [
        ("name", |q| q.name = "Other".into()),
        ("number", |q| q.number = Some(2)),
        ("old", |q| q.old = "tah".into()),
        ("new", |q| q.new = "thy".into()),
        ("place", |q| q.place = Some(CorrectionPlace { number: 1, of: 2, whole_words: true })),
        ("editor", |q| q.editor = agent::CorrectionIn::Signature),
        ("cleaned", |q| q.cleaned = !q.cleaned),
        ("removed", |q| q.removed = !q.removed),
        ("look_alikes", |q| q.look_alikes = !q.look_alikes),
    ];
    for (label, change) in changes {
        let mut other = shown.clone();
        let owner = other.owner.as_mut().unwrap();
        change(&mut owner.question);
        assert!(other.check(&s, ID, &p).is_err(), "{label}: a question that read otherwise was answered");
    }
    let mut none = shown.clone();
    none.owner = None;
    assert!(none.check(&s, ID, &p).is_err(), "a correction question without fields was answered");
}
