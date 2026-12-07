// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 5. Three things about the addresses of a `mailto:` link an agent's command
//! writes or opens:
//! - an address that `Address::parse_list` reads no address out of (`a@host <>`: the text before
//!   the angle brackets is a name to it) still names a domain to the program that opens the link,
//!   so whatever stands behind an `@` is read as one (correctness review B2: eight forms that were
//!   refused before the addresses were split);
//! - the same for every `@` of an address, not its last one alone: two `@`, an address used as the
//!   name before another, two addresses with only a space, a tab or a line break between them
//!   (security review R4-S2);
//! - what stands behind a `#` is no part of the message for this program, but a program that
//!   keeps it writes to it, so a fragment that holds an `@` is refused (R4-S1).
//!
//! Three routes: an agent's Insert › Link, `signature.set` (its gate, and what a direct run
//! keeps), and a forward of a message an agent's command brought in whose HTML holds the link.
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

fn holds_link(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| c.body.text().paragraphs().iter().any(|p| p.runs.iter().any(|run| run.style.link.is_some())))
}

/// Whether the message being written holds a link, in its text or in the quoted original.
fn carries_link(s: &Session) -> bool {
    holds_link(s)
        || s.compose.as_ref().is_some_and(|c| {
            let quote = format!("{:?}", c.quote);
            quote.contains("href") || quote.contains("link: Some")
        })
}

/// An agent's Insert › Link of `url` on words of a message being written: what was kept, when
/// it wasn't refused.
fn link_kept(url: &str) -> Option<String> {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Subject", "body": "Hello there"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    as_agent(&mut s, "compose.select", &json!({"from": 0, "to": 5})).expect("selected");
    let r = as_agent(&mut s, "compose.link", &json!({"url": url}));
    (r.is_ok() || holds_link(&s)).then(|| format!("compose.link: {r:?}, a link is there: {}", holds_link(&s)))
}

/// An agent's `signature.set` with a link to `url`, through the gate and, where the gate refuses
/// it, run directly: how the signature kept then holds a link, when it does.
fn signature_kept(url: &str) -> Option<String> {
    let sig = json!({"name": "Round Five", "html": format!("<p><a href=\"{}\">write to us</a></p>", url.replace('&', "&amp;"))});
    let mut s = session();
    let gate = agent::check(&s, "signature.set", &sig, &Class::ALL);
    s.agent = Some(Class::ALL.to_vec());
    let r = s.run("signature.set", &sig);
    s.agent = None;
    let kept = s.mailbox.signatures.iter().find(|x| x.name == "Round Five")?;
    let linked = kept.body().paragraphs().iter().any(|p| p.runs.iter().any(|run| run.style.link.is_some()))
        || kept.html().is_some_and(|html| html.contains("href"));
    linked.then(|| {
        format!(
            "signature.set: the gate: {}, the run: {r:?}, kept with its link",
            if matches!(gate, Verdict::Refuse(_)) { "refuses" } else { "lets it run" }
        )
    })
}

/// An agent's Forward of a message whose HTML holds a link to `url`, brought in by an agent's
/// command or by the owner.
fn forwarded(url: &str, by_agent: bool) -> (Session, Result<Value, CmdError>) {
    let mut s = session();
    let html = format!("<p>Questions? <a href=\"{}\">Write to us</a>.</p>", url.replace('&', "&amp;"));
    let raw = format!(
        "From: Sam Lee <sam@a.example>\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Your order\r\nMessage-ID: <r5@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"
    );
    let p = json!({"name": "in.eml", "data": b64(raw.as_bytes())});
    let r = if by_agent { as_agent(&mut s, "file.import", &p) } else { s.run("file.import", &p) };
    let id = r.expect("imported")["ids"][0].as_u64().expect("an id");
    let r = as_agent(&mut s, "mail.forward", &json!({"id": id}));
    (s, r)
}

/// The same forward of an agent-brought message: what it carries, when it wasn't refused and the
/// forward holds a link.
fn forward_kept(url: &str) -> Option<String> {
    let (s, r) = forwarded(url, true);
    (r.is_ok() && carries_link(&s)).then(|| "mail.forward: opened, and the forward holds the link".to_string())
}

