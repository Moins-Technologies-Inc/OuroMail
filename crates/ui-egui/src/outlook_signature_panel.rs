// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Inline egui rendering for `File › Signatures › Import from Outlook (experimental)…`:
//! entry button, pre-flight disclosure, fetching progress, review & clash resolution, and errors.

use egui::Ui;
use mailcraft_engine::cmd::outlook_signature::ConflictPolicy;
use mailcraft_model::Id;

use crate::MailApp;
use crate::outlook_signature_import::{Phase, eligible_accounts};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::scroll_ink;

/// Whether a signature name clashes case-insensitively with an existing local signature or the
/// signature currently open in the editor.
fn name_clashes(app: &MailApp, name: &str) -> bool {
    let trimmed = name.trim();
    app.session.mailbox.signatures.iter().any(|s| s.name.eq_ignore_ascii_case(trimmed))
        || app.session.signature_edit.as_ref().is_some_and(|e| e.signature.name.trim().eq_ignore_ascii_case(trimmed))
}

/// Translated label for a clash [`ConflictPolicy`].
fn conflict_label(policy: ConflictPolicy) -> &'static str {
    match policy {
        ConflictPolicy::KeepBoth => tl!("Keep both (rename)"),
        ConflictPolicy::Replace => tl!("Replace"),
        ConflictPolicy::Skip => tl!("Skip"),
    }
}

/// Entry button beside `Import HTML…` in `File › Signatures`.
///
/// Hidden unless at least one eligible Microsoft 365 work/school account exists and the host can
/// run Outlook signature fetch jobs. Clicking opens pre-flight disclosure only (zero requests).
pub(crate) fn button(app: &mut MailApp, ui: &mut Ui) {
    let eligible = eligible_accounts(app);
    let Some((first_id, _)) = eligible.first() else { return };
    let first_id = *first_id;
    let driven = app.driven;
    let can_open = matches!(app.outlook_signatures.phase, Phase::Idle | Phase::Error { .. });
    let r = ui.add_enabled(can_open && !driven, egui::Button::new(tl!("Import from Outlook (experimental)…")));
    app.hit.add("signatureOutlookImport", 0, r.rect);
    if r.clicked() && can_open && !driven {
        app.open_outlook_signatures_preflight(first_id);
    }
}

/// Full-width inline panel inside `File › Signatures` for pre-flight disclosure, fetching progress,
/// review & clash resolution, errors, or completion summary.
pub(crate) fn inline_panel(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    match &app.outlook_signatures.phase {
        Phase::Idle => {
            if let Some(notice) = &app.outlook_signatures.notice {
                let driven = app.driven;
                let text = notice.text.clone();
                let mut dismiss = false;
                card_frame(ui, t, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(text).color(t.text));
                        if ui.add_enabled(!driven, egui::Button::new(tl!("Dismiss"))).clicked() && !driven {
                            dismiss = true;
                        }
                    });
                });
                ui.add_space(6.0);
                if dismiss && !driven {
                    app.outlook_signatures.notice = None;
                }
            }
        }
        Phase::Preflight { account } => {
            let selected = *account;
            draw_preflight(app, ui, t, selected);
            ui.add_space(8.0);
        }
        Phase::Fetching { account } => {
            let acct_id = *account;
            draw_fetching(app, ui, t, acct_id);
            ui.add_space(8.0);
        }
        Phase::Review(_) => {
            draw_review(app, ui, t);
            ui.add_space(8.0);
        }
        Phase::Error { .. } => {
            draw_error(app, ui, t);
            ui.add_space(8.0);
        }
    }
}

fn default_badge(ui: &mut Ui, t: &Tokens, label: &str) {
    egui::Frame::NONE.fill(t.panel).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 2)).show(
        ui,
        |ui| {
            ui.label(egui::RichText::new(label).font(semibold(11.0)).color(t.accent_text));
        },
    );
}

fn card_frame(ui: &mut Ui, t: &Tokens, body: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(t.panel).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(12.0).show(ui, |ui| {
        ui.set_width((ui.available_width()).min(736.0));
        body(ui);
    });
}

