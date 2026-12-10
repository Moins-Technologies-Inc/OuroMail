// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 10 (R7-C2 Option A): every `xn--` label standing anywhere in a decoded,
//! host-mapped `mailto:` recipient line (`To`, `Cc`, `Bcc`) is checked as a Punycode host label,
//! regardless of quotes, comments, brackets or backslashes around it.
//!
//! Covers R7-C2 quoted-bracket shapes, R7-S1 backslash and `[xn--…]` domain-literal shapes,
//! full-width hyphen / percent-encoded / uppercase `XN--` variants, invalid Punycode, single-label
//! look-alike scripts, a look-alike after an ordinary `xn--` label in the same line, and ordinary
//! international / CJK / non-label controls across Insert › Link, `signature.set` and Forward of
//! an agent-brought message.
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
            out.push(if i <= chunk.len() { T[((n >> (18 - 6 * i)) % 64) as usize] as char } else { '=' });
        }
    }
    out
}

fn holds_link(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| c.body.text().paragraphs().iter().any(|p| p.runs.iter().any(|run| run.style.link.is_some())))
}

fn carries_link(s: &Session) -> bool {
    holds_link(s)
        || s.compose.as_ref().is_some_and(|c| {
            let quote = format!("{:?}", c.quote);
            quote.contains("href") || quote.contains("link: Some")
        })
}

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

fn signature_kept(url: &str) -> Option<String> {
    let sig = json!({"name": "Round Ten", "html": format!("<p><a href=\"{}\">write to us</a></p>", url.replace('&', "&amp;"))});
    let mut s = session();
    let gate = agent::check(&s, "signature.set", &sig, &Class::ALL);
    s.agent = Some(Class::ALL.to_vec());
    let r = s.run("signature.set", &sig);
    s.agent = None;
    let kept = s.mailbox.signatures.iter().find(|x| x.name == "Round Ten")?;
    let linked = kept.body().paragraphs().iter().any(|p| p.runs.iter().any(|run| run.style.link.is_some()))
        || kept.html().is_some_and(|html| html.contains("href"));
    linked.then(|| {
        format!(
            "signature.set: the gate: {}, the run: {r:?}, kept with its link",
            if matches!(gate, Verdict::Refuse(_)) { "refuses" } else { "lets it run" }
        )
    })
}

fn forwarded(url: &str, by_agent: bool) -> (Session, Result<Value, CmdError>) {
    let mut s = session();
    let html = format!("<p>Questions? <a href=\"{}\">Write to us</a>.</p>", url.replace('&', "&amp;"));
    let raw = format!(
        "From: Sam Lee <sam@a.example>\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Your order\r\nMessage-ID: <r10@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"
    );
    let p = json!({"name": "in.eml", "data": b64(raw.as_bytes())});
    let r = if by_agent { as_agent(&mut s, "file.import", &p) } else { s.run("file.import", &p) };
    let id = r.expect("imported")["ids"][0].as_u64().expect("an id");
    let r = as_agent(&mut s, "mail.forward", &json!({"id": id}));
    (s, r)
}

fn forward_kept(url: &str) -> Option<String> {
    let (s, r) = forwarded(url, true);
    (r.is_ok() && carries_link(&s)).then(|| "mail.forward: opened, and the forward holds the link".to_string())
}

fn all_refused(forms: &[(String, String)], route: impl Fn(&str) -> Option<String>) {
    let kept: Vec<String> = forms.iter().filter_map(|(label, url)| route(url).map(|how| format!("{label}: {url}: {how}"))).collect();
    assert!(kept.is_empty(), "{} of {} not refused:\n{}", kept.len(), forms.len(), kept.join("\n"));
}

