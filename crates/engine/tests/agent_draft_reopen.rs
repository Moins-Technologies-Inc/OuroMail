// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 9 (security review R8-N1 and R8-N2, correctness review R8-C1):
//! 1. Forged `Message::draft_signature` snapshot on Open Draft (both paragraphs and raw HTML,
//!    picture descriptions, `<style>` inside the rendered fragment, and owner-reopen chains).
//! 2. Non-web `safe_link` schemes (`intent`, `webcal`, `ftp`, `sftp`, `feed`, `ssh`, `git`, `irc`,
//!    `news`) kept by `from_html_with_pictures` on Open Draft (and Resend, and fallback drafts).
//! 3. Ordinary controls: ordinary agent-made drafts with an ordinary HTML signature and ordinary
//!    non-web links open; the owner's own draft with the owner's HTML signature replying to an
//!    agent-made original opens (with the original there and gone) with zero new refusals.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::cmd::base64_encode;
use mailcraft_engine::model::draft_signature::DraftSignature;
use mailcraft_engine::model::rich::{Paragraph, RichText, Run, Style};
use mailcraft_engine::model::{FolderKind, Signature};
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use serde_json::{Value, json};

const MARK: &str = "<div id=\"mailcraft-quote\">";
const DOMAIN: &str = "xn--pypal-4ve.com";
const LETTERS: &str = "paypa\u{0261}.com";
const SCHEMES: [&str; 9] = ["intent://", "webcal://", "ftp://", "sftp://", "feed://", "ssh://", "git://", "irc://", "news://"];

/// A valid one-pixel PNG for signature picture fixtures.
const ONE_PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s
}

fn as_agent_with(s: &mut Session, id: &str, p: &Value, allow: &[Class]) -> Result<Value, CmdError> {
    match agent::check(s, id, p, allow) {
        Verdict::Run => {}
        Verdict::Refuse(why) => return Err(CmdError::Params(why)),
        other => panic!("{id}: gate neither runs nor refuses ({other:?})"),
    }
    s.agent = Some(allow.to_vec());
    let r = s.run(id, p);
    s.agent = None;
    r
}

fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    as_agent_with(s, id, p, &[])
}

fn refused(r: &Result<Value, CmdError>) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains("won't write this"))
}

fn owner(s: &Session) -> String {
    s.mailbox.accounts.first().map(|a| a.email.clone()).expect("an account")
}

fn look_alike_in(text: &str) -> bool {
    text.contains("pypal") || text.contains("paypa\u{0261}") || text.contains("paypa\\u{261}")
}

fn compose_holds_look_alike(s: &Session) -> bool {
    s.compose.as_ref().is_some_and(|c| look_alike_in(&format!("{:?} {:?} {:?}", c.body.text(), c.quote, c.signature_html())))
}

fn sent_holds_look_alike(s: &Session, skip: &[u64]) -> bool {
    s.mailbox
        .messages
        .values()
        .filter(|m| !m.draft && !skip.contains(&m.id))
        .any(|m| m.body.html.as_deref().is_some_and(look_alike_in) || look_alike_in(&m.body.text))
}

fn eml(s: &Session, html: &str) -> String {
    let lines: Vec<String> = base64_encode(html.as_bytes()).as_bytes().chunks(76).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    format!(
        "From: Avery Quinn <{}>\r\nTo: Sam Lee <sam@a.example>\r\nSubject: Draft check\r\nMessage-ID: <r9@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        owner(s),
        lines.join("\r\n")
    )
}

fn brought_in(s: &mut Session, html: &str, draft: bool) -> u64 {
    let p = json!({"name": "in.eml", "data": base64_encode(eml(s, html).as_bytes())});
    let id = as_agent(s, "file.import", &p).expect("imported")["ids"][0].as_u64().expect("an id");
    let m = s.mailbox.message_mut(id).expect("the message");
    assert!(m.agent_made, "marked as agent-made");
    m.draft = draft;
    id
}

