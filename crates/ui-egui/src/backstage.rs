// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Backstage (File): accounts and the mailbox, opening and exporting, options, About.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};
use mailcraft_model::{AccountKind, Security};
use mailcraft_time::Weekday;
use serde_json::json;

use crate::theme::{Tokens, regular, semibold};
use crate::{MailApp, icons};

/// The pages: code, label, icon.
pub const PAGES: &[(&str, &str, &str)] = &[
    ("info", "Info", "info"),
    ("open", "Open & Export", "import"),
    ("options", "Options", "options"),
    ("signatures", "Signatures", "signature"),
    ("about", "About", "help"),
];

pub fn show(app: &mut MailApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let top = if app.integrated_titlebar { crate::chrome::MAC_TITLE_BAR } else { 0.0 };
    // The column of pages: the accent with its ink on a light window; in the dark a neutral
    // column, where the accent only marks the page in view.
    let (column, ink) = (t.backstage_column, t.backstage_ink);
    let nav = if crate::rtl::is_rtl() { egui::Panel::right("backstage_nav") } else { egui::Panel::left("backstage_nav") };
    nav.exact_size(210.0).resizable(false).show_separator_line(false).frame(egui::Frame::NONE.fill(column)).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        ui.add_space(top + 10.0);
        // Back to the mailbox.
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r.shrink2(vec2(8.0, 2.0)), 5.0, ink.linear_multiply(0.14));
        }
        icons::paint(
            ui.painter(),
            Rect::from_center_size(pos2(crate::rtl::x_at(r, 28.0), r.center().y), vec2(18.0, 18.0)),
            if crate::rtl::is_rtl() { "next" } else { "previous" },
            ink,
            ink,
        );
        ui.painter().text(pos2(crate::rtl::x_at(r, 48.0), r.center().y), crate::rtl::anchor(), tl!("Back"), semibold(13.5), ink);
        if resp.clicked() {
            let _ = app.run("ui.backstage", json!({"value": false}));
        }
        ui.add_space(10.0);
        for (code, label, icon) in PAGES {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            let active = app.ui.backstage_page == *code;
            if active {
                ui.painter().rect_filled(r.shrink2(vec2(8.0, 2.0)), 6.0, t.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(8.0, 2.0)), 6.0, t.hover);
            }
            let ink = if active { t.accent_soft_text } else { ink };
            if active {
                let mark = if crate::rtl::is_rtl() { r.max.x - 11.0 } else { r.min.x + 8.0 };
                ui.painter().rect_filled(Rect::from_min_size(pos2(mark, r.center().y - 9.0), vec2(3.0, 18.0)), 1.5, t.backstage_mark);
            }
            icons::paint(ui.painter(), Rect::from_center_size(pos2(crate::rtl::x_at(r, 28.0), r.center().y), vec2(16.0, 16.0)), icon, ink, ink);
            ui.painter().text(
                pos2(crate::rtl::x_at(r, 48.0), r.center().y),
                crate::rtl::anchor(),
                tl!(label),
                if active { semibold(13.0) } else { regular(13.0) },
                ink,
            );
            if resp.clicked() {
                let _ = app.run("ui.backstage", json!({"value": true, "page": code}));
            }
        }
    });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(t.surface).inner_margin(egui::Margin { left: 36, right: 36, top: 24, bottom: 24 }))
        .show(ui, |ui| {
            ui.add_space(top);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Never more than is on screen: egui would lay the page out wider and cut it off.
                ui.set_max_width(ui.available_width().min(760.0));
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                // Hebrew: every line starts at the right edge.
                crate::rtl::body(ui, |ui| match app.ui.backstage_page.as_str() {
                    "open" => open(app, ui, &t),
                    "options" => options(app, ui, &t),
                    "signatures" => crate::signatures::page(app, ui, &t),
                    "about" => about(app, ui, &t),
                    _ => info(app, ui, &t),
                });
            });
        });
}

fn heading(ui: &mut Ui, text: &str, t: &Tokens) {
    ui.label(egui::RichText::new(text).font(semibold(22.0)).color(t.text));
    ui.add_space(4.0);
}

fn section(ui: &mut Ui, text: &str, t: &Tokens) {
    ui.add_space(10.0);
    ui.label(egui::RichText::new(text).font(semibold(14.0)).color(t.accent_text));
}

/// A tile's detail: wraps (two lines at most) rather than eliding; in Hebrew every row is aligned
/// to the right, so the shorter one reaches the right edge too.
pub(crate) fn detail_job(detail: &str, width: f32, t: &Tokens, rtl: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::single_section(
        detail.to_string(),
        egui::text::TextFormat { font_id: regular(11.5), color: t.text_dim, ..Default::default() },
    );
    job.wrap = egui::text::TextWrapping { max_width: (width - 64.0).max(8.0), max_rows: 2, break_anywhere: true, overflow_character: Some('…') };
    if rtl {
        job.halign = egui::Align::RIGHT;
    }
    job
}

/// A wide button with an icon, a title and a line of explanation; `true` when clicked.
fn tile(ui: &mut Ui, icon: &str, title: &str, detail: &str, t: &Tokens) -> bool {
    let width = ui.available_width().min(560.0);
    let job = detail_job(detail, width, t, crate::rtl::is_rtl());
    let galley = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(vec2(width, 52.0f32.max(30.0 + galley.size().y)), Sense::click());
    ui.painter().rect(r, 6.0, if resp.hovered() { t.hover } else { t.panel }, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(crate::rtl::x_at(r, 26.0), r.center().y), vec2(24.0, 24.0)), icon, t.icon, t.accent);
    ui.painter().text(pos2(crate::rtl::x_at(r, 52.0), r.min.y + 18.0), crate::rtl::anchor(), title, semibold(13.0), t.text);
    // A right-aligned galley's rows end at its origin, so every row meets the right edge.
    let detail_x = crate::rtl::x_at(r, 52.0);
    ui.painter().galley(pos2(detail_x, r.min.y + 29.0), galley, t.text_dim);
    resp.clicked()
}

/// The line under an account's name on its card in File › Info: what kind of account it is, and
/// for one on a mail server, its servers.
pub(crate) fn account_detail(app: &MailApp, a: &mailcraft_model::Account) -> String {
    if a.goa.is_some() {
        return tl!("Managed by GNOME Online Accounts · IMAP and SMTP").to_string();
    }
    let server = |s: &Option<mailcraft_model::Server>| {
        s.as_ref().map(|s| {
            if s.security == Security::None { crate::i18n::fmt(tl!("{host} (not encrypted)"), &[("host", &s.host)]) } else { s.host.clone() }
        })
    };
    match a.kind {
        AccountKind::Microsoft if a.is_shared() && app.shared_refused.contains_key(&a.id) => {
            tl!("Shared mailbox · No access: Microsoft won't open it for you. Send/Receive tries again").to_string()
        }
        AccountKind::Microsoft if a.is_shared() => match app.session.mailbox.owner_of(a.id) {
            Some(owner) => crate::i18n::fmt(tl!("Shared mailbox · opened with {owner}'s sign-in"), &[("owner", &owner.email)]),
            None => tl!("Shared mailbox · the account it was opened through is gone: remove it").to_string(),
        },
        AccountKind::Local => tl!("On this device only: no mail server").to_string(),
        AccountKind::Microsoft => tl!("Signs in with Microsoft · folders kept in step through Microsoft Graph (testing)").to_string(),
        // A JMAP account names its server.
        AccountKind::Jmap => jmap_line(a),
        // An Exchange server account names its server, and says why it isn't kept in step.
        AccountKind::Exchange => ews_line(app, a),
        // A Zimbra account names its server, and says why it isn't kept in step.
        AccountKind::Zimbra => zimbra_line(app, a),
        // Kept as its file has it: this version neither sends nor receives with it.
        AccountKind::Unknown => tl!("Added by a newer version of MailCraft: send and receive with it there").to_string(),
        AccountKind::Imap => {
            let servers = format!(
                "{} · {}",
                server(&a.incoming).map_or(tl!("no incoming server").to_string(), |h| format!("IMAP {h}")),
                server(&a.outgoing).map_or(tl!("no outgoing server").to_string(), |h| format!("SMTP {h}"))
            );
            // How the owner signs in, when it isn't with a password.
            match &a.oauth {
                Some(o) => format!("{} · {servers}", crate::i18n::fmt(tl!("Signs in with {provider}"), &[("provider", o.provider.label())])),
                None => servers,
            }
        }
    }
}

/// A JMAP account's line about its server (also on its settings page): the name of the host alone,
/// as the whole address may carry the account's own.
pub(crate) fn jmap_line(a: &mailcraft_model::Account) -> String {
    match a.jmap.as_ref().and_then(mailcraft_model::JmapServer::host) {
        Some(host) => crate::i18n::fmt(tl!("JMAP {host}"), &[("host", host)]),
        None => tl!("JMAP · no usable server address").to_string(),
    }
}

/// A Zimbra account's line: the name of its server alone, and why it isn't kept in step, which is
/// the switch while Zimbra accounts are being tested, and then that the part that does it is not
/// built.
pub(crate) fn zimbra_line(app: &MailApp, a: &mailcraft_model::Account) -> String {
    let host = a.zimbra.as_ref().and_then(mailcraft_model::ZimbraServer::host);
    let Some(host) = host else { return tl!("Zimbra · no usable server address").to_string() };
    if app.session.zimbra {
        crate::i18n::fmt(tl!("Zimbra {host} · not kept in step yet: this part is not built"), &[("host", host)])
    } else {
        crate::i18n::fmt(
            tl!("Zimbra {host} · not kept in step: Zimbra accounts are switched off (start MailCraft with MAILCRAFT_ZIMBRA=1 to try them)"),
            &[("host", host)],
        )
    }
}

/// An Exchange server account's line (#252): the name of its server alone. Where it connects, as
/// whom and the certificate it trusts are under its card ([`crate::ews_setup::info_rows`]).
pub(crate) fn ews_line(app: &MailApp, a: &mailcraft_model::Account) -> String {
    let host = a.ews.as_ref().and_then(mailcraft_model::EwsServer::host);
    let Some(host) = host else { return tl!("Exchange server · no usable server address").to_string() };
    let mut line = crate::i18n::fmt(tl!("Exchange server {host}"), &[("host", host)]);
    // A certificate the system doesn't trust, which only the owner can decide about.
    if app.ews_certificate.contains_key(&a.id) {
        line = crate::i18n::fmt(tl!("{line} · the server's certificate needs your say"), &[("line", &line)]);
    }
    // The folders the last run couldn't read, as the owner knows them.
    match app.ews_unreadable.get(&a.id).filter(|folders| !folders.is_empty()) {
        Some(folders) => {
            crate::i18n::fmt(tl!("{line} · couldn't be read in the last run: {folders}"), &[("line", &line), ("folders", &folders.join(", "))])
        }
        None => line,
    }
}

/// A button on an account's card: 74 wide at least, wider when its label (in any language) needs
/// it, and at most `cap`, past which the label is cut with an ellipsis (whole on hover). The cap
/// wins over the 74 when a card is too narrow for both buttons at 74.
pub(crate) fn card_button_w(ui: &Ui, label: &str, cap: f32) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(label.to_string(), font, egui::Color32::WHITE).size().x;
    let cap = cap.max(0.0);
    (text + 2.0 * ui.spacing().button_padding.x + 4.0).clamp(74.0_f32.min(cap), cap)
}

/// Each card button's cap: a fifth of the card, so the two keep at most two fifths, as the search
/// box's scope button does.
const CARD_BUTTON_SHARE: f32 = 0.2;

