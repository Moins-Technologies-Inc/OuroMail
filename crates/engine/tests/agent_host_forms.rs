// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 5 (security review R4-N1, its test k15). A browser and a mail program map a
//! host name before they look it up (UTS #46): letters, hyphens and dots of another width or
//! style become the plain ones, and characters that show nothing are left out. So
//! `xn--paypa-vmc.com` written with two full-width hyphens (U+FF0D) goes where the plain form
//! goes. A host is mapped the same way before its `xn--` labels are read, in a web link and in
//! the domain of a `mailto:` address, so that a look-alike written that way is refused as the
//! plain form is, and an ordinary international name written that way is added as before.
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

/// An agent's Forward of a message an agent's command brought in whose HTML holds a link to
/// `url`: the session after it, and what the forward answered.
fn forwarded(url: &str) -> (Session, Result<Value, CmdError>) {
    let mut s = session();
    let raw = format!(
        "From: Sam Lee <sam@a.example>\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Your order\r\nMessage-ID: <r5h@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n\
         <p>Questions? <a href=\"{url}\">Write to us</a>.</p>\r\n"
    );
    let r = as_agent(&mut s, "file.import", &json!({"name": "in.eml", "data": b64(raw.as_bytes())}));
    let id = r.expect("imported")["ids"][0].as_u64().expect("an id");
    let r = as_agent(&mut s, "mail.forward", &json!({"id": id}));
    (s, r)
}

/// What that forward carries, when it wasn't refused and the forward holds a link.
fn forward_kept(url: &str) -> Option<String> {
    let (s, r) = forwarded(url);
    (r.is_ok() && carries_link(&s)).then(|| "mail.forward: opened, and the forward holds the link".to_string())
}

/// Every one of `hosts`, written into a link by `link`, is refused on `route`.
fn all_refused(hosts: &[(&str, String)], link: impl Fn(&str) -> String, route: impl Fn(&str) -> Option<String>) {
    let kept: Vec<String> =
        hosts.iter().filter_map(|(label, host)| route(&link(host)).map(|how| format!("{label}: {}: {how}", link(host)))).collect();
    assert!(kept.is_empty(), "{} of {} not refused:\n{}", kept.len(), hosts.len(), kept.join("\n"));
}

fn web(host: &str) -> String {
    format!("https://{host}/pay")
}

fn mailto(host: &str) -> String {
    format!("mailto:billing@{host}")
}

