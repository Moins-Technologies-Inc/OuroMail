// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Confirmation dialogs before switching a lossy HTML signature to Rich text in File › Signatures
//! and before Composer "Edit signature as text" (OuroMail #7).

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use mailcraft_engine::Session;
use serde_json::json;

use crate::dialogs::Dialog;
use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;
const SIZE: (f32, f32) = (1280.0, 900.0);
const NAME: &str = "Harbour Studio";

const LOSSY_HTML: &str = "<style>.sig{color:#0e968e}</style>\n<table cellpadding=\"0\" cellspacing=\"0\" width=\"520\"><tr><td style=\"font-family:Georgia,serif\"><b>Priya Raman</b><hr><span lang=\"fr\">Directrice</span></td><td><a href=\"https://harbour.example\"><img src=\"https://harbour.example/logo.png\" alt=\"Harbour Studio\" width=\"120\" height=\"40\"></a></td></tr></table>";

const LIGHT_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn app() -> MailApp {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    let _ = app.execute("ui.dismissReminder", json!({"all": true}));
    app
}

fn window(app: MailApp) -> Harness<'static, MailApp> {
    let mut harness = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(SIZE.0, SIZE.1)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    harness.run_steps(4);
    harness
}

fn click(h: &mut Harness<'static, MailApp>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
}

fn press_escape(h: &mut Harness<'static, MailApp>) {
    for pressed in [true, false] {
        h.event(egui::Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
}

fn click_tab(h: &mut Harness<'static, MailApp>, label: &str) {
    let rect = h.get_by_label(label).rect();
    click(h, rect.center());
}

fn open_html_signature(html: &str) -> Harness<'static, MailApp> {
    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman", "default": true})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("signature.html", json!({"html": html})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    window(a)
}

fn open_rich_signature(text: &str) -> Harness<'static, MailApp> {
    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": text, "default": true})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    window(a)
}

fn open_compose_with_html_signature(html: &str) -> Harness<'static, MailApp> {
    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman", "default": true})).unwrap();
    a.execute("signature.html", json!({"name": NAME, "html": html})).unwrap();
    a.execute("mail.new", json!({"to": "maya@lumen.example", "body": "Hello"})).unwrap();
    a.execute("compose.formatHtml", json!({})).unwrap();
    window(a)
}

fn open_html(h: &Harness<'static, MailApp>) -> Option<String> {
    h.state().session.signature_edit.as_ref().and_then(|e| e.signature.html()).map(str::to_string)
}

#[test]
fn rich_tab_on_lossy_html_asks_and_cancel_or_escape_preserves_html_byte_for_byte() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let mut h = open_html_signature(LOSSY_HTML);
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML));

    click_tab(&mut h, "Rich text");
    match &h.state().dialog {
        Some(Dialog::Confirm { command, ask, .. }) => {
            assert_eq!(command, "signature.html");
            assert_eq!(ask.title, "Switch to Rich Text?");
            assert_eq!(ask.action, "Switch to Rich text");
            assert_eq!(ask.cancel.as_deref(), Some("Keep HTML"));
            assert!(ask.text.contains("styles") && ask.text.contains("tables"), "body: {}", ask.text);
        }
        other => panic!("expected Dialog::Confirm, got {:?}", other.as_ref().map(Dialog::name)),
    }
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML), "HTML must stay untouched before confirmation");

    let cancel = h.state().hit.rect("questionCancel", 0).expect("questionCancel hit rect");
    click(&mut h, cancel.center());
    assert!(h.state().dialog.is_none(), "Keep HTML closes dialog");
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML), "Keep HTML preserves HTML byte-for-byte");
    assert!(h.state().hit.rect("signatureHtmlSource", 0).is_some(), "still on HTML source editor");

    click_tab(&mut h, "Rich text");
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "signature.html"));
    press_escape(&mut h);
    assert!(h.state().dialog.is_none(), "Escape closes dialog");
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML), "Escape preserves HTML byte-for-byte");
    assert!(h.state().hit.rect("signatureHtmlSource", 0).is_some());
}

