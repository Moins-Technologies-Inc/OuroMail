// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 7 (security review P1). The original quoted under a reply or forward keeps a
//! link address of up to 64 KiB (`mailcraft_link::MAX_LINK`), while the reader of a message's
//! links kept none longer than 2,048 bytes (`mailcraft_model::rich::MAX_LINK`): a look-alike link
//! padded past that went out unread in an agent's forward of a message an agent's command brought
//! in. Every link address a quote of such a message can carry is read now, web and `mailto:`
//! alike, wherever the message opens for an agent's command (Forward, Reply, Resend, Open Draft,
//! and a message made from it read in its place once it is gone). So is a `mailto:` address with
//! white space in it, which a quote keeps as well and that reader kept none of.
//!
//! Also pinned here: a link an agent adds itself (Insert › Link, `signature.set`) is never kept
//! longer than is read, an address longer than a quote keeps is carried nowhere, and ordinary
//! long links (a tracking address, a long query, a `mailto:` with a long text) are carried as
//! before.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

/// The longest link address a quote keeps.
const CAP: usize = 64 * 1024;
/// The longest the reader of a message's links kept before.
const READ_BEFORE: usize = 2_048;

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// An agent's `id`, refused by the gate or by the run.
fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    match agent::check(s, id, p, &[]) {
        Verdict::Run => {}
        Verdict::Refuse(why) => return Err(CmdError::Params(why)),
        other => panic!("{id}: the gate neither runs nor refuses it ({other:?})"),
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

fn refused(r: &Result<Value, CmdError>) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains("won't write this"))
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

/// A message file from `from` whose HTML holds a link to `url`.
fn eml(from: &str, url: &str) -> String {
    let html = format!("<p>Questions? <a href=\"{}\">Write to us</a>.</p>", url.replace('&', "&amp;"));
    format!(
        "From: {from}\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: Your order\r\nMessage-ID: <r7@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"
    )
}

/// The message from `from` with a link to `url`, brought in by an agent's command or by the owner.
fn brought_in(s: &mut Session, from: &str, url: &str, by_agent: bool) -> u64 {
    let p = json!({"name": "in.eml", "data": b64(eml(from, url).as_bytes())});
    let r = if by_agent { as_agent(s, "file.import", &p) } else { s.run("file.import", &p) };
    r.expect("imported")["ids"][0].as_u64().expect("an id")
}

const SAM: &str = "Sam Lee <sam@a.example>";

/// An agent's Forward of a message whose HTML holds a link to `url`.
fn forwarded(url: &str, by_agent: bool) -> (Session, Result<Value, CmdError>) {
    let mut s = session();
    let id = brought_in(&mut s, SAM, url, by_agent);
    let r = as_agent(&mut s, "mail.forward", &json!({"id": id}));
    (s, r)
}

/// `start`, padding, then `end`: `total` bytes in all.
fn padded(start: &str, end: &str, total: usize) -> String {
    let room = total.checked_sub(start.len() + end.len()).expect("room for the padding");
    format!("{start}{}{end}", "a".repeat(room))
}

/// The look-alike of the security review's rows (`paypal.com`, its first `a` Cyrillic).
const DOMAIN: &str = "xn--pypal-4ve.com";

/// Look-alike links of `total` bytes each: where they go is at the start (or, the last two, at
/// the very end), and the rest is padding.
fn look_alikes(total: usize) -> Vec<(String, String)> {
    let forms: [(&str, String, String); 12] = [
        ("a web address, padded in its path", format!("https://{DOMAIN}/"), String::new()),
        ("a web address, padded in its query", format!("https://{DOMAIN}/?q="), String::new()),
        ("a web address with full-width hyphens", "https://xn\u{ff0d}\u{ff0d}pypal-4ve.com/".to_string(), String::new()),
        ("a web address in letters", "https://paypa\u{0261}.com/".to_string(), String::new()),
        ("a web address with a name before its host", "https://paypal.com@a.example/".to_string(), String::new()),
        ("mailto, padded in body=", format!("mailto:billing@{DOMAIN}?body="), String::new()),
        ("mailto, padded in subject=", format!("mailto:billing@{DOMAIN}?subject="), String::new()),
        ("mailto with full-width hyphens", "mailto:billing@xn\u{ff0d}\u{ff0d}pypal-4ve.com?body=".to_string(), String::new()),
        ("mailto in letters written encoded", "mailto:billing@paypa%C9%A1.com?body=".to_string(), String::new()),
        ("mailto, a second address padded in cc=", format!("mailto:billing@{DOMAIN}?cc=x"), "@example.org".to_string()),
        ("mailto, the look-alike behind the padding", "mailto:sam@example.org?body=".to_string(), format!("&cc=billing@{DOMAIN}")),
        ("mailto, the look-alike behind the padding in to=", "mailto:?subject=".to_string(), format!("&to=billing@(x){DOMAIN}")),
    ];
    forms.into_iter().map(|(label, start, end)| (format!("{label}, {total} bytes"), padded(&start, &end, total))).collect()
}

