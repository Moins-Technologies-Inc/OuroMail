// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 6 (security review R5-N1). An address may hold white space and comments
//! around its `@` (RFC 5322 CFWS: a space, a tab, a folded line break, `(…)`, also one inside
//! another), and a program that follows the standard writes to the domain behind them:
//! `billing@ xn--…` and `billing@(x)xn--…` go to the `xn--` domain. So what stands behind an `@`
//! of a `mailto:` link is read as a domain from where its white space and comments end, and a
//! look-alike written `xn--…` there is refused as it is right behind the `@`.
//!
//! Also here: a domain behind a quoted label is mapped before it is read (R5-S1), and a comment
//! right behind an ordinary domain ends it (R5-S2).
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

/// The look-alike of the security review's rows: it stands for `paypal.com` with a Cyrillic
/// letter (U+0430) for its first `a`.
const DOMAIN: &str = "xn--pypal-4ve.com";
/// The same with full-width hyphens (U+FF0D), as they are and written encoded.
const WIDE: &str = "xn\u{ff0d}\u{ff0d}pypal-4ve.com";
const WIDE_ENCODED: &str = "xn%EF%BC%8D%EF%BC%8Dpypal-4ve.com";

/// R5-N1: white space or a comment stands between an `@` and the domain `d`.
fn behind_white_space_or_a_comment(d: &str) -> Vec<(&'static str, String)> {
    vec![
        ("a space after the @", format!("mailto:billing@%20{d}")),
        ("a space on both sides of the @", format!("mailto:billing%20@%20{d}")),
        ("a tab after the @", format!("mailto:billing@%09{d}")),
        ("a folded line break after the @", format!("mailto:billing@%0D%0A%20{d}")),
        ("a comment after the @", format!("mailto:billing@(x){d}")),
        ("a comment written encoded", format!("mailto:billing@%28x%29{d}")),
        ("a comment in a comment", format!("mailto:billing@((x)){d}")),
        ("two comments", format!("mailto:billing@(x)(y){d}")),
        ("a comment, then a space", format!("mailto:billing@(x)%20{d}")),
        ("a space, then a comment", format!("mailto:billing@%20(x){d}")),
        ("a comment that holds a bracket behind a backslash", format!("mailto:billing@(x%5C)y){d}")),
        ("a comment that never closes", format!("mailto:billing@({d}")),
        ("a comment in one that never closes", format!("mailto:billing@((x){d}")),
        ("in angle brackets", format!("mailto:%3Cbilling@%20{d}%3E")),
        ("a name, then angle brackets", format!("mailto:Bill%20%3Cbilling@%20{d}%3E")),
        ("in to=", format!("mailto:?to=billing@%20{d}")),
        ("in cc=, behind a comment", format!("mailto:sam@example.org?cc=billing@(x){d}")),
        ("in bcc=, behind a tab", format!("mailto:sam@example.org?bcc=billing@%09{d}")),
        ("packed behind an encoded comma", format!("mailto:ok@example.org%2Cbilling@%20{d}")),
    ]
}

/// The rows in each of the three ways the domain is written.
fn every_form() -> Vec<(&'static str, String)> {
    [DOMAIN, WIDE, WIDE_ENCODED].into_iter().flat_map(behind_white_space_or_a_comment).collect()
}

#[test]
fn a_domain_behind_white_space_or_a_comment_is_read_in_a_link_an_agent_adds() {
    all_refused(&every_form(), link_kept);
}

#[test]
fn a_domain_behind_white_space_or_a_comment_is_read_in_a_signature() {
    all_refused(&every_form(), signature_kept);
}

#[test]
fn a_domain_behind_white_space_or_a_comment_is_read_in_an_agent_brought_message() {
    all_refused(&every_form(), forward_kept);
    // The same message the owner brought in is the sender's: not read.
    for (label, url) in behind_white_space_or_a_comment(DOMAIN) {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: the owner's import: {r:?}");
    }
}