#[test]
fn rich_tab_on_lossy_html_confirm_clears_html_and_switches_to_rich() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let mut h = open_html_signature(LOSSY_HTML);
    h.state_mut().signature_note = Some(crate::signatures::Note { text: "old note".into(), error: true });

    click_tab(&mut h, "Rich text");
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "signature.html"));

    let confirm = h.state().hit.rect("questionAction", 0).expect("questionAction hit rect");
    click(&mut h, confirm.center());
    assert!(h.state().dialog.is_none());
    assert_eq!(open_html(&h), None, "Confirm clears Signature::html");
    assert!(h.state().hit.rect("signatureHtmlSource", 0).is_none(), "HTML editor replaced by rich text");
    assert!(h.state().signature_note.is_none(), "stale signature_note cleared on switch");
    let plain = h.state().session.signature_edit.as_ref().unwrap().body.plain();
    assert!(plain.contains("Priya Raman"), "stand-in text preserved: {plain:?}");
}

#[test]
fn rich_tab_on_each_lossy_html_feature_opens_confirm_dialog() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let cases = [
        ("style-tag", "<style>p{color:#123456}</style><p>Priya</p>"),
        ("table", "<table><tr><td>Priya</td></tr></table>"),
        ("remote-img", "<p>Priya</p><img src=\"https://harbour.example/logo.png\" alt=\"Logo\">"),
        ("inline-style", "<div style=\"padding:12px;border-left:2px solid #0e968e\">Priya</div>"),
        ("linked-img", "<a href=\"https://harbour.example\"><img src=\"https://harbour.example/x.png\" alt=\"X\"></a>"),
        ("hr", "<p>Priya</p><hr><p>Harbour</p>"),
        ("span-lang", "<p><span lang=\"fr\">Bonjour</span></p>"),
    ];
    for (label, html) in cases {
        let mut h = open_html_signature(html);
        click_tab(&mut h, "Rich text");
        assert!(
            matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "signature.html"),
            "{label}: expected confirm dialog"
        );
        assert_eq!(open_html(&h).as_deref(), Some(html), "{label}: HTML changed before confirm");
    }

    // Imported HTML signature owning a bound cid: picture must also ask.
    let mut a = app();
    let b64 = crate::files::base64_lite::encode(LIGHT_PNG);
    let imported = "<div>Priya</div><img src=\"logo.png\" alt=\"Logo\" width=\"12\" height=\"12\">";
    a.execute("signature.import", json!({"name": "Imported", "html": imported, "assets": [{"name": "logo.png", "data": b64}]})).unwrap();
    a.execute("signature.open", json!({"name": "Imported"})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    let expected = a.session.signature_edit.as_ref().and_then(|e| e.signature.html()).unwrap().to_string();
    let mut h = window(a);
    click_tab(&mut h, "Rich text");
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "signature.html"));
    assert_eq!(open_html(&h).as_deref(), Some(expected.as_str()));
}

