// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Confirmation guards before dropping HTML signature formatting in File › Signatures
//! (HTML -> Rich text) and before switching a message's HTML signature to editable text
//! in the composer ("Edit signature as text").

use mailcraft_model::rich::RichText;
use serde_json::json;

use crate::MailApp;
use crate::dialogs::{Dialog, Question};

/// Normalize line endings and outer whitespace for canonical round-trip comparison.
fn normalize_html(html: &str) -> String {
    html.replace("\r\n", "\n").trim().to_string()
}

/// Whether switching an HTML signature to Rich text would lose HTML-only formatting.
///
/// Empty or whitespace-only HTML, and HTML that matches `rich::to_html` of the signature's
/// stand-in rich-text body after line-ending and outer-whitespace normalization (e.g. clicking
/// HTML on a rich signature and immediately clicking back to Rich text), loses nothing and
/// switches directly. Anything else (`<style>`, tables, images, custom `style=` attributes,
/// `<hr>`, `<span lang>`, or other HTML markup) is lossy and must be confirmed.
pub(crate) fn switch_to_rich_is_lossy(html: &str, body: &RichText) -> bool {
    let trimmed = html.trim();
    if trimmed.is_empty() {
        return false;
    }
    normalize_html(trimmed) != normalize_html(&mailcraft_engine::mime::rich::to_html(body))
}

/// Temp-data key holding the signature name whose File tab should be disabled once the
/// owner confirms switching its underlying HTML signature to Rich text.
fn switch_asked() -> egui::Id {
    egui::Id::unique("mailcraft-signature-switch-rich-asked")
}

/// Handle clicking the Rich text tab in File › Signatures.
///
/// When the open signature carries lossy HTML, asks for confirmation before clearing HTML
/// (and before disabling the File tab, when clicked from File). Otherwise disables File if
/// needed and switches straight to Rich text.
pub(crate) fn on_rich_tab_clicked(app: &mut MailApp, ctx: &egui::Context, name: &str, file_tab: bool, html: Option<&str>) {
    if let Some(source) = html
        && let Some(edit) = app.session.signature_edit.as_ref()
        && switch_to_rich_is_lossy(source, edit.body.text())
    {
        ask_switch_to_rich(app, ctx, name, file_tab);
        return;
    }
    if file_tab && let Err(why) = app.run("ui.signatureFile", json!({"name": name, "enabled": false})) {
        crate::signatures::refuse(app, why);
        return;
    }
    if html.is_some() {
        app.signature_note = None;
        if let Err(why) = app.run("signature.html", json!({"html": serde_json::Value::Null})) {
            crate::signatures::refuse(app, why);
        }
    }
}

/// Ask before clearing a lossy HTML signature to Rich text. Nothing is asked over another dialog.
pub(crate) fn ask_switch_to_rich(app: &mut MailApp, ctx: &egui::Context, name: &str, from_file: bool) {
    if app.dialog.is_some() {
        return;
    }
    let mut ask = Box::new(Question::new(
        tl!("Switch to Rich Text?"),
        tl!("Switching to Rich text removes styles, tables, remote or linked pictures, and custom HTML formatting, leaving only the simpler rich-text copy.").to_string(),
        tl!("Switch to Rich text"),
        json!({}),
    ));
    ask.cancel = Some(tl!("Keep HTML").to_string());
    app.set_dialog(Some(Dialog::Confirm {
        command: "signature.html".to_string(),
        params: json!({"name": name, "html": serde_json::Value::Null}),
        ask,
    }));
    if from_file {
        ctx.data_mut(|d| d.insert_temp(switch_asked(), name.to_string()));
    }
}

/// Complete a confirmed File-tab -> Rich text switch once the dialog closes.
///
/// If the owner confirmed, `signature.html` cleared the open signature's HTML and we now
/// disable the File tab; if the owner cancelled or pressed Escape, HTML is still present and
/// the File tab stays untouched.
pub(crate) fn after_switch_question(app: &mut MailApp, ctx: &egui::Context) {
    if app.dialog.is_some() {
        return;
    }
    let Some(name) = ctx.data(|d| d.get_temp::<String>(switch_asked())) else { return };
    ctx.data_mut(|d| d.remove::<String>(switch_asked()));
    let switched = app.session.signature_edit.as_ref().is_some_and(|e| e.signature.name.eq_ignore_ascii_case(&name) && e.signature.html().is_none());
    if switched && crate::signature_files::setting_for_name(app, &name).enabled {
        if let Err(why) = app.run("ui.signatureFile", json!({"name": name, "enabled": false})) {
            crate::signatures::refuse(app, why);
        } else {
            app.signature_note = None;
        }
    }
}

/// Ask before switching the composer's HTML signature preview to editable text.
/// Nothing is asked over another dialog.
pub(crate) fn ask_compose_as_text(app: &mut MailApp) {
    if app.dialog.is_some() {
        return;
    }
    let mut params = json!({"value": true});
    if let (Some(compose), Some(map)) = (app.session.compose_id(), params.as_object_mut()) {
        map.insert("compose".into(), json!(compose));
    }
    let mut ask = Box::new(Question::new(
        tl!("Edit Signature as Text?"),
        tl!("This message will send the simpler text copy shown in the editor instead of the HTML signature's design. Your saved signature is unchanged; this affects only this message, and cannot be undone once you edit the text.").to_string(),
        tl!("Edit as text"),
        json!({}),
    ));
    ask.cancel = Some(tl!("Keep HTML").to_string());
    app.set_dialog(Some(Dialog::Confirm { command: "compose.signatureAsText".to_string(), params, ask }));
}