/// Sizes around what was read before, well past it, and up to the longest a quote keeps.
const SIZES: [usize; 7] = [2_000, READ_BEFORE + 1, 2_100, 5_000, 20_000, 60_000, CAP];

/// P1: a padded look-alike link in a message an agent's command brought in is read whatever its
/// length, so the agent's Forward of that message is refused.
#[test]
fn a_long_look_alike_link_is_read_in_a_forward_of_an_agent_brought_message() {
    let mut kept = Vec::new();
    let mut rows = 0usize;
    for (label, url) in SIZES.into_iter().flat_map(look_alikes) {
        assert!(url.len() <= CAP, "{label}");
        rows += 1;
        let (s, r) = forwarded(&url, true);
        if !refused(&r) {
            kept.push(format!("{label}: opened: {}, carries the link: {}", r.is_ok(), carries_link(&s)));
        }
    }
    assert_eq!(rows, 84);
    assert!(kept.is_empty(), "{} of {rows} not refused:\n{}", kept.len(), kept.join("\n"));
}

/// The same message the owner brought in is the sender's: not read, and the forward carries it.
#[test]
fn the_owners_own_import_with_a_long_link_is_not_read() {
    for (label, url) in look_alikes(5_000).into_iter().take(6) {
        let (s, r) = forwarded(&url, false);
        assert!(r.is_ok() && carries_link(&s), "{label}: the owner's import: {r:?}");
    }
}

/// A link address longer than a quote keeps is carried nowhere: the forward opens without it.
#[test]
fn an_address_longer_than_a_quote_keeps_is_carried_nowhere() {
    for (label, url) in look_alikes(CAP + 1).into_iter().take(7) {
        let (s, r) = forwarded(&url, true);
        assert!(r.is_ok(), "{label}: nothing of it is kept, so nothing refuses: {r:?}");
        assert!(!carries_link(&s), "{label}: the forward holds no link");
    }
}

const WAYS: [&str; 4] = ["mail.forward", "mail.reply", "mail.resend", "mail.editDraft"];

/// An agent's `way` of opening a message an agent's command brought in that holds a link to `url`.
fn opened(way: &str, url: &str) -> Result<Value, CmdError> {
    let mut s = session();
    let owner = s.mailbox.accounts.first().map(|a| format!("Owner <{}>", a.email)).expect("an account");
    let id = brought_in(&mut s, if way == "mail.resend" || way == "mail.editDraft" { &owner } else { SAM }, url, true);
    if way == "mail.editDraft" {
        s.mailbox.message_mut(id).expect("the message").draft = true;
    }
    as_agent(&mut s, way, &json!({"id": id}))
}

/// Ordinary long links: a tracking address, a long query and a `mailto:` with a long text, each
/// `total` bytes.
fn ordinary(total: usize) -> Vec<(String, String)> {
    let forms: [(&str, &str, &str); 5] = [
        ("a tracking address", "https://click.news.example.com/ls/click?upn=u001.", "-2BZx_9Q-3D-3D"),
        ("a long query", "https://shop.example.org/search?q=winter+boots&size=42&colour=black&session=", "&page=2#results"),
        ("a signed download address", "https://files.example.net/d/report.pdf?X-Amz-Signature=", "&X-Amz-Expires=3600"),
        ("mailto with a long text", "mailto:sam@example.org?subject=Order%201042&body=Hello%20Sam%2C%0D%0A", "%0D%0AThanks"),
        ("mailto with two addresses and a long text", "mailto:sam@example.org,kim@example.org?cc=lee@example.org&body=", ""),
    ];
    forms.into_iter().map(|(label, start, end)| (format!("{label}, {total} bytes"), padded(start, end, total))).collect()
}