#[test]
fn rich_tab_on_trivial_or_roundtripping_html_switches_without_dialog() {
    let _language = crate::i18n::RestoreLanguage::hold();
    for empty in ["", "   \n\t  "] {
        let mut h = open_html_signature(empty);
        click_tab(&mut h, "Rich text");
        assert!(h.state().dialog.is_none(), "empty HTML {empty:?} must not nag");
        assert_eq!(open_html(&h), None);
    }

    // Rich -> HTML -> Rich immediately without adding HTML-only markup: no dialog.
    let mut h = open_rich_signature("Priya Raman\nHarbour Studio");
    click_tab(&mut h, "HTML");
    assert!(h.state().dialog.is_none(), "Rich -> HTML must not open a dialog");
    assert!(open_html(&h).is_some());
    click_tab(&mut h, "Rich text");
    assert!(h.state().dialog.is_none(), "round-tripping HTML -> Rich must not nag");
    assert_eq!(open_html(&h), None);

    // Same canonical HTML with LF line endings and outer whitespace: no dialog.
    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman\nHarbour Studio"})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    let canonical = mailcraft_engine::mime::rich::to_html(a.session.signature_edit.as_ref().unwrap().body.text());
    let lf_padded = format!("  {}\n", canonical.replace("\r\n", "\n"));
    a.execute("signature.html", json!({"html": lf_padded})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    let mut h = window(a);
    click_tab(&mut h, "Rich text");
    assert!(h.state().dialog.is_none(), "LF/whitespace-normalized canonical HTML must not nag");
    assert_eq!(open_html(&h), None);
}

#[test]
fn rich_tab_from_file_tab_on_lossy_html_asks_first_and_keeps_file_tab_on_cancel_and_escape() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sig.html");
    std::fs::write(&path, LOSSY_HTML).unwrap();

    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman", "default": true})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("signature.html", json!({"html": LOSSY_HTML})).unwrap();
    a.execute("ui.signatureFile", json!({"name": NAME, "path": path, "enabled": true})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    let mut h = window(a);
    assert!(crate::signature_files::setting_for_name(h.state(), NAME).enabled);

    // Click Rich text from File tab: must ask BEFORE disabling file_tab.
    click_tab(&mut h, "Rich text");
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "signature.html"));
    assert!(crate::signature_files::setting_for_name(h.state(), NAME).enabled, "file_tab must not be disabled before confirm");
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML));

    // Cancel keeps File tab active and HTML untouched.
    let cancel = h.state().hit.rect("questionCancel", 0).expect("questionCancel hit rect");
    click(&mut h, cancel.center());
    assert!(h.state().dialog.is_none());
    assert!(crate::signature_files::setting_for_name(h.state(), NAME).enabled, "Cancel keeps File tab enabled");
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML));

    // Escape also keeps File tab active and HTML untouched.
    click_tab(&mut h, "Rich text");
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "signature.html"));
    press_escape(&mut h);
    assert!(h.state().dialog.is_none());
    assert!(crate::signature_files::setting_for_name(h.state(), NAME).enabled, "Escape keeps File tab enabled");
    assert_eq!(open_html(&h).as_deref(), Some(LOSSY_HTML));

    // Confirm disables File tab and clears HTML.
    click_tab(&mut h, "Rich text");
    let confirm = h.state().hit.rect("questionAction", 0).expect("questionAction hit rect");
    click(&mut h, confirm.center());
    assert!(h.state().dialog.is_none());
    assert!(!crate::signature_files::setting_for_name(h.state(), NAME).enabled, "Confirm disables File tab");
    assert_eq!(open_html(&h), None, "Confirm clears HTML");
    assert!(h.state().hit.rect("signatureFileChoose", 0).is_none());
    assert!(h.state().hit.rect("signatureHtmlSource", 0).is_none());
}

#[test]
fn rich_tab_from_file_tab_on_trivial_html_switches_without_dialog() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sig.txt");
    std::fs::write(&path, b"File signature").unwrap();

    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman", "default": true})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("signature.html", json!({"html": ""})).unwrap();
    a.execute("ui.signatureFile", json!({"name": NAME, "path": path, "enabled": true})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    let mut h = window(a);

    click_tab(&mut h, "Rich text");
    assert!(h.state().dialog.is_none());
    assert!(!crate::signature_files::setting_for_name(h.state(), NAME).enabled);
    assert_eq!(open_html(&h), None);
}

#[test]
fn compose_edit_signature_as_text_asks_and_cancel_or_escape_keeps_html() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let mut h = open_compose_with_html_signature(LOSSY_HTML);
    assert!(h.state().hit.rect("composeSignature", 0).is_some());

    let link = h.state().hit.rect("composeSignatureAsText", 0).expect("composeSignatureAsText hit rect");
    click(&mut h, link.center());
    match &h.state().dialog {
        Some(Dialog::Confirm { command, ask, .. }) => {
            assert_eq!(command, "compose.signatureAsText");
            assert_eq!(ask.title, "Edit Signature as Text?");
            assert_eq!(ask.action, "Edit as text");
            assert_eq!(ask.cancel.as_deref(), Some("Keep HTML"));
            assert!(ask.text.contains("simpler text copy") && ask.text.contains("only this message"), "body: {}", ask.text);
        }
        other => panic!("expected Dialog::Confirm, got {:?}", other.as_ref().map(Dialog::name)),
    }
    let sig = h.state().session.compose.as_ref().and_then(|c| c.signature.as_ref()).unwrap();
    assert!(!sig.as_text, "as_text must remain false before confirm");

    let cancel = h.state().hit.rect("questionCancel", 0).expect("questionCancel hit rect");
    click(&mut h, cancel.center());
    assert!(h.state().dialog.is_none());
    assert!(!h.state().session.compose.as_ref().unwrap().signature.as_ref().unwrap().as_text);
    assert!(h.state().hit.rect("composeSignature", 0).is_some(), "HTML signature stays active after Cancel");

    let link = h.state().hit.rect("composeSignatureAsText", 0).expect("composeSignatureAsText hit rect");
    click(&mut h, link.center());
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "compose.signatureAsText"));
    press_escape(&mut h);
    assert!(h.state().dialog.is_none());
    assert!(!h.state().session.compose.as_ref().unwrap().signature.as_ref().unwrap().as_text);
    assert!(h.state().hit.rect("composeSignature", 0).is_some(), "HTML signature stays active after Escape");
}

