// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! F3 (OuroMail #5): the link addresses an agent's command adds to a message being written
//! (pasted HTML with `href`, Insert › Link, a link in a pasted table) are read as `signature.set`
//! already reads a signature's: each new address alone, as `compose.set` reads a line written
//! into an empty message, refused in its words named for the command, and put back. An address
//! counts as new when the message holds it more often after the command than before, so a copy
//! of the owner's own look-alike link is read too; the owner's links are not read for what the
//! agent writes beside them. The owner's own commands are not read.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK_URL: &str = "https://paypa\u{0261}.com/login";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// A message the owner wrote by script, `Hello`, that an agent may write in (#494 aside).
fn owner_message() -> Session {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Subject", "body": "Hello"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn refusal(v: Verdict) -> Option<String> {
    match v {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
}

/// Gate (with `allow`), then the run with `agent` set.
fn as_agent(s: &mut Session, id: &str, p: &Value, allow: &[Class]) -> Result<Value, CmdError> {
    match agent::check(s, id, p, allow) {
        Verdict::Run => {}
        other => panic!("{id}: the gate lets it run ({other:?})"),
    }
    s.agent = Some(allow.to_vec());
    let r = s.run(id, p);
    s.agent = None;
    r
}

/// What `compose.set`'s gate says of a Subject `text` in an empty message, named for `id`.
fn set_words(id: &str, text: &str) -> String {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": ""})).unwrap();
    refusal(agent::check(&s, "compose.set", &json!({"subject": text}), &[]))
        .map(|why| why.replace("`compose.set`", &format!("`{id}`")))
        .expect("compose.set refuses the same text (control)")
}

fn links(s: &Session) -> Vec<String> {
    let Some(c) = s.compose.as_ref() else { return Vec::new() };
    let json = serde_json::to_string(c.body.text()).unwrap_or_default();
    let mut out = Vec::new();
    let mut rest = json.as_str();
    while let Some(at) = rest.find("\"link\":\"") {
        let tail = rest.get(at + 8..).unwrap_or("");
        let end = tail.find('"').unwrap_or(tail.len());
        out.push(tail.get(..end).unwrap_or("").to_string());
        rest = tail.get(end..).unwrap_or("");
    }
    out
}

fn body(s: &Session) -> String {
    s.compose.as_ref().map(|c| serde_json::to_string(c.body.text()).unwrap_or_default()).unwrap_or_default()
}

/// The steps an agent takes to add a link, each ending in the command that adds it.
fn adds(url: &str) -> Vec<(&'static str, Vec<(&'static str, Value)>)> {
    vec![
        (
            "paste an <a href>",
            vec![("compose.select", json!({"from": 5, "to": 5})), ("edit.paste", json!({"html": format!("<p><a href=\"{url}\">our site</a></p>")}))],
        ),
        ("Insert > Link on a word", vec![("compose.select", json!({"from": 0, "to": 5})), ("compose.link", json!({"url": url}))]),
        (
            "paste a table with a link in a cell",
            vec![
                ("compose.select", json!({"from": 5, "to": 5})),
                ("edit.paste", json!({"html": format!("<table><tr><td><a href=\"{url}\">site</a></td><td>x</td></tr></table>")})),
            ],
        ),
    ]
}