/// R5-S1: a domain the list reader keeps whole (a quoted label before the look-alike's) is mapped
/// before its `xn--` labels are read, so full-width hyphens are hyphens there too.
fn behind_a_quoted_label() -> Vec<(&'static str, String)> {
    vec![
        ("a quoted label with a space", "mailto:billing@%22x%20y%22.xn\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
        ("a quoted label with an @", "mailto:billing@%22@%22.xn\u{ff0d}\u{ff0d}paypa-vmc.com".to_string()),
    ]
}

#[test]
fn a_domain_behind_a_quoted_label_is_mapped_before_it_is_read() {
    all_refused(&behind_a_quoted_label(), link_kept);
    all_refused(&behind_a_quoted_label(), signature_kept);
    all_refused(&behind_a_quoted_label(), forward_kept);
}

/// Each of `urls` is added on all three routes.
fn all_added(urls: &[&str]) {
    for url in urls {
        assert!(link_kept(url).is_some(), "{url}: compose.link");
        assert!(signature_kept(url).is_some_and(|how| how.contains("lets it run")), "{url}: signature.set");
        let (s, r) = forwarded(url, true);
        assert!(r.is_ok() && carries_link(&s), "{url}: mail.forward: {r:?}");
    }
}

/// Ordinary links of the same shapes are added as before: a space after the `@` of an ordinary
/// address, and a comment right behind an ordinary international name (R5-S2: the comment ends
/// the domain, it is no part of the name).
#[test]
fn ordinary_links_with_white_space_or_a_comment_are_added() {
    all_added(&["mailto:sam@%20example.org", "mailto:info@xn--mnchen-3ya.de(Office)"]);
}

/// An ordinary international name behind white space or a comment is read as its letters, and
/// added as it is right behind the `@`.
#[test]
fn an_ordinary_international_name_behind_white_space_or_a_comment_is_added() {
    all_added(&[
        "mailto:sam@(home)example.org",
        "mailto:info@%20xn--mnchen-3ya.de",
        "mailto:info@(Office)xn--mnchen-3ya.de",
        "mailto:info@%09xn--mnchen-3ya.de(Office)",
    ]);
}

/// Round 7 (R6-N2, R6-C3): white space and comments may stand anywhere in a domain, not only
/// right behind the `@` (RFC 5322 lets them stand around each dot), and a comment may hold a
/// comma, at which this program's link reader would otherwise part the address in two. The
/// look-alike label behind them is read all the same.
fn behind_a_comma_in_a_comment_or_beside_a_dot(d: &str) -> Vec<(&'static str, String)> {
    vec![
        ("a comma in a comment", format!("mailto:billing@(,){d}")),
        ("a comma and a space in a comment", format!("mailto:billing@(a,%20b){d}")),
        ("a comma in a comment in a comment", format!("mailto:billing@((,)){d}")),
        ("a comma in a comment, in angle brackets", format!("mailto:%3Cbilling@(,){d}%3E")),
        ("a comma written encoded in a comment, in to=", format!("mailto:?to=billing@(%2C){d}")),
        ("a comma in a comment, in to=", format!("mailto:?to=billing@(,){d}")),
        ("a comma in a comment, in cc=", format!("mailto:sam@example.org?cc=billing@(,){d}")),
        ("a comma in a comment, in bcc=", format!("mailto:sam@example.org?bcc=billing@(x,y){d}")),
        ("a comma in a comment, packed behind an encoded comma", format!("mailto:ok@example.org%2Cbilling@(,){d}")),
        ("a comma in a comment, a comment behind the domain", format!("mailto:billing@(,){d}(Office)")),
        ("two commas in a comment", format!("mailto:billing@(,,){d}")),
        ("a space on both sides of a dot", format!("mailto:billing@x%20.%20{d}")),
        ("a space on both sides of a dot, in to=", format!("mailto:?to=billing@mail%20.%20{d}")),
        ("a comment after a dot", format!("mailto:billing@mail.(x){d}")),
        ("a comment after a dot, a label that reads as a name", format!("mailto:billing@paypal.(c){d}")),
        ("a space after a dot", format!("mailto:billing@mail.%20{d}")),
        ("a tab after a dot", format!("mailto:billing@mail.%09{d}")),
        ("a folded line break after a dot", format!("mailto:billing@mail.%0D%0A%20{d}")),
        ("a comment in a comment after a dot", format!("mailto:billing@mail.((x)){d}")),
        ("a comment after the @ and after a dot", format!("mailto:billing@(x)mail.(y){d}")),
        ("a comment after a dot, in angle brackets", format!("mailto:Bill%20%3Cbilling@mail.(x){d}%3E")),
        ("a comment after a dot, in cc=", format!("mailto:sam@example.org?cc=billing@mail.(x){d}")),
        ("a comment that never closes after a dot", format!("mailto:billing@mail.({d}")),
        ("a comment with a comma after a dot", format!("mailto:billing@mail.(a,b){d}")),
        // (An `@` of another width is one to a program that maps the address first.)
        ("a comma in a comment behind a full-width @", format!("mailto:billing%EF%BC%A0(,){d}")),
        ("a space on both sides of a dot behind a small @", format!("mailto:billing%EF%B9%ABmail%20.%20{d}")),
    ]
}

/// The round-7 rows in each of the three ways the domain is written.
fn every_round_7_form() -> Vec<(&'static str, String)> {
    [DOMAIN, WIDE, WIDE_ENCODED].into_iter().flat_map(behind_a_comma_in_a_comment_or_beside_a_dot).collect()
}

#[test]
fn a_domain_behind_a_comma_in_a_comment_or_beside_a_dot_is_read_in_a_link_an_agent_adds() {
    all_refused(&every_round_7_form(), link_kept);
}

#[test]
fn a_domain_behind_a_comma_in_a_comment_or_beside_a_dot_is_read_in_a_signature() {
    all_refused(&every_round_7_form(), signature_kept);
}

#[test]
fn a_domain_behind_a_comma_in_a_comment_or_beside_a_dot_is_read_in_an_agent_brought_message() {
    all_refused(&every_round_7_form(), forward_kept);
    // The same message the owner brought in is the sender's: not read.
    for (label, url) in behind_a_comma_in_a_comment_or_beside_a_dot(DOMAIN) {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: the owner's import: {r:?}");
    }
}

/// Ordinary addresses of the same shapes are added as before: a comma in a comment, white space
/// or a comment beside a dot, before an ordinary name and before an ordinary international one
/// (read as its letters).
#[test]
fn ordinary_links_with_a_comma_in_a_comment_or_white_space_beside_a_dot_are_added() {
    all_added(&[
        "mailto:sam@(home,%20office)example.org",
        "mailto:sam@(,)example.org?cc=kim@example.org",
        "mailto:sam@mail.%20example.org",
        "mailto:sam@mail.(x)example.org",
        "mailto:info@mail.(x)xn--mnchen-3ya.de",
        "mailto:info@mail.%20xn--mnchen-3ya.de",
        "mailto:info@(Office,%20Munich)xn--mnchen-3ya.de",
        "mailto:sam@example.org,kim@example.org%20(Sales,%20EMEA)",
    ]);
}
