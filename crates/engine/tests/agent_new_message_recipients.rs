// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! G1 and G3 (OuroMail #5): the recipients an agent's own `mail.new` starts a message with
//! (`to`, `cc`, `bcc`, or those of the `mailto:` link it gives) are read as `compose.set` reads a
//! recipient line written into an empty message: the same check, line breaks as spaces, refused
//! in the same words (named for `mail.new`), at the gate and on a direct agent run, and no message
//! is opened. The Subject's line breaks are read as the spaces `compose.set` turns them into, and
//! a `mail.new` Subject is kept with those spaces, so what is read is what is stored. The owner's
//! `mail.new` is not read.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK_NAME: &str = "Invoice from paypa\u{0261}.com <billing@example.org>";
const LOOK_ADDRESS: &str = "billing@paypa\u{0261}.com";
const HEBREW: &str = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";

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

/// What `compose.set`'s gate says of `field` set to `text` in a new, empty message, named for
/// `mail.new`; `None` when it lets it through.
fn set_verdict(field: &str, text: &str) -> Option<String> {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "", "body": "", "to": "", "cc": "", "bcc": ""})).unwrap();
    refusal(agent::check(&s, "compose.set", &json!({ field: text }), &[])).map(|why| why.replace("`compose.set`", "`mail.new`"))
}

fn set_words(field: &str, text: &str) -> String {
    set_verdict(field, text).expect("compose.set refuses the same text (control)")
}

/// The security review's recipient rows (T5), with the words `compose.set` refuses them in.
fn cases() -> Vec<(&'static str, Value, String)> {
    vec![
        ("to display name", json!({"to": LOOK_NAME}), set_words("to", LOOK_NAME)),
        ("cc address", json!({"cc": LOOK_ADDRESS}), set_words("cc", LOOK_ADDRESS)),
        ("bcc address", json!({"bcc": LOOK_ADDRESS}), set_words("bcc", LOOK_ADDRESS)),
        ("mailto to", json!({"mailto": "mailto:billing@paypa%C9%A1.com"}), set_words("to", LOOK_ADDRESS)),
        ("mailto cc", json!({"mailto": "mailto:sam@example.org?cc=billing@paypa%C9%A1.com"}), set_words("cc", LOOK_ADDRESS)),
        ("mailto bcc", json!({"mailto": "mailto:sam@example.org?bcc=billing@paypa%C9%A1.com"}), set_words("bcc", LOOK_ADDRESS)),
        ("to over a clean mailto", json!({"to": LOOK_ADDRESS, "mailto": "mailto:sam@example.org"}), set_words("to", LOOK_ADDRESS)),
        (
            "to split by a line break",
            json!({"to": format!("sam@example.org\n{LOOK_ADDRESS}")}),
            set_words("to", &format!("sam@example.org {LOOK_ADDRESS}")),
        ),
    ]
}

fn nothing_open(s: &Session) -> bool {
    s.compose.is_none() && s.composing.is_empty()
}

/// Through the gate, with no grant and with every class.
#[test]
fn the_gate_refuses_an_agents_new_message_recipients_like_compose_set() {
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, p, expected) in cases() {
            let s = session();
            let got = refusal(agent::check(&s, "mail.new", &p, &allow));
            assert_eq!(got.as_deref(), Some(expected.as_str()), "{label} (allow {}): refused in compose.set's words", allow.len());
            rows += 1;
        }
    }
    assert_eq!(rows, 16);
}

/// Run with `agent` set and no gate: refused the same way, nothing opened, no history step.
#[test]
fn a_direct_agent_run_reads_the_recipients_too() {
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
    assert_eq!(rows, 16);
}

