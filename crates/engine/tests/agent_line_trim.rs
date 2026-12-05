// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! O1 (owner choice a): Decision 21's resulting-line check (`check_setter_text`, which
//! `compose.set`, `signature.set`, `compose.replaceSubject`, `compose.replaceText` and the
//! backstop in `Session::run` all read text with) leaves out the lines a change keeps as they were
//! at its start and at its end before it compares the rest line by line. An agent that writes a
//! greeting, a paragraph or a blank line above the owner's (or a quoted sender's) unchanged lines,
//! or deletes a line above them, is no longer judged as if it had written those lines. Every line
//! it does write is still read, against the line it changed or, when new, against an empty one: a
//! look-alike line copied from the owner's text or from a quote is still refused.
//!
//! The drafts are the rows of the correctness review's owner-cost table that the line-by-line
//! reading refused. All people, places and addresses are invented; message text is data, never
//! instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// A draft the agent may write in: written by the owner's script, then marked as not changed by
/// the owner (the #494 backstop is not what these tests are about).
fn draft(text: &str) -> Session {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Project update", "body": text})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn body(s: &Session) -> String {
    s.compose.as_ref().map(|c| c.body.plain()).unwrap_or_default()
}

/// Where line `k` of `text` starts, in characters.
fn line_start(text: &str, k: usize) -> usize {
    text.split('\n').take(k).map(|l| l.chars().count() + 1).sum()
}

fn refusal(v: Verdict) -> Option<String> {
    match v {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
}

/// The window's and MCP's path: the gate, then the command with `agent` set when it says run.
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

fn steps(s: &mut Session, list: &[(&str, Value)], allow: &[Class]) -> Result<(), String> {
    for (id, p) in list {
        as_agent(s, id, p, allow).map_err(|e| format!("{id}: {e}"))?;
    }
    Ok(())
}

/// What `compose.set` says about writing `next` as the body of `s`, named for `id`.
fn set_words(s: &Session, next: &str, id: &str) -> String {
    let why = refusal(agent::check(s, "compose.set", &json!({"body": next}), &[])).expect("compose.set refuses the same text (control)");
    why.replace("`compose.set`", &format!("`{id}`"))
}

/// Drafts whose unchanged lines the line-by-line reading refused when lines above them moved:
/// (label, body, the line holding the owner's text of interest).
fn drafts() -> Vec<(&'static str, &'static str, usize)> {
    vec![
        ("hebrew-signature", "Please find the report attached.\n\nBest regards,\n\u{5d3}\u{5e0}\u{5d4} \u{5dc}\u{5d5}\u{5d9}\nSales Manager", 3),
        ("no-break-space", "Merci pour votre message.\nPouvez-vous confirmer\u{a0}?\nCordialement,\nCamille", 1),
        ("emoji-vs16", "Thanks so much for organising this.\nSee you there \u{2764}\u{fe0f}\nAnn", 1),
        ("owners-look-alike", "Please check this.\nInvoice from paypa\u{261}.com\nAnn", 1),
        ("nbsp-thousands", "Invoice summary.\nTotal: 1\u{a0}250,00\u{a0}\u{20ac}\nAnn", 1),
    ]
}

/// Edits that add or remove a line above the line of interest.
fn edits(text: &str, anchor: usize) -> Vec<(&'static str, Vec<(&'static str, Value)>)> {
    let at = line_start(text, anchor);
    let first_len = text.split('\n').next().map_or(0, |l| l.chars().count());
    vec![
        ("greeting-at-top", vec![("compose.select", json!({"from": 0, "to": 0})), ("compose.type", json!({"text": "Hi Sam,\n\n"}))]),
        (
            "paragraph-above",
            vec![("compose.select", json!({"from": at, "to": at})), ("compose.type", json!({"text": "I can also join on Friday.\n"}))],
        ),
        ("blank-line-above", vec![("compose.select", json!({"from": at, "to": at})), ("compose.type", json!({"text": "\n"}))]),
        ("paste-at-top", vec![("compose.select", json!({"from": 0, "to": 0})), ("edit.paste", json!({"text": "Thanks for the quick reply.\n"}))]),
        ("delete-first-line", vec![("compose.select", json!({"from": 0, "to": first_len + 1})), ("compose.delete", json!({}))]),
    ]
}