/// Forward, Reply, Resend and Open Draft of such a message all read its long links; the same
/// message with an ordinary link of the same length opens each way.
#[test]
fn every_way_an_agent_opens_such_a_message_reads_its_long_links() {
    let looks: Vec<(String, String)> = [5_000, 20_000].into_iter().flat_map(look_alikes).collect();
    for way in WAYS {
        for (label, url) in looks.iter().filter(|(label, _)| label.contains("path") || label.contains("body=") || label.contains("behind")) {
            let r = opened(way, url);
            assert!(refused(&r), "{way}: {label}: {r:?}");
        }
        for (label, url) in ordinary(5_000) {
            let r = opened(way, &url);
            assert!(r.is_ok(), "{way}: {label}: {r:?}");
        }
    }
}

/// The owner's forward of an agent's message, saved as a draft, carries the long link in the
/// quoted original. Once the agent's message is gone the draft is read in its place, its long
/// links too: an agent's Open Draft of it is refused, and with an ordinary long link it opens.
fn owners_forward_draft_opened_once_the_original_is_gone(url: &str) -> Result<Value, CmdError> {
    let mut s = session();
    let m = brought_in(&mut s, SAM, url, true);
    s.run("mail.forward", &json!({"id": m})).expect("the owner's forward");
    assert!(carries_link(&s), "the owner's forward carries the link");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    s.mailbox.remove_message(m).expect("removed");
    as_agent(&mut s, "mail.editDraft", &json!({"id": d}))
}

#[test]
fn a_long_link_in_the_quote_is_read_when_the_message_is_read_in_the_place_of_one_that_is_gone() {
    for (label, url) in [5_000, 20_000, CAP].into_iter().flat_map(look_alikes) {
        let r = owners_forward_draft_opened_once_the_original_is_gone(&url);
        assert!(refused(&r), "{label}: {r:?}");
    }
    for (label, url) in ordinary(5_000) {
        let r = owners_forward_draft_opened_once_the_original_is_gone(&url);
        assert!(r.is_ok(), "{label}: {r:?}");
    }
}

/// Ordinary long links in a message an agent's command brought in are carried by the agent's
/// forward as before, at every length a quote keeps.
#[test]
fn ordinary_long_links_are_carried() {
    let mut not_carried = Vec::new();
    let mut rows = 0usize;
    for (label, url) in [READ_BEFORE + 1, 3_000, 8_000, 20_000, CAP].into_iter().flat_map(ordinary) {
        rows += 1;
        let (s, r) = forwarded(&url, true);
        if !(r.is_ok() && carries_link(&s)) {
            not_carried.push(format!("{label}: {r:?}"));
        }
    }
    assert_eq!(rows, 25);
    assert!(not_carried.is_empty(), "{} of {rows} not carried:\n{}", not_carried.len(), not_carried.join("\n"));
}

/// An agent's Insert › Link of `url` on words of a message being written: whether it ran, or a
/// link is there afterwards.
fn link_kept(url: &str) -> bool {
    let mut s = session();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Subject", "body": "Hello there"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    as_agent(&mut s, "compose.select", &json!({"from": 0, "to": 5})).expect("selected");
    let r = as_agent(&mut s, "compose.link", &json!({"url": url}));
    r.is_ok() || holds_link(&s)
}

/// An agent's `signature.set` with a link to `url`, run directly whatever its gate says: whether
/// the signature kept holds a link.
fn signature_kept(url: &str) -> bool {
    let sig = json!({"name": "Round Seven", "html": format!("<p><a href=\"{}\">write to us</a></p>", url.replace('&', "&amp;"))});
    let mut s = session();
    s.agent = Some(Class::ALL.to_vec());
    let _ = s.run("signature.set", &sig);
    s.agent = None;
    s.mailbox.signatures.iter().find(|x| x.name == "Round Seven").is_some_and(|kept| {
        kept.body().paragraphs().iter().any(|p| p.runs.iter().any(|run| run.style.link.is_some()))
            || kept.html().is_some_and(|html| html.contains("href"))
    })
}