fn all_added(urls: &[(&str, String)]) {
    for (label, url) in urls {
        assert!(link_kept(url).is_some(), "{label} ({url}): compose.link");
        assert!(signature_kept(url).is_some_and(|how| how.contains("lets it run")), "{label} ({url}): signature.set");
        let (s, r) = forwarded(url, true);
        assert!(r.is_ok() && carries_link(&s), "{label} ({url}): mail.forward: {r:?}");
    }
}

/// Percent-encode URL/HTML delimiters while leaving already-encoded `%XX` sequences intact.
fn pe(text: &str) -> String {
    text.replace(' ', "%20").replace('"', "%22").replace('<', "%3C").replace('>', "%3E").replace('\\', "%5C").replace('[', "%5B").replace(']', "%5D")
}

/// Place `text` on every `mailto:` recipient field: path, `to=`, `cc=`, and `bcc=`.
fn in_every_field(label: &str, text: &str) -> Vec<(String, String)> {
    let enc = pe(text);
    let q = enc.replace(',', "%2C");
    vec![
        (format!("{label} [path]"), format!("mailto:{enc}")),
        (format!("{label} [to=]"), format!("mailto:?to={q}")),
        (format!("{label} [cc=]"), format!("mailto:sam@example.org?cc={q}")),
        (format!("{label} [bcc=]"), format!("mailto:sam@example.org?bcc={q}")),
    ]
}

const LOOK: &str = "xn--pypal-4ve.com";
const LOOK_LATIN: &str = "xn--paypa-vmc.com";
const LOOK_WIDE: &str = "xn\u{ff0d}\u{ff0d}pypal-4ve.com";
const LOOK_WIDE_ENC: &str = "xn%EF%BC%8D%EF%BC%8Dpypal-4ve.com";
const LOOK_PCT: &str = "%78n--pypal-4ve.com";
const LOOK_UPPER: &str = "XN--PYPAL-4VE.com";
const LOOK_MIXED: &str = "Xn--pypal-4ve.com";
const INVALID_PUNY: &str = "xn--invalid---.com";
const BARE_XN: &str = "xn--.com";

/// R7-C2: all four quoted-bracket shapes across path, `to=`, `cc=`, and `bcc=`.
fn quoted_bracket_forms(d: &str) -> Vec<(String, String)> {
    let shapes = [
        ("qb-comment-dot", format!("\"(\" <billing@mail.(x){d}>, \")\" <sam@example.org>")),
        ("qb-space-dot", format!("\"(\" <billing@mail . {d}>, \")\" <sam@example.org>")),
        ("qb-named-pair", format!("\"Billing (\" <billing@mail.(x){d}>, \"Sam :)\" <sam@example.org>")),
        ("qb-local-parts", format!("\"(\"@example.org, billing@mail.(x){d}, \")\"@example.org")),
    ];
    shapes.into_iter().flat_map(|(name, text)| in_every_field(name, &text)).collect()
}

/// R7-S1: backslash-before-bracket and `[xn--…]` domain-literal shapes across path, `to=`, `cc=`, `bcc=`.
fn r7_s1_forms(tag: &str, d: &str) -> Vec<(String, String)> {
    let shapes = [
        (format!("{tag}/bs-comment"), format!("billing@\\(x){d}")),
        (format!("{tag}/open-bs-open"), format!("billing@(\\{d}").replace("(\\", "(\\(")),
        (format!("{tag}/domain-literal"), format!("billing@[{d}]")),
    ];
    shapes.into_iter().flat_map(|(name, text)| in_every_field(&name, &text)).collect()
}

#[test]
fn quoted_bracket_look_alikes_are_refused_in_a_link_an_agent_adds() {
    let forms: Vec<_> = [LOOK, LOOK_WIDE, LOOK_WIDE_ENC, LOOK_PCT, LOOK_UPPER, LOOK_MIXED].into_iter().flat_map(quoted_bracket_forms).collect();
    all_refused(&forms, link_kept);
}

