// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! N1 (owner option A′): whatever command an agent runs, what it leaves in the Subject and the
//! body of a message being written is read as `compose.set` reads the same text (Decision 21's
//! resulting-line check, `check_setter_text`). `Session::run` compares each message's Subject and
//! body before and after an agent's command and, on a refusal, puts everything back: the text,
//! the message's own undo, the history. The six routes the security review reproduced
//! (`compose.select` + `compose.type`, `edit.replace` with spans and with `all`, `compose.select` +
//! `insert.symbol` or `edit.paste`, `compose.delete` + `compose.type`) are refused in
//! `compose.set`'s words with the command's id. The owner's runs are not read; plain, accented and
//! CJK agent edits, and edits on lines beside the owner's own text, still run.
//!
//! Also: N2 (the gate reads the message `compose` names), N3 (a Subject replacement while a
//! signature is open), and the Subject's line-break-to-space rule at the gate.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const PRIOR: &str = "Invoice from paypal.com";
const ATTACK: &str = "Invoice from paypa\u{0261}.com";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// A message an agent may write in: Subject and body written by the owner's script, then marked
/// as not changed by the owner (the #494 backstop is not what these tests are about).
fn message(subject: &str, body: &str) -> Session {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": subject, "body": body})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn subject(s: &Session) -> String {
    s.compose.as_ref().map(|c| c.subject.clone()).unwrap_or_default()
}

fn body(s: &Session) -> String {
    s.compose.as_ref().map(|c| c.body.plain()).unwrap_or_default()
}

/// Where `needle` starts in `text`, in characters.
fn at(text: &str, needle: &str) -> usize {
    let b = text.find(needle).expect("fixture needle");
    text[..b].chars().count()
}

fn refusal(v: Verdict) -> Option<String> {
    match v {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
}

/// What `compose.set` says about `params` (a Subject or a body) on `s`, named for `id`.
fn set_words(s: &Session, params: &Value, id: &str) -> String {
    let why = refusal(agent::check(s, "compose.set", params, &[])).expect("compose.set refuses the same text (control)");
    why.replace("`compose.set`", &format!("`{id}`"))
}

/// The six routes of the security review, each a list of agent steps on a body holding `PRIOR`.
fn routes() -> Vec<(&'static str, Vec<(&'static str, Value)>)> {
    let l = at(PRIOR, "l.com");
    vec![
        ("select+type", vec![("compose.select", json!({"from": l, "to": l + 1})), ("compose.type", json!({"text": "\u{0261}"}))]),
        ("edit.replace spans", vec![("edit.replace", json!({"text": "l", "with": "\u{0261}", "spans": [{"from": l, "to": l + 1}]}))]),
        ("edit.replace all", vec![("edit.replace", json!({"text": "paypal", "with": "paypa\u{0261}", "all": true}))]),
        ("select+insert.symbol", vec![("compose.select", json!({"from": l, "to": l + 1})), ("insert.symbol", json!({"char": "\u{0261}"}))]),
        ("select+paste", vec![("compose.select", json!({"from": l, "to": l + 1})), ("edit.paste", json!({"text": "\u{0261}"}))]),
        ("delete+type", vec![("compose.delete", json!({"from": l, "to": l + 1})), ("compose.type", json!({"text": "\u{0261}"}))]),
    ]
}

/// The window's and MCP's path: the gate, then the command with `agent` set when it says run.
/// A refusal by either is returned as its words.
fn as_agent(s: &mut Session, id: &str, params: &Value, allow: &[Class]) -> Result<Value, String> {
    if let Some(why) = refusal(agent::check(s, id, params, allow)) {
        return Err(why);
    }
    s.agent = Some(allow.to_vec());
    let r = s.run(id, params);
    s.agent = None;
    r.map_err(|e| match e {
        CmdError::Params(why) => why,
        other => format!("not compose.set's kind of refusal: {other:?}"),
    })
}

