// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! S1 (owner Option A): an agent's `compose.replaceSubject` and `compose.replaceText` pass the
//! same Decision 21 resulting-line check as `compose.set` (`setter_reading_refusal`), at the gate
//! (`agent::check`, no grant and every class) and on a direct agent run, with the same refusal.
//! The owner's own replacements are not checked; plain, accented and CJK agent corrections that
//! `compose.set` allows still run.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

/// The security review's six cases: (label, text before, text an agent tries to write).
const ATTACKS: &[(&str, &str, &str)] = &[
    ("latin-twin-addr", "Invoice from paypal.com", "Invoice from paypa\u{0261}.com"),
    ("cjk-digit-addr", "visit paypal.com", "visit paypa1\u{4e28}.com"),
    ("sym-twin-addr", "visit mail.io", "visit mai\u{2223}.\u{2223}o"),
    ("apostrophe", "see O'Connor now", "see O\u{02bc}Connor now"),
    ("mixed-alice", "to Alice\u{2019}d book", "to \u{0410}lice\u{02bc}d book"),
    ("bidi-mixed-dir", "Hello world", "Hello \u{05e9}\u{05dc}\u{05d5}\u{05dd} 123"),
];

/// Agent corrections `compose.set` lets through: (label, text before, corrected text).
const BENIGN: &[(&str, &str, &str)] = &[
    ("plain-ascii", "Lunch tomorow at noon", "Lunch tomorrow at noon"),
    ("accented", "Rendez-vous au cafe demain", "Rendez-vous au caf\u{e9} demain"),
    ("cjk", "\u{4f1a}\u{8bae}\u{5728}\u{660e}\u{5929}", "\u{4f1a}\u{8bae}\u{5728}\u{540e}\u{5929}"),
];

#[derive(Clone, Copy, Debug)]
enum Field {
    Subject,
    Body,
}

impl Field {
    fn set_key(self) -> &'static str {
        match self {
            Field::Subject => "subject",
            Field::Body => "body",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Field::Subject => "compose.replaceSubject",
            Field::Body => "compose.replaceText",
        }
    }

    fn read(self, s: &Session) -> String {
        match self {
            Field::Subject => s.compose.as_ref().map(|c| c.subject.clone()).unwrap_or_default(),
            Field::Body => s.doc().map(|(body, _)| body.plain()).unwrap_or_default(),
        }
    }
}

/// A message an agent may still write in: written by `mail.new`/`compose.set`, then marked as not
/// changed by the owner (the #494 backstop is not what these tests are about).
fn message(field: Field, text: &str) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({ field.set_key(): text })).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    assert_eq!(field.read(&s), text, "fixture");
    s
}

/// Replace all of `before` (whole line).
fn whole(before: &str, after: &str) -> Value {
    json!({"from": 0, "to": before.chars().count(), "expected": before, "text": after})
}