fn info(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, tl!("Info"), t);
    section(ui, tl!("Accounts"), t);
    // (Each shared mailbox right under the account it is opened through, a little in: #70.)
    let accounts: Vec<mailcraft_model::Account> = app.session.mailbox.accounts_in_order().into_iter().cloned().collect();
    for a in &accounts {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width().min(560.0), 58.0), Sense::hover());
        let r = if a.is_shared() { Rect::from_min_max(pos2(row.min.x + 24.0, row.min.y), row.max) } else { row };
        ui.painter().rect(r, 6.0, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        crate::widgets::avatar(ui, pos2(r.min.x + 30.0, r.center().y), 17.0, &a.address());
        let title = if a.email.is_empty() { tl!("Local mailbox").to_string() } else { a.address().full() };
        // The text runs up to the buttons at the right: Settings, and Remove. The only account can
        // be removed too, leaving an empty mailbox (#313); the empty mailbox's own placeholder
        // can't. (A shared mailbox has both: its settings are its name and colour, #1385.)
        let removable = a.is_shared() || app.session.mailbox.placeholder() != Some(a.id);
        let cap = r.width() * CARD_BUTTON_SHARE;
        let settings_w = card_button_w(ui, tl!("Settings"), cap);
        let remove_w = card_button_w(ui, tl!("Remove"), cap);
        // A label cut at the cap is named whole in the button's tooltip.
        let settings_cut = card_button_w(ui, tl!("Settings"), f32::INFINITY) > settings_w;
        let remove_cut = card_button_w(ui, tl!("Remove"), f32::INFINITY) > remove_w;
        let tip = |label: &str, cut: bool, tip: &str| if cut { format!("{label}: {tip}") } else { tip.to_owned() };
        let button_room = if a.email.is_empty() { 0.0 } else { settings_w + 8.0 } + if removable { remove_w + 8.0 } else { 0.0 };
        let text_w = (r.width() - 70.0 - button_room).max(0.0);
        crate::theme::paint_clipped(ui.painter(), pos2(r.min.x + 58.0, r.min.y + 20.0), text_w, &title, semibold(13.0), t.text);
        let detail = account_detail(app, a);
        crate::theme::paint_clipped(ui.painter(), pos2(r.min.x + 58.0, r.min.y + 39.0), text_w, &detail, regular(11.5), t.text_dim);
        // Sending, calendar and contacts through Microsoft wait for the owner's say-so.
        if app.graph_consent_needed(a.id) {
            // An account kept in step through Graph gets its mail that way too: without it, none.
            let link = if a.kind == AccountKind::Microsoft {
                ui.link(tl!("Connect to Microsoft (mail, calendar and contacts)")).on_hover_text(tl!(
                    "Sign in once more to let MailCraft read and change your mail, send, and show your calendar and contacts through Microsoft."
                ))
            } else {
                ui.link(tl!("Connect calendar and contacts")).on_hover_text(tl!(
                    "Sign in once more to let MailCraft send through Microsoft and show your calendar and contacts. Mail works without it."
                ))
            };
            if link.clicked() {
                let _ = app.run("ui.connectMicrosoft", json!({"account": a.id}));
            }
        }
        // The buttons sit on the card: placed without moving the page's layout on (`ui.put` would
        // take it back up into the card, and what follows was drawn over it).
        let on_card = |ui: &mut Ui, right: f32, w: f32, button: egui::Button<'_>| {
            let br = Rect::from_min_size(pos2(r.max.x - right, r.center().y - 13.0), vec2(w, 26.0));
            ui.new_child(egui::UiBuilder::new().max_rect(br)).add_sized(br.size(), button)
        };
        // Right-aligned, 12 from the card's edge, 8 between them.
        let remove_at = remove_w + 12.0;
        let settings_at = settings_w + 12.0 + if removable { remove_w + 8.0 } else { 0.0 };
        // (An account kept in step through Graph has no servers to change, #312.)
        let settings_tip = if a.is_shared() {
            // (Its sign-in is its owner's, #70: only its name and colour are its own, #1385.)
            tl!("Change the name the folder pane shows for this shared mailbox, and its colour")
        } else if a.kind == AccountKind::Microsoft {
            tl!("Change this account's name, sign-in and mail to keep offline")
        } else {
            tl!("Change this account's name, servers and sign-in")
        };
        let settings_tip = tip(tl!("Settings"), settings_cut, settings_tip);
        if !a.email.is_empty()
            && on_card(ui, settings_at, settings_w, egui::Button::new(tl!("Settings")).truncate()).on_hover_text(settings_tip).clicked()
        {
            let _ = app.run("ui.dialog", json!({"name": "account", "id": a.id}));
        }
        if a.is_shared() {
            if on_card(ui, remove_at, remove_w, egui::Button::new(tl!("Remove")).truncate())
                .on_hover_text(tip(
                    tl!("Remove"),
                    remove_cut,
                    tl!("Close this shared mailbox and remove the mail kept for it here. Nothing on the server changes."),
                ))
                .clicked()
            {
                let _ = app.run("account.removeSharedMailbox", json!({"id": a.id}));
            }
        } else if removable
            && on_card(ui, remove_at, remove_w, egui::Button::new(tl!("Remove")).truncate())
                .on_hover_text(tip(tl!("Remove"), remove_cut, tl!("Remove this account and the mail kept for it here")))
                .clicked()
        {
            let _ = app.run("account.remove", json!({"id": a.id}));
        }
        // Whether the owner's permission for a shared mailbox's calendars was given (#70); Ask
        // again is on the line of the account it is opened through.
        if a.is_shared()
            && let Some(line) = app.shared_calendar_line(a.id)
        {
            crate::rtl::line(ui, |ui| {
                ui.add_space(36.0);
                ui.label(egui::RichText::new(line).font(regular(11.5)).color(t.text_dim));
            });
            ui.add_space(4.0);
        }
        // An Exchange server account: its server, user name, sign-in and certificate (#252).
        if a.kind == AccountKind::Exchange {
            crate::ews_setup::info_rows(app, ui, t, a);
        }
        // Its calendar servers want a password of their own that nothing here has (#209).
        crate::dav_password_ask::info_row(app, ui, t, a.id);
        // Where its calendars and contacts are kept, on a calendar server (#209).
        crate::dav_settings::info_row(app, ui, t, a);
        // Where keeping the to-dos, the rules, the automatic replies and the categories in step
        // with Outlook stands, in one line, with a way to turn it on (#661); what each stands at
        // is its tip.
        if let Some((line, details, again)) = app.sync_line(a.id) {
            crate::rtl::line(ui, |ui| {
                ui.add_space(36.0);
                ui.label(egui::RichText::new(line).font(regular(11.5)).color(t.text_dim)).on_hover_text(&details);
                let tip = app.sync_tip(a.id);
                if again && ui.link(tl!("Ask again")).on_hover_text(tip).clicked() {
                    app.ask_sync_again(a.id);
                }
            });
            ui.add_space(4.0);
        }
        // To-dos that exist only here, with the way to send them to To Do (#248).
        if app.tasks_line(a.id).is_some()
            && let Some((line, _)) = app.local_tasks_line().filter(|_| app.tasks_working_first() == Some(a.id))
        {
            crate::rtl::line(ui, |ui| {
                ui.add_space(36.0);
                ui.label(egui::RichText::new(line).font(regular(11.5)).color(t.text_dim));
                let tip = tl!("Choose whether these tasks are sent to a Microsoft account's To Do. Nothing is sent unless you say so.");
                if ui.link(tl!("Send to To Do…")).on_hover_text(tip).clicked() {
                    app.ui.backstage = false;
                    app.offer_local_tasks();
                }
            });
            ui.add_space(4.0);
        }
        // Where the automatic replies stand, and whether MailCraft may change them, with a way
        // to sign in again or to ask for that permission again.
        if let Some((line, again)) = app.auto_replies_line(a.id) {
            crate::rtl::line(ui, |ui| {
                ui.add_space(36.0);
                ui.label(egui::RichText::new(line).font(regular(11.5)).color(t.text_dim));
                match again {
                    Some(crate::auto_replies::Again::SignIn) => {
                        let tip = tl!("Sign in again: Microsoft's page opens in your browser. Mail and your calendar work as they are meanwhile.");
                        if ui.link(tl!("Sign In Again")).on_hover_text(tip).clicked() {
                            let _ = app.run("ui.automaticRepliesSignIn", json!({"account": a.id}));
                        }
                    }
                    None => {}
                }
            });
            ui.add_space(4.0);
        }
        // Messages that failed to download in several runs and were left out, with a way to try
        // them again (#1581).
        if let Some(line) = app.left_out_line(a.id) {
            crate::rtl::line(ui, |ui| {
                ui.add_space(36.0);
                ui.label(egui::RichText::new(line).font(regular(11.5)).color(t.text_dim));
                let tip = tl!(
                    "Ask for these messages again at the next Send / Receive. The mail on the server is untouched, and nothing is lost if they fail again."
                );
                if ui.link(tl!("Try again")).on_hover_text(tip).clicked() {
                    app.retry_left_out(a.id);
                }
            });
            ui.add_space(4.0);
        }
        // Which messages are kept whole on this computer (R3.2); a shared mailbox keeps as much
        // as its owner's account (#70).
        if a.kind.has_offline_window() && !a.is_shared() {
            download_in_full(app, ui, a);
            // How far back mail is kept in full (#143), beside it.
            crate::rtl::line(ui, |ui| {
                ui.add_space(12.0);
                ui.label(tl!("Mail to keep offline:"));
                crate::keep_offline::slider(app, ui, a.id, a.keep_offline);
            });
            ui.add_space(8.0);
        }
        // A mailbox of the organisation that the owner was given Full Access to (#70).
        // (Not for a personal Microsoft account, which has none.)
        if a.can_open_shared() {
            crate::rtl::line(ui, |ui| {
                ui.add_space(12.0);
                let link = ui.link(tl!("Add Shared Mailbox…")).on_hover_text(tl!(
                    "Open a mailbox of your organisation that you were given Full Access to, such as a team's, under this account"
                ));
                if link.clicked() {
                    let _ = app.run("ui.dialog", json!({"name": "sharedMailbox", "account": a.id}));
                }
            });
            // Where searching its organisation's directory for one stands in this session.
            if let Some(line) = app.directory_line(a.id) {
                ui.horizontal(|ui| {
                    ui.add_space(36.0);
                    let said = ui.label(egui::RichText::new(line.said).font(regular(11.5)).color(t.text_dim));
                    if app.held_perm(a.id).is_none() {
                        said.on_hover_text(tl!(
                            "If you allowed it before, or your administrator did for everybody, the first search in Add Shared Mailbox goes without a question."
                        ));
                    }
                });
                // (Its links on a line of their own, which wraps: nothing is pushed off a narrow page.)
                if line.help || line.copy || line.again {
                    ui.horizontal_wrapped(|ui| {
                    ui.add_space(36.0);
                    if line.help && ui.link(tl!("What to do next")).clicked() {
                        let _ = app.run("ui.approvalHelp", json!({"account": a.id}));
                    }
                    if line.copy && ui.link(tl!("Copy a message for my administrator")).clicked() {
                        let _ = app.run("ui.copyAdminMessage", json!({"account": a.id}));
                    }
                    if line.again {
                        let link = ui.link(tl!("Ask again")).on_hover_text(tl!(
                            "Ask for permission to search your organisation's directory in Add Shared Mailbox: Microsoft's page opens in your browser. Without it, you type the shared mailbox's address."
                        ));
                        app.hit.add("directoryAskAgain", a.id, link.rect);
                        if link.clicked() {
                            app.directory_ask_again(a.id);
                        }
                    }
                });
                }
            }
            ui.add_space(4.0);
        }
    }
    if tile(
        ui,
        "account",
        tl!("Add Account"),
        tl!(
            "Type your e-mail address and MailCraft finds the rest: Microsoft 365, Outlook.com, Google and other providers, or a mailbox on this device only"
        ),
        t,
    ) {
        let _ = app.run("ui.dialog", json!({"name": "account"}));
    }
    if app.services.gnome_discovery().is_some()
        && tile(ui, "account", tl!("Import accounts from GNOME…"), tl!("Link an existing GNOME mail account or set it up separately"), t)
    {
        let _ = app.run("ui.dialog", json!({"name": "gnomeAccounts"}));
    }
    crate::auto_replies::info_tiles(app, ui, t);
    // The calendar of an account that signs in with Microsoft is kept on its server: the owner
    // can see for himself that what is changed here arrives there.
    let microsoft = |a: &&mailcraft_model::Account| a.oauth.as_ref().is_some_and(|o| o.provider == mailcraft_model::OAuthProvider::Microsoft);
    if app.services.check_calendar.is_some() && accounts.iter().any(|a| microsoft(&a)) {
        section(ui, tl!("Calendar"), t);
        let detail = if app.checking_calendar() {
            tl!("Checking: the report comes in a moment…")
        } else {
            tl!(
                "Makes one test appointment a year from today in your account's calendar, changes it and deletes it again, and shows what the server answered"
            )
        };
        if tile(ui, "calendar", tl!("Check Calendar Connection"), detail, t)
            && let Err(e) = app.run("ui.checkCalendar", json!({}))
        {
            app.status(e);
        }
    }
    subscribed_calendars(app, ui, t);
    section(ui, tl!("Mailbox"), t);
    if let Ok(v) = app.session.run("file.info", &json!({})) {
        let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0);
        let line = format!(
            "{} · {} · {} · {} · {}",
            tln!(n("messages"), "{n} message", "{n} messages"),
            tln!(n("unread"), "{n} unread", "{n} unread"),
            tln!(n("contacts"), "{n} contact", "{n} contacts"),
            tln!(n("events"), "{n} event", "{n} events"),
            tln!(n("tasks"), "{n} task", "{n} tasks"),
        );
        ui.label(egui::RichText::new(line).color(t.text));
        // The browser's storage that won't take it says why, with what the owner can do.
        let unkept = crate::opening::stored_state(app).and_then(crate::opening::unkept_text);
        // (A look around, `?sample` or `?empty`, saves nothing: autosave is off.)
        let place = match (&app.session.path, app.services.persist.is_some() && app.autosave, unkept) {
            (Some(p), ..) => crate::i18n::fmt(tl!("Kept in {path}, saved as you go."), &[("path", &p.to_string_lossy())]),
            (None, true, Some(why)) => why,
            (None, true, None) => tl!("Kept in this browser's storage, saved as you go. Use Open & Export to keep a copy as a file.").to_string(),
            (None, false, _) => tl!("Not kept anywhere yet: use Open & Export › Save Mailbox As.").to_string(),
        };
        ui.label(egui::RichText::new(place).color(t.text_dim));
    }
    if app.enabled("ui.downloadStoredMailbox")
        && tile(ui, "export", tl!("Download the Stored Mailbox"), tl!("What is kept in this browser now, as it is"), t)
        && let Err(e) = app.run("ui.downloadStoredMailbox", json!({}))
    {
        app.status(e);
    }
    if app.enabled("ui.replaceStoredMailbox")
        && tile(ui, "replace", tl!("Replace the Stored Mailbox"), tl!("Keep this window's mailbox in this browser in its place, from now on"), t)
        && let Err(e) = app.run("ui.replaceStoredMailbox", json!({}))
    {
        app.status(e);
    }
    section(ui, tl!("Rules and Categories"), t);
    if tile(ui, "rules", tl!("Manage Rules"), tl!("What happens to mail as it arrives"), t) {
        let _ = app.run("ui.dialog", json!({"name": "rules"}));
    }
    if tile(ui, "categorize", tl!("Categories"), tl!("Names and colours for sorting mail, events, people and tasks"), t) {
        let _ = app.run("ui.dialog", json!({"name": "categories"}));
    }
    // Everything MailCraft keeps here, gone (#177).
    crate::data_removal::section(app, ui, t);
}