/// Every route, with no grant and with every class: the last step is refused in `compose.set`'s
/// words (named for that step), and leaves the message, its own undo and the history as they were.
#[test]
fn every_agent_body_writer_is_refused_like_compose_set() {
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, steps) in routes() {
            let mut s = message("Subject", PRIOR);
            let (last, lead) = steps.split_last().expect("a route has a step");
            for (id, p) in lead {
                as_agent(&mut s, id, p, &allow).unwrap_or_else(|e| panic!("{label}: {id} leads the route: {e}"));
            }
            let expected = set_words(&s, &json!({"body": ATTACK}), last.0);
            let (compose, composing, text) = (s.compose.clone(), s.composing.clone(), body(&s));
            let (undo, label_before, moved) = (s.can_undo(), s.undo_label(), s.undo_steps_moved());
            let got = as_agent(&mut s, last.0, &last.1, &allow);
            assert_eq!(got.err().as_deref(), Some(expected.as_str()), "{label} (allow {}): refused in compose.set's words", allow.len());
            assert_eq!(body(&s), text, "{label}: the body is as it was before the step");
            assert!(s.compose == compose && s.composing == composing, "{label}: every message as it was, its own undo too");
            assert_eq!((s.can_undo(), s.undo_label(), s.undo_steps_moved()), (undo, label_before, moved), "{label}: no step left behind");
            rows += 1;
        }
    }
    assert_eq!(rows, 12);
}

/// A look-alike on the body's second line, the first one left alone.
#[test]
fn a_look_alike_typed_on_a_later_line_is_refused() {
    let prior = format!("Hello Sam,\n{PRIOR}");
    let attack = format!("Hello Sam,\n{ATTACK}");
    let l = at(&prior, "l.com");
    let mut s = message("Subject", &prior);
    as_agent(&mut s, "compose.select", &json!({"from": l, "to": l + 1}), &[]).unwrap();
    let expected = set_words(&s, &json!({"body": attack}), "compose.type");
    assert_eq!(as_agent(&mut s, "compose.type", &json!({"text": "\u{0261}"}), &[]).err(), Some(expected));
    assert_eq!(body(&s), prior);
}

/// The same routes run by the owner write the text: the owner's runs are not read.
#[test]
fn the_owners_own_edits_are_not_read() {
    for (label, steps) in routes() {
        let mut s = message("Subject", PRIOR);
        for (id, p) in &steps {
            s.run(id, p).unwrap_or_else(|e| panic!("{label}: owner {id} failed: {e}"));
        }
        assert_eq!(body(&s), ATTACK, "{label}: the owner's edit is written");
    }
}

/// Plain, accented and CJK edits by every route still run for an agent with no grant.
#[test]
fn ordinary_agent_edits_still_run() {
    let cases: Vec<(&str, &str, Vec<(&str, Value)>, &str)> = vec![
        (
            "plain select+type",
            "Lunch tomorow at noon",
            vec![("compose.select", json!({"from": 11, "to": 11})), ("compose.type", json!({"text": "r"}))],
            "Lunch tomorrow at noon",
        ),
        (
            "accented edit.replace spans",
            "Rendez-vous au cafe demain",
            vec![("edit.replace", json!({"text": "e", "with": "\u{e9}", "spans": [{"from": 18, "to": 19}]}))],
            "Rendez-vous au caf\u{e9} demain",
        ),
        (
            "plain edit.replace all",
            "Lunch tomorow, tomorow",
            vec![("edit.replace", json!({"text": "tomorow", "with": "tomorrow", "all": true}))],
            "Lunch tomorrow, tomorrow",
        ),
        (
            "accented insert.symbol",
            "Rendez-vous au cafe demain",
            vec![("compose.select", json!({"from": 18, "to": 19})), ("insert.symbol", json!({"char": "\u{e9}"}))],
            "Rendez-vous au caf\u{e9} demain",
        ),
        (
            "cjk paste",
            "\u{4f1a}\u{8bae}\u{5728}\u{660e}\u{5929}",
            vec![("compose.select", json!({"from": 3, "to": 4})), ("edit.paste", json!({"text": "\u{540e}"}))],
            "\u{4f1a}\u{8bae}\u{5728}\u{540e}\u{5929}",
        ),
        (
            "plain delete+type",
            "Lunch tomorow at noon",
            vec![("compose.delete", json!({"from": 6, "to": 13})), ("compose.type", json!({"text": "tomorrow"}))],
            "Lunch tomorrow at noon",
        ),
    ];
    for (label, prior, steps, after) in cases {
        let mut s = message("Subject", prior);
        assert!(matches!(agent::check(&s, "compose.set", &json!({"body": after}), &[]), Verdict::Run), "{label}: compose.set allows it (control)");
        for (id, p) in &steps {
            as_agent(&mut s, id, p, &[]).unwrap_or_else(|e| panic!("{label}: agent {id} refused: {e}"));
        }
        assert_eq!(body(&s), after, "{label}: written");
    }
}

