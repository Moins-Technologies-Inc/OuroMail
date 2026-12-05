// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! F2: a picture's description an agent gives (`insert.picture`'s `alt`, or the `alt` of an
//! `<img>` in HTML it pastes) is said in the plain-text part that is sent, `[like this]`. The
//! backstop in `Session::run` reads it there as `compose.set` reads the same words written into
//! the body (Decision 21's resulting-line check): refused in `compose.set`'s words, named for the
//! command, and everything put back. The picture's place in the editor (one U+FFFC) is no word
//! and is not read; a picture without a description, an ordinary description and the owner's own
//! pictures are not refused.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn message(body: &str) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Subject", "body": body})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

/// The body as the plain-text part says it: each picture as its description in brackets.
fn said(s: &Session) -> String {
    s.compose.as_ref().map(|c| c.body.text().to_plain_with(|id| c.pictures.iter().find(|p| p.id == id).map(|p| p.alt.clone()))).unwrap_or_default()
}

fn pictures(s: &Session) -> usize {
    s.compose.as_ref().map_or(0, |c| c.pictures.len())
}

fn refusal(v: Verdict) -> Option<String> {
    match v {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
}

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

fn img(alt: &str) -> String {
    format!("<img src=\"data:image/png;base64,{PNG}\" alt=\"{alt}\">")
}

/// The two routes of the security review, giving a picture the description `alt`.
fn routes(alt: &str) -> Vec<(&'static str, Vec<(&'static str, Value)>)> {
    vec![
        ("insert.picture alt", vec![("insert.picture", json!({"data": PNG, "alt": alt}))]),
        ("pasted <img alt>", vec![("compose.formatHtml", json!({})), ("edit.paste", json!({"html": img(alt)}))]),
    ]
}

#[test]
fn an_agents_look_alike_picture_description_is_refused_like_compose_set() {
    let mut rows = 0;
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for (label, list) in routes(LOOK) {
            // What the plain-text part would say after the same steps taken by the owner.
            let mut owner = message("Hello");
            for (id, p) in &list {
                owner.run(id, p).unwrap_or_else(|e| panic!("{label}: the owner's {id}: {e:?}"));
            }
            let result = said(&owner);
            assert!(result.contains(&format!("[{LOOK}]")), "{label}: the description is said: {result:?}");
            let mut s = message("Hello");
            let (last, lead) = list.split_last().expect("a route has a step");
            for (id, p) in lead {
                as_agent(&mut s, id, p, &allow).unwrap_or_else(|e| panic!("{label}: {id}: {e}"));
            }
            let why = refusal(agent::check(&s, "compose.set", &json!({"body": result}), &[])).expect("compose.set refuses the same words (control)");
            let expected = why.replace("`compose.set`", &format!("`{}`", last.0));
            let (compose, composing) = (s.compose.clone(), s.composing.clone());
            let got = as_agent(&mut s, last.0, &last.1, &allow);
            assert_eq!(got.err().as_deref(), Some(expected.as_str()), "{label} (allow {}): refused in compose.set's words", allow.len());
            assert!(s.compose == compose && s.composing == composing, "{label}: every message as it was");
            assert_eq!(pictures(&s), 0, "{label}: no picture left");
            rows += 1;
        }
    }
    assert_eq!(rows, 4);
}

#[test]
fn an_ordinary_description_or_none_runs() {
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        for alt in ["Company logo", "Caf\u{e9} terrace", ""] {
            for (label, list) in routes(alt) {
                let mut s = message("Hello");
                for (id, p) in &list {
                    as_agent(&mut s, id, p, &allow).unwrap_or_else(|e| panic!("{label} {alt:?}: {id}: {e}"));
                }
                assert_eq!(pictures(&s), 1, "{label} {alt:?}: the picture is in");
            }
        }
    }
}

/// The owner's own look-alike description is theirs: not read, and an agent writing elsewhere in
/// the message (a greeting above it) is not refused for it.
#[test]
fn the_owners_described_picture_is_not_read() {
    for (label, list) in routes(LOOK) {
        let mut s = message("Hello");
        for (id, p) in &list {
            s.run(id, p).unwrap_or_else(|e| panic!("{label}: {id}: {e:?}"));
        }
        if let Some(c) = s.compose.as_mut() {
            c.owner_changed = false;
        }
        assert!(said(&s).contains(LOOK), "{label}");
        let r = as_agent(&mut s, "compose.select", &json!({"from": 0, "to": 0}), &[])
            .and_then(|_| as_agent(&mut s, "compose.type", &json!({"text": "Hi Sam,\n\n"}), &[]));
        assert!(r.is_ok(), "{label}: {r:?}");
        assert!(said(&s).starts_with("Hi Sam,\n\n"), "{label}");
    }
}