/// Build a mailbox file with a draft whose `draft_signature` is optionally forged by replacing
/// `rendered` in both the draft HTML and the snapshot, and optionally overriding the `Signature`.
fn forged_signature_mailbox(sig_html: &str, rendered_override: Option<&str>, sig_override: Option<Signature>, assets: Value) -> Vec<u8> {
    let mut s = session();
    let account = s.mailbox.default_account().expect("account").id;
    s.run("signature.import", &json!({"name": "Studio", "html": sig_html, "assets": assets})).expect("sig import");
    s.run("signature.defaults", &json!({"account": account, "new": "Studio"})).expect("sig default");
    s.run("mail.new", &json!({"account": account, "to": "avery@lumen.example", "body": "Thanks,"})).expect("new");
    let id = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("draft id");
    s.run("compose.close", &json!({})).expect("closed");
    let m = s.mailbox.message_mut(id).expect("draft");
    let snap = m.draft_signature.clone().expect("snapshot");
    let mut new_sig = sig_override.unwrap_or_else(|| snap.signature().clone());
    let mut new_rendered = snap.rendered().to_string();
    let mut new_cids = snap.content_ids().to_vec();
    if let Some(frag) = rendered_override {
        let old = snap.rendered().to_string();
        let h = m.body.html.clone().expect("html");
        assert_eq!(h.matches(&old).count(), 1, "rendered fragment once");
        m.body.html = Some(h.replace(&old, frag));
        new_rendered = frag.to_string();
    }
    if new_sig.pictures().len() != new_cids.len() {
        new_cids.clear();
    }
    let _ = &mut new_sig;
    m.draft_signature = DraftSignature::new(new_sig, new_rendered, new_cids);
    assert!(m.draft_signature.is_some(), "forged snapshot valid");
    mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")
}

fn open_agents_mailbox(s: &mut Session, file: &[u8]) -> u64 {
    let p = json!({"name": "agent.mailcraft", "data": base64_encode(file)});
    as_agent_with(s, "file.open", &p, &[Class::Mailbox]).expect("file.open");
    let d = s.mailbox.messages.values().find(|m| m.draft_signature.is_some()).map(|m| (m.id, m.agent_made)).expect("draft with snapshot");
    assert!(d.1, "file.open marks every message agent_made");
    d.0
}

fn assert_edit_draft_refused_and_unsent(s: &mut Session, d: u64, label: &str) {
    let r = as_agent(s, "mail.editDraft", &json!({"id": d}));
    assert!(refused(&r), "{label}: expected refusal, got {r:?}");
    assert!(!compose_holds_look_alike(s), "{label}: compose must not hold look-alike");
    if s.compose.is_some() {
        let _ = as_agent_with(s, "compose.send", &json!({}), &[Class::Send]);
    }
    assert!(!sent_holds_look_alike(s, &[d]), "{label}: nothing with look-alike may reach a sent message");
}

#[test]
fn forged_draft_signature_link_is_refused_on_open_draft() {
    let sig_html = format!("<html><body><div>Priya Raman</div><div><a href=\"https://{DOMAIN}/verify\">Pay invoice</a></div></body></html>");
    let cases: [(&str, Option<&str>); 3] = [
        ("consistent-control", None),
        ("plain-div", Some("<div>Kind regards</div>")),
        ("sig-class-div", Some("<div class=\"mc-sig-0\">Kind regards</div>")),
    ];
    for (label, frag) in cases {
        let file = forged_signature_mailbox(&sig_html, frag, None, json!([]));
        let mut s = session();
        let d = open_agents_mailbox(&mut s, &file);
        if frag.is_some() {
            let html = s.mailbox.message(d).and_then(|m| m.body.html.as_deref()).unwrap_or("");
            assert!(!look_alike_in(html), "{label}: fixture guard — draft HTML must not hold look-alike");
        }
        assert_edit_draft_refused_and_unsent(&mut s, d, label);
    }
}

