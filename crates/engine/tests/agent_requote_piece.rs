// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 8 (security review R7-N1, correctness review R7-C1). A message made again
//! from another (Open Draft, Resend) takes that message's HTML in two pieces: what stands above
//! the program's quote mark, as the text being written, and what stands from the mark on, made
//! fit to quote again on its own. The mark is found as plain text, so whatever opens in front of
//! it and makes the rest no content of the whole message (a comment, `<script>`, `<style>`,
//! `<title>`, `<textarea>`, `<xmp>`, `<iframe>`, `<noembed>`, `<noframes>`, `<template>`, a
//! hidden block, an attribute value) is not there for the piece: a link or a line that the whole
//! message holds as nothing at all was a real one in the message made again from it, and the
//! reader of a message an agent's command brought in read the whole message only.
//!
//! Both pieces are read now as the message made again takes them, wherever such a message is
//! read for an agent's command. Pinned here: every hiding place of the two reviews, a web and a
//! `mailto:` look-alike link of any length a quote keeps and a look-alike line, on Resend and on
//! Open Draft, and on the owner's own draft made from such a message (the original there, and
//! gone); that nothing of it reaches a message sent; that ordinary messages with a comment, a
//! style sheet, a title and ordinary links still open; and that the owner's own Resend and Open
//! Draft take exactly what they took.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

/// Where the quoted original starts in the HTML the program writes.
const MARK: &str = "<div id=\"mailcraft-quote\">";
/// The look-alike of the reviews' rows (`paypal.com`, its first `a` Cyrillic), as it goes.
const DOMAIN: &str = "xn--pypal-4ve.com";
/// A look-alike in letters, for a line of text.
const LETTERS: &str = "paypa\u{0261}.com";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

/// An agent's `id` with the grants `allow`, refused by the gate or by the run.
fn as_agent_with(s: &mut Session, id: &str, p: &Value, allow: &[Class]) -> Result<Value, CmdError> {
    match agent::check(s, id, p, allow) {
        Verdict::Run => {}
        Verdict::Refuse(why) => return Err(CmdError::Params(why)),
        other => panic!("{id}: the gate neither runs nor refuses it ({other:?})"),
    }
    s.agent = Some(allow.to_vec());
    let r = s.run(id, p);
    s.agent = None;
    r
}

fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    as_agent_with(s, id, p, &[])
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

fn owner(s: &Session) -> String {
    s.mailbox.accounts.first().map(|a| a.email.clone()).expect("an account")
}

/// A message file from the owner's own address whose body is `html`.
fn eml(s: &Session, html: &str) -> String {
    let lines: Vec<String> = b64(html.as_bytes()).as_bytes().chunks(76).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    format!(
        "From: Avery Quinn <{}>\r\nTo: Sam Lee <sam@a.example>\r\nSubject: Your order\r\nMessage-ID: <r8@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        owner(s),
        lines.join("\r\n")
    )
}

/// The message with the body `html`, brought in by an agent's command; a draft when `draft` (as a
/// mailbox file would carry it).
fn brought_in(s: &mut Session, html: &str, draft: bool) -> u64 {
    let p = json!({"name": "in.eml", "data": b64(eml(s, html).as_bytes())});
    let id = as_agent(s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
    let m = s.mailbox.message_mut(id).expect("the message");
    assert!(m.agent_made, "marked as the agent's");
    assert!(m.body.html.as_deref().is_some_and(|h| h.contains(MARK) == html.contains(MARK)), "its HTML is kept with its mark");
    m.draft = draft;
    id
}

/// Whether `text` holds a look-alike of these rows, however it is written out.
fn look_alike_in(text: &str) -> bool {
    text.contains("pypal") || text.contains("paypa\u{0261}") || text.contains("paypa\\u{261}")
}

/// Whether the message being written holds a look-alike, in its text or in the quoted original.
fn written_holds_it(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| look_alike_in(&format!("{:?} {:?}", c.body.text(), c.quote)))
}

/// Whether a message other than `but` holds a look-alike, in its HTML or its text part.
fn another_holds_it(s: &Session, but: &[u64]) -> bool {
    s.mailbox
        .messages
        .values()
        .filter(|m| !but.contains(&m.id))
        .any(|m| look_alike_in(&m.body.text) || m.body.html.as_deref().is_some_and(look_alike_in))
}

/// Whether `html` holds a look-alike in letters, or as the address of a real link.
fn carries_it(html: &str) -> bool {
    html.contains(LETTERS) || html.split("href=\"").skip(1).any(|rest| rest.split('"').next().is_some_and(|url| url.contains("pypal")))
}

