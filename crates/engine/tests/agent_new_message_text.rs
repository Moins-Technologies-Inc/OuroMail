// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! F1: the Subject and text an agent's own `mail.new` starts a message with (its `subject` and
//! `body`, or those of a `mailto:` link) are read as `compose.set` reads the same text written
//! into an empty message (Decision 21's resulting-line check): at the gate, and when the command
//! is run with `agent` set without the gate. A refusal is `compose.set`'s, named for `mail.new`,
//! and no message is opened. The owner's `mail.new` is not read; ordinary agent text still opens.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
const MAILTO: &str = "mailto:sam@example.org?subject=Invoice%20from%20paypa%C9%A1.com&body=Pay%20at%20paypa%C9%A1.com";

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

/// What `compose.set` says of `field` set to `text` in a new, empty message, named for `mail.new`.
fn set_words(field: &str, text: &str) -> String {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "", "body": ""})).unwrap();
    let why = refusal(agent::check(&s, "compose.set", &json!({ field: text }), &[])).expect("compose.set refuses the same text (control)");
    why.replace("`compose.set`", "`mail.new`")
}

/// The security review's four cases, with the words `compose.set` refuses them in.
fn cases() -> Vec<(&'static str, Value, String)> {
    vec![
        ("subject and body", json!({"subject": LOOK, "body": LOOK}), set_words("subject", LOOK)),
        ("subject", json!({"subject": LOOK}), set_words("subject", LOOK)),
        ("body", json!({"body": LOOK}), set_words("body", LOOK)),
        ("mailto link", json!({"mailto": MAILTO}), set_words("subject", LOOK)),
    ]
}

fn nothing_open(s: &Session) -> bool {
    s.compose.is_none() && s.composing.is_empty()
}

/// Through the gate (the window's and MCP's path), with no grant and with every class.
#[test]
fn the_gate_refuses_an_agents_new_message_text_like_compose_set() {
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, p, expected) in cases() {
            let s = session();
            let got = refusal(agent::check(&s, "mail.new", &p, &allow));
            assert_eq!(got.as_deref(), Some(expected.as_str()), "{label} (allow {}): refused in compose.set's words", allow.len());
            rows += 1;
        }
    }
    assert_eq!(rows, 8);
}

/// Run with `agent` set and no gate: refused the same way, nothing opened, no history step.
#[test]
fn a_direct_agent_run_of_mail_new_is_refused_too() {
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, p, expected) in cases() {
            let mut s = session();
            let (undo, label_before) = (s.can_undo(), s.undo_label());
            s.agent = Some(allow.clone());
            let r = s.run("mail.new", &p);
            s.agent = None;
            match r {
                Err(CmdError::Params(why)) => assert_eq!(why, expected, "{label} (allow {})", allow.len()),
                other => panic!("{label} (allow {}): refused like compose.set, got {other:?}", allow.len()),
            }
            assert!(nothing_open(&s), "{label}: no message opened");
            assert_eq!((s.can_undo(), s.undo_label()), (undo, label_before), "{label}: no step left behind");
            rows += 1;
        }
    }
    assert_eq!(rows, 8);
}

/// The owner's `mail.new` (a script, a link clicked) opens what it says.
#[test]
fn the_owners_new_message_is_not_read() {
    for (label, p, _) in cases() {
        let mut s = session();
        s.run("mail.new", &p).unwrap_or_else(|e| panic!("{label}: {e:?}"));
        assert!(!nothing_open(&s), "{label}: opened");
    }
}

/// Ordinary agent text opens as before.
#[test]
fn an_agents_ordinary_new_message_opens() {
    let ordinary = [
        json!({"subject": "Lunch on Friday", "body": "Caf\u{e9} at noon?\nSee you there"}),
        json!({"subject": "\u{6771}\u{4eac}\u{306e}\u{4f1a}\u{8b70}", "body": "\u{6771}\u{4eac}\u{3067}\u{4f1a}\u{3044}\u{307e}\u{3057}\u{3087}\u{3046}"}),
        json!({"mailto": "mailto:sam@example.org?subject=Lunch&body=See%20you%20at%20noon"}),
        // CORR S6: an accented Subject, and a Hebrew line on its own in the text.
        json!({"subject": "R\u{e9}union \u{e0} Z\u{fc}rich", "body": "Bonjour,\n\u{5e9}\u{5dc}\u{5d5}\u{5dd}\nCamille"}),
        json!({}),
    ];
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for p in &ordinary {
            let mut s = session();
            assert_eq!(refusal(agent::check(&s, "mail.new", p, &allow)), None, "{p}");
            s.agent = Some(allow.clone());
            let r = s.run("mail.new", p);
            s.agent = None;
            assert!(r.is_ok(), "{p}: {r:?}");
            assert!(!nothing_open(&s), "{p}: opened");
        }
    }
}