fn draw_preflight(app: &mut MailApp, ui: &mut Ui, t: &Tokens, mut selected: Id) {
    let eligible = eligible_accounts(app);
    if eligible.is_empty() {
        app.outlook_signatures.phase = Phase::Idle;
        return;
    }
    if !eligible.iter().any(|(id, _)| *id == selected)
        && let Some((first, _)) = eligible.first()
    {
        selected = *first;
    }
    let driven = app.driven;
    let selected_email = eligible.iter().find(|(id, _)| *id == selected).map(|(_, e)| e.clone()).unwrap_or_default();
    let mut start = false;
    let mut cancel = false;

    card_frame(ui, t, |ui| {
        ui.label(egui::RichText::new(tl!("Import signatures from Outlook (experimental)")).font(semibold(15.0)).color(t.text));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tl!("• One-way, read-only import: nothing is written back to Outlook.")).font(regular(12.0)).color(t.text));
        ui.label(
            egui::RichText::new(tl!(
                "• Connects to Microsoft (outlook.office.com) to read roaming signatures for the selected work or school account."
            ))
            .font(regular(12.0))
            .color(t.text),
        );
        ui.label(
            egui::RichText::new(tl!("• Experimental: Microsoft may change or disable this endpoint at any time.")).font(regular(12.0)).color(t.text),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tl!("Account:")).font(semibold(12.5)).color(t.text));
            if eligible.len() > 1 {
                ui.add_enabled_ui(!driven, |ui| {
                    egui::ComboBox::from_id_salt("outlook_sig_account_picker").selected_text(&selected_email).width(280.0).show_ui(ui, |ui| {
                        for (id, email) in &eligible {
                            if ui.selectable_label(*id == selected, email).clicked() && !driven {
                                selected = *id;
                            }
                        }
                    });
                });
            } else {
                ui.label(egui::RichText::new(&selected_email).font(regular(12.5)).color(t.text));
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let cont = crate::widgets::primary_button(ui, tl!("Continue"), !driven);
            app.hit.add("signatureOutlookContinue", 0, cont.rect);
            if cont.clicked() && !driven {
                start = true;
            }
            let canc = ui.add_enabled_ui(!driven, |ui| crate::widgets::plain_button(ui, tl!("Cancel"))).inner;
            app.hit.add("signatureOutlookCancel", 0, canc.rect);
            if canc.clicked() && !driven {
                cancel = true;
            }
        });
    });

    if cancel && !driven {
        app.outlook_signatures.phase = Phase::Idle;
    } else if start && !driven {
        app.start_outlook_signatures_fetch(selected);
    } else if let Phase::Preflight { account } = &mut app.outlook_signatures.phase {
        *account = selected;
    }
}

fn draw_fetching(app: &mut MailApp, ui: &mut Ui, t: &Tokens, account: Id) {
    let driven = app.driven;
    let email = app.session.mailbox.account(account).map(|a| a.email.clone()).unwrap_or_default();
    let mut cancel = false;
    card_frame(ui, t, |ui| {
        ui.label(egui::RichText::new(tl!("Import signatures from Outlook (experimental)")).font(semibold(15.0)).color(t.text));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(egui::RichText::new(crate::jobs::outlook_signatures_progress_label()).color(t.text));
            if !email.is_empty() {
                ui.label(egui::RichText::new(email).color(t.text_dim));
            }
        });
        ui.add_space(6.0);
        let canc = ui.add_enabled_ui(!driven, |ui| crate::widgets::plain_button(ui, tl!("Cancel"))).inner;
        app.hit.add("signatureOutlookCancel", 0, canc.rect);
        if canc.clicked() && !driven {
            cancel = true;
        }
    });
    if cancel && !driven {
        app.cancel_outlook_signatures();
    }
}