/// Every one of `forms` is refused on `route`.
fn all_refused(forms: &[(&str, String)], route: impl Fn(&str) -> Option<String>) {
    let kept: Vec<String> = forms.iter().filter_map(|(label, url)| route(url).map(|how| format!("{label}: {url}: {how}"))).collect();
    assert!(kept.is_empty(), "{} of {} not refused:\n{}", kept.len(), forms.len(), kept.join("\n"));
}

/// The look-alike of the correctness review's rows, and the security review's.
const LOOK: &str = "billing@xn--pypal-4ve.com";
const LOOK2: &str = "billing@xn--paypa-vmc.com";

/// B2: the eight forms `Address::parse_list` reads no address out of, or another one.
fn no_address_to_the_list_reader() -> Vec<(&'static str, String)> {
    vec![
        ("empty angle brackets after it", format!("mailto:{LOOK}%20%3C%3E")),
        ("the same without the space", format!("mailto:{LOOK}%3C%3E")),
        ("empty angle brackets before it", format!("mailto:%3C%3E%20{LOOK}")),
        ("a word in angle brackets after it", format!("mailto:{LOOK}%20%3Cx%3E")),
        ("a space in angle brackets after it", format!("mailto:{LOOK}%20%3C%20%3E")),
        ("in to=", format!("mailto:?to={LOOK}%20%3C%3E")),
        ("in cc=", format!("mailto:sam@example.org?cc={LOOK}%20%3C%3E")),
        ("packed behind an encoded comma", format!("mailto:sam@example.org%2C{LOOK}%20%3C%3E")),
    ]
}

#[test]
fn a_domain_behind_an_at_is_read_where_no_address_parses_in_a_link_an_agent_adds() {
    all_refused(&no_address_to_the_list_reader(), link_kept);
}

#[test]
fn a_domain_behind_an_at_is_read_where_no_address_parses_in_a_signature() {
    all_refused(&no_address_to_the_list_reader(), signature_kept);
}

#[test]
fn a_domain_behind_an_at_is_read_where_no_address_parses_in_an_agent_brought_message() {
    all_refused(&no_address_to_the_list_reader(), forward_kept);
    // The same message the owner brought in is the sender's: not read.
    for (label, url) in no_address_to_the_list_reader() {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: the owner's import: {r:?}");
    }
}

/// R4-S2: the look-alike is not behind the last `@` of what the list reader takes as one address.
fn not_behind_the_last_at() -> Vec<(&'static str, String)> {
    vec![
        ("two @, the second written encoded", "mailto:billing%40xn--paypa-vmc.com@example.org".to_string()),
        ("two @, the first written encoded", "mailto:billing@xn--paypa-vmc.com%40example.org".to_string()),
        ("an encoded # and a second @", "mailto:billing@xn--paypa-vmc.com%23@example.org".to_string()),
        ("used as the name before another address", format!("mailto:{LOOK2}%20%3Cok@example.org%3E")),
        ("after a quoted address", format!("mailto:%22%3Cok@example.org%3E%22%20{LOOK2}")),
        ("after a quote that never closes, in to=", format!("mailto:?to=%22{LOOK2},ok@example.org")),
        ("a space before the next address", format!("mailto:{LOOK2}%20ok@example.org")),
        ("a tab before the next address", format!("mailto:{LOOK2}%09ok@example.org")),
        ("a line break before the next address", format!("mailto:{LOOK2}%0D%0Aok@example.org")),
        ("in bcc=, a space before the next", format!("mailto:ok@example.org?bcc={LOOK2}%20ok@example.net")),
        ("behind a full-width @ (U+FF20)", "mailto:ok@example.org\u{ff20}xn--paypa-vmc.com".to_string()),
        ("behind a full-width @ written encoded", "mailto:ok@example.org%EF%BC%A0xn--paypa-vmc.com".to_string()),
    ]
}

