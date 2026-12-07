// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, owner decision 1, the parts of a message an agent's command brought in: its HTML
//! is read as well as its text part (what the reading pane shows can differ from the text part,
//! GHSA-xh67-66vf-wmp6), and a link address in it is read even where its words read as nothing
//! else would refuse.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";
const LOOK_URL: &str = "https://paypa\u{0261}.com/login";
const SAM: &str = "Sam Lee <sam@a.example>";
const ANSWERS: [&str; 5] = ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment", "mail.replyAndDelete"];

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    match agent::check(s, id, p, &[]) {
        Verdict::Run => {}
        other => panic!("{id}: the gate lets it run ({other:?})"),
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

fn head(subject: &str, tag: &str, kind: &str) -> String {
    format!(
        "From: {SAM}\r\nTo: Avery Quinn <avery@lumen.example>\r\nSubject: {subject}\r\nMessage-ID: <{tag}@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: {kind}\r\n\r\n"
    )
}

/// A text part and an HTML part that say different things.
fn alternative(text: &str, html: &str, tag: &str) -> String {
    format!(
        "{}--b1\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n--b1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n--b1--\r\n",
        head("Plan", tag, "multipart/alternative; boundary=\"b1\"")
    )
}

fn html_only(html: &str, tag: &str) -> String {
    format!("{}{html}\r\n", head("Plan", tag, "text/html; charset=utf-8"))
}

fn import(s: &mut Session, eml: &str) -> u64 {
    let r = as_agent(s, "file.import", &json!({"name": "in.eml", "data": b64(eml.as_bytes())})).expect("imported");
    r["ids"][0].as_u64().expect("an id")
}

fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

/// The HTML part the reading pane shows is read, though the text part beside it says nothing
/// that would be refused.
#[test]
fn an_agent_imported_html_part_is_read_beside_its_text_part() {
    for id in ANSWERS {
        let mut s = session();
        let m = import(&mut s, &alternative("Hello Sam, see you soon.", &format!("<p>{LOOK}</p>"), "p1"));
        let r = as_agent(&mut s, id, &json!({"id": m}));
        assert!(refused(&r, id), "{id}: {r:?}");
        assert_eq!(open_count(&s), 0, "{id}: nothing opened");
    }
}

/// A link address is read on its own: words that read as ordinary text don't hide it.
#[test]
fn an_agent_imported_link_is_read_under_ordinary_words() {
    for id in ANSWERS {
        let mut s = session();
        let m = import(&mut s, &html_only(&format!("<p>Please see the plan.</p><p><a href=\"{LOOK_URL}\">the plan</a></p>"), "p2"));
        let r = as_agent(&mut s, id, &json!({"id": m}));
        assert!(refused(&r, id), "{id}: {r:?}");
        assert_eq!(open_count(&s), 0, "{id}: nothing opened");
    }
}

/// The same messages with ordinary words and an ordinary link open.
#[test]
fn ordinary_agent_imported_parts_open() {
    for id in ANSWERS {
        let mut s = session();
        let m = import(
            &mut s,
            &alternative("Hello Sam, see you soon.", "<p>Hello Sam, see <a href=\"https://example.org/plan\">the plan</a>.</p>", "p3"),
        );
        as_agent(&mut s, id, &json!({"id": m})).unwrap_or_else(|e| panic!("{id}: opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{id}");
    }
}

/// The text part is read as well as what the reading pane shows: a reply, a forward or Resend
/// carries it to those who read the text part.
#[test]
fn an_agent_imported_text_part_is_read_beside_its_html() {
    for id in ANSWERS {
        let mut s = session();
        let m = import(&mut s, &alternative(&format!("Hello Sam,\r\n{LOOK}"), "<p>Hello Sam, see you soon.</p>", "p4"));
        let r = as_agent(&mut s, id, &json!({"id": m}));
        assert!(refused(&r, id), "{id}: {r:?}");
        assert_eq!(open_count(&s), 0, "{id}: nothing opened");
    }
}

/// A link address in the HTML is read on its own, though neither part's words hold it.
#[test]
fn an_agent_imported_link_beside_a_text_part_is_read() {
    for id in ANSWERS {
        let mut s = session();
        let m = import(&mut s, &alternative("Please see the plan.", &format!("<p>Please see <a href=\"{LOOK_URL}\">the plan</a>.</p>"), "p5"));
        let r = as_agent(&mut s, id, &json!({"id": m}));
        assert!(refused(&r, id), "{id}: {r:?}");
        assert_eq!(open_count(&s), 0, "{id}: nothing opened");
    }
}

/// A message file from the owner whose HTML part alone holds a link to `url`: its Subject, its
/// text part and what the reading pane shows of it are plain ASCII words.
fn href_only(s: &Session, url: &str) -> String {
    let me = format!("Avery Quinn <{}>", s.mailbox.accounts[0].email);
    format!(
        "From: {me}\r\nTo: sam@a.example\r\nSubject: Plan\r\nMessage-ID: <k@a.example>\r\nDate: Mon, 16 Jun 2025 09:00:00 +0000\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"zz\"\r\n\r\n--zz\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
         Click here\r\n--zz\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p><a href=\"{url}\">Click here</a></p>\r\n--zz--\r\n"
    )
}

/// The security review's k1 and k2: a host that goes elsewhere than it reads, written in ASCII
/// (Punycode; a name and an @ before the host) only in the `href` of an agent's message. Nothing
/// else of the message would be refused, so only the read of its link addresses stops it.
#[test]
fn an_ascii_link_address_only_in_the_html_of_an_agents_message_is_read() {
    for url in ["https://xn--paypa-vmc.com/login", "https://paypal.com@evil.example/"] {
        for id in ["mail.editDraft", "mail.forward", "mail.resend"] {
            let mut s = session();
            let kind = if id == "mail.editDraft" { mailcraft_engine::model::FolderKind::Drafts } else { mailcraft_engine::model::FolderKind::Inbox };
            let folder = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, kind).expect("folder");
            let raw = href_only(&s, url);
            let p = json!({"name": "m.eml", "data": b64(raw.as_bytes()), "folder": folder});
            let m = as_agent(&mut s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
            let r = as_agent(&mut s, id, &json!({"id": m}));
            assert!(refused(&r, id), "{url} {id}: {r:?}");
            assert_eq!(open_count(&s), 0, "{url} {id}: nothing opened");
        }
    }
}

/// The same message with an ordinary address opens.
#[test]
fn an_ordinary_link_address_only_in_the_html_of_an_agents_message_opens() {
    for id in ["mail.editDraft", "mail.forward", "mail.resend"] {
        let mut s = session();
        let kind = if id == "mail.editDraft" { mailcraft_engine::model::FolderKind::Drafts } else { mailcraft_engine::model::FolderKind::Inbox };
        let folder = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, kind).expect("folder");
        let raw = href_only(&s, "https://example.org/login");
        let p = json!({"name": "m.eml", "data": b64(raw.as_bytes()), "folder": folder});
        let m = as_agent(&mut s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
        as_agent(&mut s, id, &json!({"id": m})).unwrap_or_else(|e| panic!("{id}: opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{id}");
    }
}