/// A look-alike address added by an agent's command is refused in `compose.set`'s words for that
/// address alone, named for the command, and the message is left as it was. (A route that keeps
/// no such link for the owner either, as the HTML reader drops an `href` holding a direction
/// control, adds nothing to read: such a row only checks nothing was added.)
#[test]
fn a_link_address_an_agent_adds_is_read() {
    let mut rows = 0;
    let mut refused = 0;
    for url in [LOOK_URL, "https://example.org/\u{202e}gpj.exe", "mailto:billing@paypa\u{0261}.com"] {
        for (label, steps) in adds(url) {
            let mut owner = owner_message();
            for (id, p) in &steps {
                owner.run(id, p).unwrap_or_else(|e| panic!("{label}: the owner's {id}: {e:?}"));
            }
            if !links(&owner).iter().any(|l| l == url) {
                for allow in [Vec::new(), Class::ALL.to_vec()] {
                    let mut s = owner_message();
                    for (id, p) in &steps {
                        let _ = as_agent(&mut s, id, p, &allow);
                    }
                    assert!(!links(&s).iter().any(|l| l == url), "{label} {url:?}: nothing added");
                    rows += 1;
                }
                continue;
            }
            for allow in [Vec::new(), Class::ALL.to_vec()] {
                let mut s = owner_message();
                let (setup, last) = steps.split_at(steps.len() - 1);
                for (id, p) in setup {
                    as_agent(&mut s, id, p, &allow).unwrap_or_else(|e| panic!("{label}: {id}: {e:?}"));
                }
                let before = body(&s);
                let (id, p) = &last[0];
                match as_agent(&mut s, id, p, &allow) {
                    Err(CmdError::Params(why)) => assert_eq!(why, set_words(id, url), "{label} {url:?} (allow {})", allow.len()),
                    other => panic!("{label} {url:?} (allow {}): refused, got {other:?}", allow.len()),
                }
                assert_eq!(body(&s), before, "{label}: put back");
                rows += 1;
                refused += 1;
            }
        }
    }
    assert_eq!(rows, 18);
    assert!(refused >= 14, "rows refused: {refused}");
}

/// Ordinary addresses are added as before.
#[test]
fn ordinary_link_addresses_are_added() {
    for url in ["https://example.org/a?b=c", "mailto:sam@example.org", "tel:+15551234567", "https://docs.example.com/caf%C3%A9"] {
        for (label, steps) in adds(url) {
            let mut s = owner_message();
            for (id, p) in &steps {
                as_agent(&mut s, id, p, &[]).unwrap_or_else(|e| panic!("{label} {url:?}: {id}: {e:?}"));
            }
            assert!(links(&s).iter().any(|l| l == url), "{label} {url:?}: added ({:?})", links(&s));
        }
    }
}