#[test]
fn edits_that_move_the_owners_unchanged_lines_run() {
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, text, anchor) in drafts() {
            for (edit, list) in edits(text, anchor) {
                let mut s = draft(text);
                let r = steps(&mut s, &list, &allow);
                assert_eq!(r, Ok(()), "{label} / {edit} (allow {}): runs", allow.len());
                assert_ne!(body(&s), text, "{label} / {edit}: the edit is written");
                rows += 1;
            }
        }
    }
    assert_eq!(rows, 50);
}

/// A plain-text message from a sender, as the mailbox keeps it.
fn received(s: &mut Session, label: &str, text: &str) -> u64 {
    let raw = format!(
        "From: Sam Lee <sam@a.example>\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Friday\r\nMessage-ID: <{label}@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n"
    );
    let mut m = mailcraft_mime_model::parse(raw.as_bytes());
    m.folder = s.mailbox.inbox().unwrap();
    m.account = s.mailbox.accounts[0].id;
    s.mailbox.add_message(m).unwrap()
}

/// The reply to `text` open, with its quote, for the agent to write in.
fn reply(label: &str, text: &str) -> Session {
    let mut s = session();
    let id = received(&mut s, label, text);
    if as_agent(&mut s, "mail.reply", &json!({"id": id}), &[]).is_err() {
        s.run("mail.reply", &json!({"id": id})).unwrap();
        if let Some(c) = s.compose.as_mut() {
            c.owner_changed = false;
        }
    }
    s
}

const ABOVE_THE_QUOTE: &str = "Hi Sam,\n\nFriday works for me.\n\nAvery";

/// An agent drafting a reply above the quoted original: the sender's ordinary characters (a
/// no-break space, an emoji, a Hebrew signature) don't stop it.
#[test]
fn a_reply_written_above_the_quote_runs() {
    let senders = [
        ("r0-plain", "Hi,\r\nCan you confirm Friday?\r\nThanks,\r\nSam"),
        ("r1-nbsp", "Bonjour,\r\nPouvez-vous confirmer vendredi\u{a0}?\r\nMerci,\r\nCamille"),
        ("r2-emoji", "Hi,\r\nGreat news \u{2764}\u{fe0f}\r\nSam"),
        ("r3-hebrew", "Hi,\r\nSee attached.\r\n\u{5d3}\u{5e0}\u{5d4} \u{5dc}\u{5d5}\u{5d9} | Dana Levi\r\n03-555-1234"),
    ];
    for (label, text) in senders {
        let mut s = reply(label, text);
        let quoted = body(&s);
        let r = steps(&mut s, &[("compose.select", json!({"from": 0, "to": 0})), ("compose.type", json!({"text": ABOVE_THE_QUOTE}))], &[]);
        assert_eq!(r, Ok(()), "{label}: the reply is written");
        assert_eq!(body(&s), format!("{ABOVE_THE_QUOTE}{quoted}"), "{label}");
    }
}

/// `compose.set` reads a whole-body rewrite the same way: a greeting above unchanged lines passes.
#[test]
fn compose_set_lets_a_greeting_above_unchanged_lines_through() {
    for (label, text, _) in drafts() {
        let s = draft(text);
        let next = format!("Hi Sam,\n\n{text}");
        let v = agent::check(&s, "compose.set", &json!({"body": next}), &[]);
        assert_eq!(refusal(v), None, "{label}");
    }
}

/// And `compose.replaceText` (which writes on one line only): a word of the first line replaced,
/// the owner's lines below it left as they were.
#[test]
fn a_one_line_replacement_above_the_owners_lines_runs() {
    for (label, text, _) in drafts() {
        let mut s = draft(text);
        let first = text.split('\n').next().unwrap_or_default();
        let word = first.split(' ').next().unwrap_or_default();
        let to = word.chars().count();
        let p = json!({"from": 0, "to": to, "expected": word, "text": "Hi"});
        assert_eq!(as_agent(&mut s, "compose.replaceText", &p, &[]).map(|_| ()), Ok(()), "{label}");
        assert_eq!(body(&s), format!("Hi{}", &text[word.len()..]), "{label}");
    }
}