#[test]
fn the_domain_behind_every_at_is_read_in_a_link_an_agent_adds() {
    all_refused(&not_behind_the_last_at(), link_kept);
}

#[test]
fn the_domain_behind_every_at_is_read_in_a_signature() {
    all_refused(&not_behind_the_last_at(), signature_kept);
}

#[test]
fn the_domain_behind_every_at_is_read_in_an_agent_brought_message() {
    all_refused(&not_behind_the_last_at(), forward_kept);
}

/// R4-S1: an address behind a `#`.
fn an_address_in_the_fragment() -> Vec<(&'static str, String)> {
    vec![
        ("a look-alike behind # and a comma", format!("mailto:ok@example.org#,{LOOK2}")),
        ("a cc= behind #", format!("mailto:ok@example.org#?cc={LOOK2}")),
        ("a cc= behind a # in the Subject", format!("mailto:ok@example.org?subject=Hi#&cc={LOOK2}")),
        ("a look-alike letter written encoded", "mailto:ok@example.org#,billing@paypa%C9%A1.com".to_string()),
        ("the @ written encoded", "mailto:ok@example.org#,billing%40xn--paypa-vmc.com".to_string()),
        ("nothing before the #", format!("mailto:#{LOOK2}")),
        ("an ordinary address behind #", "mailto:ok@example.org#lin@example.org".to_string()),
        ("a full-width @ (U+FF20) behind #", "mailto:ok@example.org#,billing\u{ff20}xn--paypa-vmc.com".to_string()),
        ("a full-width @ written encoded behind #", "mailto:ok@example.org#,billing%EF%BC%A0xn--paypa-vmc.com".to_string()),
        ("a small @ (U+FE6B) behind #", "mailto:ok@example.org#,billing\u{fe6b}xn--paypa-vmc.com".to_string()),
        ("a small @ written encoded behind #", "mailto:ok@example.org#,billing%ef%b9%abxn--paypa-vmc.com".to_string()),
    ]
}

#[test]
fn a_fragment_that_holds_an_at_is_refused_in_a_link_an_agent_adds() {
    all_refused(&an_address_in_the_fragment(), link_kept);
}

#[test]
fn a_fragment_that_holds_an_at_is_refused_in_a_signature() {
    all_refused(&an_address_in_the_fragment(), signature_kept);
}

#[test]
fn a_fragment_that_holds_an_at_is_refused_in_an_agent_brought_message() {
    all_refused(&an_address_in_the_fragment(), forward_kept);
    for (label, url) in an_address_in_the_fragment() {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: the owner's import: {r:?}");
    }
}

/// Ordinary links of the same shapes are added as before: an address with empty angle brackets,
/// an ordinary international name so written, an `@` inside a quoted name, two addresses, an
/// ordinary international name that ends where an angle bracket or a space follows it, and a
/// fragment with no `@` in it.
#[test]
fn ordinary_links_of_these_shapes_are_added() {
    for url in [
        "mailto:sam@example.org%20%3C%3E",
        "mailto:info@xn--mnchen-3ya.de%20%3C%3E",
        "mailto:%22sam@work%22%20%3Csam@example.org%3E",
        "mailto:Sam%20Lee%20%3Csam@example.org%3E,lin@example.org",
        "mailto:sam@example.org%20lin@example.org",
        "mailto:sam@example.org?cc=info@xn--mnchen-3ya.de%20%3Clin@example.org%3E",
        "mailto:info@example.xn--mnchen-3ya%3Clin@example.org%3E",
        "mailto:info@example.xn--mnchen-3ya%20lin@example.org",
        "mailto:sam@example.org#top",
        "mailto:sam@example.org?subject=Ticket%20#123",
    ] {
        assert!(link_kept(url).is_some(), "{url}: compose.link");
        assert!(signature_kept(url).is_some_and(|how| how.contains("lets it run")), "{url}: signature.set");
        let (s, r) = forwarded(url, true);
        assert!(r.is_ok() && carries_link(&s), "{url}: mail.forward: {r:?}");
    }
}