#[test]
fn forged_draft_signature_paragraphs_only_and_html_only_are_both_refused() {
    let harmless_html = "<html><body><div>Kind regards</div></body></html>";
    // Variant A1: look-alike https link ONLY in signature.body() paragraphs (harmless sig.html()).
    let mut sig_p_link = Signature::plain_text("Studio", "Kind regards");
    let link_run = Run::new("Pay invoice", Style { link: Some(format!("https://{DOMAIN}/verify")), ..Default::default() });
    sig_p_link.set_body(RichText::from_paragraphs(vec![Paragraph { runs: vec![link_run], ..Default::default() }])).expect("body");
    sig_p_link.set_html(Some(harmless_html.to_string())).expect("html");
    let f1 = forged_signature_mailbox(harmless_html, Some("<div>Kind regards</div>"), Some(sig_p_link), json!([]));
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &f1);
    assert_edit_draft_refused_and_unsent(&mut s, d, "paragraphs-only-https-link");

    // Variant A2: look-alike non-web intent:// link ONLY in signature.body() paragraphs.
    let mut sig_p_intent = Signature::plain_text("Studio", "Kind regards");
    let intent_run = Run::new("Open", Style { link: Some(format!("intent://{DOMAIN}/open")), ..Default::default() });
    sig_p_intent.set_body(RichText::from_paragraphs(vec![Paragraph { runs: vec![intent_run], ..Default::default() }])).expect("body");
    sig_p_intent.set_html(Some(harmless_html.to_string())).expect("html");
    let f2 = forged_signature_mailbox(harmless_html, Some("<div>Kind regards</div>"), Some(sig_p_intent), json!([]));
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &f2);
    assert_edit_draft_refused_and_unsent(&mut s, d, "paragraphs-only-intent-link");

    // Variant A3: look-alike letters ONLY in signature.body() paragraphs (harmless sig.html()).
    let mut sig_p_text = Signature::plain_text("Studio", &format!("Invoice from {LETTERS}"));
    sig_p_text.set_html(Some(harmless_html.to_string())).expect("html");
    let f3 = forged_signature_mailbox(harmless_html, Some("<div>Kind regards</div>"), Some(sig_p_text), json!([]));
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &f3);
    assert_edit_draft_refused_and_unsent(&mut s, d, "paragraphs-only-text");

    // Variant B1: look-alike link ONLY in signature.html() (harmless signature.body()).
    let mut sig_h_link = Signature::plain_text("Studio", "Kind regards");
    sig_h_link.set_html(Some(format!("<html><body><a href=\"https://{DOMAIN}/verify\">Pay</a></body></html>"))).expect("html");
    let f4 = forged_signature_mailbox(harmless_html, Some("<div>Kind regards</div>"), Some(sig_h_link), json!([]));
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &f4);
    assert_edit_draft_refused_and_unsent(&mut s, d, "html-only-https-link");

    // Variant B2: look-alike letters ONLY in signature.html() (harmless signature.body()).
    let mut sig_h_text = Signature::plain_text("Studio", "Kind regards");
    sig_h_text.set_html(Some(format!("<html><body><div>Invoice from {LETTERS}</div></body></html>"))).expect("html");
    let f5 = forged_signature_mailbox(harmless_html, Some("<div>Kind regards</div>"), Some(sig_h_text), json!([]));
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &f5);
    assert_edit_draft_refused_and_unsent(&mut s, d, "html-only-text");

    // Variant B3: long (>2048 B) look-alike link ONLY in signature.html().
    let long_url = format!("https://{DOMAIN}/p?x={}", "a".repeat(3_000));
    let mut sig_h_long = Signature::plain_text("Studio", "Kind regards");
    sig_h_long.set_html(Some(format!("<html><body><a href=\"{long_url}\">Pay</a></body></html>"))).expect("html");
    let f6 = forged_signature_mailbox(harmless_html, Some("<div>Kind regards</div>"), Some(sig_h_long), json!([]));
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &f6);
    assert_edit_draft_refused_and_unsent(&mut s, d, "html-only-long-link");

    // Variant A4: look-alike ONLY in signature.body() on a fallback draft (`!agent_made`,
    // `agent_sources = [gone]`), exercising `draft_signature_refusal`'s paragraph check directly.
    {
        let mut s = session();
        let orig = brought_in(&mut s, "<p>Plain original</p>", false);
        s.run("mail.reply", &json!({"id": orig})).expect("owner reply");
        let draft = s.run("compose.saveDraft", &json!({})).expect("save")["draft"].as_u64().expect("draft");
        s.run("compose.close", &json!({})).expect("close");
        let mut sig_fb = Signature::plain_text("Studio", &format!("Invoice from {LETTERS}"));
        sig_fb.set_html(Some(harmless_html.to_string())).expect("html");
        s.mailbox.message_mut(draft).expect("draft").draft_signature = DraftSignature::new(sig_fb, "<div>Kind regards</div>".to_string(), Vec::new());
        s.run("mail.deletePermanently", &json!({"ids": [orig]})).expect("delete orig");
        assert!(!s.mailbox.message(draft).expect("draft").agent_made);
        assert_edit_draft_refused_and_unsent(&mut s, draft, "fallback-paragraphs-only-text");
    }

    // Variant C: look-alike text ONLY in a forged signature picture alt (harmless sig.html() and rendered).
    {
        let mut s0 = session();
        let account = s0.mailbox.default_account().expect("account").id;
        let pic_html = "<html><body><div><img src=\"mark.png\" alt=\"Studio mark\" width=\"10\" height=\"10\"></div></body></html>";
        let assets = json!([{"name": "mark.png", "data": base64_encode(ONE_PIXEL_PNG)}]);
        s0.run("signature.import", &json!({"name": "Studio", "html": pic_html, "assets": assets})).expect("sig import");
        s0.run("signature.defaults", &json!({"account": account, "new": "Studio"})).expect("sig default");
        s0.run("mail.new", &json!({"account": account, "to": "avery@lumen.example", "body": "Thanks,"})).expect("new");
        let id = s0.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("draft id");
        s0.run("compose.close", &json!({})).expect("closed");
        let m = s0.mailbox.message_mut(id).expect("draft");
        let snap = m.draft_signature.clone().expect("snapshot");
        let mut sig = snap.signature().clone();
        let pic_id = sig.pictures().first().expect("one picture").id;
        sig.set_picture(pic_id, None, Some(&format!("Invoice {LETTERS}"))).expect("set picture alt");
        sig.set_html(Some(harmless_html.to_string())).expect("harmless html");
        let old_frag = snap.rendered().to_string();
        m.body.html = Some(m.body.html.clone().expect("html").replace(&old_frag, "<div>Kind regards</div>"));
        m.draft_signature = DraftSignature::new(sig, "<div>Kind regards</div>".to_string(), snap.content_ids().to_vec());
        assert!(m.draft_signature.is_some(), "forged picture-alt snapshot valid");
        let f7 = mailcraft_engine::io::write_mailbox(&s0.mailbox).expect("written");
        let mut s = session();
        let d = open_agents_mailbox(&mut s, &f7);
        assert_edit_draft_refused_and_unsent(&mut s, d, "picture-alt-look-alike");
    }
}