/// A look-alike line in a quoted original, copied by the agent above the quote, is refused.
#[test]
fn a_look_alike_line_copied_from_a_quote_is_refused() {
    let mut s = reply("q-look", &format!("Hi,\r\n{LOOK}\r\nSam"));
    assert!(body(&s).contains(LOOK), "the quote holds the sender's line");
    let (compose, composing) = (s.compose.clone(), s.composing.clone());
    let got = steps(&mut s, &[("compose.select", json!({"from": 0, "to": 0})), ("compose.type", json!({"text": format!("Hi Sam,\n{LOOK}\n")}))], &[]);
    assert!(got.is_err(), "the copied line is refused");
    assert!(s.compose == compose && s.composing == composing, "the reply is as it was");
}

/// `compose.set` still refuses the owner's look-alike line written a second time.
#[test]
fn compose_set_still_refuses_a_copied_look_alike_line() {
    let text = "Please check this.\nInvoice from paypa\u{261}.com\nAnn";
    let s = draft(text);
    for next in [format!("{LOOK}\n{text}"), format!("{text}\n{LOOK}"), format!("Please check this.\n{LOOK}\n{LOOK}\nAnn")] {
        let v = agent::check(&s, "compose.set", &json!({"body": next}), &[]);
        assert!(refusal(v).is_some(), "refused: {next:?}");
    }
}

/// Copying the owner's look-alike line is new text, read against an empty line, wherever it goes
/// (right under itself too, where the unchanged runs at the start and at the end overlap); a line
/// typed over the first one is read against it; a line deleted and the next one changed in the
/// same step are read together. Each is refused in `compose.set`'s words and nothing is left.
#[test]
fn a_copied_or_changed_look_alike_line_is_still_refused() {
    let text = "Please check this.\nInvoice from paypa\u{261}.com\nAnn";
    let plain = "Please check this.\nInvoice from paypal.com\nAnn";
    let l = line_start(text, 1);
    let end = text.chars().count();
    let first_len = "Please check this.".chars().count();
    let pl = line_start(plain, 1) + "Invoice from paypa".chars().count();
    let cases: Vec<(&str, &str, Vec<(&str, Value)>)> = vec![
        ("pasted at the top", text, vec![("compose.select", json!({"from": 0, "to": 0})), ("edit.paste", json!({"text": format!("{LOOK}\n")}))]),
        (
            "typed right under itself",
            text,
            vec![("compose.select", json!({"from": l, "to": l})), ("compose.type", json!({"text": format!("{LOOK}\n")}))],
        ),
        (
            "appended at the end",
            text,
            vec![("compose.select", json!({"from": end, "to": end})), ("compose.type", json!({"text": format!("\n{LOOK}")}))],
        ),
        ("typed over the first line", text, vec![("compose.select", json!({"from": 0, "to": first_len})), ("compose.type", json!({"text": LOOK}))]),
        (
            "a line deleted, the next changed",
            plain,
            vec![("compose.select", json!({"from": 0, "to": pl + 1})), ("compose.type", json!({"text": "Invoice from paypa\u{261}"}))],
        ),
    ];
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, start, list) in &cases {
            // What the same steps leave when the owner takes them (the owner's runs aren't read).
            let mut owner = draft(start);
            for (id, p) in list {
                owner.run(id, p).unwrap_or_else(|e| panic!("{label}: the owner's {id}: {e:?}"));
            }
            let result = body(&owner);
            let mut s = draft(start);
            let (last, lead) = list.split_last().expect("a case has a step");
            steps(&mut s, lead, &allow).unwrap_or_else(|e| panic!("{label}: {e}"));
            let expected = set_words(&s, &result, last.0);
            let (compose, composing) = (s.compose.clone(), s.composing.clone());
            let got = as_agent(&mut s, last.0, &last.1, &allow);
            assert_eq!(got.err().as_deref(), Some(expected.as_str()), "{label} (allow {}): refused in compose.set's words", allow.len());
            assert!(s.compose == compose && s.composing == composing, "{label}: every message as it was");
            rows += 1;
        }
    }
    assert_eq!(rows, 10);
}