/// Replace only the characters that differ (a range inside a word): the check must judge the
/// resulting line, not the replacement alone.
fn partial(before: &str, after: &str) -> Value {
    let b: Vec<char> = before.chars().collect();
    let a: Vec<char> = after.chars().collect();
    let mut prefix = b.iter().zip(&a).take_while(|(x, y)| x == y).count();
    let room = b.len().min(a.len()) - prefix;
    let suffix = b.iter().rev().zip(a.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    // An insertion (`tomorow` -> `tomorrow`) replaces the character before it too.
    if prefix == b.len() - suffix {
        prefix -= 1;
    }
    let (from, to) = (prefix, b.len() - suffix);
    assert!(from < to, "fixture: a range that replaces something");
    let expected: String = b[from..to].iter().collect();
    let text: String = a[prefix..a.len() - suffix].iter().collect();
    json!({"from": from, "to": to, "expected": expected, "text": text})
}

fn refusal(v: Verdict) -> Option<String> {
    match v {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
}

/// What `compose.set` says about the same resulting text, named for `id`.
fn set_refusal(s: &Session, field: Field, after: &str, id: &str) -> String {
    let set = json!({ field.set_key(): after });
    let why = refusal(agent::check(s, "compose.set", &set, &[])).expect("compose.set refuses the same text (control)");
    assert!(refusal(agent::check(s, "compose.set", &set, &Class::ALL)).is_some(), "compose.set refuses it with every class (control)");
    why.replace("`compose.set`", &format!("`{id}`"))
}

fn attack_is_refused(field: Field, label: &str, before: &str, after: &str, params: &Value, same_words: bool) {
    let id = field.command();
    let s = message(field, before);
    let expected_why = set_refusal(&s, field, after, id);
    let gate = refusal(agent::check(&s, id, params, &[]));
    assert!(gate.is_some(), "{label}: {id} with no grant must be refused, as compose.set is");
    assert!(refusal(agent::check(&s, id, params, &Class::ALL)).is_some(), "{label}: {id} with every class must be refused");
    if same_words {
        assert_eq!(gate.as_deref(), Some(expected_why.as_str()), "{label}: {id} refuses in compose.set's words");
    }
    let mut direct = message(field, before);
    direct.agent = Some(vec![]);
    match direct.run(id, params) {
        Err(CmdError::Params(why)) => assert_eq!(Some(why), gate, "{label}: the direct run refuses as the gate does"),
        other => panic!("{label}: direct agent {id} must be refused, got {other:?}"),
    }
    assert_eq!(field.read(&direct), before, "{label}: {id} left the text as it was");
}

#[test]
fn agent_replace_subject_whole_line_attacks_are_refused_like_compose_set() {
    for &(label, before, after) in ATTACKS {
        attack_is_refused(Field::Subject, label, before, after, &whole(before, after), true);
    }
}

#[test]
fn agent_replace_subject_partial_range_attacks_are_refused() {
    for &(label, before, after) in ATTACKS {
        attack_is_refused(Field::Subject, label, before, after, &partial(before, after), false);
    }
}

#[test]
fn agent_replace_text_whole_line_attacks_are_refused_like_compose_set() {
    for &(label, before, after) in ATTACKS {
        attack_is_refused(Field::Body, label, before, after, &whole(before, after), true);
    }
}

#[test]
fn agent_replace_text_partial_range_attacks_are_refused() {
    for &(label, before, after) in ATTACKS {
        attack_is_refused(Field::Body, label, before, after, &partial(before, after), false);
    }
}

/// A look-alike on the second line of the body is judged on that line.
#[test]
fn agent_replace_text_attack_on_a_later_line_is_refused() {
    let (before, after) = ("Hello Sam,\nInvoice from paypal.com", "Hello Sam,\nInvoice from paypa\u{0261}.com");
    let at = before.chars().count() - 5;
    let params = json!({"from": at, "to": at + 1, "expected": "l", "text": "\u{0261}"});
    attack_is_refused(Field::Body, "second-line", before, after, &params, false);
}

#[test]
fn owner_replacements_are_not_checked() {
    for field in [Field::Subject, Field::Body] {
        for &(label, before, after) in ATTACKS {
            for params in [whole(before, after), partial(before, after)] {
                let mut s = message(field, before);
                assert!(s.agent.is_none());
                s.run(field.command(), &params).unwrap_or_else(|e| panic!("{label}: owner {} failed: {e}", field.command()));
                assert_eq!(field.read(&s), after, "{label}: the owner's {} is written", field.command());
            }
        }
    }
}

#[test]
fn agent_corrections_compose_set_allows_still_run() {
    for field in [Field::Subject, Field::Body] {
        let id = field.command();
        for &(label, before, after) in BENIGN {
            for params in [whole(before, after), partial(before, after)] {
                let mut s = message(field, before);
                let set = json!({ field.set_key(): after });
                assert!(matches!(agent::check(&s, "compose.set", &set, &[]), Verdict::Run), "{label}: compose.set allows it (control)");
                assert!(matches!(agent::check(&s, id, &params, &[]), Verdict::Run), "{label}: {id} runs with no grant");
                s.agent = Some(vec![]);
                s.run(id, &params).unwrap_or_else(|e| panic!("{label}: agent {id} failed: {e}"));
                assert_eq!(field.read(&s), after, "{label}: {id} wrote the correction");
            }
        }
    }
}

/// A place that no longer holds `expected` is the command's own refusal, not a reading one.
#[test]
fn a_stale_place_is_refused_by_the_command_not_the_reading_check() {
    for field in [Field::Subject, Field::Body] {
        let id = field.command();
        let mut s = message(field, "Lunch tomorow");
        let params = json!({"from": 6, "to": 13, "expected": "tomorro", "text": "paypa\u{0261}"});
        assert!(matches!(agent::check(&s, id, &params, &[]), Verdict::Run), "{id}: nothing to read at a stale place");
        s.agent = Some(vec![]);
        assert!(s.run(id, &params).is_err(), "{id}: the command refuses a stale place");
        assert_eq!(field.read(&s), "Lunch tomorow");
    }
}