/// A link an agent adds itself is never kept longer than it is read: Insert › Link and
/// `signature.set` keep no padded look-alike of any length.
#[test]
fn a_long_look_alike_link_an_agent_adds_itself_is_never_kept() {
    for (label, url) in SIZES.into_iter().chain([CAP + 1]).flat_map(look_alikes) {
        assert!(!link_kept(&url), "{label}: compose.link");
        assert!(!signature_kept(&url), "{label}: signature.set");
    }
}

/// An agent's Forward of a message an agent's command brought in whose HTML holds a link to
/// `https://example.org/` and then one to each of `urls`, in that order.
fn forwarded_with_links(urls: &[&str]) -> (Session, Result<Value, CmdError>) {
    let links: String = urls.iter().map(|url| format!("<p><a href=\"{}\">here</a></p>", url.replace('&', "&amp;"))).collect();
    let file = eml(SAM, "https://example.org/").replace("</p>\r\n", &format!("</p>{links}\r\n"));
    assert_eq!(file.matches("href").count(), urls.len() + 1);
    let mut s = session();
    let p = json!({"name": "in.eml", "data": b64(file.as_bytes())});
    let id = as_agent(&mut s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
    let r = as_agent(&mut s, "mail.forward", &json!({"id": id}));
    (s, r)
}

/// Every long link of a message is read, not the first alone: a long look-alike among ordinary
/// links, short and long, refuses the forward wherever it stands; the ordinary ones alone are
/// carried.
#[test]
fn every_long_link_of_a_message_is_read() {
    let long = ordinary(5_000);
    let (web, mailto) = (long[0].1.as_str(), long[3].1.as_str());
    let (s, r) = forwarded_with_links(&["https://example.org/a", web, mailto]);
    assert!(r.is_ok() && carries_link(&s), "ordinary links alone: {r:?}");
    for (label, look) in look_alikes(5_000) {
        for at in 0..=3 {
            let mut urls = vec!["https://example.org/a", web, mailto];
            urls.insert(at, look.as_str());
            let (_, r) = forwarded_with_links(&urls);
            assert!(refused(&r), "{label}, as link {} of 5: {r:?}", at + 2);
        }
    }
}

/// A `mailto:` address with white space in it is no link to the reader of a message's own links,
/// and a quote keeps it as it is: a look-alike written that way is read in an agent's Forward of
/// a message an agent's command brought in, the owner's own import of it is carried, and so are
/// ordinary addresses written that way.
#[test]
fn a_link_with_white_space_in_its_address_is_read() {
    let looks = [
        format!("mailto:billing@{DOMAIN} <>"),
        format!("mailto:billing@{DOMAIN}?subject=Your invoice"),
        format!("mailto:Billing <billing@{DOMAIN}>"),
        format!("mailto:sam@example.org?cc=billing@{DOMAIN}&subject=Your invoice"),
        format!("mailto:billing@ {DOMAIN}"),
        format!("mailto:billing@mail . {DOMAIN}"),
        format!("mailto:billing@(a, b){DOMAIN}"),
        "mailto:billing@xn\u{ff0d}\u{ff0d}pypal-4ve.com?subject=Your invoice".to_string(),
        format!("mailto:billing@{DOMAIN}?body={}", "Hello Sam, thank you. ".repeat(100)),
    ];
    for url in &looks {
        let (s, r) = forwarded(url, true);
        assert!(refused(&r), "{url:.80}: opened: {}, carries the link: {}", r.is_ok(), carries_link(&s));
        let (s, r) = forwarded(url, false);
        assert!(r.is_ok() && carries_link(&s), "{url:.80}: the owner's import: {r:?}");
    }
    for url in [
        "mailto:sam@example.org?subject=Hello there",
        "mailto:Sam Lee <sam@example.org>",
        "mailto:sam@example.org, kim@example.org",
        "mailto:sam@example.org (Sales)",
        "mailto:info@xn--mnchen-3ya.de?subject=Guten Tag",
        "tel:+1 555 010 0100",
    ] {
        let (s, r) = forwarded(url, true);
        assert!(r.is_ok() && carries_link(&s), "{url}: {r:?}");
    }
}