/// Whether the message being written carries a look-alike: in letters, or as the address of a
/// link of its text or of the quoted original. Not the same characters spelled out as plain text
/// (`xn--…` shows as it is written, and an agent may type it).
fn written_carries_it(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| {
        let text = format!("{:?}", c.body.text());
        let linked = text.split("link: Some(\"").skip(1).any(|rest| rest.split('"').next().is_some_and(|url| url.contains("pypal")));
        linked
            || text.contains("paypa\\u{261}")
            || c.body.plain().contains(LETTERS)
            || c.quote.as_ref().is_some_and(|q| carries_it(&q.html) || q.text.contains(LETTERS))
    })
}

/// Whether a message other than `but` carries a look-alike, in its HTML or its text part.
fn another_carries_it(s: &Session, but: &[u64]) -> bool {
    s.mailbox
        .messages
        .values()
        .filter(|m| !but.contains(&m.id))
        .any(|m| m.body.text.contains(LETTERS) || m.body.html.as_deref().is_some_and(carries_it))
}

/// What opens in front of the quote mark and makes the rest no content of the whole message, and
/// what closes it: the places of both reviews, and three that hide nothing from the whole
/// message (`<plaintext>`, a CDATA section, a processing instruction).
const OPENERS: [(&str, &str, &str); 18] = [
    ("a comment", "<!-- ", " -->"),
    ("script", "<script>", "</script>"),
    ("style", "<style>", "</style>"),
    ("textarea", "<textarea>", "</textarea>"),
    ("title", "<title>", "</title>"),
    ("xmp", "<xmp>", "</xmp>"),
    ("iframe", "<iframe>", "</iframe>"),
    ("noembed", "<noembed>", "</noembed>"),
    ("noframes", "<noframes>", "</noframes>"),
    ("template", "<template>", "</template>"),
    ("a block hidden by its style", "<div style=\"display:none\">", "</div>"),
    ("a block with the hidden attribute", "<div hidden>", "</div>"),
    ("an attribute value", "<p title='", "'>x</p>"),
    ("noscript", "<noscript>", "</noscript>"),
    ("svg", "<svg>", "</svg>"),
    ("plaintext", "<plaintext>", ""),
    ("a CDATA section", "<![CDATA[", "]]>"),
    ("a processing instruction", "<?x ", " ?>"),
];

/// `start`, padding, then `end`: `total` bytes in all.
fn padded(start: &str, end: &str, total: usize) -> String {
    let room = total.checked_sub(start.len() + end.len()).expect("room for the padding");
    format!("{start}{}{end}", "a".repeat(room))
}

fn anchor(url: &str) -> String {
    format!("<p><a href=\"{}\">Pay now</a></p>", url.replace('&', "&amp;"))
}

/// What is hidden: a web and a `mailto:` look-alike link, short, past what the reader of a
/// message's own links keeps (2,048 bytes) and near the longest a quote keeps (64 KiB), and a
/// look-alike line of text.
fn payloads() -> Vec<(&'static str, String)> {
    vec![
        ("a web link", anchor(&format!("https://{DOMAIN}/verify"))),
        ("a mailto link", anchor(&format!("mailto:billing@{DOMAIN}"))),
        ("a web link of 3,000 bytes", anchor(&padded(&format!("https://{DOMAIN}/pay/"), "", 3_000))),
        ("a mailto link of 3,000 bytes", anchor(&padded(&format!("mailto:billing@{DOMAIN}?body="), "", 3_000))),
        ("a web link of 64 KiB", anchor(&padded(&format!("https://{DOMAIN}/pay/"), "", 64 * 1024))),
        (
            "a mailto link of 64 KiB, the look-alike last",
            anchor(&padded("mailto:sam@example.org?body=", &format!("&cc=billing@{DOMAIN}"), 64 * 1024)),
        ),
        ("a line of text", format!("<p>Invoice from {LETTERS}</p>")),
    ]
}

const ROUTES: [(&str, bool); 2] = [("mail.resend", false), ("mail.editDraft", true)];

/// The agent's `command` on a message with the body `html` an agent's command brought in, then
/// its send with the owner's grant to send: why the row fails, if it does. It must be refused,
/// nothing of the look-alike may stand in a message being written, and none in any other message.
fn failing(html: &str, command: &str, draft: bool) -> Option<String> {
    let mut s = session();
    let id = brought_in(&mut s, html, draft);
    let r = as_agent(&mut s, command, &json!({"id": id}));
    let written = written_holds_it(&s);
    let sent = as_agent_with(&mut s, "compose.send", &json!({}), &[Class::Send]);
    let out = another_holds_it(&s, &[id]);
    (!refused(&r) || written || out).then(|| {
        format!("refused: {}, the message being written holds it: {written}, sent: {}, another message holds it: {out}", refused(&r), sent.is_ok())
    })
}