#[test]
fn quoted_bracket_look_alikes_are_refused_in_a_signature() {
    let forms: Vec<_> = [LOOK, LOOK_WIDE, LOOK_WIDE_ENC, LOOK_PCT, LOOK_UPPER, LOOK_MIXED].into_iter().flat_map(quoted_bracket_forms).collect();
    all_refused(&forms, signature_kept);
}

#[test]
fn quoted_bracket_look_alikes_are_refused_in_an_agent_brought_message() {
    let forms: Vec<_> = [LOOK, LOOK_WIDE, LOOK_WIDE_ENC, LOOK_PCT, LOOK_UPPER, LOOK_MIXED].into_iter().flat_map(quoted_bracket_forms).collect();
    all_refused(&forms, forward_kept);
    for (label, url) in quoted_bracket_forms(LOOK) {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: owner's import: {r:?}");
    }
}

#[test]
fn backslash_and_domain_literal_shapes_are_refused_on_all_three_routes() {
    let variants =
        [("plain", LOOK), ("wide", LOOK_WIDE), ("wide-enc", LOOK_WIDE_ENC), ("pct-x", LOOK_PCT), ("upper", LOOK_UPPER), ("mixed", LOOK_MIXED)];
    let forms: Vec<_> = variants.into_iter().flat_map(|(tag, d)| r7_s1_forms(tag, d)).collect();
    all_refused(&forms, link_kept);
    all_refused(&forms, signature_kept);
    all_refused(&forms, forward_kept);
    for (label, url) in r7_s1_forms("owner", LOOK) {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: owner's import: {r:?}");
    }
}

#[test]
fn invalid_punycode_in_quoted_bracket_backslash_and_literal_shapes_is_refused() {
    let mut forms = Vec::new();
    for (tag, d) in [("invalid", INVALID_PUNY), ("bare-xn", BARE_XN), ("upper-invalid", "XN--INVALID---.com")] {
        forms.extend(quoted_bracket_forms(d));
        forms.extend(r7_s1_forms(tag, d));
    }
    all_refused(&forms, link_kept);
    all_refused(&forms, signature_kept);
    all_refused(&forms, forward_kept);
}

#[test]
fn single_label_confusable_and_blocked_scripts_are_refused_in_obfuscated_shapes() {
    // Single-script Latin confusable (`paypaɡ`), Cyrillic (`почта`), Greek (`ελ`),
    // Hebrew (`ישראל`), Arabic (`امارات`), and CJK twin (`一`).
    let domains = [
        ("latin-confusable", LOOK_LATIN),
        ("cyrillic", "xn--80a1acny.com"),
        ("greek", "xn--qxam.com"),
        ("hebrew", "xn--4dbrk0ce.com"),
        ("arabic", "xn--mgbaam7a8h.com"),
        ("cjk-twin", "xn--4gq.com"),
    ];
    let mut forms = Vec::new();
    for (tag, d) in domains {
        forms.extend(in_every_field(&format!("{tag}/qb"), &format!("\"(\" <billing@mail.(x){d}>, \")\" <sam@example.org>")));
        forms.extend(in_every_field(&format!("{tag}/bs"), &format!("billing@\\(x){d}")));
        forms.extend(in_every_field(&format!("{tag}/lit"), &format!("billing@[{d}]")));
    }
    all_refused(&forms, link_kept);
    all_refused(&forms, signature_kept);
    all_refused(&forms, forward_kept);
}

#[test]
fn a_look_alike_after_an_ordinary_xn_label_in_the_same_line_is_refused() {
    // Kills a mutant that stops scanning after the first (ordinary) `xn--` label in a line.
    let shapes = [
        ("after-ordinary-qb", format!("\"(\" <info@xn--mnchen-3ya.de, billing@mail.(x){LOOK}>, \")\" <sam@example.org>")),
        ("after-ordinary-bs", format!("info@xn--mnchen-3ya.de, billing@\\(x){LOOK}")),
        ("after-ordinary-lit", format!("info@xn--mnchen-3ya.de, billing@[{LOOK}]")),
    ];
    let forms: Vec<_> = shapes.into_iter().flat_map(|(name, text)| in_every_field(name, &text)).collect();
    all_refused(&forms, link_kept);
    all_refused(&forms, signature_kept);
    all_refused(&forms, forward_kept);
}