#[test]
fn compose_edit_signature_as_text_confirm_switches_and_leaves_saved_signature_unchanged() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let mut h = open_compose_with_html_signature(LOSSY_HTML);
    let link = h.state().hit.rect("composeSignatureAsText", 0).expect("composeSignatureAsText hit rect");
    click(&mut h, link.center());
    assert!(matches!(&h.state().dialog, Some(Dialog::Confirm { command, .. }) if command == "compose.signatureAsText"));

    let confirm = h.state().hit.rect("questionAction", 0).expect("questionAction hit rect");
    click(&mut h, confirm.center());
    assert!(h.state().dialog.is_none());
    assert!(h.state().session.compose.as_ref().unwrap().signature.as_ref().unwrap().as_text);
    assert!(h.state().hit.rect("composeSignature", 0).is_none());
    assert!(h.state().hit.rect("composeSignatureAsHtml", 0).is_some());
    assert_eq!(
        h.state().session.mailbox.signature(NAME).and_then(|s| s.html()),
        Some(LOSSY_HTML),
        "saved mailbox signature HTML must stay untouched"
    );
}

#[test]
fn html_tab_from_rich_text_switches_without_dialog() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let mut h = open_rich_signature("Priya Raman");
    click_tab(&mut h, "HTML");
    assert!(h.state().dialog.is_none(), "Rich text -> HTML must not ask");
    assert!(open_html(&h).is_some());
    assert!(h.state().hit.rect("signatureHtmlSource", 0).is_some());
}

#[test]
fn direct_commands_bypass_ui_confirmation_dialogs() {
    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman", "default": true})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("signature.html", json!({"html": LOSSY_HTML})).unwrap();
    a.execute("signature.html", json!({"html": null})).unwrap();
    assert!(a.dialog.is_none(), "direct signature.html(null) opens no dialog");
    assert_eq!(a.session.signature_edit.as_ref().and_then(|e| e.signature.html()), None);

    a.execute("signature.html", json!({"name": NAME, "html": LOSSY_HTML})).unwrap();
    a.execute("signature.save", json!({})).unwrap();
    a.execute("mail.new", json!({"to": "maya@lumen.example", "body": "Hello"})).unwrap();
    a.execute("compose.formatHtml", json!({})).unwrap();
    a.execute("compose.signatureAsText", json!({"value": true})).unwrap();
    assert!(a.dialog.is_none(), "direct compose.signatureAsText opens no dialog");
    assert!(a.session.compose.as_ref().unwrap().signature.as_ref().unwrap().as_text);
}

#[test]
fn does_not_open_over_an_existing_dialog() {
    let mut a = app();
    a.execute("signature.set", json!({"name": NAME, "text": "Priya Raman", "default": true})).unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("signature.html", json!({"html": LOSSY_HTML})).unwrap();
    a.execute("mail.new", json!({"to": "maya@lumen.example", "body": "Hello"})).unwrap();
    a.set_dialog(Some(Dialog::Refused { text: "Existing dialog".into() }));

    let ctx = egui::Context::default();
    crate::signature_switch_confirm::ask_switch_to_rich(&mut a, &ctx, NAME, true);
    assert!(matches!(&a.dialog, Some(Dialog::Refused { text }) if text == "Existing dialog"));

    crate::signature_switch_confirm::ask_compose_as_text(&mut a);
    assert!(matches!(&a.dialog, Some(Dialog::Refused { text }) if text == "Existing dialog"));
}

#[test]
fn formatted_rich_signature_roundtrips_through_html_tab_without_dialog() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let mut a = app();
    a.execute(
        "signature.set",
        json!({"name": NAME, "html": "<div><b>Priya Raman</b></div><div><a href=\"https://harbour.example\">harbour.example</a></div>"}),
    )
    .unwrap();
    a.execute("signature.open", json!({"name": NAME})).unwrap();
    a.execute("ui.backstage", json!({"value": true, "page": "signatures"})).unwrap();
    let mut h = window(a);

    click_tab(&mut h, "HTML");
    assert!(h.state().dialog.is_none());
    assert!(open_html(&h).is_some());

    click_tab(&mut h, "Rich text");
    assert!(h.state().dialog.is_none(), "formatted rich signature round-tripping via HTML tab must not nag");
    assert_eq!(open_html(&h), None);
}