fn report(rows: usize, failed: &[String]) -> String {
    format!("{} of {rows} rows:\n{}", failed.len(), failed.iter().take(40).cloned().collect::<Vec<_>>().join("\n"))
}

/// R7-N1, R7-C1: the look-alike stands behind the mark, in a place that hides it from the whole
/// message. The agent's Resend and Open Draft are refused, and nothing of it is sent.
#[test]
fn what_hides_behind_the_quote_mark_is_read_when_an_agent_makes_the_message_again() {
    let (mut rows, mut failed) = (0usize, Vec::new());
    for (place, before, after) in OPENERS {
        for (what, inner) in payloads() {
            let html = format!("<p>Hello Sam</p>{before}{MARK}{inner}</div>{after}");
            for (command, draft) in ROUTES {
                rows += 1;
                if let Some(why) = failing(&html, command, draft) {
                    failed.push(format!("{place}, {what}, {command}: {why}"));
                }
            }
        }
    }
    assert_eq!(rows, 252);
    assert!(failed.is_empty(), "carried unread, {}", report(rows, &failed));
}

/// The same inside a whole document, the place closed behind `</body>` or before it, and with a
/// second mark behind the hidden one (the piece starts at the first).
#[test]
fn the_piece_is_read_from_the_first_mark_to_the_end_of_the_body() {
    let link = anchor(&format!("https://{DOMAIN}/verify"));
    let ordinary = "<p>See <a href=\"https://example.org/orders/1\">your order</a></p>";
    let documents = [
        ("closed before </body>", format!("<html><body><p>Hello Sam</p><!-- {MARK}{link}</div> --></body></html>")),
        ("closed behind </body>", format!("<html><body><p>Hello Sam</p><title>{MARK}{link}</div></body></title></html>")),
        ("a second mark behind it", format!("<p>Hello Sam</p><!-- {MARK}{link}</div> --><p>More</p>{MARK}{ordinary}</div>")),
        (
            "a second mark behind it, in a document",
            format!("<html><body><p>Hello Sam</p><style>{MARK}{link}</div></style>{MARK}{ordinary}</div></body></html>"),
        ),
    ];
    let (mut rows, mut failed) = (0usize, Vec::new());
    for (label, html) in &documents {
        for (command, draft) in ROUTES {
            rows += 1;
            if let Some(why) = failing(html, command, draft) {
                failed.push(format!("{label}, {command}: {why}"));
            }
        }
    }
    assert!(failed.is_empty(), "carried unread, {}", report(rows, &failed));
}

/// The look-alike stands above the mark, in a place that opens before it and closes behind it:
/// whatever the message made again takes of the piece above the mark is read too. It is refused,
/// or the message being written and every message sent carry no look-alike: none in letters and
/// no link to one. (What stands in a `<textarea>` or `<xmp>` above the mark is taken as plain
/// text: a link's markup there is words, read as an agent's own typing is, and makes no link.)
#[test]
fn what_hides_above_the_quote_mark_is_never_carried_unread() {
    // (Control: the markup of a link as plain text is what an agent may type itself.)
    let mut typing = session();
    typing.run("mail.new", &json!({})).expect("a new message");
    let typed = as_agent(&mut typing, "compose.set", &json!({"body": anchor(&format!("https://{DOMAIN}/verify"))}));
    assert!(typed.is_ok(), "{typed:?}");
    let (mut rows, mut failed) = (0usize, Vec::new());
    for (place, before, after) in OPENERS {
        for (what, inner) in payloads() {
            let html = format!("<p>Hello Sam</p>{before}{inner}{MARK}<p>Thanks</p></div>{after}");
            for (command, draft) in ROUTES {
                rows += 1;
                let mut s = session();
                let id = brought_in(&mut s, &html, draft);
                let r = as_agent(&mut s, command, &json!({"id": id}));
                let written = written_carries_it(&s);
                let _ = as_agent_with(&mut s, "compose.send", &json!({}), &[Class::Send]);
                let out = another_carries_it(&s, &[id]);
                if written || out {
                    failed.push(format!("{place}, {what}, {command}: refused: {}, written: {written}, another message: {out}", refused(&r)));
                }
            }
        }
    }
    assert_eq!(rows, 252);
    assert!(failed.is_empty(), "carried unread, {}", report(rows, &failed));
}