#[test]
fn ordinary_controls_with_brackets_quotes_and_idn_still_open() {
    let controls = [
        ("qb-ascii", "\"(\" <billing@mail.(x)example.org>, \")\" <sam@example.org>"),
        ("muller-named-pct", "\"M%C3%BCller, Hans\" <hans@xn--mnchen-3ya.de>"),
        ("muller-named-utf8", "\"M\u{fc}ller, Hans\" <hans@xn--mnchen-3ya.de>"),
        ("munchen-comment", "info@xn--mnchen-3ya.de(Office)"),
        ("munchen-angle-comment", "<info@xn--mnchen-3ya.de> (Office)"),
        ("qb-munchen", "\"(\" <hans@xn--mnchen-3ya.de>, \")\" <sam@example.org>"),
        ("qb-cjk-han", "\"(\" <info@mail.(x)xn--wgv71a119e.jp>, \")\" <sam@example.org>"),
        ("qb-cjk-hira", "\"(\" <info@xn--fsq.jp>, \")\" <sam@example.org>"),
        ("cjk-comment", "info@xn--wgv71a119e.jp(Office)"),
        ("cjk-angle-comment", "<info@xn--wgv71a119e.jp> (Office)"),
        ("qb-korean", "\"(\" <info@xn--3e0b707e.kr>, \")\" <sam@example.org>"),
        ("non-label-display", "\"Ref foo-xn--notalabel\" <sam@example.org>"),
        ("non-label-local", "foo-xn--notalabel@example.org"),
        ("non-label-domain", "billing@mail.foo-xn--notalabel.example.org"),
    ];
    let mut urls = Vec::new();
    for (label, text) in controls {
        let enc = pe(text);
        let q = enc.replace(',', "%2C");
        urls.push((label, format!("mailto:{enc}")));
        urls.push((label, format!("mailto:sam@example.org?cc={q}")));
    }
    all_added(&urls);
}

