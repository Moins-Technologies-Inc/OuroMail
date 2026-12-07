// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! G4 (OuroMail #5): a picture's description is kept without U+FFFC (the editor's stand-in for a
//! picture), so the HTML part's `alt`, the plain-text part's `[description]` and what the agent
//! check reads are the same text. Synthetic text only.

use mailcraft_engine::{Session, sample};
use serde_json::json;

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// `insert.picture` and pasted `<img alt>` both keep the description without U+FFFC, and the
/// saved message's HTML and text carry none.
#[test]
fn a_description_is_kept_without_the_object_replacement_character() {
    for (label, id, p) in [
        ("insert.picture", "insert.picture", json!({"data": PNG, "alt": "Our\u{fffc} logo\u{fffc}", "at": 5})),
        ("pasted img", "edit.paste", json!({"html": format!("<p><img src=\"data:image/png;base64,{PNG}\" alt=\"Our\u{fffc} logo\u{fffc}\"></p>")})),
    ] {
        let mut s = session();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.set", &json!({"subject": "Logo", "body": "Hello"})).unwrap();
        s.run("compose.select", &json!({"from": 5, "to": 5})).unwrap();
        s.run(id, &p).unwrap_or_else(|e| panic!("{label}: {e:?}"));
        let c = s.compose.as_ref().expect("open");
        let alts: Vec<&str> = c.pictures.iter().map(|x| x.alt.as_str()).collect();
        assert_eq!(alts, ["Our logo"], "{label}: kept description");
        let d = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().expect("draft id");
        let m = s.mailbox.message(d).expect("the draft");
        let html = m.body.html.as_deref().unwrap_or("");
        assert!(html.contains("alt=\"Our logo\""), "{label}: HTML alt {html}");
        assert!(!html.contains('\u{fffc}') && !m.body.text.contains('\u{fffc}'), "{label}: no U+FFFC sent");
        assert!(m.body.text.contains("[Our logo]"), "{label}: text part {:?}", m.body.text);
    }
}

/// A signature's picture keeps its description without U+FFFC too (security review S6): put in a
/// new message and saved, its HTML and text carry none.
#[test]
fn a_signature_pictures_description_is_kept_without_it() {
    let mut s = session();
    s.run("signature.set", &json!({"name": "Work", "text": "Avery", "default": true})).unwrap();
    s.run("signature.picture.add", &json!({"name": "Work", "data": PNG, "alt": "\u{fffc}Logo\u{fffc}"})).unwrap();
    let sig = s.mailbox.signatures.iter().find(|x| x.name == "Work").expect("the signature");
    let alts: Vec<&str> = sig.pictures().iter().map(|p| p.alt.as_str()).collect();
    assert_eq!(alts, ["Logo"], "kept description");
    s.run("mail.new", &json!({"subject": "Hi", "body": "Hello"})).unwrap();
    let d = s.run("compose.saveDraft", &json!({})).unwrap()["draft"].as_u64().expect("draft id");
    let m = s.mailbox.message(d).expect("the draft");
    let html = m.body.html.as_deref().unwrap_or("");
    assert!(html.contains("alt=\"Logo\""), "HTML alt {html}");
    assert!(!html.contains('\u{fffc}') && !m.body.text.contains('\u{fffc}'), "no U+FFFC sent");
}