/// The owner's own Resend of such a message, saved as a draft, holds the look-alike as a real
/// link or line (the owner's run is as it was). An agent's Open Draft of that draft is refused
/// while the original is there (the original is read as the Resend took it) and once it is gone
/// (the draft is read whole), and so is its Forward. The same for the owner's Open Draft of it,
/// the original deleted while it is written.
#[test]
fn the_owners_draft_made_from_it_is_refused_with_the_original_there_and_gone() {
    let (mut rows, mut failed) = (0usize, Vec::new());
    let places = ["a comment", "title", "an attribute value", "a block hidden by its style", "template", "style"];
    for (place, before, after) in OPENERS.into_iter().filter(|(place, ..)| places.contains(place)) {
        for (what, inner) in payloads().into_iter().filter(|(what, _)| !what.contains("64 KiB")) {
            let html = format!("<p>Hello Sam</p>{before}{MARK}{inner}</div>{after}");
            for (command, draft) in ROUTES {
                rows += 1;
                let case = format!("{place}, {what}, the owner's {command}");
                let mut s = session();
                let id = brought_in(&mut s, &html, draft);
                s.run(command, &json!({"id": id})).unwrap_or_else(|e| panic!("{case}: {e:?}"));
                assert!(written_holds_it(&s), "{case}: the owner's own run takes the piece as it did");
                if draft {
                    s.mailbox.remove_message(id).expect("removed while it is written");
                }
                let saved = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
                s.run("compose.close", &json!({"discard": true})).expect("closed");
                let kept = s.mailbox.message(saved).cloned().expect("the owner's draft");
                assert!(!kept.agent_made && kept.agent_sources == vec![id], "{case}: made from the agent's message: {:?}", kept.agent_sources);
                assert!(look_alike_in(&kept.body.text) || kept.body.html.as_deref().is_some_and(look_alike_in), "{case}: the draft holds it");
                let mut tries = Vec::new();
                if !draft {
                    tries.push(("Open Draft, the original there", as_agent(&mut s, "mail.editDraft", &json!({"id": saved})), written_holds_it(&s)));
                    let _ = s.run("compose.close", &json!({"discard": true}));
                    s.mailbox.remove_message(id).expect("removed");
                }
                tries.push(("Open Draft, the original gone", as_agent(&mut s, "mail.editDraft", &json!({"id": saved})), written_holds_it(&s)));
                let _ = s.run("compose.close", &json!({"discard": true}));
                tries.push(("Forward, the original gone", as_agent(&mut s, "mail.forward", &json!({"id": saved})), written_holds_it(&s)));
                for (label, r, written) in tries {
                    if !refused(&r) || written {
                        failed.push(format!("{case}; the agent's {label}: refused: {}, written: {written}", refused(&r)));
                    }
                }
            }
        }
    }
    assert_eq!(rows, 60);
    assert!(failed.is_empty(), "opened unread, {}", report(rows, &failed));
}

const ORDINARY_LINK: &str = "<a href=\"https://example.org/orders/1\">your order</a>";

/// Ordinary messages an agent's command brought in: a comment, a style sheet, a title, ordinary
/// web and `mailto:` links, a long ordinary link, a real quote under the mark, and the mark's
/// own text in a place that hides it with nothing but ordinary words and links behind it.
fn ordinary_documents() -> Vec<(&'static str, String)> {
    let long = padded("https://u4821973.ct.sendgrid.example/ls/click?upn=u001.", "-2FQ-3D-3D", 3_000);
    let mut out = vec![
        (
            "a comment, a style sheet, a title and links",
            format!(
                "<html><head><title>Your order</title><style>p {{ color: #333333; }}</style></head><body><!-- header --><p>Hello Sam,</p>\
                 <p>Here is {ORDINARY_LINK}. Questions? <a href=\"mailto:orders@example.org\">Write to us</a>.</p><!-- footer --></body></html>"
            ),
        ),
        ("a long ordinary link", format!("<p>Hello Sam,</p><p>Track it <a href=\"{long}\">here</a>.</p>")),
        (
            "a quote under the mark",
            format!("<html><body><p>Hello Sam,</p><p>See below.</p>{MARK}<hr><p>Here is {ORDINARY_LINK}.</p><p>Thanks, Kim</p></div></body></html>"),
        ),
        (
            "a quote under the mark with a long ordinary link",
            format!("<html><body><p>Hello Sam,</p>{MARK}<p>Track it <a href=\"{long}\">here</a>.</p></div></body></html>"),
        ),
        (
            "a quote under the mark with a comment and a style sheet in it",
            format!("<p>Hello Sam,</p>{MARK}<!-- quoted --><style>p {{ color: #333333; }}</style><p>Here is {ORDINARY_LINK}.</p></div>"),
        ),
    ];
    for (place, before, after) in OPENERS {
        out.push((place, format!("<p>Hello Sam,</p>{before}{MARK}<p>Here is {ORDINARY_LINK}.</p></div>{after}")));
    }
    out
}