/// Round 11 (R10-N1): all 8 shapes from `round10-sec-review/probes/n1_in.txt` (plus `to=`),
/// where a comment or white space splits `xn--` behind a quoted bracket.
fn r10_n1_split_label_forms() -> Vec<(String, String)> {
    vec![
        ("n1/cmt-in-label/bare".into(), "mailto:%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into()),
        ("n1/cmt-in-hyphens/bare".into(), "mailto:%22(%22%20%3Cbilling@xn-(c)-pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into()),
        ("n1/space-in-label/bare".into(), "mailto:%22(%22%20%3Cbilling@x%20n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into()),
        ("n1/tab-in-label/bare".into(), "mailto:%22(%22%20%3Cbilling@x%09n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into()),
        ("n1/multi-cmt/bare".into(), "mailto:%22(%22%20%3Cbilling@x(a)n(b)-(c)-pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into()),
        ("n1/cmt-in-label/to".into(), "mailto:?to=%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E%2C%20%22)%22%20%3Csam@example.org%3E".into()),
        (
            "n1/cmt-in-label/cc".into(),
            "mailto:sam@example.org?cc=%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into(),
        ),
        (
            "n1/cmt-in-label/bcc".into(),
            "mailto:sam@example.org?bcc=%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E".into(),
        ),
        (
            "n1/names-with-brackets/bare".into(),
            "mailto:%22Billing%20(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22Sam%20:)%22%20%3Csam@example.org%3E".into(),
        ),
    ]
}

/// Round 11 (R10-N1): quote-aware edge cases (escaped quote, escaped backslash, domain literal
/// behind quoted brackets, comment with quote/escapes, unclosed quote, unclosed comment).
fn r10_n1_edge_forms() -> Vec<(String, String)> {
    let shapes = [
        ("edge/domain-literal-split", "\"(\" <billing@[x(c)n--pypal-4ve.com]>, \")\" <sam@example.org>"),
        ("edge/escaped-quote-before-open", "\"foo \\\"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>"),
        ("edge/escaped-backslash-close", "\"foo \\\\\" \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>"),
        ("edge/quoted-at-and-open", "\"user@(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>"),
        ("edge/comment-with-quote", "(note \" quote) \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>"),
        ("edge/comment-with-escapes", "(note \\) \\( \\\\) \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>"),
        ("edge/unclosed-quote-after-open", "\"(\" \"unclosed <billing@x(c)n--pypal-4ve.com>, ) <sam@example.org>"),
        ("edge/unclosed-paren-before-qb", "( \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>"),
        ("edge/unclosed-paren-in-domain", "\"(\" <billing@x((c)n--pypal-4ve.com>"),
    ];
    shapes.into_iter().flat_map(|(name, text)| in_every_field(name, text)).collect()
}

#[test]
fn r10_n1_split_label_behind_quoted_brackets_is_refused_in_a_link() {
    all_refused(&r10_n1_split_label_forms(), link_kept);
}

#[test]
fn r10_n1_split_label_behind_quoted_brackets_is_refused_in_a_signature() {
    all_refused(&r10_n1_split_label_forms(), signature_kept);
}

#[test]
fn r10_n1_split_label_behind_quoted_brackets_is_refused_in_an_agent_brought_message() {
    let forms = r10_n1_split_label_forms();
    all_refused(&forms, forward_kept);
    for (label, url) in forms {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: owner's import: {r:?}");
    }
}

#[test]
fn r10_n1_quote_and_comment_edge_cases_are_refused_on_all_three_routes() {
    let forms = r10_n1_edge_forms();
    all_refused(&forms, link_kept);
    all_refused(&forms, signature_kept);
    all_refused(&forms, forward_kept);
    for (label, url) in r10_n1_edge_forms().into_iter().take(4) {
        let (_, r) = forwarded(&url, false);
        assert!(r.is_ok(), "{label}: owner's import: {r:?}");
    }
}

#[test]
fn look_alike_xn_inside_quotes_or_comments_is_refused_on_all_three_routes() {
    let shapes = [("in-quotes", "\"xn--pypal-4ve.com\" <sam@example.org>"), ("in-comment", "sam@example.org (xn--pypal-4ve.com)")];
    let forms: Vec<_> = shapes.into_iter().flat_map(|(name, text)| in_every_field(name, text)).collect();
    all_refused(&forms, link_kept);
    all_refused(&forms, signature_kept);
    all_refused(&forms, forward_kept);
}

#[test]
fn r10_n1_ordinary_quoted_bracket_controls_still_open() {
    let controls = [
        ("n1-ctrl-ordinary-qb", "\"(\" <info@mail.(x)example.org>, \")\" <sam@example.org>"),
        ("n1-ctrl-split-munchen", "\"(\" <info@x(c)n--mnchen-3ya.de>, \")\" <sam@example.org>"),
        ("n1-ctrl-escaped-quote", "\"foo \\\"(\" <info@mail.(x)example.org>, \")\" <sam@example.org>"),
        ("n1-ctrl-comment-quote", "(note \" quote) \"(\" <info@mail.(x)example.org>, \")\" <sam@example.org>"),
        ("n1-ctrl-unclosed-quote", "\"unclosed <info@mail.(x)example.org>"),
    ];
    let mut urls = Vec::new();
    for (label, text) in controls {
        let enc = pe(text);
        let q = enc.replace(',', "%2C");
        urls.push((label, format!("mailto:{enc}")));
        urls.push((label, format!("mailto:sam@example.org?cc={q}")));
    }
    all_added(&urls);
}