/// The calendars subscribed to (#209): where each is read from, how it is doing, and what the
/// owner may do about it. The address itself is never shown: it may hold a secret.
fn subscribed_calendars(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let rows: Vec<(mailcraft_model::Id, String, mailcraft_model::subscription::Subscription)> = app
        .session
        .mailbox
        .calendars
        .iter()
        .filter_map(|c| c.subscription.clone().map(|sub| (c.id, c.name.clone(), sub)))
        .take(mailcraft_model::subscription::MAX_SUBSCRIBED)
        .collect();
    section(ui, tl!("Subscribed calendars"), t);
    if rows.is_empty() {
        ui.label(
            egui::RichText::new(tl!(
                "Calendars on the web (an .ics address) kept up to date here, read-only. Calendar › Open Calendar › From Internet… subscribes to one."
            ))
            .font(regular(11.5))
            .color(t.text_dim),
        );
    }
    let can_update = app.services.subscription.is_some();
    for (id, name, sub) in rows {
        crate::rtl::line(ui, |ui| {
            ui.label(egui::RichText::new(&name).font(semibold(13.0)).color(t.text));
            ui.label(egui::RichText::new(&sub.host).font(regular(11.5)).color(t.text_dim));
        });
        let needs_address = app.subscription_needs_address(id);
        let (line, bad) = if needs_address {
            (
                tl!("Its address wasn't kept (it may hold a secret): enter it again to update this calendar. What it held is shown meanwhile.")
                    .to_string(),
                true,
            )
        } else if let Some(failure) = sub.failed() {
            (crate::i18n::fmt(tl!("Couldn't update: {why}. What it held stays."), &[("why", &failure.message())]), true)
        } else if sub.checked <= 0 {
            (tl!("Not read yet.").to_string(), false)
        } else {
            let when = crate::dates::list_label(sub.checked, app.session.now(), app.session.offset_at(sub.checked), app.session.prefs.twelve_hour);
            let held = tln!(sub.events, "{n} event", "{n} events");
            (crate::i18n::fmt(tl!("Updated {when} · {held}"), &[("when", &when), ("held", &held)]), false)
        };
        ui.label(egui::RichText::new(line).font(regular(11.5)).color(if bad { t.red } else { t.text_dim }));
        if sub.capped {
            // (Said, not dropped silently: the limits are in the engine.)
            ui.label(
                egui::RichText::new(crate::i18n::fmt(
                    tl!("The file has more events than are kept ({one} a calendar, {all} in all): the rest are left out."),
                    &[
                        ("one", &mailcraft_model::subscription::MAX_EVENTS.to_string()),
                        ("all", &mailcraft_model::subscription::MAX_EVENTS_TOTAL.to_string()),
                    ],
                ))
                .font(regular(11.5))
                .color(t.red),
            );
        }
        crate::rtl::line(ui, |ui| {
            let mut chosen = sub.interval();
            egui::ComboBox::from_id_salt(("subscription-interval", id)).selected_text(crate::subscribed::interval_words(chosen)).show_ui(ui, |ui| {
                for minutes in crate::subscribed::INTERVALS {
                    ui.selectable_value(&mut chosen, minutes, crate::subscribed::interval_words(minutes));
                }
            });
            if chosen != sub.interval() {
                let _ = app.run("calendar.subscriptionSettings", json!({"id": id, "intervalMinutes": chosen}));
            }
            if can_update && !needs_address && ui.link(tl!("Update Now")).clicked() {
                let _ = app.run("calendar.refreshSubscribed", json!({"id": id}));
            }
            if ui.link(tl!("Unsubscribe")).clicked() {
                let _ = app.run("calendar.unsubscribe", json!({"id": id}));
            }
        });
        if needs_address {
            let mut again = app.subscribed.again.take().filter(|(calendar, ..)| *calendar == id).unwrap_or((id, String::new(), String::new()));
            let mut submit = false;
            crate::rtl::line(ui, |ui| {
                let field =
                    egui::TextEdit::singleline(&mut again.1).password(true).hint_text(tl!("The address of the calendar")).desired_width(280.0);
                crate::text_menu::field(ui.add(field));
                submit = ui.button(tl!("Use This Address")).clicked();
            });
            if submit {
                match app.execute("calendar.subscriptionSettings", json!({"id": id, "address": again.1.trim()})) {
                    Ok(_) => again = (id, String::new(), String::new()),
                    Err(e) => again.2 = e,
                }
            }
            if !again.2.is_empty() {
                ui.label(egui::RichText::new(&again.2).font(regular(11.5)).color(t.red));
            }
            app.subscribed.again = Some(again);
        }
        ui.add_space(6.0);
    }
    if tile(
        ui,
        "calendar",
        tl!("Subscribe to Internet Calendar"),
        tl!("Keep a calendar from the web up to date here: its address ends in .ics or starts with webcal://"),
        t,
    ) {
        let _ = app.run("ui.dialog", json!({"name": "subscribe"}));
    }
}

/// "Download messages in full" for a Microsoft account: everything, or up to a size (larger ones
/// download when opened).
fn download_in_full(app: &mut MailApp, ui: &mut Ui, a: &mailcraft_model::Account) {
    use mailcraft_model::DownloadInFull;
    let choices = [
        (DownloadInFull::UpTo10Mb, "upTo10Mb", tl!("Up to 10 MB")),
        (DownloadInFull::UpTo25Mb, "upTo25Mb", tl!("Up to 25 MB")),
        (DownloadInFull::UpTo50Mb, "upTo50Mb", tl!("Up to 50 MB")),
        (DownloadInFull::Everything, "everything", tl!("Everything")),
    ];
    let now = choices.iter().find(|(c, _, _)| *c == a.download_in_full).map_or("", |(_, _, label)| *label);
    ui.add_space(4.0);
    crate::rtl::line(ui, |ui| {
        ui.add_space(12.0);
        ui.label(tl!("Download messages in full:"));
        egui::ComboBox::from_id_salt(("download-in-full", a.id))
            .selected_text(now)
            .show_ui(ui, |ui| {
                for (choice, code, label) in choices {
                    if ui.selectable_label(a.download_in_full == choice, label).clicked() && a.download_in_full != choice {
                        let _ = app.run("account.edit", json!({"id": a.id, "downloadInFull": code}));
                        app.resume_fetch();
                    }
                }
            })
            .response
            .on_hover_text(tl!("Larger messages download when you open them. Choosing less removes nothing already downloaded."));
    });
    ui.add_space(8.0);
}

fn open(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, tl!("Open & Export"), t);
    section(ui, tl!("Bring in"), t);
    if tile(ui, "import", tl!("Import"), tl!("Messages (.eml, .mbox), calendars (.ics) and contacts (.vcf)"), t) {
        let _ = app.run("ui.import", json!({}));
    }
    if tile(ui, "import", tl!("Import a Folder of Mailboxes"), tl!("Every mbox file under a folder, keeping its subfolders, into one new folder"), t)
    {
        let _ = app.run("file.importFolderTree", json!({}));
    }
    if tile(ui, "import", tl!("Import a .pst File"), tl!("The mail, contacts, calendar, tasks and notes of a .pst file, onto this computer"), t) {
        let _ = app.run("file.importPst", json!({}));
    }
    if tile(ui, "open", tl!("Open Mailbox File"), tl!("Replace what is open with a .mailcraft file"), t) {
        let _ = app.run("ui.open", json!({}));
    }
    // A colleague's calendar, by address (#70); kept on this computer only.
    if app.session.mailbox.accounts.iter().any(crate::open_shared::can_open)
        && tile(
            ui,
            "calendar",
            tl!("Open Shared Calendar"),
            tl!("A colleague's calendar, by their address, with your work or school account. Kept on this computer only"),
            t,
        )
    {
        let _ = app.run("ui.dialog", json!({"name": "openCalendar"}));
    }
    section(ui, tl!("Save out"), t);
    let save_out = [
        ("save", tl!("Save Mailbox As"), tl!("Everything here in one .mailcraft file"), "file.saveAs"),
        ("save", tl!("Save Message As"), tl!("The selected message, as .eml"), "file.exportMessage"),
        ("print", tl!("Print"), tl!("The selected messages, on a printer"), "file.print"),
        ("save", tl!("Save as PDF"), tl!("The selected messages as they print, as .pdf"), "file.saveAsPdf"),
        ("export", tl!("Export Folder"), tl!("The messages of the folder in view, as .mbox"), "file.exportFolder"),
        ("calendar", tl!("Save Calendar"), tl!("Every event and task, as .ics"), "file.exportCalendar"),
        ("people", tl!("Export Contacts"), tl!("Every contact, as .vcf"), "file.exportContacts"),
    ];
    for (icon, title, text, command) in save_out {
        if tile(ui, icon, title, text, t) {
            let _ = app.run(command, json!({}));
        }
    }
    section(ui, tl!("Start over"), t);
    if tile(ui, "mail", tl!("Sample Mailbox"), tl!("Invented mail, meetings, people and tasks to try things on"), t) {
        let _ = app.run("file.new", json!({"sample": true}));
        app.ui.backstage = false;
    }
    if tile(ui, "newMail", tl!("Empty Mailbox"), tl!("Nothing in it: replaces what is open here"), t) {
        let _ = app.run("file.new", json!({}));
        app.ui.backstage = false;
    }
    if !app.ui.recent.is_empty() {
        section(ui, tl!("Recent"), t);
        for path in app.ui.recent.clone() {
            if ui.link(path.as_str()).clicked() {
                // (File closes once it is open.)
                let _ = app.run("file.open", json!({"path": path}));
            }
        }
    }
}

/// A row of File › Options whose value is picked from a list, set by a `ui.*` command that takes
/// `{"value": code}`.
struct Choice<'a, T> {
    /// The picker's egui id.
    id: &'static str,
    /// Its name in the hit map.
    hit: &'static str,
    command: &'static str,
    all: &'a [T],
    cur: T,
}

/// Draws `pick` after `label`; `names` gives each value's English name and its code.
fn choice_row<T: Copy + PartialEq>(
    app: &mut MailApp,
    ui: &mut Ui,
    label: &str,
    hover: &str,
    pick: Choice<'_, T>,
    names: fn(T) -> (&'static str, &'static str),
) {
    let mut rect = egui::Rect::NOTHING;
    row(ui, label, |ui| {
        let shown = tl!(names(pick.cur).0).to_string();
        let combo = egui::ComboBox::from_id_salt(pick.id).selected_text(shown.clone()).show_ui(ui, |ui| {
            for &v in pick.all {
                let (name, code) = names(v);
                if ui.selectable_label(v == pick.cur, tl!(name)).clicked() {
                    let _ = app.run(pick.command, json!({"value": code}));
                }
            }
        });
        // (Its name for a screen reader: the row's label is painted.)
        combo.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label);
            info.current_text_value = Some(shown.clone());
            info
        });
        rect = combo.response.rect;
        combo.response.on_hover_text(hover);
    });
    app.hit.add(pick.hit, 0, rect);
}