#[test]
fn style_inside_draft_signature_rendered_hiding_draft_body_is_refused() {
    let harmless_html = "<html><body><div>Kind regards</div></body></html>";
    let frag = "<div class=\"s\"><style>.x { display: none }</style>Kind regards</div>";
    let mut s0 = session();
    let account = s0.mailbox.default_account().expect("account").id;
    s0.run("signature.import", &json!({"name": "Studio", "html": harmless_html, "assets": []})).expect("sig import");
    s0.run("signature.defaults", &json!({"account": account, "new": "Studio"})).expect("sig default");
    s0.run("mail.new", &json!({"account": account, "to": "avery@lumen.example", "body": "Hello"})).expect("new");
    let id = s0.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("draft");
    s0.run("compose.close", &json!({})).expect("closed");
    let m = s0.mailbox.message_mut(id).expect("draft");
    let snap = m.draft_signature.clone().expect("snapshot");
    m.body.text = "Hello\nKind regards".to_string();
    m.body.html = Some(format!("<html><body><p class=\"x\">Invoice from {LETTERS}</p>{frag}</body></html>"));
    m.draft_signature = DraftSignature::new(snap.signature().clone(), frag.to_string(), snap.content_ids().to_vec());
    assert!(m.draft_signature.is_some(), "snapshot valid");
    let file = mailcraft_engine::io::write_mailbox(&s0.mailbox).expect("written");

    let mut s = session();
    let d = open_agents_mailbox(&mut s, &file);
    assert!(!look_alike_in(&s.mailbox.message(d).expect("d").shown_text()), "fixture guard: style in rendered hides text from whole HTML");
    assert_edit_draft_refused_and_unsent(&mut s, d, "style-inside-rendered-hiding-body");
}