/// An edit on a line beside one holding the owner's own look-alike runs: only what the agent's
/// command changed is read.
#[test]
fn an_edit_beside_the_owners_own_look_alike_runs() {
    let prior = format!("{ATTACK}\nLunch tomorow");
    let mut s = message("Subject", &prior);
    let t = at(&prior, "tomorow") + 4;
    as_agent(&mut s, "compose.select", &json!({"from": t, "to": t}), &[]).unwrap();
    as_agent(&mut s, "compose.type", &json!({"text": "r"}), &[]).unwrap();
    assert_eq!(body(&s), format!("{ATTACK}\nLunch tomorrow"));
}

/// A table an agent pastes is read by its cells' words: a look-alike in one is refused, an
/// ordinary table goes in.
#[test]
fn a_pasted_tables_words_are_read() {
    let table = |cell: &str| format!("<table><tr><td>{cell}</td><td>due friday</td></tr></table>");
    let mut s = message("Subject", "Hello");
    as_agent(&mut s, "compose.select", &json!({"from": 5, "to": 5}), &[]).unwrap();
    let compose = s.compose.clone();
    let got = as_agent(&mut s, "edit.paste", &json!({"html": table(ATTACK)}), &[]);
    assert!(got.as_ref().is_err_and(|why| why.starts_with("`edit.paste`")), "refused: {got:?}");
    assert!(s.compose == compose, "the message as it was");
    as_agent(&mut s, "edit.paste", &json!({"html": table(PRIOR)}), &[]).unwrap();
    let tables = s.compose.as_ref().map_or(0, |c| c.body.text().paragraphs().iter().flat_map(|p| &p.runs).filter(|r| r.table.is_some()).count());
    assert_eq!(tables, 1, "the ordinary table went in");
}

/// A message other than the current one, named with `compose`: read too.
#[test]
fn a_named_message_is_read_as_the_current_one_is() {
    let mut s = message("Subject", PRIOR);
    let first = s.compose_id().unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"body": "Lunch on friday at noon ok"})).unwrap();
    for c in s.compose.iter_mut().chain(s.composing.iter_mut()) {
        c.owner_changed = false;
    }
    let l = at(PRIOR, "l.com");
    let expected = set_words(&s, &json!({"compose": first, "body": ATTACK}), "compose.type");
    as_agent(&mut s, "compose.select", &json!({"compose": first, "from": l, "to": l + 1}), &[]).unwrap();
    let got = as_agent(&mut s, "compose.type", &json!({"compose": first, "text": "\u{0261}"}), &[]);
    assert_eq!(got.err(), Some(expected));
    let named = s.composing_by_id(first).map(|c| c.body.plain()).unwrap_or_default();
    assert_eq!(named, PRIOR, "the named message keeps its text");
    assert_eq!(body(&s), "Lunch on friday at noon ok", "the current one too");
}

/// The Subject through a writer with no check of its own: an agent's `compose.redo` of a Subject
/// replacement, and its `compose.undo` back to an earlier Subject.
#[test]
fn a_look_alike_subject_put_back_by_an_agents_undo_or_redo_is_refused() {
    let l = at(PRIOR, "l.com");
    let to_attack = json!({"from": l, "to": l + 1, "expected": "l", "text": "\u{0261}"});
    let to_prior = json!({"from": l, "to": l + 1, "expected": "\u{0261}", "text": "l"});
    for (id, owner_steps) in [
        ("compose.redo", vec![("compose.replaceSubject", to_attack.clone()), ("compose.undo", json!({}))]),
        ("compose.undo", vec![("compose.replaceSubject", to_attack.clone()), ("compose.replaceSubject", to_prior)]),
    ] {
        let mut s = message(PRIOR, "Body");
        for (step, p) in &owner_steps {
            s.run(step, p).unwrap_or_else(|e| panic!("owner {step}: {e}"));
        }
        if let Some(c) = s.compose.as_mut() {
            c.owner_changed = false;
        }
        assert_eq!(subject(&s), PRIOR, "fixture");
        let expected = set_words(&s, &json!({"subject": ATTACK}), id);
        let compose = s.compose.clone();
        assert_eq!(as_agent(&mut s, id, &json!({}), &[]).err(), Some(expected), "{id}: refused in compose.set's words");
        assert_eq!(subject(&s), PRIOR, "{id}: the Subject is as it was");
        assert!(s.compose == compose, "{id}: and the message's own undo");
    }
}

