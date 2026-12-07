// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 4. Two things about `mailto:` links an agent's command writes or opens:
//! - a fragment (`#…`) is no part of the message a link starts, so a link that holds one is an
//!   ordinary link: nothing of who it writes to was left out (correctness review B1);
//! - an address can hold another behind a percent-encoded separator (`%2C`, `%3B`): a click on the
//!   link writes to both, so both are read; and a domain's labels joined by an ideographic or
//!   full-width full stop (U+3002, U+FF0E, U+FF61), which mail programs read as a dot, are read as
//!   labels (security review R3-N2b, its test k9).
//!
//! Three routes: an agent's Insert › Link, `signature.set`, and a forward of a message an agent's
//! command brought in whose HTML holds the link.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    match agent::check(s, id, p, &[]) {
        Verdict::Run => {}
        other => return Err(CmdError::Params(format!("gate: {other:?}"))),
    }
    s.agent = Some(Vec::new());
    let r = s.run(id, p);
    s.agent = None;
    r
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            out.push(if i <= chunk.len() { T[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// An agent's Insert › Link of `url` on words of a message being written.
fn linked(url: &str) -> (Session, Result<Value, CmdError>) {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Subject", "body": "Hello there"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    as_agent(&mut s, "compose.select", &json!({"from": 0, "to": 5})).expect("selected");
    let r = as_agent(&mut s, "compose.link", &json!({"url": url}));
    (s, r)
}

fn holds_link(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| c.body.text().paragraphs().iter().any(|p| p.runs.iter().any(|run| run.style.link.is_some())))
}

/// An agent's `signature.set` with a link to `url`: whether the gate refuses it.
fn signature_refused(url: &str) -> bool {
    let sig = json!({"name": "Work", "html": format!("<p><a href=\"{url}\">write to us</a></p>")});
    matches!(agent::check(&session(), "signature.set", &sig, &Class::ALL), Verdict::Refuse(_))
}

/// An agent's Forward of a message whose HTML holds a link to `url`, brought in by an agent's
/// command or by the owner.
fn forwarded(url: &str, by_agent: bool) -> Result<Value, CmdError> {
    let mut s = session();
    let html = format!("<p>Questions? <a href=\"{}\">Write to us</a>.</p>", url.replace('&', "&amp;"));
    let raw = format!(
        "From: Sam Lee <sam@a.example>\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Your order\r\nMessage-ID: <r4@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"
    );
    let p = json!({"name": "in.eml", "data": b64(raw.as_bytes())});
    let r = if by_agent { as_agent(&mut s, "file.import", &p) } else { s.run("file.import", &p) };
    let id = r.expect("imported")["ids"][0].as_u64().expect("an id");
    as_agent(&mut s, "mail.forward", &json!({"id": id}))
}

fn refused(r: &Result<Value, CmdError>) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains("won't write this"))
}

/// Ordinary links that hold a `#`: a fragment, and a `#` written as it is in a Subject.
const WITH_A_FRAGMENT: [&str; 4] = [
    "mailto:sam@example.org#top",
    "mailto:sam@example.org?subject=Ticket%20#123",
    "mailto:support@example.org?subject=Order#A-17&body=Hello",
    "mailto:sam@example.org#",
];

#[test]
fn an_agent_adds_a_mailto_link_that_holds_a_fragment() {
    for url in WITH_A_FRAGMENT {
        let (s, r) = linked(url);
        r.unwrap_or_else(|e| panic!("{url}: added: {e:?}"));
        assert!(holds_link(&s), "{url}: the link is there");
    }
}

#[test]
fn a_signature_keeps_a_mailto_link_that_holds_a_fragment() {
    for url in WITH_A_FRAGMENT {
        assert!(!signature_refused(url), "{url}: signature.set");
    }
}

#[test]
fn an_agent_brought_message_with_a_fragment_in_a_mailto_link_is_forwarded() {
    for url in WITH_A_FRAGMENT {
        let r = forwarded(url, true);
        assert!(r.is_ok(), "{url}: {r:?}");
    }
}

/// A fragment hides nothing: the address before it is read as in any link.
#[test]
fn a_look_alike_before_a_fragment_is_still_refused() {
    for url in ["mailto:billing@xn--paypa-vmc.com#top", "mailto:ok@example.org?cc=billing@xn--paypa-vmc.com#top"] {
        let (s, r) = linked(url);
        assert!(refused(&r), "{url}: {r:?}");
        assert!(!holds_link(&s), "{url}: no link is left");
        assert!(signature_refused(url), "{url}: signature.set");
    }
}

