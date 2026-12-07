// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, security review N2: a `mailto:` link goes to every address it names, before its
//! `?` and after it (`to=`, `cc=`, `bcc=`), each as it reads once percent-decoded (RFC 6068). Each
//! is read by the host rule (S7): a domain written as `xn--…` as the letters it stands for, a
//! percent-encoded one as what it decodes to. The same rule reads a signature's links
//! (`signature.set`).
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

const LOOK_ALIKES: [(&str, &str); 8] = [
    ("to= after the ?", "mailto:?to=billing@xn--paypa-vmc.com"),
    ("cc= after the ?", "mailto:ok@example.org?cc=billing@xn--paypa-vmc.com"),
    ("bcc= after the ?", "mailto:ok@example.org?bcc=billing@xn--paypa-vmc.com"),
    ("a second address before the ?", "mailto:ok@example.org,billing@xn--paypa-vmc.com"),
    ("xn-- percent-encoded", "mailto:billing@%78n--paypa-vmc.com"),
    ("letters percent-encoded", "mailto:billing@paypa%C9%A1.com"),
    ("letters percent-encoded in cc=", "mailto:ok@example.org?subject=Hi&cc=billing@paypa%C9%A1.com"),
    ("the field name percent-encoded", "mailto:ok@example.org?%63c=billing@xn--paypa-vmc.com"),
];

/// k4 of the security review: every address of a `mailto:` link is read, decoded.
#[test]
fn every_address_of_a_mailto_link_is_read() {
    for (label, url) in LOOK_ALIKES {
        let (s, r) = linked(url);
        assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("won't write this")), "{label}: compose.link {url}: {r:?}");
        assert!(!holds_link(&s), "{label}: no link is left");
        assert!(signature_refused(url), "{label}: signature.set {url}");
    }
}

/// One address read wrongly fails by name: the query's, then the encoded domain.
#[test]
fn an_address_after_the_question_mark_is_read() {
    let (_, r) = linked("mailto:ok@example.org?cc=billing@xn--paypa-vmc.com");
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn a_percent_encoded_domain_is_read_as_it_decodes() {
    let (_, r) = linked("mailto:billing@%78n--paypa-vmc.com");
    assert!(r.is_err(), "xn-- behind an escape: {r:?}");
    let (_, r) = linked("mailto:billing@paypa%C9%A1.com");
    assert!(r.is_err(), "letters behind escapes: {r:?}");
}

/// Ordinary `mailto:` links are added as before: several addresses, a Subject and text, an
/// ordinary international name written either way.
#[test]
fn ordinary_mailto_links_are_added() {
    for url in [
        "mailto:sam@example.org",
        "mailto:sam@example.org,lin@example.org",
        "mailto:sam@example.org?subject=Hello%20there&body=See%20you%20soon",
        "mailto:sam@example.org?cc=lin@example.org&bcc=kit@example.org",
        "mailto:?to=sam@example.org",
        "mailto:info@xn--mnchen-3ya.de",
        "mailto:sam@example.org?cc=info@xn--mnchen-3ya.de",
        "mailto:sam%2Blists@example.org",
        "mailto:?to=%22Info%22%20%3Cinfo@xn--mnchen-3ya.de%3E",
        "MAILTO:sam@example.org?Subject=Hello",
    ] {
        let (s, r) = linked(url);
        r.unwrap_or_else(|e| panic!("{url}: added: {e:?}"));
        assert!(holds_link(&s), "{url}: the link is there");
        assert!(!signature_refused(url), "{url}: signature.set");
    }
}

/// A link that holds more than is read of it can't hide an address there: more addresses than a
/// field takes (200), or one longer than a header line (998 bytes). Each fits in a link the
/// program keeps (2,048 bytes), and the same link without the hidden address is refused too, for
/// what was left out of it can't be told.
#[test]
fn a_mailto_link_that_holds_more_than_is_read_is_refused() {
    let many: Vec<String> = (0..200).map(|n| format!("a{n}@b.cc")).collect();
    let behind_many = format!("mailto:{},billing@xn--paypa-vmc.com", many.join(","));
    let behind_long = format!("mailto:ok@example.org?cc={}@example.org,billing@xn--paypa-vmc.com", "a".repeat(1_000));
    let long_alone = format!("mailto:ok@example.org?cc={}@example.org", "a".repeat(1_000));
    for (label, url) in
        [("the 201st address", &behind_many), ("after an address too long to read", &behind_long), ("an address too long to read", &long_alone)]
    {
        assert!(url.len() < 2_048, "{label}: a link the program keeps ({})", url.len());
        let (s, r) = linked(url);
        assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("won't write this")), "{label}: {r:?}");
        assert!(!holds_link(&s), "{label}: no link is left");
        assert!(signature_refused(url), "{label}: signature.set");
    }
    // As many addresses as are read, all ordinary, are added.
    let few: Vec<String> = (0..150).map(|n| format!("a{n}@b.cc")).collect();
    let url = format!("mailto:{}", few.join(","));
    let (s, r) = linked(&url);
    r.unwrap_or_else(|e| panic!("150 addresses: added: {e:?}"));
    assert!(holds_link(&s));
}

/// A web address with percent escapes in its host is no link in this program: nobody's command
/// keeps one, so there is none for the host rule to read. Escapes after the host are the path's.
#[test]
fn a_web_address_with_escapes_in_its_host_is_never_kept() {
    for url in ["https://paypa%C9%A1.com/login", "https://%78n--paypa-vmc.com/login", "https://%78N--paypa-vmc.com:8443/login"] {
        let (s, r) = linked(url);
        assert!(r.is_err(), "{url}: {r:?}");
        assert!(!holds_link(&s), "{url}: no link is left");
        let mut owner = session();
        owner.run("mail.new", &json!({})).unwrap();
        owner.run("compose.set", &json!({"body": "Hello there"})).unwrap();
        owner.run("compose.select", &json!({"from": 0, "to": 5})).unwrap();
        assert!(owner.run("compose.link", &json!({"url": url})).is_err(), "{url}: the owner's command keeps none either");
    }
    for url in ["https://example.org/a%20b?q=%C3%A9", "https://example.org:8443/a%40b"] {
        let (s, r) = linked(url);
        r.unwrap_or_else(|e| panic!("{url}: added: {e:?}"));
        assert!(holds_link(&s), "{url}: the link is there");
        assert!(!signature_refused(url), "{url}: signature.set");
    }
}