/// N2: the gate reads the message `compose` names, as `compose.set`'s check does.
#[test]
fn the_gate_reads_the_message_compose_names() {
    for (id, key) in [("compose.replaceSubject", "subject"), ("compose.replaceText", "body")] {
        let mut s = session();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.set", &json!({ key: PRIOR })).unwrap();
        let first = s.compose_id().unwrap();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.set", &json!({ key: "Lunch on friday at noon ok" })).unwrap();
        for c in s.compose.iter_mut().chain(s.composing.iter_mut()) {
            c.owner_changed = false;
        }
        let l = at(PRIOR, "l.com");
        let p = json!({"compose": first, "from": l, "to": l + 1, "expected": "l", "text": "\u{0261}"});
        let expected = set_words(&s, &json!({"compose": first, key: ATTACK}), id);
        for allow in [Vec::new(), Class::ALL.to_vec()] {
            assert_eq!(
                refusal(agent::check(&s, id, &p, &allow)),
                Some(expected.clone()),
                "{id} (allow {}): the gate refuses for the named message",
                allow.len()
            );
        }
    }
}

/// N3: with a signature open in File › Signatures, an agent's Subject replacement is still read
/// at the gate (it writes the message's Subject, not the signature), and refused when run.
#[test]
fn a_subject_replacement_with_a_signature_open_is_refused() {
    let l = at(PRIOR, "l.com");
    let p = json!({"from": l, "to": l + 1, "expected": "l", "text": "\u{0261}"});
    let expected = set_words(&message(PRIOR, "Body"), &json!({"subject": ATTACK}), "compose.replaceSubject");
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        let mut s = message(PRIOR, "Body");
        s.mailbox.signatures.clear();
        s.run("signature.set", &json!({"name": "Studio", "text": "Kind regards"})).unwrap();
        s.run("signature.open", &json!({"name": "Studio"})).unwrap();
        assert!(s.signature_edit.is_some(), "fixture");
        assert_eq!(
            refusal(agent::check(&s, "compose.replaceSubject", &p, &allow)),
            Some(expected.clone()),
            "allow {}: the gate refuses",
            allow.len()
        );
        s.agent = Some(allow.clone());
        assert!(s.run("compose.replaceSubject", &p).is_err(), "allow {}: the run refuses", allow.len());
        s.agent = None;
        assert_eq!(subject(&s), PRIOR);
    }
}

/// The Subject is one line: a line break an agent's `compose.replaceSubject` brings becomes a
/// space, and the gate reads the line it becomes. Here the right-to-left word lands beside Latin
/// text on that one line (refused, as `compose.set` refuses that Subject), where on a line of its
/// own it would be allowed (control).
#[test]
fn the_gate_reads_a_subject_line_break_as_the_space_it_becomes() {
    let prior = "Hello world";
    for brk in ["\r\n", "\r", "\n"] {
        let s = message(prior, "Body");
        let text = format!("{brk}\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
        let one_line = format!("Hello {}\u{5e9}\u{5dc}\u{5d5}\u{5dd}", " ".repeat(brk.chars().count()));
        let expected = set_words(&s, &json!({"subject": one_line}), "compose.replaceSubject");
        // Control: read as two lines (a body), the same words would be allowed.
        let b = message("Subject", prior);
        let two_lines = format!("Hello {brk}\u{5e9}\u{5dc}\u{5d5}\u{5dd}");
        assert!(
            matches!(agent::check(&b, "compose.set", &json!({"body": two_lines}), &[]), Verdict::Run),
            "{brk:?}: on lines of their own (control)"
        );
        let p = json!({"from": 6, "to": 11, "expected": "world", "text": text});
        assert_eq!(refusal(agent::check(&s, "compose.replaceSubject", &p, &[])), Some(expected), "{brk:?}: the gate reads one line");
    }
}