/// The owner's own look-alike link stays theirs: an agent's greeting beside it runs; a copy of it
/// the agent pastes is new and is read.
#[test]
fn the_owners_link_is_not_read_but_a_copy_of_it_is() {
    let mut s = owner_message();
    s.run("compose.select", &json!({"from": 5, "to": 5})).unwrap();
    s.run("edit.paste", &json!({"html": format!("<p><a href=\"{LOOK_URL}\">pay here</a></p>")})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    assert_eq!(links(&s).iter().filter(|l| *l == LOOK_URL).count(), 1);
    as_agent(&mut s, "compose.select", &json!({"from": 0, "to": 0}), &[]).unwrap();
    as_agent(&mut s, "compose.type", &json!({"text": "Hi Sam,\n"}), &[]).unwrap_or_else(|e| panic!("a greeting above the owner's link runs: {e:?}"));
    let before = body(&s);
    let r = as_agent(&mut s, "edit.paste", &json!({"html": format!("<p><a href=\"{LOOK_URL}\">again</a></p>")}), &[]);
    assert!(matches!(r, Err(CmdError::Params(_))), "a copy of the owner's look-alike link is read: {r:?}");
    assert_eq!(body(&s), before);
}

/// The owner's own commands add what they add.
#[test]
fn the_owners_links_are_not_read() {
    for (label, steps) in adds(LOOK_URL) {
        let mut s = owner_message();
        for (id, p) in &steps {
            s.run(id, p).unwrap_or_else(|e| panic!("{label}: {id}: {e:?}"));
        }
        assert!(links(&s).iter().any(|l| l == LOOK_URL), "{label}");
    }
}

/// A message the owner wrote by script with `html` in it, which an agent may write in.
fn owner_links(html: &str) -> Session {
    let mut s = owner_message();
    s.run("compose.select", &json!({"from": 0, "to": 5})).unwrap();
    s.run("edit.paste", &json!({"html": html})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

/// The agent selects the whole text and pastes `html` over it.
fn paste_over(s: &mut Session, html: &str) -> Result<Value, CmdError> {
    let len = s.compose.as_ref().map(|c| c.body.plain().chars().count()).unwrap_or(0);
    as_agent(s, "compose.select", &json!({"from": 0, "to": len}), &[]).unwrap();
    as_agent(s, "edit.paste", &json!({"html": html}), &[])
}

/// The owner's look-alike link on "pay here" and an ordinary one on "Unsubscribe": a paste that
/// swaps them, moves the look-alike onto other words, copies it, or puts another look-alike in the
/// ordinary one's place is refused and put back (security review S5): a link is the owner's only
/// on the words it was on.
#[test]
fn a_link_moved_onto_other_words_is_read() {
    let owner = format!("<p>Hello</p><p><a href=\"{LOOK_URL}\">pay here</a></p><p><a href=\"https://example.org/unsub\">Unsubscribe</a></p>");
    let cases = [
        ("swap", format!("<p>Hello</p><p><a href=\"https://example.org/unsub\">pay here</a></p><p><a href=\"{LOOK_URL}\">Unsubscribe</a></p>")),
        (
            "move onto Hello",
            format!("<p><a href=\"{LOOK_URL}\">Hello</a></p><p>pay here</p><p><a href=\"https://example.org/unsub\">Unsubscribe</a></p>"),
        ),
        (
            "one more copy",
            format!(
                "<p><a href=\"{LOOK_URL}\">Hello</a></p><p><a href=\"{LOOK_URL}\">pay here</a></p><p><a href=\"https://example.org/unsub\">Unsubscribe</a></p>"
            ),
        ),
        (
            "another look-alike",
            format!("<p>Hello</p><p><a href=\"{LOOK_URL}\">pay here</a></p><p><a href=\"https://p\u{0430}ypal.com/\">Unsubscribe</a></p>"),
        ),
    ];
    for (label, html) in cases {
        let mut s = owner_links(&owner);
        assert!(links(&s).iter().any(|l| l == LOOK_URL), "{label}: the owner's link is there");
        let before = body(&s);
        let r = paste_over(&mut s, &html);
        assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("`edit.paste`")), "{label}: {r:?}");
        assert_eq!(body(&s), before, "{label}: put back");
    }
}

/// The owner's links reused as they were run: the same text pasted over itself, an ordinary link
/// of the owner's put on new words too, and the owner's two ordinary links swapped (an address an
/// agent may add anyway). Each pairing that changed is read, and ordinary addresses pass.
#[test]
fn the_owners_links_reused_as_they_were_run() {
    let look = format!("<p>Hello</p><p><a href=\"{LOOK_URL}\">pay here</a></p><p><a href=\"https://example.org/unsub\">Unsubscribe</a></p>");
    let mut s = owner_links(&look);
    paste_over(&mut s, &look).unwrap_or_else(|e| panic!("the same text again: {e:?}"));
    assert_eq!(links(&s).iter().filter(|l| *l == LOOK_URL).count(), 1);
    let plain = "<p>Hello</p><p><a href=\"https://example.org/plan\">the plan</a></p><p><a href=\"https://example.org/unsub\">Unsubscribe</a></p>";
    let mut s = owner_links(plain);
    let reuse = "<p>Hello, <a href=\"https://example.org/plan\">see here</a></p><p><a href=\"https://example.org/plan\">the plan</a></p><p><a href=\"https://example.org/unsub\">Unsubscribe</a></p>";
    paste_over(&mut s, reuse).unwrap_or_else(|e| panic!("an ordinary link on new words: {e:?}"));
    let mut s = owner_links(plain);
    let swapped = "<p>Hello</p><p><a href=\"https://example.org/unsub\">the plan</a></p><p><a href=\"https://example.org/plan\">Unsubscribe</a></p>";
    paste_over(&mut s, swapped).unwrap_or_else(|e| panic!("two ordinary links swapped: {e:?}"));
}

/// Where a link goes is its host (security review S7): a host label written in Punycode is read as
/// the letters it stands for, so a look-alike written that way is refused as the same look-alike
/// in letters is; a label that stands for nothing is refused; so is an address with a name and an
/// `@` before its host, which goes to the host after the `@`. By every route that adds a link.
#[test]
fn a_host_written_to_read_otherwise_is_refused() {
    let mut refused = 0;
    for url in [
        "https://xn--paypa-vmc.com/login",
        "https://xn--pypal-4ve.com/",
        "HTTPS://XN--PAYPA-VMC.COM/",
        "https://xn--.example.org/",
        "https://paypal.com@evil.example/login",
        "https://sam@example.org/plan",
        "https://paypal.com%40evil.example/",
        "https:\\\\paypal.com@evil.example/",
        "ftp://paypal.com@evil.example/",
        "mailto:billing@xn--paypa-vmc.com",
    ] {
        for (label, steps) in adds(url) {
            let mut owner = owner_message();
            for (id, p) in &steps {
                let _ = owner.run(id, p);
            }
            let kept = links(&owner).iter().any(|l| l == url);
            let mut s = owner_message();
            let (setup, last) = steps.split_at(steps.len() - 1);
            for (id, p) in setup {
                as_agent(&mut s, id, p, &[]).unwrap_or_else(|e| panic!("{label}: {id}: {e:?}"));
            }
            let before = body(&s);
            let (id, p) = &last[0];
            let r = as_agent(&mut s, id, p, &[]);
            if kept {
                assert!(matches!(&r, Err(CmdError::Params(why)) if why.contains("won't write this")), "{label} {url:?}: {r:?}");
                refused += 1;
            }
            assert!(!links(&s).iter().any(|l| l == url), "{label} {url:?}: not added");
            if r.is_err() {
                assert_eq!(body(&s), before, "{label} {url:?}: put back");
            }
        }
    }
    assert!(refused >= 12, "rows refused: {refused}");
}

/// `signature.set` reads the addresses it adds the same way.
#[test]
fn signature_set_reads_hosts_the_same_way() {
    let s = session();
    for url in ["https://xn--paypa-vmc.com/login", "https://paypal.com@evil.example/"] {
        let p = json!({"name": "Work", "html": format!("<p><a href=\"{url}\">site</a></p>")});
        let why = refusal(agent::check(&s, "signature.set", &p, &Class::ALL)).unwrap_or_else(|| panic!("{url}: refused"));
        assert!(why.contains("`signature.set` won't write this"), "{url}: {why}");
    }
    let p = json!({"name": "Work", "html": "<p><a href=\"https://xn--mnchen-3ya.de/\">site</a></p>"});
    assert!(refusal(agent::check(&s, "signature.set", &p, &Class::ALL)).is_none(), "an ordinary international host");
}

/// Ordinary hosts are added as before: an international name in Punycode or in letters, an `@`
/// after the host (in the query), a `mailto:` address, one with an international domain.
#[test]
fn ordinary_hosts_are_added() {
    for url in ["https://xn--mnchen-3ya.de/", "https://m\u{fc}nchen.de/", "https://example.org/a?b=c@d", "mailto:sam@xn--mnchen-3ya.de"] {
        for (label, steps) in adds(url) {
            let mut owner = owner_message();
            for (id, p) in &steps {
                owner.run(id, p).unwrap_or_else(|e| panic!("{label}: the owner's {id}: {e:?}"));
            }
            let mut s = owner_message();
            for (id, p) in &steps {
                as_agent(&mut s, id, p, &[]).unwrap_or_else(|e| panic!("{label} {url:?}: {id}: {e:?}"));
            }
            assert_eq!(links(&s), links(&owner), "{label} {url:?}: as the owner's");
        }
    }
}