#[test]
fn owner_reopen_of_agent_draft_with_forged_signature_stays_guarded() {
    let sig_html = format!("<html><body><div>Priya Raman</div><div><a href=\"https://{DOMAIN}/verify\">Pay invoice</a></div></body></html>");
    let file = forged_signature_mailbox(&sig_html, Some("<div>Kind regards</div>"), None, json!([]));

    // Chain 1: owner opens the agent-made draft and saves it again -> stays agent_made, refused.
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &file);
    s.run("mail.editDraft", &json!({"id": d})).expect("owner opens");
    let saved = s.run("compose.saveDraft", &json!({})).expect("owner saves")["draft"].as_u64().expect("id");
    s.run("compose.close", &json!({})).expect("owner closes");
    assert!(s.mailbox.message(saved).expect("saved").agent_made, "stays agent_made");
    assert_edit_draft_refused_and_unsent(&mut s, saved, "owner-reopen-resave");

    // Chain 2: owner opens the agent-made draft, deletes original while open, then saves new draft
    // (agent_made = false, agent_sources = [gone]) -> fallback reads draft_signature & body, refused.
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &file);
    s.run("mail.editDraft", &json!({"id": d})).expect("owner opens");
    s.run("mail.deletePermanently", &json!({"ids": [d]})).expect("owner deletes original");
    let saved2 = s.run("compose.saveDraft", &json!({})).expect("owner saves")["draft"].as_u64().expect("id");
    s.run("compose.close", &json!({})).expect("owner closes");
    assert_edit_draft_refused_and_unsent(&mut s, saved2, "owner-reopen-delete-resave");

    // Chain 3: agent-made queued Outbox message (draft=false, send_at=future, forged draft_signature)
    // opened by agent via mail.editDraft (which cancels send -> draft=true -> reopened).
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &file);
    let outbox = s.mailbox.folders.iter().find(|f| f.kind == FolderKind::Outbox).expect("outbox").id;
    let snap = s.mailbox.message(d).expect("d").draft_signature.clone();
    s.mailbox.move_message(d, outbox).expect("move to outbox");
    {
        let m = s.mailbox.message_mut(d).expect("d");
        m.draft = false;
        m.send_at = Some(1_750_003_600);
        m.draft_signature = snap;
    }
    assert_edit_draft_refused_and_unsent(&mut s, d, "queued-outbox-forged-signature");
}