/// A labelled row: the label on the left, the control after it.
/// Proof fields keep every existing action in the column: wrap actions rather than clip them.
/// Other Options rows retain their baseline layout.
fn proof_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min((ui.clip_rect().right() - ui.cursor().left() - 8.0).max(80.0)));
        let t = Tokens::get(ui.ctx());
        let wide = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), regular(12.5), t.text).size().x + 12.0).max(210.0);
        if ui.available_width() < wide + 320.0 {
            ui.label(label);
            ui.horizontal_wrapped(add);
        } else {
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(wide, 24.0), Sense::hover());
                ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, regular(12.5), t.text);
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(add);
                });
            });
        }
    });
}

fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    crate::rtl::line(ui, |ui| {
        let t = Tokens::get(ui.ctx());
        // A label longer than the column, as a translation can be, pushes its control along.
        let wide = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), regular(12.5), t.text).size().x + 12.0).max(210.0);
        let (r, _) = ui.allocate_exact_size(vec2(wide, 24.0), Sense::hover());
        ui.painter().text(pos2(crate::rtl::x_at(r, 0.0), r.center().y), crate::rtl::anchor(), label, regular(12.5), t.text);
        add(ui);
    });
}

/// The accent choices: six swatches — five named and one of the owner's own colour, which opens a
/// picker under it — the one in use marked with a ring and a tick, each reachable and pressable
/// from the keyboard.
fn accent_swatches(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let cur = app.ui.accent;
    let custom = app.ui.custom_accent;
    for (i, a) in crate::theme::Accent::ALL.into_iter().enumerate() {
        let name = match a {
            crate::theme::Accent::Ouro => tl!("Ouro"),
            crate::theme::Accent::Blue => tl!("Blue"),
            crate::theme::Accent::Teal => tl!("Teal"),
            crate::theme::Accent::Violet => tl!("Violet"),
            crate::theme::Accent::Graphite => tl!("Graphite"),
            crate::theme::Accent::Custom => tl!("Custom color"),
        };
        let ink = a.ink(t.dark, app.ui.high_contrast, custom);
        // The swatch of a custom colour shows the colour itself, not the shade the theme fits it to.
        let disc_color = if a == crate::theme::Accent::Custom { app.ui.custom_accent_color() } else { ink.accent };
        // The tick reads on the disc: the ink of a preset is made for its accent, while a custom
        // colour as chosen gets black or white, whichever stands out more on it.
        let tick_color = if a == crate::theme::Accent::Custom { crate::theme::black_or_white_on(disc_color) } else { ink.on_accent };
        let w = ui.fonts_mut(|f| f.layout_no_wrap(name.to_string(), regular(12.5), t.text).size().x) + 40.0;
        let (r, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
        app.hit.add("optionAccent", i as u64, r);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, a == cur, name));
        let on = a == cur;
        if on || resp.hovered() {
            ui.painter().rect_filled(r, 4.0, if on { t.checked } else { t.hover });
        }
        let disc = pos2(crate::rtl::x_at(r, 14.0), r.center().y);
        ui.painter().circle_filled(disc, 7.0, disc_color);
        if on {
            ui.painter().circle_stroke(disc, 9.5, Stroke::new(1.5, t.text));
            let tick = [disc + vec2(-3.5, 0.0), disc + vec2(-1.0, 3.0), disc + vec2(3.5, -3.0)];
            ui.painter().add(egui::Shape::line(tick.to_vec(), Stroke::new(1.8, tick_color)));
        }
        ui.painter().text(pos2(crate::rtl::x_at(r, 28.0), r.center().y), crate::rtl::anchor(), name, regular(12.5), t.text);
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 4.0, Stroke::new(2.0, t.focus_ring), egui::StrokeKind::Inside);
        }
        if resp.clicked() {
            let _ = app.run("ui.accent", json!({"accent": a.code()}));
        }
        // The owner's own colour opens a picker under the swatch, to change it while it is in use.
        if a == crate::theme::Accent::Custom {
            let popup_id = egui::Popup::default_response_id(&resp);
            // A command can set another accent while the picker is open (the control channel, MCP),
            // which no click closes it with: close it when Custom is no longer the accent.
            if app.ui.accent != crate::theme::Accent::Custom && egui::Popup::is_id_open(ui.ctx(), popup_id) {
                egui::Popup::close_id(ui.ctx(), popup_id);
            }
            let pid = ui.scope_id().with("accent-custom-picker");
            let hex_id = pid.with("hex");
            let sync_id = pid.with("sync");
            let current = app.ui.custom_accent_color();
            let shown = egui::Popup::from_toggle_button_response(&resp)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .accessible_name(tl!("Custom color"))
                .show(|ui| {
                    ui.set_min_width(240.0);
                    // The working copy starts from the saved colour, and follows it when it changes
                    // from outside while the picker is open (`sync` is the saved colour it reflects).
                    let stale = ui.ctx().data_mut(|d| d.get_temp::<egui::Color32>(sync_id)).is_none_or(|s| s != current);
                    let mut color = if stale { current } else { ui.ctx().data_mut(|d| d.get_temp::<egui::Color32>(pid)).unwrap_or(current) };
                    let mut changed = egui::widgets::color_picker::color_picker_color32(ui, &mut color, egui::widgets::color_picker::Alpha::Opaque);
                    // A hex field of our own, for a colour pasted in: applied once it parses. An
                    // incomplete edit is kept while the saved colour has not changed.
                    let mut text = if stale {
                        crate::theme::hex_string(current)
                    } else {
                        ui.ctx().data_mut(|d| d.get_temp::<String>(hex_id)).unwrap_or_else(|| crate::theme::hex_string(color))
                    };
                    if changed {
                        text = crate::theme::hex_string(color);
                    }
                    let hex = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0).hint_text("#RRGGBB"));
                    hex.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tl!("Accent colour as hex")));
                    if hex.changed()
                        && let Some(c) = crate::theme::parse_hex_color(&text)
                    {
                        color = c;
                        changed = true;
                    }
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(pid, color);
                        d.insert_temp(hex_id, text);
                        d.insert_temp(sync_id, if changed { color } else { current });
                    });
                    if changed {
                        let _ = app.run("ui.accent", json!({"accent": "custom", "color": crate::theme::hex_string(color)}));
                    }
                });
            if shown.is_none() {
                // Closed: drop the working copy, so the next open starts from the saved colour.
                ui.ctx().data_mut(|d| {
                    d.remove::<egui::Color32>(pid);
                    d.remove::<String>(hex_id);
                    d.remove::<egui::Color32>(sync_id);
                });
            }
        }
    }
}

/// File › Options › Spelling: as-you-type, the default language, the two ignore switches, and the
/// custom dictionary. Every change is a command.
fn spelling_options(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let show_spelling = egui::Id::unique("backstage-show-spelling");
    if ui.ctx().data(|d| d.get_temp::<bool>(show_spelling).unwrap_or(false)) {
        ui.scroll_to_rect(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(1.0, 1.0)), Some(egui::Align::TOP));
        ui.ctx().data_mut(|d| d.remove::<bool>(show_spelling));
    }
    let languages = {
        let Some(host) = app.services.spelling.as_deref() else {
            ui.label(tl!("Spelling is unavailable on this platform"));
            return;
        };
        let mut languages = host.locales();
        languages.sort_unstable();
        languages.dedup();
        languages
    };
    let mut as_you_type = app.ui.check_spelling_as_you_type;
    let switch = ui.checkbox(&mut as_you_type, tl!("Check spelling as you type"));
    app.hit.add("optionSpellingAsYouType", 0, switch.rect);
    if switch.changed() {
        let _ = app.run("ui.spelling", json!({"asYouType": as_you_type}));
    }
    let saved = app.ui.spelling_language.clone();
    let offered = languages.iter().any(|tag| tag == &saved);
    row(ui, tl!("Default spelling language"), |ui| {
        let shown = if saved.is_empty() || !offered { tl!("Automatic").to_string() } else { crate::spelling::locale_name(&saved) };
        let combo = egui::ComboBox::from_id_salt("opt_spelling_language").selected_text(shown.clone()).show_ui(ui, |ui| {
            if ui.selectable_label(saved.is_empty() || !offered, tl!("Automatic")).clicked() {
                let _ = app.run("ui.spelling", json!({"language": ""}));
            }
            for tag in &languages {
                if ui.selectable_label(offered && tag == &saved, crate::spelling::locale_name(tag)).clicked() {
                    let _ = app.run("ui.spelling", json!({"language": tag}));
                }
            }
        });
        combo.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tl!("Default spelling language"));
            info.current_text_value = Some(shown.clone());
            info
        });
    });
    let mut upper = app.ui.spelling_ignore_uppercase;
    if ui.checkbox(&mut upper, tl!("Ignore words in UPPERCASE")).changed() {
        let _ = app.run("ui.spelling", json!({"ignoreUppercase": upper}));
    }
    let mut numbers = app.ui.spelling_ignore_numbers;
    if ui.checkbox(&mut numbers, tl!("Ignore words that contain numbers")).changed() {
        let _ = app.run("ui.spelling", json!({"ignoreNumbers": numbers}));
    }
    ui.label(egui::RichText::new(tl!("Custom dictionary")).color(t.text));
    let count = app.ui.custom_dictionary.len();
    ui.label(tln!(count, "{n} word", "{n} words"));
    if count > 0 {
        egui::ScrollArea::vertical().id_salt("opt_spelling_dictionary").max_height(132.0).auto_shrink([false, true]).show_rows(
            ui,
            24.0,
            count,
            |ui, range| {
                let shown: Vec<String> = range.filter_map(|index| app.ui.custom_dictionary.get(index).cloned()).collect();
                for word in shown {
                    crate::rtl::line(ui, |ui| {
                        ui.add(egui::Label::new(word.clone()).truncate());
                        if ui.button(tl!("Remove")).clicked() {
                            let _ = app.run("ui.dictionary.remove", json!({"word": word}));
                        }
                    });
                }
            },
        );
    }
    let draft_id = ui.scope_id().with("spelling_dict_draft");
    let mut draft = ui.ctx().data(|data| data.get_temp::<String>(draft_id)).unwrap_or_default();
    crate::rtl::line(ui, |ui| {
        let edit = ui.add(egui::TextEdit::singleline(&mut draft).hint_text(tl!("Words, separated by commas or spaces")).desired_width(280.0));
        let add = ui.button(tl!("Add"));
        if add.clicked() || (edit.lost_focus() && crate::keys::enter(ui.ctx(), ui.layer_id())) {
            let pending: Vec<String> = crate::spelling::split_words(&draft).iter().map(|word| (*word).to_string()).collect();
            draft = crate::spelling::words_not_added(app, pending).join(" ");
        }
    });
    ui.ctx().data_mut(|data| data.insert_temp(draft_id, draft));
}