/// A look-alike written as `xn--…` before an encoded separator, another address after it.
const PACKED: [(&str, &str); 6] = [
    ("an encoded comma", "mailto:billing@xn--paypa-vmc.com%2Cok@example.org"),
    ("an encoded comma and space", "mailto:billing@xn--paypa-vmc.com%2C%20ok@example.org"),
    ("an encoded semicolon", "mailto:billing@xn--paypa-vmc.com%3Bok@example.org"),
    ("an encoded semicolon in to=", "mailto:?to=billing@xn--paypa-vmc.com%3Bok@example.org"),
    ("an encoded semicolon in cc=", "mailto:ok@example.org?cc=billing@xn--paypa-vmc.com%3B%20ok@example.org"),
    ("three packed, the look-alike in the middle", "mailto:ok@example.org%2Cbilling@xn--paypa-vmc.com%3Bok@example.net"),
];

/// k9 of the security review, by route: Insert › Link.
#[test]
fn an_address_behind_an_encoded_separator_is_read_in_a_link_an_agent_adds() {
    for (label, url) in PACKED {
        let (s, r) = linked(url);
        assert!(refused(&r), "{label}: compose.link {url}: {r:?}");
        assert!(!holds_link(&s), "{label}: no link is left");
    }
}

#[test]
fn an_address_behind_an_encoded_separator_is_read_in_a_signature() {
    for (label, url) in PACKED {
        assert!(signature_refused(url), "{label}: signature.set {url}");
    }
}

#[test]
fn an_address_behind_an_encoded_separator_is_read_in_an_agent_brought_message() {
    for (label, url) in PACKED {
        let r = forwarded(url, true);
        assert!(refused(&r), "{label}: mail.forward {url}: {r:?}");
        // The same message the owner brought in is the sender's: not read.
        let r = forwarded(url, false);
        assert!(r.is_ok(), "{label}: the owner's import: {r:?}");
    }
}

/// Labels joined by a full stop of another width: read as labels, written encoded or as it is.
fn dotted(dot: char) -> [String; 2] {
    let encoded: String = dot.to_string().bytes().map(|b| format!("%{b:02X}")).collect();
    [format!("mailto:billing@secure{encoded}xn--paypa-vmc.com"), format!("mailto:billing@secure{dot}xn--paypa-vmc.com")]
}

fn a_full_stop_of_another_width_is_read_as_a_dot(dot: char) {
    for url in dotted(dot) {
        let (s, r) = linked(&url);
        assert!(refused(&r), "compose.link {url}: {r:?}");
        assert!(!holds_link(&s), "{url}: no link is left");
        assert!(signature_refused(&url), "signature.set {url}");
    }
}

#[test]
fn an_ideographic_full_stop_joins_labels() {
    a_full_stop_of_another_width_is_read_as_a_dot('\u{3002}');
}

#[test]
fn a_fullwidth_full_stop_joins_labels() {
    a_full_stop_of_another_width_is_read_as_a_dot('\u{ff0e}');
}

#[test]
fn a_halfwidth_ideographic_full_stop_joins_labels() {
    a_full_stop_of_another_width_is_read_as_a_dot('\u{ff61}');
}

/// Ordinary addresses packed the same way are added as before, an ordinary international name
/// among them.
#[test]
fn ordinary_packed_addresses_are_added() {
    for url in [
        "mailto:sam@example.org%2Clin@example.org",
        "mailto:sam@example.org%2C%20lin@example.org",
        "mailto:sam@example.org%3Blin@example.org",
        "mailto:info@xn--mnchen-3ya.de%2Csam@example.org",
        "mailto:?to=%22Lee%2C%20Sam%22%20%3Csam@example.org%3E%3B%20lin@example.org",
        "mailto:?to=%22Info%22%20%3Cinfo@xn--mnchen-3ya.de%3E",
    ] {
        let (s, r) = linked(url);
        r.unwrap_or_else(|e| panic!("{url}: added: {e:?}"));
        assert!(holds_link(&s), "{url}: the link is there");
        assert!(!signature_refused(url), "{url}: signature.set");
        let r = forwarded(url, true);
        assert!(r.is_ok(), "{url}: mail.forward: {r:?}");
    }
}