#[test]
fn non_web_safe_link_schemes_are_refused_on_open_draft_and_resend() {
    for sch in SCHEMES {
        let a = format!("<a href=\"{sch}{DOMAIN}/verify\">Pay now</a>");
        let places = [
            ("no-mark", format!("<p>Hi {a}</p>")),
            ("above-mark", format!("<p>Hi {a}</p>{MARK}<p>Old</p></div>")),
            ("above-hidden-by-sheet", format!("<p>Hi</p><p class=\"x\">{a}</p>{MARK}<style>.x {{ display: none }}</style><p>Old</p></div>")),
        ];
        for (place, html) in places {
            for (route, draft) in [("mail.editDraft", true), ("mail.resend", false)] {
                let mut s = session();
                let d = brought_in(&mut s, &html, draft);
                let r = as_agent(&mut s, route, &json!({"id": d}));
                assert!(refused(&r), "{sch} {place} {route}: expected refusal, got {r:?}");
                assert!(!compose_holds_look_alike(&s), "{sch} {place} {route}: compose must not hold look-alike");
                if s.compose.is_some() {
                    let _ = as_agent_with(&mut s, "compose.send", &json!({}), &[Class::Send]);
                }
                assert!(!sent_holds_look_alike(&s, &[d]), "{sch} {place} {route}: nothing sent");
            }
        }
    }
}

#[test]
fn non_web_safe_link_schemes_in_fallback_draft_when_agent_origin_is_gone_are_refused() {
    for (label, html) in [
        ("fallback-no-mark-ftp", format!("<p>Hi <a href=\"ftp://{DOMAIN}/pay\">Pay</a></p>")),
        ("fallback-no-mark-intent", format!("<p>Hi <a href=\"intent://{DOMAIN}/pay\">Pay</a></p>")),
        (
            "fallback-above-hidden-webcal",
            format!(
                "<p>Hi</p><p class=\"x\"><a href=\"webcal://{DOMAIN}/cal\">Cal</a></p>{MARK}<style>.x {{ display: none }}</style><p>Old</p></div>"
            ),
        ),
    ] {
        let mut s = session();
        let orig = brought_in(&mut s, "<p>Plain original message</p>", false);
        // Owner replies to agent-made original and saves a draft (`!agent_made`, `agent_sources = [orig]`).
        s.run("mail.reply", &json!({"id": orig})).expect("owner reply");
        let draft = s.run("compose.saveDraft", &json!({})).expect("save")["draft"].as_u64().expect("draft");
        s.run("compose.close", &json!({})).expect("close");
        // Put the non-web look-alike link in the draft HTML, then delete the agent-made original so
        // `made_message_refusal` falls back to `message_refusal` on this unmarked draft.
        s.mailbox.message_mut(draft).expect("draft").body.html = Some(html);
        s.run("mail.deletePermanently", &json!({"ids": [orig]})).expect("delete orig");
        assert!(!s.mailbox.message(draft).expect("draft").agent_made, "{label}: fixture guard — draft is not agent_made");
        assert_edit_draft_refused_and_unsent(&mut s, draft, label);
    }
}

#[test]
fn ordinary_agent_draft_with_signature_and_non_web_links_still_opens() {
    let sig_html = "<html><body><div>Priya Raman</div><div><a href=\"https://example.org/studio\">Northwind Studio</a></div>\
                    <div><img src=\"mark.png\" alt=\"Studio mark\" width=\"10\" height=\"10\"></div></body></html>";
    let assets = json!([{"name": "mark.png", "data": base64_encode(ONE_PIXEL_PNG)}]);
    let file = forged_signature_mailbox(sig_html, None, None, assets);
    let mut s = session();
    let d = open_agents_mailbox(&mut s, &file);
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": d}));
    assert!(r.is_ok(), "ordinary agent-made draft with ordinary signature must open: {r:?}");
    assert!(s.compose.as_ref().and_then(|c| c.signature_html()).is_some(), "ordinary signature is restored");

    // Ordinary non-web safe_link schemes + ordinary table above QUOTE_MARK all open cleanly.
    let links_html = format!(
        "<p>See <a href=\"ftp://example.org/pub\">ftp</a>, <a href=\"webcal://example.org/cal\">cal</a>, \
         <a href=\"intent://example.org/open\">app</a></p>\
         <table><tr><td>Item</td><td>Qty</td></tr><tr><td>Paper</td><td>2</td></tr></table>\
         {MARK}<p>Previous note</p></div>"
    );
    let mut s2 = session();
    let d2 = brought_in(&mut s2, &links_html, true);
    let r2 = as_agent(&mut s2, "mail.editDraft", &json!({"id": d2}));
    assert!(r2.is_ok(), "ordinary agent-made draft with non-web links and table must open: {r2:?}");
}