fn options(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, tl!("Options"), t);
    section(ui, tl!("General"), t);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut on = app.ui.close_to_tray;
        let switch = ui.checkbox(&mut on, tl!("Close to system tray")).on_hover_text(tl!(
            "Keep MailCraft running for mail and reminders when you close its window. Click its icon beside the clock to show it again, or choose Quit from the icon's menu. If no system tray is available, closing exits MailCraft."
        ));
        app.hit.add("optionCloseToTray", 0, switch.rect);
        if switch.changed() {
            let _ = app.run("ui.closeToTray", json!({"value": on}));
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        ui.label(tl!("Requires a system tray."));
    }
    // Mail, or what was open when MailCraft was closed (#1400).
    let pick = Choice {
        id: "opt_start_view",
        hit: "optionStartView",
        command: "ui.startView",
        all: &crate::start_view::StartView::ALL,
        cur: app.ui.start_view,
    };
    let hover = tl!("Mail, or the module that was open when MailCraft was closed: Mail, Calendar, People or Tasks.");
    choice_row(app, ui, tl!("When MailCraft starts, show"), hover, pick, |s| (s.label(), s.code()));
    row(ui, tl!("Clock"), |ui| {
        let (chosen, twelve) = (app.session.prefs.clock_chosen, app.session.prefs.twelve_hour);
        let now = (chosen == Some(true)).then_some(twelve);
        let name = |c: Option<bool>| match c {
            None => tl!("Automatic (the language's)"),
            Some(true) => tl!("12-hour (3:05 PM)"),
            Some(false) => tl!("24-hour (15:05)"),
        };
        egui::ComboBox::from_id_salt("opt_clock").selected_text(name(now)).show_ui(ui, |ui| {
            for (c, code) in [(None, "auto"), (Some(true), "12"), (Some(false), "24")] {
                if ui.selectable_label(c == now, name(c)).clicked() {
                    let _ = app.run("file.options", json!({"clock": code}));
                }
            }
        });
    });
    row(ui, tl!("Interface theme"), |ui| {
        let cur = app.ui.theme;
        egui::ComboBox::from_id_salt("opt_theme").selected_text(tl!(cur.label())).show_ui(ui, |ui| {
            for a in crate::theme::Appearance::ALL {
                if ui.selectable_label(a == cur, tl!(a.label())).clicked() {
                    let _ = app.run("ui.theme", json!({"value": a.code()}));
                }
            }
        });
    });
    // The greys of the dark theme (#1384): neutral, or tinted blue as before #1242.
    let pick =
        Choice { id: "opt_dark_style", hit: "optionDarkStyle", command: "ui.darkStyle", all: &crate::theme::DarkStyle::ALL, cur: app.ui.dark_style };
    let hover = tl!("The greys the dark theme is drawn in: neutral, or tinted blue. The light theme stays as it is.");
    choice_row(app, ui, tl!("Dark theme"), hover, pick, |s| (s.label(), s.code()));
    let pick =
        Choice { id: "opt_animations", hit: "optionAnimations", command: "ui.animations", all: &crate::motion::Motion::ALL, cur: app.ui.animations };
    let hover = tl!(
        "Use system setting follows Animation effects in Windows' settings. Where MailCraft can't read the system's setting yet, animations play until you choose Never play."
    );
    choice_row(app, ui, tl!("Animations"), hover, pick, |m| (m.label(), m.code()));
    let mut strong = app.ui.high_contrast;
    if ui.checkbox(&mut strong, tl!("High contrast")).on_hover_text(tl!("Stronger text and edges, in the light or the dark theme.")).changed() {
        let _ = app.run("ui.highContrast", json!({"on": strong}));
    }
    // The swatches wrap under the label in a narrow window rather than widening the page.
    crate::rtl::line_wrapped(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(210.0, 24.0), Sense::hover());
        ui.painter().text(pos2(crate::rtl::x_at(r, 0.0), r.center().y), crate::rtl::anchor(), tl!("Accent"), regular(12.5), t.text);
        accent_swatches(app, ui, t);
    });
    let mut light = app.ui.light_messages;
    if ui
        .checkbox(&mut light, tl!("Show messages on a light background in the dark theme"))
        .on_hover_text(tl!("Messages keep the colours their senders chose, on a white page, while the rest of the window stays dark."))
        .changed()
    {
        let _ = app.run("ui.lightMessages", json!({"value": light}));
    }
    row(ui, tl!("Language"), |ui| {
        // Each language by its own name, so the owner finds theirs whatever the window speaks.
        let name = |l: crate::i18n::Lang| l.picker_name();
        let auto = app.ui.language == crate::i18n::AUTO;
        let cur = app.language();
        let shown = if auto { tl!("Automatic").to_string() } else { name(cur) };
        egui::ComboBox::from_id_salt("opt_language").selected_text(shown).show_ui(ui, |ui| {
            if ui.selectable_label(auto, tl!("Automatic")).clicked() {
                let _ = app.run("ui.language", json!({"language": crate::i18n::AUTO}));
            }
            for l in crate::i18n::Lang::available() {
                if ui.selectable_label(!auto && l == cur, name(l)).clicked() {
                    let _ = app.run("ui.language", json!({"language": l.code()}));
                }
            }
        });
    });
    row(ui, tl!("Interface size"), |ui| {
        let cur = app.ui.interface_size.percent();
        egui::ComboBox::from_id_salt("opt_size").selected_text(format!("{cur}%")).show_ui(ui, |ui| {
            for p in crate::theme::InterfaceSize::PRESETS {
                if ui.selectable_label(p == cur, format!("{p}%")).clicked() {
                    let _ = app.run("ui.interfaceSize", json!({"value": p}));
                }
            }
        });
    });
    let prefs = app.session.prefs.clone();
    let set = |app: &mut MailApp, params: serde_json::Value| {
        let _ = app.run("file.options", params);
    };
    section(ui, tl!("Mail"), t);
    ui.label(tl!("Swipe horizontally over a message to run its chosen action. On Windows, a horizontal mouse wheel can also trigger it."));
    for (direction, label, current) in
        [("left", tl!("Swipe to the left"), app.ui.swipe_left), ("right", tl!("Swipe to the right"), app.ui.swipe_right)]
    {
        row(ui, label, |ui| {
            let combo = egui::ComboBox::from_id_salt(("opt_swipe", direction)).selected_text(current.label()).show_ui(ui, |ui| {
                for action in crate::swipe::Action::ALL {
                    if ui.selectable_label(action == current, action.label()).clicked() {
                        let _ = app.run("ui.swipeAction", json!({"direction": direction, "action": action.code()}));
                    }
                }
            });
            combo.response.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, label);
                info.current_text_value = Some(current.label().to_string());
                info
            });
        });
    }
    let mut mark = prefs.mark_read_on_open;
    if ui.checkbox(&mut mark, tl!("Mark a message as read when it is opened in the reading pane")).changed() {
        set(app, json!({"markReadOnOpen": mark}));
    }
    let mut quote = prefs.quote_on_reply;
    if ui.checkbox(&mut quote, tl!("Include the original message when replying")).changed() {
        set(app, json!({"quoteOnReply": quote}));
    }
    let mut lists = prefs.auto_lists;
    if ui
        .checkbox(&mut lists, tl!("Automatic bulleted and numbered lists"))
        .on_hover_text(tl!(
            "Typing * or - and a space at the start of a line starts a bulleted list, 1. or 1) a numbered one. Undo puts what you typed back."
        ))
        .changed()
    {
        set(app, json!({"autoLists": lists}));
    }
    let mut capitalize = prefs.auto_capitalize;
    if ui
        .checkbox(&mut capitalize, tl!("Capitalize the first word of sentences"))
        .on_hover_text(tl!("Capitalizes after you finish typing a word. Undo restores what you typed."))
        .changed()
    {
        set(app, json!({"autoCapitalize": capitalize}));
    }
    let mut in_window = app.ui.replies_in_window;
    let switch = ui
        .checkbox(&mut in_window, tl!("Open new messages, replies and forwards in a new window"))
        .on_hover_text(tl!("Otherwise they start in the reading pane, where Pop Out moves them into a window of their own."));
    app.hit.add("optionRepliesInWindow", 0, switch.rect);
    if switch.changed() {
        let _ = app.run("ui.repliesInWindow", json!({"value": in_window}));
    }
    row(ui, tl!("Preview lines in the message list"), |ui| {
        egui::ComboBox::from_id_salt("opt_preview").selected_text(prefs.preview_lines.to_string()).show_ui(ui, |ui| {
            for n in 0u8..=3 {
                if ui.selectable_label(n == prefs.preview_lines, n.to_string()).clicked() {
                    set(app, json!({"previewLines": n}));
                }
            }
        });
    });
    row(ui, tl!("Messages to download per folder"), |ui| {
        egui::ComboBox::from_id_salt("opt_sync")
            .selected_text(if prefs.sync_limit == 0 { tl!("All").to_string() } else { prefs.sync_limit.to_string() })
            .show_ui(ui, |ui| {
                for n in [100u32, 500, 2000, 10_000, 0] {
                    if ui.selectable_label(n == prefs.sync_limit, if n == 0 { tl!("All").to_string() } else { n.to_string() }).clicked() {
                        set(app, json!({"syncLimit": n}));
                    }
                }
            })
            .response
            .on_hover_text(tl!("For IMAP accounts. Microsoft and Exchange server accounts keep mail by Mail to keep offline, in File › Info."));
    });
    // Undo Send (#950): how long a message waits in the Outbox after Send, so that it can still be taken back.
    row(ui, tl!("Wait before sending"), |ui| {
        let wait = |n: u8| match n {
            0 => tl!("Off").to_string(),
            // (A whole number of minutes from a minute on, #1799.)
            n if n >= 60 && n % 60 == 0 => tln!(u64::from(n / 60), "{n} minute", "{n} minutes"),
            n => tln!(u64::from(n), "{n} second", "{n} seconds"),
        };
        egui::ComboBox::from_id_salt("opt_wait_before_sending")
            .selected_text(wait(prefs.undo_send()))
            .show_ui(ui, |ui| {
                for n in mailcraft_engine::Prefs::UNDO_SEND_CHOICES {
                    if ui.selectable_label(n == prefs.undo_send(), wait(n)).clicked() {
                        let _ = app.run("sync.waitBeforeSending", json!({"seconds": n}));
                    }
                }
            })
            .response
            .on_hover_text(tl!("After Send, a message waits in the Outbox for this long and shows Undo. Off sends it with the next Send/Receive."));
    });
    // (Whose Favorites the folder pane shows, for an account that signs in with Microsoft.)
    crate::favorites_sync::options(app, ui, t);
    section(ui, tl!("Spelling"), t);
    spelling_options(app, ui, t);
    // Where the system can show them (not in the browser).
    if app.services.alert.is_some() {
        section(ui, tl!("Desktop alerts"), t);
        crate::alerts::options(app, ui, t);
    }
    section(ui, tl!("Pictures in mail"), t);
    crate::reading::remote::options(app, ui, t);
    crate::sender_images::options(app, ui, t);
    crate::reading::attachment_pictures::options(app, ui);
    crate::attachment_preview::options(app, ui);
    section(ui, tl!("Accounts"), t);
    let mut remember = app.ui.remember_sign_in;
    if ui
        .checkbox(&mut remember, tl!("Remember passwords and sign-ins on this computer"))
        .on_hover_text(tl!(
            "Kept in the system's credential store, never in the mailbox or its settings. Without it you sign in again each time MailCraft starts."
        ))
        .changed()
    {
        let _ = app.run("ui.rememberSignIn", json!({"value": remember}));
    }
    // Said in the status bar once; kept in sight here for as long as the session lasts.
    if remember && let Some(trouble) = app.secrets_trouble {
        ui.label(egui::RichText::new(crate::store_trouble_notice(trouble)).color(t.text_dim));
    }
    row(ui, tl!("Microsoft application ID"), |ui| {
        // What Microsoft knows this installation by when an account signs in on its page; an
        // identifier from an app registration, not a secret.
        let built_in = !app.services.microsoft_client_id.is_empty();
        let mut id = app.ui.microsoft_client_id.clone();
        let hint = if built_in { tl!("The one this build came with") } else { tl!("Needed for Outlook.com and Microsoft 365 accounts") };
        let edit = egui::TextEdit::singleline(&mut id).hint_text(hint).desired_width(340.0);
        if crate::text_menu::field(ui.add(edit)).changed() {
            let _ = app.execute("ui.microsoftClientId", json!({"value": id.trim()}));
        }
    });
    row(ui, tl!("Google Desktop application ID"), |ui| {
        let mut id = app.ui.google_client_id.clone();
        let hint = if app.services.google_client_id.is_empty() {
            tl!("Waiting for MailCraft's Google registration")
        } else {
            tl!("The one this build came with")
        };
        if ui.add(egui::TextEdit::singleline(&mut id).hint_text(hint).desired_width(300.0)).changed() {
            let _ = app.execute("ui.googleClientId", json!({"value": id.trim()}));
        }
    });
    row(ui, tl!("Send and receive automatically"), |ui| {
        let label = |n: u32| match n {
            0 => tl!("Only when I ask").to_string(),
            1 => tl!("Every minute").to_string(),
            n => crate::i18n::fmt(tl!("Every {n} minutes"), &[("n", &n.to_string())]),
        };
        egui::ComboBox::from_id_salt("opt_sync_minutes").selected_text(label(prefs.sync_minutes)).show_ui(ui, |ui| {
            for n in [1u32, 5, 15, 30, 60, 0] {
                if ui.selectable_label(n == prefs.sync_minutes, label(n)).clicked() {
                    set(app, json!({"syncMinutes": n}));
                }
            }
        });
    });
    proofing(app, ui, t);
    section(ui, tl!("Security"), t);
    crate::security::options(app, ui, t);
    section(ui, tl!("Calendar"), t);
    row(ui, tl!("Week starts on"), |ui| {
        egui::ComboBox::from_id_salt("opt_week").selected_text(tl!(prefs.week_start.name())).show_ui(ui, |ui| {
            for d in [Weekday::Sun, Weekday::Mon, Weekday::Sat] {
                if ui.selectable_label(d == prefs.week_start, tl!(d.name())).clicked() {
                    set(app, json!({"weekStart": d.name()}));
                }
            }
        });
    });
    row(ui, tl!("Working hours"), |ui| {
        let hour = |h: u8| crate::dates::time(h % 24, 0, prefs.twelve_hour);
        egui::ComboBox::from_id_salt("opt_work_start").selected_text(hour(prefs.work_start)).show_ui(ui, |ui| {
            for h in 0u8..prefs.work_end.min(23) {
                if ui.selectable_label(h == prefs.work_start, hour(h)).clicked() {
                    set(app, json!({"workStart": h}));
                }
            }
        });
        ui.label("–");
        egui::ComboBox::from_id_salt("opt_work_end").selected_text(hour(prefs.work_end)).show_ui(ui, |ui| {
            for h in (prefs.work_start + 1)..=24 {
                if ui.selectable_label(h == prefs.work_end, hour(h)).clicked() {
                    set(app, json!({"workEnd": h}));
                }
            }
        });
    });
    // (The mailbox's own working hours are the ones in effect unless this says otherwise.)
    crate::calendar_view::work_hours_option(app, ui);
    row(ui, tl!("Reminder for new appointments"), |ui| {
        let label = |m: Option<u32>| match m {
            None => tl!("None").to_string(),
            Some(0) => tl!("At start time").to_string(),
            Some(m) => crate::dates::duration(i64::from(m)),
        };
        egui::ComboBox::from_id_salt("opt_reminder").selected_text(label(prefs.default_reminder)).show_ui(ui, |ui| {
            for m in [None, Some(0u32), Some(5), Some(10), Some(15), Some(30), Some(60)] {
                if ui.selectable_label(m == prefs.default_reminder, label(m)).clicked() {
                    set(app, json!({"defaultReminder": m}));
                }
            }
        });
    });
    // (A reminder falling due opens the reminders window, asks the taskbar for attention and shows
    // a desktop alert, unless this is off; View › Reminders Window still lists what is due, and
    // nothing of a reminder is changed or unsent.)
    let mut popups = app.ui.show_calendar_reminder_popups;
    let switch = ui.checkbox(&mut popups, tl!("Show calendar reminder pop-ups"));
    app.hit.add("calendarReminderPopups", 0, switch.rect);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(tl!(
                    "Display reminder windows when calendar appointments are due. Disabling this option does not remove reminders from appointments."
                ))
                .font(regular(11.5))
                .color(t.text_dim),
            )
            .wrap(),
        );
    });
    if switch.changed() {
        let _ = app.run("ui.reminderPopups", json!({"value": popups}));
    }
    row(ui, tl!("Time scale"), |ui| {
        // What one row of the calendar's hours stands for.
        let current = mailcraft_engine::cmd::calendar_extra::time_scale(&app.session);
        let label = |minutes: u8| tln!(minutes, "{n} minute", "{n} minutes");
        egui::ComboBox::from_id_salt("opt_time_scale").selected_text(label(current)).show_ui(ui, |ui| {
            for minutes in mailcraft_engine::cmd::calendar_extra::TIME_SCALES {
                if ui.selectable_label(minutes == current, label(minutes)).clicked() {
                    let _ = app.run("view.timeScale", json!({"minutes": minutes}));
                }
            }
        });
    });
    let mut numbers = prefs.week_numbers;
    if ui.checkbox(&mut numbers, tl!("Show week numbers in the Month view and the date navigator")).changed() {
        let _ = app.run("view.weekNumbers", json!({"value": numbers}));
    }
    crate::reading::invitation_options(app, ui);
    time_zones(app, ui, &prefs);
}