fn draw_review(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let driven = app.driven;
    let clashes: Vec<bool> = match &app.outlook_signatures.phase {
        Phase::Review(r) => r.items.iter().map(|it| name_clashes(app, &it.name)).collect(),
        _ => return,
    };
    let mut do_import = false;
    let mut do_close = false;

    card_frame(ui, t, |ui| {
        let Phase::Review(review) = &mut app.outlook_signatures.phase else { return };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tl!("Review Outlook signatures")).font(semibold(15.0)).color(t.text));
            if !review.account_email.is_empty() {
                ui.label(egui::RichText::new(&review.account_email).font(regular(12.0)).color(t.text_dim));
            }
        });
        ui.add_space(4.0);

        if review.items.is_empty() {
            ui.label(egui::RichText::new(tl!("No Outlook signatures found for this account.")).color(t.text_dim));
            ui.add_space(6.0);
            let close = ui.add_enabled_ui(!driven, |ui| crate::widgets::plain_button(ui, tl!("Close"))).inner;
            app.hit.add("signatureOutlookClose", 0, close.rect);
            if close.clicked() && !driven {
                do_close = true;
            }
            return;
        }

        ui.scope(|ui| {
            let style = ui.style_mut();
            style.spacing.scroll = egui::style::ScrollStyle {
                dormant_handle_opacity: 1.0,
                active_handle_opacity: 1.0,
                interact_handle_opacity: 1.0,
                ..egui::style::ScrollStyle::solid()
            };
            style.visuals.widgets.inactive.bg_fill = scroll_ink(t);
            egui::ScrollArea::vertical()
                .id_salt("outlook_sig_review_list")
                .max_height(260.0)
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                    for (i, item) in review.items.iter_mut().enumerate() {
                        let is_new = review.new_default.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(&item.name));
                        let is_reply = review.reply_default.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(&item.name));
                        let has_clash = clashes.get(i).copied().unwrap_or(false);

                        egui::Frame::NONE.fill(t.surface).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(8.0).show(
                            ui,
                            |ui| {
                                ui.set_width((ui.available_width()).max(200.0));
                                ui.horizontal_wrapped(|ui| {
                                    let mut include = item.include;
                                    let cb = ui.add_enabled(
                                        !driven,
                                        egui::Checkbox::new(&mut include, egui::RichText::new(&item.name).font(semibold(13.0)).color(t.text)),
                                    );
                                    app.hit.add("signatureOutlookInclude", i as u64, cb.rect);
                                    if !driven {
                                        item.include = include;
                                    }
                                    let fmt_label =
                                        if item.html.as_deref().is_some_and(|h| !h.trim().is_empty()) { tl!("HTML") } else { tl!("Plain text") };
                                    ui.label(egui::RichText::new(fmt_label).font(regular(11.5)).color(t.text_dim));
                                    if is_new {
                                        default_badge(ui, t, tl!("New mail default"));
                                    }
                                    if is_reply {
                                        default_badge(ui, t, tl!("Reply/forward default"));
                                    }
                                });
                                if has_clash {
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(tl!("A signature with this name already exists:"))
                                                .font(regular(12.0))
                                                .color(t.text_dim),
                                        );
                                        let combo = ui
                                            .add_enabled_ui(!driven, |ui| {
                                                egui::ComboBox::from_id_salt(("outlook_sig_conflict", i))
                                                    .selected_text(conflict_label(item.conflict))
                                                    .width(180.0)
                                                    .show_ui(ui, |ui| {
                                                        for policy in [ConflictPolicy::KeepBoth, ConflictPolicy::Replace, ConflictPolicy::Skip] {
                                                            if ui.selectable_label(item.conflict == policy, conflict_label(policy)).clicked()
                                                                && !driven
                                                            {
                                                                item.conflict = policy;
                                                            }
                                                        }
                                                    })
                                            })
                                            .inner;
                                        app.hit.add("signatureOutlookConflict", i as u64, combo.response.rect);
                                    });
                                }
                            },
                        );
                        ui.add_space(4.0);
                    }
                });
        });

        if review.new_default.is_some() || review.reply_default.is_some() {
            ui.add_space(6.0);
            if review.new_default.is_some() {
                let mut apply_new = review.apply_new_default;
                let cb = ui.add_enabled(!driven, egui::Checkbox::new(&mut apply_new, tl!("Use Outlook's new-mail default for this account")));
                app.hit.add("signatureOutlookApplyNew", 0, cb.rect);
                if !driven {
                    review.apply_new_default = apply_new;
                }
            }
            if review.reply_default.is_some() {
                let mut apply_reply = review.apply_reply_default;
                let cb = ui.add_enabled(!driven, egui::Checkbox::new(&mut apply_reply, tl!("Use Outlook's reply/forward default for this account")));
                app.hit.add("signatureOutlookApplyReply", 0, cb.rect);
                if !driven {
                    review.apply_reply_default = apply_reply;
                }
            }
        }

        if let Some(err) = &review.import_error {
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(err.as_str()).color(t.red)).wrap());
        }

        ui.add_space(8.0);
        let any_selected = review.items.iter().any(|it| it.include);
        ui.horizontal(|ui| {
            let imp = crate::widgets::primary_button(ui, tl!("Import"), any_selected && !driven);
            app.hit.add("signatureOutlookImportCommit", 0, imp.rect);
            if imp.clicked() && any_selected && !driven {
                do_import = true;
            }
            let canc = ui.add_enabled_ui(!driven, |ui| crate::widgets::plain_button(ui, tl!("Cancel"))).inner;
            app.hit.add("signatureOutlookCancel", 0, canc.rect);
            if canc.clicked() && !driven {
                do_close = true;
            }
        });
    });

    if do_close && !driven {
        app.outlook_signatures.phase = Phase::Idle;
    } else if do_import && !driven {
        app.commit_outlook_signatures_import();
    }
}

fn draw_error(app: &mut MailApp, ui: &mut Ui, t: &Tokens) {
    let driven = app.driven;
    let (account, message, can_retry) = match &app.outlook_signatures.phase {
        Phase::Error { account, message, can_retry } => (*account, message.clone(), *can_retry),
        _ => return,
    };
    let retry_account = account.filter(|id| can_retry && eligible_accounts(app).iter().any(|(e, _)| e == id));
    let mut retry = false;
    let mut close = false;

    card_frame(ui, t, |ui| {
        ui.label(egui::RichText::new(tl!("Import signatures from Outlook (experimental)")).font(semibold(15.0)).color(t.text));
        ui.add_space(4.0);
        ui.add(egui::Label::new(egui::RichText::new(message).color(t.red)).wrap());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if retry_account.is_some() {
                let r = crate::widgets::primary_button(ui, tl!("Retry"), !driven);
                app.hit.add("signatureOutlookRetry", 0, r.rect);
                if r.clicked() && !driven {
                    retry = true;
                }
            }
            let c = ui.add_enabled_ui(!driven, |ui| crate::widgets::plain_button(ui, tl!("Close"))).inner;
            app.hit.add("signatureOutlookClose", 0, c.rect);
            if c.clicked() && !driven {
                close = true;
            }
        });
    });

    if close && !driven {
        app.outlook_signatures.phase = Phase::Idle;
    } else if retry
        && !driven
        && let Some(acct) = retry_account
    {
        app.start_outlook_signatures_fetch(acct);
    }
}