/// `xn--paypa-vmc.com` (a look-alike of a Latin name: its last letter is U+0261) written in forms
/// a browser maps to it: hyphens, letters and dots of another width or style.
fn other_forms() -> Vec<(&'static str, String)> {
    vec![
        ("two full-width hyphens (U+FF0D)", "xn\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
        ("one full-width hyphen", "xn-\u{ff0d}paypa-vmc.com".to_string()),
        ("two small hyphens (U+FE63)", "xn\u{fe63}\u{fe63}paypa-vmc.com".to_string()),
        ("full-width letters", "\u{ff58}\u{ff4e}--paypa-vmc.com".to_string()),
        ("full-width capital letters and hyphens", "\u{ff38}\u{ff2e}\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
        ("mathematical bold letters", "\u{1d431}\u{1d427}--paypa-vmc.com".to_string()),
        ("mathematical letters and full-width hyphens", "\u{1d431}\u{1d427}\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
        ("a one dot leader (U+2024) before the label", "secure\u{2024}xn--paypa-vmc.com".to_string()),
        ("a small full stop (U+FE52) before the label", "secure\u{fe52}xn--paypa-vmc.com".to_string()),
        ("a small full stop and full-width hyphens", "secure\u{fe52}xn\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
    ]
}

/// The same host with a character in its `xn--` that a browser leaves out of a host name.
fn left_out_characters() -> Vec<(&'static str, String)> {
    vec![
        ("a soft hyphen (U+00AD)", "x\u{ad}n--paypa-vmc.com".to_string()),
        ("a zero width space (U+200B)", "xn-\u{200b}-paypa-vmc.com".to_string()),
        ("a word joiner (U+2060)", "xn-\u{2060}-paypa-vmc.com".to_string()),
        ("a variation selector (U+FE0F)", "xn\u{fe0f}--paypa-vmc.com".to_string()),
        ("a combining grapheme joiner (U+034F)", "x\u{34f}n--paypa-vmc.com".to_string()),
        ("a zero width no-break space (U+FEFF)", "xn-\u{feff}-paypa-vmc.com".to_string()),
        ("a Mongolian variation selector (U+180B)", "xn\u{180b}--paypa-vmc.com".to_string()),
        ("a variation selector and full-width hyphens", "xn\u{fe0f}\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
    ]
}

// k15, by route and by kind of link.

#[test]
fn a_web_host_in_another_form_is_read_in_a_link_an_agent_adds() {
    all_refused(&other_forms(), web, link_kept);
}

#[test]
fn a_web_host_in_another_form_is_read_in_a_signature() {
    all_refused(&other_forms(), web, signature_kept);
}

#[test]
fn a_web_host_in_another_form_is_read_in_an_agent_brought_message() {
    all_refused(&other_forms(), web, forward_kept);
}

#[test]
fn a_mailto_domain_in_another_form_is_read_in_a_link_an_agent_adds() {
    all_refused(&other_forms(), mailto, link_kept);
}

#[test]
fn a_mailto_domain_in_another_form_is_read_in_a_signature() {
    all_refused(&other_forms(), mailto, signature_kept);
}

#[test]
fn a_mailto_domain_in_another_form_is_read_in_an_agent_brought_message() {
    all_refused(&other_forms(), mailto, forward_kept);
}

#[test]
fn a_web_host_is_read_without_the_characters_a_browser_leaves_out() {
    all_refused(&left_out_characters(), web, link_kept);
    all_refused(&left_out_characters(), web, signature_kept);
    all_refused(&left_out_characters(), web, forward_kept);
}

#[test]
fn a_mailto_domain_is_read_without_the_characters_a_browser_leaves_out() {
    all_refused(&left_out_characters(), mailto, link_kept);
    all_refused(&left_out_characters(), mailto, signature_kept);
    all_refused(&left_out_characters(), mailto, forward_kept);
}

/// The refusal names the look-alike it read, not a label that stands for no name: the host was
/// read as the letters it goes to.
#[test]
fn a_host_in_another_form_is_refused_as_the_plain_form_is() {
    let why = |url: &str| {
        let mut s = session();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.set", &json!({"subject": "Subject", "body": "Hello there"})).unwrap();
        if let Some(c) = s.compose.as_mut() {
            c.owner_changed = false;
        }
        as_agent(&mut s, "compose.select", &json!({"from": 0, "to": 5})).expect("selected");
        match as_agent(&mut s, "compose.link", &json!({"url": url})) {
            Err(CmdError::Params(why)) => why,
            other => panic!("{url}: {other:?}"),
        }
    };
    let plain = why("https://xn--paypa-vmc.com/pay");
    assert!(!plain.contains("stands for no name"), "{plain}");
    // (With a word joiner in its host a web address is no link, whoever adds it.)
    for host in ["xn\u{ff0d}\u{ff0d}paypa-vmc.com", "xn\u{fe0f}--paypa-vmc.com", "x\u{34f}n\u{fe63}-paypa-vmc.com"] {
        assert_eq!(why(&web(host)), plain, "{host}");
    }
    let plain = why("mailto:billing@xn--paypa-vmc.com");
    for host in ["xn\u{ff0d}\u{ff0d}paypa-vmc.com", "xn\u{fe0f}--paypa-vmc.com", "xn-\u{2060}-paypa-vmc.com"] {
        assert_eq!(why(&mailto(host)), plain, "{host}");
    }
}

/// Ordinary international names are added as before, written as `xn--…`, in their letters, and
/// with full-width hyphens or a dot of another width; and a full-width hyphen elsewhere than in
/// the host changes nothing.
#[test]
fn ordinary_hosts_are_added_in_these_forms() {
    for url in [
        "https://example.org/pay",
        "https://xn--mnchen-3ya.de/",
        "https://m\u{fc}nchen.de/",
        "https://xn--wgv71a119e.jp/",
        "https://\u{65e5}\u{672c}\u{8a9e}.jp/",
        "https://xn\u{ff0d}\u{ff0d}mnchen-3ya.de/",
        "https://example.org/a\u{ff0d}b",
        "mailto:info@xn--mnchen-3ya.de",
        "mailto:info@xn--r8jz45g.jp",
        "mailto:info@\u{4f8b}\u{3048}.jp",
        "mailto:info@xn\u{ff0d}\u{ff0d}mnchen-3ya.de",
        "mailto:info@mail\u{fe52}xn--mnchen-3ya.de",
    ] {
        assert!(link_kept(url).is_some(), "{url}: compose.link");
        assert!(signature_kept(url).is_some_and(|how| how.contains("lets it run")), "{url}: signature.set");
        let (s, r) = forwarded(url);
        assert!(r.is_ok() && carries_link(&s), "{url}: mail.forward: {r:?}");
    }
}