/// The time zone the calendar is shown in, and a second one for its time bar, each with a label
/// for the bar: this computer's own zone unless another is chosen, as in Outlook's options.
fn time_zones(app: &mut MailApp, ui: &mut Ui, prefs: &mailcraft_engine::Prefs) {
    use mailcraft_time::Zone;
    // What is typed into a zone's list, kept from frame to frame.
    let typed = |ui: &Ui, key: &str| ui.data(|data| data.get_temp::<String>(egui::Id::unique(key))).unwrap_or_default();
    let keep = |ui: &Ui, key: &str, text: String| ui.data_mut(|data| data.insert_temp(egui::Id::unique(key), text));
    let label = |ui: &mut Ui, text: &str| {
        let mut text = text.to_string();
        let field = egui::TextEdit::singleline(&mut text).hint_text(tl!("Label")).desired_width(80.0).char_limit(24);
        crate::text_menu::field(ui.add(field)).changed().then_some(text)
    };
    let follows = Zone::named(&prefs.time_zone).is_none();
    row(ui, tl!("Time zone"), |ui| {
        if let Some(text) = label(ui, &prefs.zone_label) {
            let _ = app.run("view.timeZone", json!({"label": text}));
        }
        let mut query = typed(ui, "opt_zone_query");
        if let Some(zone) = crate::zones::picker(ui, egui::Id::unique("opt_zone"), &app.session, app.session.zone(), &mut query, 250.0) {
            let _ = app.run("view.timeZone", json!({"zone": zone.id()}));
        }
        keep(ui, "opt_zone_query", query);
        let mut own = follows;
        if ui.checkbox(&mut own, tl!("This computer's, wherever it goes")).changed() {
            // (Unticked, the calendar stays in the zone it is in now, wherever the computer goes.)
            let zone = if own { serde_json::Value::Null } else { json!(app.session.zone().id()) };
            let _ = app.run("view.timeZone", json!({"zone": zone}));
        }
    });
    let second = mailcraft_engine::cmd::zones::second_zone(&app.session);
    row(ui, tl!("Second time zone"), |ui| {
        let mut shown = second.is_some();
        if ui.checkbox(&mut shown, tl!("Show in the time bar")).changed() {
            let zone = if shown { json!("UTC") } else { serde_json::Value::Null };
            let _ = app.run("view.timeZone", json!({"second": zone}));
        }
        let Some(second) = second else { return };
        if let Some(text) = label(ui, &prefs.second_zone_label) {
            let _ = app.run("view.timeZone", json!({"secondLabel": text}));
        }
        let mut query = typed(ui, "opt_second_zone_query");
        if let Some(zone) = crate::zones::picker(ui, egui::Id::unique("opt_second_zone"), &app.session, second, &mut query, 250.0) {
            let _ = app.run("view.timeZone", json!({"second": zone.id()}));
        }
        keep(ui, "opt_second_zone_query", query);
    });
}

/// Everyone who has worked on MailCraft, on GitHub.
pub(crate) const CONTRIBUTORS_LINK: &str = "https://github.com/UCSLabs/mailcraft/graphs/contributors";

/// The line of About that credits the people who made the program: a link to the project's
/// contributors, shown as where it leads, in one piece.
pub(crate) fn contributors(ui: &mut Ui) {
    crate::rtl::line_wrapped(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(tl!("Made by its contributors:"));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let shown = CONTRIBUTORS_LINK.trim_start_matches("https://");
        if ui.link(shown).on_hover_text(CONTRIBUTORS_LINK).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(CONTRIBUTORS_LINK));
        }
    });
}

fn about(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, tl!("About MailCraft"), t);
    ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Version {version}"), &[("version", env!("CARGO_PKG_VERSION"))])).color(t.text_dim));
    ui.label(tl!(
        "Mail, calendar, people and tasks, written from scratch in Rust. It runs natively on macOS, Windows, Linux and BSD, and in the browser."
    ));
    ui.label(tl!("Open source under the MIT License or the Apache License 2.0, at your option."));
    if app.services.update_check.is_some() {
        section(ui, tl!("Updates"), t);
        crate::updates::about(app, ui, t);
    }
    section(ui, tl!("Contributors"), t);
    contributors(ui);
    if ui.button(tl!("Show Contributors")).clicked() {
        app.ui.backstage = false;
        let _ = app.run("ui.dialog", json!({"name": "contributors"}));
    }
    section(ui, tl!("What it is made of"), t);
    ui.label(tl!("The interface fonts are Inter, Source Sans 3 and JetBrains Mono (SIL Open Font License 1.1). Every icon is drawn in code and is original work. No artwork, fonts or text from other mail programs are included."));
    section(ui, tl!("Your mail stays yours"), t);
    ui.label(tl!("Messages are shown without running anything in them, and the pictures a message keeps on the web are downloaded only when you ask. Passwords are kept in memory only while the app is open."));
    section(ui, tl!("Scripts and agents"), t);
    let parity = mailcraft_engine::catalog::parity(&app.session.registry);
    ui.label(crate::i18n::fmt(
        tl!("Everything the interface does is a command: {commands} of them, covering {percent}% of the feature catalog. The command line, the control channel and the MCP server run the same commands."),
        &[("commands", &parity["commands"].to_string()), ("percent", &parity["percent"].to_string())],
    ));
    if ui.button(tl!("Search Commands")).clicked() {
        app.ui.backstage = false;
        let _ = app.run("ui.dialog", json!({"name": "commands"}));
    }
}