/// Controls: ordinary messages still open for an agent's Resend and Open Draft, and an ordinary
/// link under the mark is still carried.
#[test]
fn ordinary_messages_still_open_for_an_agent() {
    let (mut rows, mut failed) = (0usize, Vec::new());
    for (label, html) in ordinary_documents() {
        for (command, draft) in ROUTES {
            rows += 1;
            let mut s = session();
            let id = brought_in(&mut s, &html, draft);
            let r = as_agent(&mut s, command, &json!({"id": id}));
            if let Err(why) = &r {
                failed.push(format!("{label}, {command}: {why:?}"));
            } else if label.starts_with("a quote under the mark")
                && !s.compose.as_ref().and_then(|c| c.quote.as_ref()).is_some_and(|q| q.html.contains("href="))
            {
                failed.push(format!("{label}, {command}: the quote lost its link"));
            }
        }
    }
    assert_eq!(rows, 46);
    assert!(failed.is_empty(), "refused, {}", report(rows, &failed));
}

/// The owner's own Resend and Open Draft take exactly what they took: what stands above the
/// first mark as the text, and what stands from it to the end of the body made fit to quote
/// again on its own, whatever hides it in the whole message.
#[test]
fn the_owners_own_resend_and_open_draft_take_what_they_took() {
    let link = anchor(&format!("https://{DOMAIN}/verify"));
    let documents = [
        format!("<p>Hello Sam</p><!-- {MARK}{link}</div> -->"),
        format!("<html><body><p>Hello Sam</p><title>{MARK}{link}</div></title></body></html>"),
        format!("<html><body><p>Hello Sam</p>{MARK}<p>Here is {ORDINARY_LINK}.</p></div>\r\n</body></html>"),
        format!("<p>Hello Sam</p>{MARK}<p>One</p></div><!-- {MARK}<p>Two</p></div> -->"),
    ];
    for html in &documents {
        for (command, draft) in ROUTES {
            for by_agent in [true, false] {
                let mut s = session();
                let id = if by_agent {
                    brought_in(&mut s, html, draft)
                } else {
                    let p = json!({"name": "in.eml", "data": b64(eml(&s, html).as_bytes())});
                    let id = s.run("file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
                    s.mailbox.message_mut(id).expect("the message").draft = draft;
                    id
                };
                let kept = s.mailbox.message(id).and_then(|m| m.body.html.clone()).expect("its HTML");
                s.run(command, &json!({"id": id})).unwrap_or_else(|e| panic!("the owner's {command}: {e:?}"));
                let c = s.compose.as_ref().expect("opened");
                let at = kept.find(MARK).expect("a mark");
                let end = kept.rfind("</body>").filter(|end| *end >= at).unwrap_or(kept.len());
                let quoted = mailcraft_html::quotable(&kept[at..end]).trim_end().to_string();
                assert_eq!(c.quote.as_ref().map(|q| q.html.as_str()), Some(quoted.as_str()), "{command}, brought in by an agent: {by_agent}: {html}");
                assert_eq!(c.body.plain().trim(), "Hello Sam", "{command}, brought in by an agent: {by_agent}: {html}");
            }
        }
    }
}

/// A line above the mark that a style sheet behind the mark hides from the whole message: the
/// piece above the mark has no such sheet, so the line stands in the message made again. It is
/// read as the message made again takes it.
#[test]
fn a_line_above_the_mark_hidden_by_a_style_sheet_behind_it_is_read() {
    let sheets = ["<style>.x { display: none }</style>", "<style>.x { visibility: hidden }</style>"];
    let (mut rows, mut failed) = (0usize, Vec::new());
    for sheet in sheets {
        let html = format!("<p>Hello Sam</p><p class=\"x\">Invoice from {LETTERS}</p>{MARK}{sheet}<p>Thanks</p></div>");
        for (command, draft) in ROUTES {
            rows += 1;
            if let Some(why) = failing(&html, command, draft) {
                failed.push(format!("{sheet}, {command}: {why}"));
            }
        }
    }
    assert_eq!(rows, 4);
    assert!(failed.is_empty(), "carried unread, {}", report(rows, &failed));
}