/// Every recipient line, ordinary or not, gets the verdict `compose.set` gives it in an empty
/// message, in its words; the command's own precedence holds (what the caller names first, then
/// the link's).
#[test]
fn mail_new_recipients_get_compose_sets_verdict() {
    let lines = [
        "Sam Lee <sam@example.org>",
        "sam@example.org; ann@example.org",
        "Jos\u{e9} N\u{fa}\u{f1}ez <jose@example.org>",
        "\u{7530}\u{4e2d} <tanaka@example.jp>",
        "Fran\u{e7}ois M\u{fc}ller <fm@example.de>",
        LOOK_NAME,
        LOOK_ADDRESS,
        "sam@example.org\r\nann@example.org",
        "Pay \u{202e}moc.lapyap <x@example.org>",
    ];
    let mut rows = 0;
    let mut ran = 0;
    for field in ["to", "cc", "bcc"] {
        for line in lines {
            let expected = set_verdict(field, &line.replace(['\r', '\n'], " "));
            let got = refusal(agent::check(&session(), "mail.new", &json!({ field: line }), &[]));
            assert_eq!(got, expected, "{field} = {line:?}");
            ran += usize::from(got.is_none());
            rows += 1;
        }
    }
    assert_eq!(rows, 27);
    assert!(ran >= 15, "ordinary recipient lines still open ({ran})");
    // A clean `to` wins over a link's look-alike one: the link's is never used.
    assert_eq!(
        refusal(agent::check(&session(), "mail.new", &json!({"to": "sam@example.org", "mailto": "mailto:billing@paypa%C9%A1.com"}), &[])),
        None
    );
}

/// The owner's `mail.new` opens what it says, recipients and all.
#[test]
fn the_owners_new_message_recipients_are_not_read() {
    for (label, p, _) in cases() {
        let mut s = session();
        s.run("mail.new", &p).unwrap_or_else(|e| panic!("{label}: {e:?}"));
        assert!(!nothing_open(&s), "{label}: opened");
    }
}

/// G3: a Subject's line breaks are read as the spaces `compose.set` makes of them. A Hebrew word
/// and a comma each pass on a line of their own, but not as one line: `compose.set` refuses the
/// joined line, and so must `mail.new`, at the gate.
#[test]
fn a_subject_line_break_is_read_as_the_space_it_becomes() {
    let payloads = [
        format!("{HEBREW}\n,"),
        format!("Hello\n{HEBREW}"),
        format!("{HEBREW}\r\n123"),
        format!("Re:\r{HEBREW}"),
        "Lunch\non Friday".to_string(),
        format!("{HEBREW}\n\u{5d0}"),
    ];
    let mut split_differs = 0;
    for p in &payloads {
        let joined = set_verdict("subject", &p.replace(['\r', '\n'], " "));
        let got = refusal(agent::check(&session(), "mail.new", &json!({"subject": p}), &[]));
        assert_eq!(got, joined, "{p:?}: mail.new reads the Subject as compose.set does");
        let split = set_verdict("body", p);
        split_differs += usize::from(split.is_none() && joined.is_some());
    }
    assert!(split_differs >= 4, "rows where reading the lines apart would let it through: {split_differs}");
}

/// CORR S1: a `mail.new` Subject is kept with its line breaks as spaces, as `compose.set` keeps
/// one, so that the text read is the text stored (and sent).
#[test]
fn a_new_messages_subject_is_kept_with_spaces_for_line_breaks() {
    for (given, kept) in
        [("Lunch\non Friday", "Lunch on Friday"), ("Lunch\r\non Friday", "Lunch  on Friday"), ("Lunch\ron Friday", "Lunch on Friday")]
    {
        let mut s = session();
        s.run("mail.new", &json!({"subject": given})).unwrap();
        assert_eq!(s.compose.as_ref().map(|c| c.subject.as_str()), Some(kept), "{given:?}");
        let mut set = session();
        set.run("mail.new", &json!({})).unwrap();
        set.run("compose.set", &json!({"subject": given})).unwrap();
        assert_eq!(set.compose.as_ref().map(|c| c.subject.as_str()), Some(kept), "{given:?}: as compose.set keeps it");
    }
}