/// File › Options › Spelling & Grammar (#954): what is checked, in which languages, with which
/// words, and where grammar comes from.
///
/// Everything here is a setting of the session's ([`mailcraft_engine::Prefs::proof`]), changed by
/// `proof.set` (or `proof.addWord` / `proof.removeWord`), which the front end keeps between runs.
/// Nothing of a message is on this page, and no message is sent by it: the connection test asks the
/// grammar server one made-up sentence and says what came back.
fn proofing(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    use crate::proof::language_label;
    use mailcraft_model::proof::Language;
    section(ui, tl!("Spelling & Grammar"), t);
    let settings = app.session.prefs.proof.clone();
    let set = |app: &mut MailApp, params: serde_json::Value| {
        let _ = app.run("proof.set", params);
    };
    let mut spelling = settings.check_spelling;
    if ui
        .checkbox(&mut spelling, tl!("Check spelling as you write"))
        .on_hover_text(tl!("Every word is looked at against every dictionary that is on, and a word is right when any of them knows it: English and French in one sentence need no switching."))
        .changed()
    {
        set(app, json!({"checkSpelling": spelling}));
    }
    let mut live = settings.as_you_type;
    if ui
        .checkbox(&mut live, tl!("Check while typing, not only when asked"))
        .on_hover_text(tl!("Off: Review › Spelling & Grammar checks the message when it is asked to."))
        .changed()
    {
        set(app, json!({"asYouType": live}));
    }
    // The dictionaries: every one ticked is looked at, at the same time.
    ui.horizontal_wrapped(|ui| {
        ui.label(tl!("Dictionaries"));
        for language in Language::ALL {
            let mut on = settings.languages.contains(&language);
            if ui.checkbox(&mut on, language_label(language)).changed() {
                let mut languages: Vec<Language> = settings.languages.clone();
                if on && !languages.contains(&language) {
                    languages.push(language);
                } else if !on {
                    languages.retain(|l| *l != language);
                }
                if !languages.is_empty() {
                    let codes: Vec<&str> = languages.iter().map(|l| l.code()).collect();
                    set(app, json!({"languages": codes}));
                }
            }
        }
    });
    proof_row(ui, tl!("Dictionary folder"), |ui| {
        // The folder is a field the owner edits and Save is the one thing that writes it: losing
        // the field's focus never does, and neither does a folder the picker delivered. Browse is
        // the owner's own press, on the build that has a folder dialog.
        let staged = app.proof_dictionary_pick.take();
        let (response, pending) = dictionary_field(ui, &settings.dictionary_dir, staged);
        app.hit.add("proofDictionaryDir", 0, response.rect);
        let can_browse = app.services.file_dialog.is_some() && !app.driven && app.session.agent.is_none();
        let browse = ui.add_enabled(can_browse, egui::Button::new(tl!("Browse…")));
        app.hit.add("proofDictionaryBrowse", 0, browse.rect);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(("proof-owner-button-id", "proofDictionaryBrowse")), browse.id));
        if !can_browse {
            browse.clone().on_disabled_hover_text(tl!("This build has no folder dialog: type the folder instead."));
        } else if browse.clicked() {
            // One dialog at a time: a second press is answered in the status bar ([`crate::files`]).
            let _ = app.run("ui.proofDictionaryFolder", json!({}));
        }
        let save = ui.add(egui::Button::new(tl!("Save")));
        app.hit.add("proofDictionarySave", 0, save.rect);
        if save.clicked() {
            save_dictionary_folder(app, &settings.dictionary_dir, &pending);
        }
    });
    let read = app.session.proof.read.clone();
    if let Some(note) = &app.session.proof.note {
        ui.label(egui::RichText::new(note.as_str()).color(t.orange).small());
    } else if !read.is_empty() {
        ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Reading: {names}"), &[("names", &read.join(", "))])).color(t.text_dim).small());
    }
    // The owner's own words.
    let personal = settings.personal_words();
    ui.horizontal_wrapped(|ui| {
        ui.label(tl!("Your own words"));
        if personal.is_empty() {
            ui.label(egui::RichText::new(tl!("None yet.")).color(t.text_dim).small());
        }
        for word in personal.iter().take(64) {
            if ui.small_button(format!("{word} ×")).on_hover_text(tl!("Remove it from the dictionary")).clicked() {
                let _ = app.run("proof.removeWord", json!({"word": word}));
            }
        }
    });
    ui.horizontal(|ui| {
        let mut text: String = ui.data(|d| d.get_temp::<String>(egui::Id::unique("opt_proof_word"))).unwrap_or_default();
        let resp = ui.add(egui::TextEdit::singleline(&mut text).hint_text(tl!("Add a word")).desired_width(180.0));
        if resp.changed() {
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("opt_proof_word"), text.clone()));
        }
        if ui.add_enabled(!text.trim().is_empty(), egui::Button::new(tl!("Add"))).clicked() {
            let _ = app.run("proof.addWord", json!({"word": text.trim()}));
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("opt_proof_word"), String::new()));
        }
    });
    // Grammar: a LanguageTool server on this computer only.
    ui.add_space(2.0);
    let mut grammar = settings.check_grammar;
    if ui
        .checkbox(&mut grammar, tl!("Check grammar with a LanguageTool server"))
        .on_hover_text(tl!("The message text is sent only to a LanguageTool server on this computer. Remote grammar servers are not supported."))
        .changed()
    {
        set(app, json!({"checkGrammar": grammar}));
    }
    // A second way to have LanguageTool on this computer, as a setting of its own: choosing it
    // rewrites no address and starts nothing. The address below stays exactly as typed.
    let mut managed = settings.managed_server;
    let mode = ui
        .checkbox(&mut managed, tl!("Let MailCraft download and run LanguageTool on this computer"))
        .on_hover_text(tl!(
            "MailCraft can fetch the official LanguageTool server and keep it in MailCraft's own folder. It needs Java 17 or newer, which MailCraft does not install. Nothing is checked, downloaded, started, or stopped except by a button below."
        ));
    app.hit.add("proofManagedMode", 0, mode.rect);
    if mode.changed() {
        set(app, json!({"managedServer": managed}));
    }
    proof_row(ui, tl!("Server"), |ui| {
        // The address the owner typed is kept exactly as it is: choosing the built-in server
        // only stops the address being the one in use, and turning it off finds it again.
        let manual = !managed;
        let (response, changed) =
            ui.add_enabled_ui(manual, |ui| proofing_field(ui, "proofServer", &settings.grammar_url, "http://127.0.0.1:8081")).inner;
        app.hit.add("proofServer", 0, response.rect);
        if let Some(url) = changed {
            set(app, json!({"grammarUrl": url.trim()}));
        }
        if !manual {
            response.on_disabled_hover_text(tl!("Kept as it is: the built-in server is the one in use."));
        } else if ui.button(tl!("Test the connection")).clicked() {
            crate::proof::test(app);
        }
    });
    // The connection test's answer, and a refusal's note, belong to one exact configuration: the
    // mode, the address, the grammar switch, the languages and the quiet rules. A command can
    // change any of them between frames, so the change is noticed here — after the address a
    // field may have just committed, and before anything of the old configuration is read for
    // this frame. Nothing is asked of the host by this.
    if crate::proof::sync_connection_test(app) {
        ui.data_mut(|data| data.remove::<(NoteKey, crate::proof_server::Issue)>(managed_note_id()));
    }
    if managed {
        // The cached snapshot of the built-in server: reading it is all a frame does, and it
        // never checks, downloads, starts, or stops anything.
        match app.services.proof_server.clone() {
            None => {
                ui.label(
                    egui::RichText::new(tl!(
                        "This build cannot run a built-in LanguageTool server. Turn this switch off to use the address kept in Server: install LanguageTool yourself and name its address there."
                    ))
                    .color(t.orange)
                    .small(),
                );
            }
            Some(server) => {
                ui.add_enabled_ui(!app.driven && app.session.agent.is_none(), |ui| {
                    managed_panel(ui, t, &mut app.hit, server.as_ref(), &server.status())
                });
            }
        }
    }

    // The connection test asks the address the owner typed, so its answer is not read as news of
    // the built-in server: it is neither drawn nor kept while that server is chosen.
    if !managed {
        // The answer a pending test gives, or the one the last test left: both belong to the
        // manual address, and both are said in words on this page.
        let said = crate::proof::test_result(app).or_else(|| app.proof.tested.clone());
        if let Some(said) = said {
            ui.label(egui::RichText::new(said).color(t.text_dim).small());
        }
    }
    if !settings.ignored_rules.is_empty() {
        ui.horizontal(|ui| {
            ui.label(crate::tln!(settings.ignored_rules.len(), "{n} grammar rule is quiet", "{n} grammar rules are quiet"));
            if ui.button(tl!("Check every rule again")).clicked() {
                let _ = app.run("proof.forgetRules", json!({}));
            }
        });
    }
}

#[cfg(test)]
#[path = "backstage_proof_tests.rs"]
mod proof_tests;

/// The most bytes a dictionary folder's setting keeps: the limit `proof.set` itself refuses past
/// (`crates/engine/src/cmd/proof.rs`), checked here too so that a path is never shortened to fit.
const MOST_FOLDER_BYTES: usize = 1_024;

/// The dictionary folder's field: the text it keeps across frames, and a folder the picker
/// delivered, which replaces what was typed once. Nothing is written here: Save is what does.
fn dictionary_field(ui: &mut Ui, saved: &str, staged: Option<String>) -> (egui::Response, String) {
    let id = egui::Id::unique("proofDictionaryDir");
    let (last_saved, mut edit) = ui.data(|d| d.get_temp::<(String, String)>(id)).unwrap_or_else(|| (saved.to_string(), saved.to_string()));
    // A setting changed elsewhere — a script, or the Save that just went through, whose folder
    // the engine keeps exactly as it was set — is shown as it is now.
    if last_saved != saved {
        edit = saved.to_string();
    }
    // Only an accepted answer of the picker gets this far: a cancelled or closed dialog leaves
    // the typing exactly as it was.
    if let Some(picked) = staged {
        edit = picked;
    }
    let response = ui.add(
        egui::TextEdit::singleline(&mut edit)
            .id(id)
            .char_limit(2_000)
            .desired_width(ui.available_width().clamp(80.0, 260.0))
            .hint_text(tl!("Use installed dictionaries")),
    );
    ui.data_mut(|d| d.insert_temp(id, (saved.to_string(), edit.clone())));
    (response, edit)
}

/// Save: the one thing that writes the dictionary folder. A folder already kept is left exactly
/// as it is — no command runs — and one that can't be kept whole is said, with both the field's
/// text and the setting left as they were.
fn save_dictionary_folder(app: &mut MailApp, saved: &str, pending: &str) {
    if pending == saved {
        return;
    }
    if let Err(why) = folder_sound(pending) {
        app.status(why);
        return;
    }
    // No dictionary is read and no status is asked of the host on the frame that saves: the
    // engine drops what was read of the old folder by itself.
    let _ = app.run("proof.set", json!({"dictionaryDir": pending}));
}

/// Why `folder` can't be kept as it is, in words for the owner. Never a shortened folder: one
/// that can't be kept whole is refused, and the folder in the settings stays.
fn folder_sound(folder: &str) -> Result<(), String> {
    if folder.len() > MOST_FOLDER_BYTES {
        return Err(tl!(
            "That folder's path is longer than 1024 bytes, which is the most a setting keeps. Nothing was changed: the folder in the settings stays as it was."
        )
        .to_string());
    }
    if folder.contains('\0') {
        return Err(tl!(
            "That folder's path holds a NUL character, which no folder may have. Nothing was changed: the folder in the settings stays as it was."
        )
        .to_string());
    }
    Ok(())
}

/// Retain uncommitted input across frames instead of discarding each keystroke from settings.
fn proofing_field(ui: &mut Ui, name: &'static str, saved: &str, hint: &str) -> (egui::Response, Option<String>) {
    let id = egui::Id::unique(name);
    let (last_saved, mut edit) = ui.data(|d| d.get_temp::<(String, String)>(id)).unwrap_or_else(|| (saved.to_string(), saved.to_string()));
    if last_saved != saved {
        edit = saved.to_string();
    }
    let response =
        ui.add(egui::TextEdit::singleline(&mut edit).id(id).char_limit(2_000).desired_width(ui.available_width().clamp(80.0, 260.0)).hint_text(hint));
    let changed = (response.lost_focus() && edit != saved).then(|| edit.clone());
    ui.data_mut(|d| d.insert_temp(id, (saved.to_string(), edit)));
    (response, changed)
}

/// What File › Options offers for a cached snapshot: one explicit operation per thing the owner
/// may do, and nothing else.
///
/// A phase whose work is still finishing offers nothing: its own operation is drawn disabled
/// until the host says it is done. `Unchecked` is not `NotInstalled` — nothing was inspected yet,
/// so the only operation is the read-only check. Java is never fetched or installed here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ManagedOptions {
    check: bool,
    download: bool,
    cancel: bool,
    start: bool,
    stop: bool,
    /// The operation that is still finishing, if any: drawn disabled, and nothing else admitted.
    pending: Option<crate::proof_server::Action>,
}

fn managed_options(phase: crate::proof_server::Phase, java: crate::proof_server::Java, issue: Option<crate::proof_server::Issue>) -> ManagedOptions {
    use crate::proof_server::{Action, Issue, Java, Phase};
    let mut options = ManagedOptions::default();
    match phase {
        Phase::Unavailable => {}
        Phase::Unchecked => options.check = true,
        Phase::Checking => options.pending = Some(Action::Check),
        Phase::NotInstalled => {
            options.download = true;
            options.check = true;
        }
        Phase::Downloading => options.cancel = true,
        Phase::Extracting => options.cancel = true,
        Phase::Cancelling => options.pending = Some(Action::Cancel),
        Phase::Installed | Phase::Stopped => {
            options.start = java == Java::Available;
            options.check = true;
        }
        Phase::Starting => options.pending = Some(Action::Start),
        Phase::Running => options.stop = true,
        Phase::Stopping => options.pending = Some(Action::Stop),
        Phase::Cancelled => {
            options.download = true;
            options.check = true;
        }
        Phase::Failed => {
            options.check = true;
            // A download that failed before anything was unpacked may be tried again, by an
            // explicit press. A copy that did not verify, or an archive that could not be read,
            // is left exactly where it is: there is no repair and no overwrite.
            options.download = issue == Some(Issue::DownloadFailed);
        }
    }
    options
}