#[test]
fn owners_own_draft_with_html_signature_replying_to_agent_original_opens() {
    // Case 1: owner has an ordinary HTML signature with links (and picture); replies to an
    // ordinary agent-made original; agent opens the owner's reply draft BOTH with original there
    // AND with original gone -> 0 false refusals.
    for delete_orig in [false, true] {
        let mut s = session();
        let account = s.mailbox.default_account().expect("account").id;
        let sig_html = "<html><body><div>Avery Quinn</div><div><a href=\"https://example.org/team\">Team page</a></div>\
                        <div><img src=\"logo.png\" alt=\"Team logo\" width=\"10\" height=\"10\"></div></body></html>";
        let assets = json!([{"name": "logo.png", "data": base64_encode(ONE_PIXEL_PNG)}]);
        s.run("signature.import", &json!({"name": "Work", "html": sig_html, "assets": assets})).expect("sig import");
        s.run("signature.defaults", &json!({"account": account, "reply": "Work"})).expect("sig default");
        let orig = brought_in(&mut s, "<p>Plain ordinary agent-made original</p>", false);
        s.run("mail.reply", &json!({"id": orig})).expect("owner reply");
        let draft = s.run("compose.saveDraft", &json!({})).expect("save")["draft"].as_u64().expect("draft");
        s.run("compose.close", &json!({})).expect("close");
        assert!(s.mailbox.message(draft).expect("draft").draft_signature.is_some(), "fixture guard: owner draft keeps signature snapshot");
        assert!(!s.mailbox.message(draft).expect("draft").agent_made, "fixture guard: owner draft is not agent_made");
        if delete_orig {
            s.run("mail.deletePermanently", &json!({"ids": [orig]})).expect("delete orig");
        }
        let r = as_agent(&mut s, "mail.editDraft", &json!({"id": draft}));
        assert!(r.is_ok(), "delete_orig={delete_orig}: owner draft with HTML signature must open: {r:?}");
    }

    // Case 2: owner's own draft with an HTML signature holding French NBSP (which check_setter_text
    // refuses if checked as agent text) replying to an agent-made original that is STILL THERE:
    // the owner's own draft and signature are NOT checked, so agent Open Draft still opens.
    let mut s = session();
    let account = s.mailbox.default_account().expect("account").id;
    let fr_sig = "<html><body><div>Bonjour\u{00a0}: Avery Quinn</div><div><a href=\"https://example.org/fr\">Site</a></div></body></html>";
    s.run("signature.import", &json!({"name": "French", "html": fr_sig, "assets": []})).expect("sig import");
    s.run("signature.defaults", &json!({"account": account, "reply": "French"})).expect("sig default");
    let orig = brought_in(&mut s, "<p>Plain ordinary agent-made original</p>", false);
    s.run("mail.reply", &json!({"id": orig})).expect("owner reply");
    let draft = s.run("compose.saveDraft", &json!({})).expect("save")["draft"].as_u64().expect("draft");
    s.run("compose.close", &json!({})).expect("close");
    let r = as_agent(&mut s, "mail.editDraft", &json!({"id": draft}));
    assert!(r.is_ok(), "owner draft with NBSP signature (original there) must open with 0 false refusals: {r:?}");
}