/// The built-in server as File › Options shows it: the cached phase, the Java that was found, the
/// version, a download's progress, and one button for each operation the owner may ask for.
///
/// Drawing is not an action: [`crate::proof_server::ManagedServer::status`] is a bounded snapshot,
/// and `request` is called only from the click of an enabled button, in the same frame as the
/// click. Cancellation and stopping stay pending in the words and controls until the host reports
/// the cleanup finished.
fn managed_panel(
    ui: &mut Ui,
    t: &Tokens,
    hit: &mut crate::control::HitMap,
    server: &dyn crate::proof_server::ManagedServer,
    status: &crate::proof_server::Status,
) {
    use crate::proof_server::{Action, Issue, Phase};

    let phase = status.phase;
    let java = status.java;
    let version = status.version.as_str();
    let endpoint = status.endpoint.as_deref();
    let downloaded_bytes = status.downloaded_bytes;
    let total_bytes = status.total_bytes;
    let issue = status.issue;
    let options = managed_options(phase, java, issue);

    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(tl!("Built-in server:")).color(t.text_dim).small());
        ui.label(egui::RichText::new(managed_phase_label(phase)).color(managed_phase_colour(phase, t)).small());
        // Only a running instance has an address, and only one this computer may use.
        if phase == Phase::Running
            && let Some(url) = endpoint.filter(|url| mailcraft_model::proof::address_allowed(url, false))
        {
            ui.label(egui::RichText::new(url).color(t.text_dim).small().monospace());
        }
    });
    if !version.is_empty() {
        let version: String = version.chars().take(64).collect();
        ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Version {version}"), &[("version", &version)])).color(t.text_dim).small());
    }
    // Java is only ever discovered here, so the words add the advice to press Check installation
    // only when that button is on screen: an unavailable, busy, or running state draws none.
    managed_java(ui, t, java, options.check);
    match phase {
        Phase::Downloading => {
            ui.label(egui::RichText::new(managed_progress(downloaded_bytes, total_bytes)).color(t.text_dim).small());
        }
        // Unpacking has no honest percentage: how much is left is not read, and stale byte
        // counts from the download are not shown as progress.
        Phase::Extracting => {
            ui.label(egui::RichText::new(tl!("Extracting… how much is left is not known.")).color(t.text_dim).small());
        }
        Phase::Cancelling => {
            ui.label(egui::RichText::new(tl!("Cancelling… the work stops once its cleanup has finished.")).color(t.orange).small());
        }
        Phase::Stopping => {
            ui.label(egui::RichText::new(tl!("Stopping… the server stops once the helper has been reaped.")).color(t.orange).small());
        }
        // This host cannot do any of it, so no operation is drawn and none is named in the words.
        Phase::Unavailable => {
            ui.label(
                egui::RichText::new(tl!(
                    "The built-in server is not available in this build or on this computer, so there is nothing here to check, download, or start."
                ))
                .color(t.text_dim)
                .small(),
            );
        }
        // A failure the host reported no kind for: said as exactly that, with the one recovery
        // this page can offer, and no claim that anything is repaired on its own.
        Phase::Failed if issue.is_none() => {
            managed_lines(
                ui,
                &[
                    tl!("The last operation did not finish, and no further detail was reported."),
                    tl!("Nothing is repaired or replaced automatically."),
                    tl!("Next: press Check installation to look at what is on this computer."),
                ],
                t.orange,
            );
        }
        _ => {}
    }
    if matches!(phase, Phase::NotInstalled | Phase::Cancelled) || (phase == Phase::Failed && issue == Some(Issue::DownloadFailed)) {
        ui.label(
            egui::RichText::new(tl!(
                "Download fetches the official LanguageTool server archive over HTTPS from its own project and unpacks it into MailCraft's own folder. The licences and notices that come with LanguageTool stay in the installed copy, which is where they remain; the archive itself is not kept after that. Nothing is downloaded until you press Download."
            ))
            .color(t.text_dim)
            .small(),
        );
        ui.label(
            egui::RichText::new(tl!("LanguageTool needs Java 17 or newer, which MailCraft does not download or install.")).color(t.text_dim).small(),
        );
    }
    match issue {
        // A failed check and a failed download are not the same thing, and neither is repaired,
        // replaced or removed here: what is said is shared by a bad download and a copy already
        // on this computer, so neither is described as the other.
        Some(Issue::IntegrityFailed) => {
            managed_lines(ui, &managed_verify_lines(Issue::IntegrityFailed), t.orange);
        }
        Some(Issue::InvalidArchive) => {
            managed_lines(ui, &managed_verify_lines(Issue::InvalidArchive), t.orange);
        }
        Some(issue) => {
            ui.label(egui::RichText::new(managed_issue_text(issue)).color(t.orange).small());
        }
        None => {}
    }
    // A refused request is kept only while the state that produced it stands: a new phase, or a
    // change of mode, clears it, so an old refusal is never read as a verdict on the new state.
    let note_key = NoteKey { phase, issue };
    if let Some((key, _)) = ui.data(|data| data.get_temp::<(NoteKey, Issue)>(managed_note_id()))
        && key != note_key
    {
        ui.data_mut(|data| data.remove::<(NoteKey, Issue)>(managed_note_id()));
    }
    ui.horizontal_wrapped(|ui| {
        let mut asked = None;
        if options.check || options.pending == Some(Action::Check) {
            let label = if options.pending == Some(Action::Check) { tl!("Checking…") } else { tl!("Check installation") };
            if managed_button(ui, hit, "proofManagedCheck", label, options.check) {
                asked = Some(Action::Check);
            }
        }
        if options.download && managed_button(ui, hit, "proofManagedDownload", tl!("Download"), true) {
            asked = Some(Action::Download);
        }
        if options.cancel || options.pending == Some(Action::Cancel) {
            let label = if options.pending == Some(Action::Cancel) { tl!("Cancelling…") } else { tl!("Cancel download") };
            if managed_button(ui, hit, "proofManagedCancel", label, options.cancel) {
                asked = Some(Action::Cancel);
            }
        }
        if options.start || options.pending == Some(Action::Start) {
            let label = if options.pending == Some(Action::Start) { tl!("Starting…") } else { tl!("Start server") };
            if managed_button(ui, hit, "proofManagedStart", label, options.start) {
                asked = Some(Action::Start);
            }
        }
        if options.stop || options.pending == Some(Action::Stop) {
            let label = if options.pending == Some(Action::Stop) { tl!("Stopping…") } else { tl!("Stop server") };
            if managed_button(ui, hit, "proofManagedStop", label, options.stop) {
                asked = Some(Action::Stop);
            }
        }
        // The one place an owner's operation is asked of the host: a button that was drawn
        // enabled and clicked this frame. A refusal is said in words; nothing is retried.
        if let Some(action) = asked {
            match server.request(action) {
                Ok(()) => {
                    ui.data_mut(|data| data.remove::<(NoteKey, Issue)>(managed_note_id()));
                }
                Err(issue) => {
                    ui.data_mut(|data| data.insert_temp(managed_note_id(), (note_key, issue)));
                }
            }
        }
    });
    if let Some(issue) =
        ui.data(|data| data.get_temp::<(NoteKey, Issue)>(managed_note_id())).and_then(|(key, issue)| (key == note_key).then_some(issue))
    {
        ui.label(egui::RichText::new(managed_issue_text(issue)).color(t.orange).small());
    }
}

/// What a stored refusal is about: the phase and the reported failure it was refused in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NoteKey {
    phase: crate::proof_server::Phase,
    issue: Option<crate::proof_server::Issue>,
}

/// Where the last refusal's kind is kept between frames (a note under the buttons, never a
/// setting and never part of the mailbox).
fn managed_note_id() -> egui::Id {
    egui::Id::unique("opt_proof_managed_note")
}

fn managed_button(ui: &mut Ui, hit: &mut crate::control::HitMap, key: &'static str, label: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, egui::Button::new(label));
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(("proof-owner-button-id", key)), response.id));
    hit.add(key, 0, response.rect);
    enabled && response.clicked()
}

/// The Java the host last found, in honest words.
///
/// `Unknown` is what a build that has not looked for Java reports **and** what one that found a
/// launcher it could not probe reports: it says neither that Java is absent nor that it was never
/// searched for. The advice to press Check installation is given only when `check` is true, so the
/// words never point at a button the current phase does not draw.
fn managed_java(ui: &mut Ui, t: &Tokens, java: crate::proof_server::Java, check: bool) {
    use crate::proof_server::Java;
    let (said, colour): (Vec<&'static str>, egui::Color32) = match java {
        Java::Available => (vec![tl!("Java 17 or newer: found.")], t.text_dim),
        Java::Missing => (
            if check {
                vec![tl!("Java 17 or newer is not installed. MailCraft never installs Java: install it yourself, then press Check installation.")]
            } else {
                vec![tl!("Java 17 or newer is not installed. MailCraft never installs Java: install it yourself.")]
            },
            t.orange,
        ),
        Java::TooOld => {
            let mut lines = vec![
                tl!("The Java on this computer is older than 17."),
                tl!("LanguageTool needs Java 17 or newer, installed separately; MailCraft will not install it."),
            ];
            if check {
                lines.push(tl!("Next: install it yourself, then press Check installation."));
            }
            (lines, t.orange)
        }
        Java::Unknown => (
            vec![
                tl!("Whether Java 17 or newer is installed is not known."),
                tl!("MailCraft has not looked yet, or found a Java it could not probe."),
                if check { tl!("Next: press Check installation. MailCraft does not install Java.") } else { tl!("MailCraft does not install Java.") },
            ],
            t.text_dim,
        ),
    };
    managed_lines(ui, &said, colour);
}

/// Words about the built-in server, one short line each (what happened, then what to do next),
/// close together so that they read as one note rather than as a dense paragraph.
fn managed_lines(ui: &mut Ui, lines: &[&str], colour: egui::Color32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for line in lines {
            ui.label(egui::RichText::new(*line).color(colour).small());
        }
    });
}

/// A check that did not verify, or an archive that could not be read, in words that are true
/// whether what failed was the download or the copy already on this computer.
///
/// The checksum is the one this build pins for the official archive: this build computes it from
/// the official HTTPS archive when the pin is prepared and takes nothing from the archive's
/// author. Nothing here repairs, replaces or overwrites anything; temporary files are cleaned up
/// when possible, and nothing is promised about the ones cleanup could not remove.
fn managed_verify_lines(issue: crate::proof_server::Issue) -> Vec<&'static str> {
    use crate::proof_server::Issue;
    let kept = tl!("An existing installation is never overwritten, and temporary files are cleaned up when possible.");
    let next = tl!("Next: press Check installation to look at what is on this computer.");
    match issue {
        Issue::IntegrityFailed => vec![
            tl!("MailCraft could not verify the LanguageTool files."),
            tl!("They do not match the checksum pinned in this MailCraft build, or its installed-file manifest."),
            tl!("Both were computed from the official HTTPS archive when the pin was prepared; they are not signed or supplied by upstream."),
            kept,
            next,
        ],
        _ => vec![tl!("The downloaded archive could not be read, so nothing was installed."), kept, next],
    }
}

fn managed_phase_label(phase: crate::proof_server::Phase) -> &'static str {
    use crate::proof_server::Phase;
    match phase {
        Phase::Unavailable => tl!("not available on this computer"),
        Phase::Unchecked => tl!("not checked yet"),
        Phase::Checking => tl!("checking the installation…"),
        Phase::NotInstalled => tl!("not installed"),
        Phase::Downloading => tl!("downloading…"),
        Phase::Extracting => tl!("extracting…"),
        Phase::Cancelling => tl!("cancelling…"),
        Phase::Installed => tl!("installed, not running"),
        Phase::Starting => tl!("starting…"),
        Phase::Running => tl!("running"),
        Phase::Stopping => tl!("stopping…"),
        Phase::Stopped => tl!("stopped"),
        Phase::Cancelled => tl!("cancelled"),
        Phase::Failed => tl!("failed"),
    }
}

fn managed_phase_colour(phase: crate::proof_server::Phase, t: &Tokens) -> egui::Color32 {
    use crate::proof_server::Phase;
    match phase {
        Phase::Running => t.green,
        Phase::Failed | Phase::Unavailable => t.red,
        _ => t.text_dim,
    }
}

/// A cached failure in words, without any server output, command line, or draft.
fn managed_issue_text(issue: crate::proof_server::Issue) -> &'static str {
    use crate::proof_server::Issue;
    match issue {
        Issue::Unavailable => tl!("This computer cannot perform that operation."),
        Issue::Busy => tl!("The built-in server is busy with another request; nothing else was started."),
        Issue::JavaMissing => tl!("Java 17 or newer is needed to start it."),
        Issue::JavaTooOld => tl!("The Java on this computer is older than 17."),
        Issue::DownloadFailed => tl!("The download did not finish."),
        Issue::IntegrityFailed => tl!("What was downloaded did not match the checksum this build pins for the official archive."),
        Issue::InvalidArchive => tl!("The downloaded archive could not be read."),
        Issue::InstallFailed => tl!("It could not be unpacked into MailCraft's folder."),
        Issue::NotInstalled => tl!("There is no installed copy to start."),
        Issue::StartFailed => tl!("It did not start."),
        Issue::StartTimedOut => tl!("It did not answer in time."),
        Issue::Cancelled => tl!("The last operation was cancelled."),
    }
}

/// A download's progress, from the snapshot's two byte counts only: a percentage when the total
/// is known, and the bytes so far otherwise. Never a clock, never a guess.
fn managed_progress(downloaded: u64, total: u64) -> String {
    let so_far = managed_size(downloaded);
    if total == 0 {
        return crate::i18n::fmt(tl!("Downloading… {so_far} so far"), &[("so_far", &so_far)]);
    }
    let percent = downloaded.saturating_mul(100) / total;
    let percent = percent.min(100).to_string();
    let total = managed_size(total);
    crate::i18n::fmt(tl!("Downloading… {percent}% ({so_far} of {total})"), &[("percent", &percent), ("so_far", &so_far), ("total", &total)])
}

/// A byte count as the owner reads it: whole MB, whole KB, or bytes.
fn managed_size(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const KIB: u64 = 1024;
    if bytes >= MIB {
        crate::i18n::fmt(tl!("{n} MB"), &[("n", &format!("{:.1}", bytes as f64 / MIB as f64))])
    } else if bytes >= KIB {
        crate::i18n::fmt(tl!("{n} KB"), &[("n", &format!("{:.1}", bytes as f64 / KIB as f64))])
    } else {
        crate::i18n::fmt(tl!("{n} bytes"), &[("n", &bytes.to_string())])
    }
}
