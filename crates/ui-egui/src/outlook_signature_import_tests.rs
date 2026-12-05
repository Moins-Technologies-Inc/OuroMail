// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! UI, lifecycle, error translation, and headless screenshot tests for
//! `File › Signatures › Import from Outlook (experimental)…`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::Path;

use mailcraft_engine::agent::Class;
use mailcraft_engine::cmd::outlook_signature::{ConflictPolicy, ImportBatchError, OutlookImportCode};
use mailcraft_engine::{CmdError, Session};
use mailcraft_host::job_sign_in::ForeignSignIn;
use mailcraft_host::outlook_signatures::{
    FetchedOutlookSignature, FetchedOutlookSignatures, OutlookSignatureFailure, OutlookSignaturesJob, OutlookSignaturesOutcome,
    OutlookSignaturesResult,
};
use mailcraft_model::sync::Tokens;
use mailcraft_model::{Id, Mailbox};
use serde_json::json;

use crate::control::{ControlRequest, Outcome};
use crate::data_removal::{DataWipe, WipeReport};
use crate::outlook_signature_errors::{translate_cmd_error, translate_import_error, translate_outcome};
use crate::{MailApp, Services};

const NOW: i64 = 1_791_993_600;
const SIZE: (f32, f32) = (1280.0, 900.0);
const OWNER: &str = "ada@example.org";

type LaunchLog = Arc<Mutex<Vec<(OutlookSignaturesJob, Sender<OutlookSignaturesResult>)>>>;

fn eligible_app() -> (MailApp, Id, LaunchLog) {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    let acct = app.execute("account.add", json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    app.tokens.insert(
        acct,
        Tokens {
            access: "own-access".into(),
            refresh: "rt-1".into(),
            expires_at: mailcraft_time::now() + 3_600,
            email: OWNER.into(),
            ..Default::default()
        },
    );
    let launched: LaunchLog = Arc::default();
    let log = launched.clone();
    app.services.outlook_signatures = Some(Box::new(move |job: OutlookSignaturesJob| -> Receiver<OutlookSignaturesResult> {
        let (tx, rx) = channel();
        log.lock().unwrap().push((job, tx));
        rx
    }));
    let _ = app.execute("ui.backstage", json!({"value": true, "page": "signatures"}));
    (app, acct, launched)
}

fn harness(app: MailApp) -> Harness<'static, MailApp> {
    let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(SIZE.0, SIZE.1)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn hit_rect(h: &Harness<'static, MailApp>, key: &str, id: u64) -> egui::Rect {
    h.state().hit.rect(key, id).unwrap_or_else(|| panic!("expected hit rect `{key}` ({id}) to be drawn"))
}

fn click(h: &mut Harness<'static, MailApp>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

fn two_synthetic_signatures() -> FetchedOutlookSignatures {
    FetchedOutlookSignatures {
        signatures: vec![
            FetchedOutlookSignature {
                name: "Work".into(),
                html: Some("<p><strong>Ada Lovelace</strong><br>Analytical Engines Ltd.</p>".into()),
                text: Some("Ada Lovelace\nAnalytical Engines Ltd.".into()),
            },
            FetchedOutlookSignature { name: "Short Reply".into(), html: None, text: Some("Best,\nAda".into()) },
        ],
        new_default: Some("Work".into()),
        reply_default: Some("Short Reply".into()),
    }
}

#[test]
fn button_visibility_respects_account_eligibility_and_host_capability() {
    // 1. Ineligible accounts only (IMAP, Gmail, consumer Outlook.com, shared mailbox): button absent.
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    let _ = app.execute(
        "account.add",
        json!({"email": "imap@example.org", "incoming": {"host": "imap.example.org", "port": 993}, "outgoing": {"host": "smtp.example.org", "port": 465}}),
    );
    let _ = app.execute("account.add", json!({"email": "ada@gmail.com", "kind": "google"}));
    let _ = app.execute("account.add", json!({"email": "ada@outlook.com", "kind": "microsoft"}));
    app.services.outlook_signatures = Some(Box::new(|_| channel().1));
    let _ = app.execute("ui.backstage", json!({"value": true, "page": "signatures"}));
    let h = harness(app);
    assert!(h.state().hit.rect("signatureOutlookImport", 0).is_none(), "ineligible accounts must hide Outlook import button");

    // 2. Eligible account present, but host service absent (WASM / unsupported host): button absent.
    let (mut app_no_host, _, _) = eligible_app();
    app_no_host.services.outlook_signatures = None;
    let h_no_host = harness(app_no_host);
    assert!(h_no_host.state().hit.rect("signatureOutlookImport", 0).is_none(), "missing host service must hide Outlook import button");

    // 3. Eligible M365 work/school account + host service present: button visible.
    let (app_ok, _, _) = eligible_app();
    let h_ok = harness(app_ok);
    let _ = hit_rect(&h_ok, "signatureOutlookImport", 0);
    assert!(h_ok.query_by_label_contains("Import from Outlook (experimental)").is_some());
}

#[test]
fn preflight_disclosure_opens_before_any_request_and_cancel_sends_zero_requests() {
    let (app, _, launched) = eligible_app();
    let mut h = harness(app);

    // Click entry button -> opens pre-flight disclosure with 0 requests sent.
    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "preflight");
    assert_eq!(launched.lock().unwrap().len(), 0, "pre-flight disclosure must never start a network request");
    assert!(h.query_by_label_contains("outlook.office.com").is_some());
    assert!(h.query_by_label_contains("read-only").is_some());

    // Cancel dismisses cleanly with 0 requests sent.
    let cancel_btn = hit_rect(&h, "signatureOutlookCancel", 0);
    click(&mut h, cancel_btn.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");
    assert_eq!(launched.lock().unwrap().len(), 0);

    // Re-open pre-flight and press Continue -> launches exactly 1 fetch job.
    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    let cont_btn = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont_btn.center());
    assert_eq!(launched.lock().unwrap().len(), 1);
    assert_eq!(h.state().outlook_signatures_phase_name(), "fetching");
    assert!(h.state().outlook_signatures_busy());
}

#[test]
fn fetching_state_shows_translated_progress_and_cancel_stops_job() {
    let (app, _, launched) = eligible_app();
    let mut h = harness(app);

    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    let cont_btn = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont_btn.center());

    assert!(h.query_by_label_contains("Reading signatures from Outlook").is_some());
    let cancel_flag = launched.lock().unwrap()[0].0.cancel.clone();
    assert!(!cancel_flag.load(Ordering::Acquire));

    let cancel_btn = hit_rect(&h, "signatureOutlookCancel", 0);
    click(&mut h, cancel_btn.center());
    assert!(cancel_flag.load(Ordering::Acquire), "Cancel must set job cancel flag");
    assert!(!h.state().outlook_signatures_busy());
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");
}

#[test]
fn empty_fetched_list_shows_translated_empty_message_and_close() {
    let (app, acct, launched) = eligible_app();
    let mut h = harness(app);

    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    let cont_btn = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont_btn.center());

    let (_, tx) = launched.lock().unwrap().pop().unwrap();
    tx.send(OutlookSignaturesResult { account: acct, tokens: None, outcome: OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures::default()) })
        .unwrap();
    h.run_steps(4);

    assert_eq!(h.state().outlook_signatures_phase_name(), "review");
    assert!(h.query_by_label_contains("No Outlook signatures found for this account.").is_some());

    let close_btn = hit_rect(&h, "signatureOutlookClose", 0);
    click(&mut h, close_btn.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");
}

#[test]
fn review_panel_defaults_keep_both_and_unticked_opt_in_and_imports_atomically() {
    let (mut app, acct, launched) = eligible_app();
    app.execute("signature.set", json!({"name": "Work", "text": "Existing local work signature"})).unwrap();
    let mut h = harness(app);

    // Open preflight -> Continue -> deliver 2 signatures (one clashing "Work", one "Short Reply").
    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    let cont = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont.center());
    let (_, tx) = launched.lock().unwrap().pop().unwrap();
    tx.send(OutlookSignaturesResult { account: acct, tokens: None, outcome: OutlookSignaturesOutcome::Fetched(two_synthetic_signatures()) }).unwrap();
    h.run_steps(4);

    assert_eq!(h.state().outlook_signatures_phase_name(), "review");
    let items = h.state().outlook_signatures_review_items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0], ("Work".into(), true, ConflictPolicy::KeepBoth), "OQ-1: KeepBoth must be default");
    assert_eq!(items[1], ("Short Reply".into(), true, ConflictPolicy::KeepBoth));
    assert_eq!(
        h.state().outlook_signatures_review_defaults(),
        Some((false, false)),
        "OQ-2: both opt-in default checkboxes must be unticked by default"
    );
    let _ = hit_rect(&h, "signatureOutlookConflict", 0);
    assert!(h.state().hit.rect("signatureOutlookConflict", 1).is_none(), "non-clashing item must not show clash selector");
    assert!(h.query_by_label_contains("A signature with this name already exists:").is_some());
    assert!(h.query_by_label_contains("Use Outlook's new-mail default for this account").is_some());
    assert!(h.query_by_label_contains("Use Outlook's reply/forward default for this account").is_some());

    // Click Import with defaults unticked -> atomic import adds "Work (Outlook)" + "Short Reply", leaves account defaults untouched.
    let imp_btn = hit_rect(&h, "signatureOutlookImportCommit", 0);
    click(&mut h, imp_btn.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");
    let sigs: Vec<String> = h.state().session.mailbox.signatures.iter().map(|s| s.name.clone()).collect();
    assert!(sigs.iter().any(|n| n == "Work"), "existing Work preserved");
    assert!(sigs.iter().any(|n| n == "Work (Outlook)"), "clashing Work renamed with (Outlook)");
    assert!(sigs.iter().any(|n| n == "Short Reply"), "plain-text signature imported");
    let acct_live = h.state().session.mailbox.account(acct).unwrap();
    assert!(acct_live.signature.is_empty(), "new-mail default must stay untouched when unticked");
    assert!(acct_live.reply_signature().is_empty(), "reply default must stay untouched when unticked");

    // Second pass: opt in to BOTH defaults and import -> account defaults updated.
    h.state_mut().open_outlook_signatures_review_for_test(acct, two_synthetic_signatures());
    h.state_mut().set_outlook_signature_defaults(true, true);
    h.run_steps(3);
    let imp_btn2 = hit_rect(&h, "signatureOutlookImportCommit", 0);
    click(&mut h, imp_btn2.center());
    let acct_after = h.state().session.mailbox.account(acct).unwrap();
    assert_eq!(acct_after.signature, "Work (Outlook 2)");
    assert_eq!(acct_after.reply_signature(), "Short Reply (Outlook)");
}

#[test]
fn dirty_open_editor_replace_refusal_shows_translated_error_and_leaves_editor_untouched() {
    let (mut app, acct, _) = eligible_app();
    app.execute("signature.set", json!({"name": "Work", "text": "Original Work"})).unwrap();
    app.execute("signature.open", json!({"name": "Work"})).unwrap();
    app.execute("compose.type", json!({"text": " UNSAVED_WIP"})).unwrap();
    assert!(app.session.signature_edit.as_ref().unwrap().dirty);

    let before_sigs = app.session.mailbox.signatures.clone();
    let before_editor = app.session.signature_edit.clone();

    app.open_outlook_signatures_review_for_test(acct, two_synthetic_signatures());
    app.set_outlook_signature_conflict(0, ConflictPolicy::Replace);
    let mut h = harness(app);

    let imp_btn = hit_rect(&h, "signatureOutlookImportCommit", 0);
    click(&mut h, imp_btn.center());

    assert_eq!(h.state().outlook_signatures_phase_name(), "review", "stays in review so user can change Replace");
    let err = h.state().outlook_signatures_error_text().expect("translated dirty-editor error shown");
    assert!(err.contains("Work"), "error must name the dirty signature cleanly: {err}");
    assert!(!err.contains("[code="), "error must never expose raw command error format: {err}");
    assert!(!err.contains("dirty_editor_conflict"), "error must never expose raw machine code: {err}");
    assert_eq!(h.state().session.mailbox.signatures, before_sigs, "mailbox signatures untouched on error");
    assert_eq!(h.state().session.signature_edit, before_editor, "dirty editor untouched on error");
}

#[test]
fn all_fetch_outcomes_and_work_offline_render_translated_messages_without_raw_leaks() {
    // 1. Work Offline refuses with 0 requests and translated offline message.
    let (mut app, acct, launched) = eligible_app();
    app.execute("sync.offline", json!({"value": true})).unwrap();
    let mut h = harness(app);
    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    let cont = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont.center());
    assert_eq!(launched.lock().unwrap().len(), 0, "Work Offline must send 0 requests");
    let offline_err = h.state().outlook_signatures_error_text().expect("offline error rendered");
    assert!(offline_err.contains("offline"), "expected translated offline refusal: {offline_err}");

    // 2. Every OutlookSignaturesOutcome & OutlookSignatureFailure variant translates cleanly with zero token/UPN leaks.
    let stranger = "mallory@example.net";
    let outcomes = [
        (OutlookSignaturesOutcome::ConsentNeeded, false),
        (OutlookSignaturesOutcome::SignInRefused, false),
        (OutlookSignaturesOutcome::ForeignSignIn(ForeignSignIn { signed_in_as: stranger.into() }), false),
        (OutlookSignaturesOutcome::Denied, false),
        (OutlookSignaturesOutcome::Ineligible, false),
        (OutlookSignaturesOutcome::Cancelled, false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::Network), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::Timeout), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::RateLimited { retry_after_secs: Some(30) }), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::RateLimited { retry_after_secs: None }), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::EndpointUnavailable), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::UnexpectedShape), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::TooLarge), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::ItemNotFound), false),
        (OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::EndpointUnavailable), true),
    ];
    for (outcome, stopped_early) in outcomes {
        let msg = translate_outcome(&outcome, stopped_early);
        assert!(!msg.trim().is_empty(), "empty translation for {outcome:?} stopped_early={stopped_early}");
        assert!(!msg.contains(stranger), "ForeignSignIn error leaked stranger UPN: {msg}");
        assert!(!msg.contains("AADSTS"), "error leaked raw AADSTS code: {msg}");
        assert!(!msg.contains("Bearer"), "error leaked Bearer: {msg}");
    }

    // 3. Deliver ForeignSignIn through live harness poll -> renders error panel without UPN leak.
    let (app2, acct2, launched2) = eligible_app();
    let mut h2 = harness(app2);
    let btn2 = hit_rect(&h2, "signatureOutlookImport", 0);
    click(&mut h2, btn2.center());
    let cont2 = hit_rect(&h2, "signatureOutlookContinue", 0);
    click(&mut h2, cont2.center());
    let (_, tx2) = launched2.lock().unwrap().pop().unwrap();
    tx2.send(OutlookSignaturesResult {
        account: acct2,
        tokens: None,
        outcome: OutlookSignaturesOutcome::ForeignSignIn(ForeignSignIn { signed_in_as: stranger.into() }),
    })
    .unwrap();
    h2.run_steps(4);
    assert_eq!(h2.state().outlook_signatures_phase_name(), "error");
    let rendered = h2.state().outlook_signatures_error_text().unwrap();
    assert!(!rendered.is_empty() && !rendered.contains(stranger));
    let _ = acct;
}

#[test]
fn all_31_outlook_import_codes_map_to_translated_messages() {
    assert_eq!(OutlookImportCode::ALL.len(), 31, "expected all 31 OutlookImportCode variants");
    for &code in OutlookImportCode::ALL {
        let err = ImportBatchError::new(code).with_name("Work");
        let msg = translate_import_error(&err);
        assert!(!msg.trim().is_empty(), "missing translation for {code:?}");
        assert!(!msg.contains("[code="), "raw code prefix leaked for {code:?}: {msg}");
        assert!(!msg.contains(code.code()), "raw machine code leaked for {code:?}: {msg}");
    }
    let dirty = translate_import_error(&ImportBatchError::for_item(OutlookImportCode::DirtyEditorConflict, 0).with_name("My Sig"));
    assert!(dirty.contains("My Sig"), "DirtyEditorConflict must name the dirty signature: {dirty}");
}

#[test]
fn mailbox_switch_leaving_page_and_account_removal_clear_state_and_forget_job() {
    // 1. Leaving File › Signatures cancels in-flight job and clears UI state.
    let (app, acct, launched) = eligible_app();
    let mut h = harness(app);
    let btn = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, btn.center());
    let cont = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont.center());
    let cancel1 = launched.lock().unwrap()[0].0.cancel.clone();
    assert!(h.state().outlook_signatures_busy());

    let _ = h.state_mut().execute("ui.backstage", json!({"value": false}));
    h.run_steps(3);
    assert!(cancel1.load(Ordering::Acquire), "leaving File › Signatures must cancel in-flight job");
    assert!(!h.state().outlook_signatures_busy());
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");

    // 2. Mailbox switch clears review state and forgets in-flight job.
    let (mut app2, acct2, launched2) = eligible_app();
    assert!(app2.start_outlook_signatures_fetch(acct2));
    let cancel2 = launched2.lock().unwrap()[0].0.cancel.clone();
    app2.session.replace_mailbox(Mailbox::with_local_account("", ""), None);
    app2.drop_secrets_if_replaced();
    assert!(cancel2.load(Ordering::Acquire), "mailbox switch must cancel job");
    assert!(!app2.outlook_signatures_busy());
    assert_eq!(app2.outlook_signatures_phase_name(), "idle");

    // 3. Account removal clears review/fetching state and forgets job.
    let (mut app3, acct3, launched3) = eligible_app();
    assert!(app3.start_outlook_signatures_fetch(acct3));
    let cancel3 = launched3.lock().unwrap()[0].0.cancel.clone();
    app3.execute("account.remove", json!({"id": acct3})).unwrap();
    assert!(cancel3.load(Ordering::Acquire), "account removal must cancel job");
    assert!(!app3.outlook_signatures_busy());
    assert_eq!(app3.outlook_signatures_phase_name(), "idle");

    let _ = (acct, AtomicBool::new(false), AtomicUsize::new(0));
}

#[test]
fn render_outlook_signature_import_screenshots_when_requested() {
    let Ok(dir) = std::env::var("OURO_RENDER_SIGIMPORT_SHOTS") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&out_dir).unwrap();

    for (theme_name, dark) in [("light", false), ("dark", true)] {
        // Pre-flight screenshot
        let (mut app_pre, acct, _) = eligible_app();
        app_pre.execute("signature.set", json!({"name": "Work", "text": "Ada Lovelace\nAnalytical Engines Ltd."})).unwrap();
        let _ = app_pre.execute("ui.theme", json!({"value": if dark { "dark" } else { "light" }}));
        app_pre.open_outlook_signatures_preflight_for_test(acct);
        let mut h_pre = Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size(egui::vec2(1280.0, 900.0))
            .with_pixels_per_point(1.0)
            .build_ui_state(
                |ui, app: &mut MailApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                app_pre,
            );
        h_pre.run_steps(6);
        let img = h_pre.render().expect("render preflight screenshot");
        img.save(out_dir.join(format!("preflight-{theme_name}.png"))).expect("save preflight png");

        // Review screenshot (2 synthetic signatures, clash Keep both dropdown, default badges, unticked opt-in checkboxes)
        let (mut app_rev, acct2, _) = eligible_app();
        app_rev.execute("signature.set", json!({"name": "Work", "text": "Ada Lovelace\nAnalytical Engines Ltd."})).unwrap();
        let _ = app_rev.execute("ui.theme", json!({"value": if dark { "dark" } else { "light" }}));
        app_rev.open_outlook_signatures_review_for_test(acct2, two_synthetic_signatures());
        let mut h_rev = Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size(egui::vec2(1280.0, 900.0))
            .with_pixels_per_point(1.0)
            .build_ui_state(
                |ui, app: &mut MailApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                app_rev,
            );
        h_rev.run_steps(6);
        let img2 = h_rev.render().expect("render review screenshot");
        img2.save(out_dir.join(format!("review-{theme_name}.png"))).expect("save review png");
    }
}
/// Drive frames with synthetic control-channel events as the desktop loop does (`raw_input_hook`).
fn driven_frames(h: &mut Harness<'static, MailApp>) {
    for _ in 0..60 {
        let last = h.state().synthetic.is_empty();
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().raw_input_hook(&mut raw);
        *h.input_mut() = raw;
        h.step();
        if last {
            break;
        }
    }
    h.run_steps(3);
}

/// Send a control-channel request from an agent allowed `--allow input`.
fn agent_req(h: &mut Harness<'static, MailApp>, method: &str, params: serde_json::Value) -> serde_json::Value {
    let (req, _rx) = ControlRequest::new(method, params);
    let ctx = h.ctx.clone();
    match crate::control::handle(h.state_mut(), &ctx, &req.from_agent(vec![Class::Input])) {
        Outcome::Done(v) => v,
        Outcome::Pending | Outcome::Screenshot { .. } => json!({"pending": true}),
    }
}

/// Agent with `--allow input` clicks a published hit region and runs driven frames.
fn agent_click(h: &mut Harness<'static, MailApp>, kind: &str, id: u64) -> serde_json::Value {
    let resp = agent_req(h, "ui.click", json!({"kind": kind, "id": id}));
    driven_frames(h);
    resp
}

struct FakeWipe;
impl DataWipe for FakeWipe {
    fn erase(&self, _mailbox: Option<&Path>) -> WipeReport {
        WipeReport::default()
    }
}

#[test]
fn sec01_driven_agent_input_cannot_trigger_preflight_fetch_options_or_import() {
    let (app, acct, launched) = eligible_app();
    let mut h = harness(app);

    // 1. Direct engine.execute of signature.importOutlook is refused (NEVER).
    let direct = agent_req(
        &mut h,
        "engine.execute",
        json!({"command": "signature.importOutlook", "params": {"account": acct, "items": [{"name": "Work", "text": "x"}]}}),
    );
    assert_eq!(direct["ok"], false, "direct signature.importOutlook must be refused: {direct}");

    // 2. Agent opens File > Signatures (SAFE) and attempts synthetic ui.click on entry button.
    let open = agent_req(&mut h, "ui.backstage", json!({"value": true, "page": "signatures"}));
    assert_eq!(open["ok"], true, "ui.backstage is SAFE: {open}");
    h.run_steps(3);
    let _ = hit_rect(&h, "signatureOutlookImport", 0);

    // Entry button must render disabled on a driven frame and ignore agent synthetic clicks.
    h.state_mut().driven = true;
    h.step();
    assert!(
        h.get_by_label("Import from Outlook (experimental)…").accesskit_node().is_disabled(),
        "SEC-01: entry button must be disabled during driven frame"
    );
    h.state_mut().driven = false;
    h.step();
    assert!(!h.get_by_label("Import from Outlook (experimental)…").accesskit_node().is_disabled());

    let _ = agent_click(&mut h, "signatureOutlookImport", 0);
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle", "SEC-01: driven click must not open preflight");
    assert_eq!(launched.lock().unwrap().len(), 0, "SEC-01: driven click must launch 0 fetches");
    h.state_mut().driven = true;
    assert!(!h.state_mut().open_outlook_signatures_preflight(acct), "SEC-01: driven open preflight backstop must refuse");
    h.state_mut().driven = false;
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");

    // 3. Owner opens preflight -> Continue/Cancel must resist driven frames & agent clicks.
    let entry_rect = hit_rect(&h, "signatureOutlookImport", 0);
    click(&mut h, entry_rect.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "preflight");

    h.state_mut().driven = true;
    h.step();
    assert!(h.get_by_label("Continue").accesskit_node().is_disabled(), "SEC-01: Continue must be disabled on driven frame");
    h.state_mut().driven = false;
    h.step();

    let _ = agent_click(&mut h, "signatureOutlookContinue", 0);
    assert_eq!(h.state().outlook_signatures_phase_name(), "preflight", "SEC-01: driven Continue must not launch fetch");
    assert_eq!(launched.lock().unwrap().len(), 0);
    let _ = agent_click(&mut h, "signatureOutlookCancel", 0);
    assert_eq!(h.state().outlook_signatures_phase_name(), "preflight", "SEC-01: driven Cancel must not dismiss preflight");

    // Direct backstop on start_outlook_signatures_fetch during driven frame.
    h.state_mut().driven = true;
    assert!(!h.state_mut().start_outlook_signatures_fetch(acct), "SEC-01: driven start backstop must refuse");
    h.state_mut().driven = false;
    assert_eq!(launched.lock().unwrap().len(), 0);

    // 4. Owner starts fetch -> driven Cancel cannot cancel in-flight fetch (UI or direct backstop).
    let cont_rect = hit_rect(&h, "signatureOutlookContinue", 0);
    click(&mut h, cont_rect.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "fetching");
    assert_eq!(launched.lock().unwrap().len(), 1);
    let cancel_flag = launched.lock().unwrap()[0].0.cancel.clone();

    let _ = agent_click(&mut h, "signatureOutlookCancel", 0);
    assert_eq!(h.state().outlook_signatures_phase_name(), "fetching", "SEC-01: driven Cancel must not stop fetching");
    assert!(!cancel_flag.load(Ordering::Acquire));
    h.state_mut().driven = true;
    h.state_mut().cancel_outlook_signatures();
    h.state_mut().driven = false;
    assert!(h.state().outlook_signatures_busy(), "SEC-01: driven cancel_outlook_signatures backstop must refuse");

    // 5. Deliver signatures -> Review phase: driven clicks cannot toggle checkboxes, opt-ins, Cancel, or Import.
    let (_, tx) = launched.lock().unwrap().pop().unwrap();
    tx.send(OutlookSignaturesResult { account: acct, tokens: None, outcome: OutlookSignaturesOutcome::Fetched(two_synthetic_signatures()) }).unwrap();
    h.run_steps(4);
    assert_eq!(h.state().outlook_signatures_phase_name(), "review");

    h.state_mut().driven = true;
    h.step();
    assert!(h.get_by_label("Import").accesskit_node().is_disabled(), "SEC-01: Import must be disabled on driven frame");
    h.state_mut().driven = false;
    h.step();

    let _ = agent_click(&mut h, "signatureOutlookInclude", 0);
    let _ = agent_click(&mut h, "signatureOutlookApplyNew", 0);
    let _ = agent_click(&mut h, "signatureOutlookApplyReply", 0);
    let _ = agent_click(&mut h, "signatureOutlookImportCommit", 0);
    let _ = agent_click(&mut h, "signatureOutlookCancel", 0);
    assert_eq!(h.state().outlook_signatures_phase_name(), "review", "SEC-01: driven review clicks must not close or import");
    assert!(h.state().outlook_signatures_review_items()[0].1, "SEC-01: driven click must not untick include");
    assert_eq!(h.state().outlook_signatures_review_defaults(), Some((false, false)), "SEC-01: driven click must not tick opt-in defaults");
    assert!(h.state().session.mailbox.signatures.is_empty(), "SEC-01: driven click must import 0 signatures");

    // Direct backstop on commit_outlook_signatures_import during driven frame.
    h.state_mut().driven = true;
    assert!(!h.state_mut().commit_outlook_signatures_import(), "SEC-01: driven commit backstop must refuse");
    h.state_mut().driven = false;
    assert!(h.state().session.mailbox.signatures.is_empty());

    // 6. Real owner clicks (driven == false) still toggle opt-in and commit cleanly.
    let apply_new = hit_rect(&h, "signatureOutlookApplyNew", 0);
    click(&mut h, apply_new.center());
    assert_eq!(h.state().outlook_signatures_review_defaults(), Some((true, false)));
    let imp_rect = hit_rect(&h, "signatureOutlookImportCommit", 0);
    click(&mut h, imp_rect.center());
    assert_eq!(h.state().outlook_signatures_phase_name(), "idle");
    assert_eq!(h.state().session.mailbox.signatures.len(), 2);
    assert_eq!(h.state().session.mailbox.account(acct).unwrap().signature, "Work");
}

#[test]
fn nb_sec_p5_1_and_nb_corr_3_edit_undo_and_redo_to_personal_clears_review() {
    // Undo: work -> edit personal -> edit organisation -> open Review -> edit.undo flips back to personal -> Review cleared.
    let (mut app, acct, _) = eligible_app();
    app.execute("account.edit", json!({"id": acct, "directory": "personal"})).unwrap();
    app.execute("account.edit", json!({"id": acct, "directory": "organisation"})).unwrap();
    app.open_outlook_signatures_review_for_test(acct, two_synthetic_signatures());
    assert_eq!(app.outlook_signatures_phase_name(), "review");
    app.execute("edit.undo", json!({})).unwrap();
    assert_eq!(app.outlook_signatures_phase_name(), "idle", "NB-SEC-P5-1/NB-CORR-3: edit.undo to personal must clear Review");

    // Redo: work -> edit personal -> edit.undo (back to work) -> open Review -> edit.redo flips back to personal -> Review cleared.
    let (mut app2, acct2, _) = eligible_app();
    app2.execute("account.edit", json!({"id": acct2, "directory": "personal"})).unwrap();
    app2.execute("edit.undo", json!({})).unwrap();
    app2.open_outlook_signatures_review_for_test(acct2, two_synthetic_signatures());
    assert_eq!(app2.outlook_signatures_phase_name(), "review");
    app2.execute("edit.redo", json!({})).unwrap();
    assert_eq!(app2.outlook_signatures_phase_name(), "idle", "NB-SEC-P5-1/NB-CORR-3: edit.redo to personal must clear Review");
}

#[test]
fn nb_corr_1_whitespace_only_html_displays_plain_text_badge_and_imports_plain_text() {
    let (mut app, acct, _) = eligible_app();
    app.open_outlook_signatures_review_for_test(
        acct,
        FetchedOutlookSignatures {
            signatures: vec![FetchedOutlookSignature {
                name: "WS Fallback".into(),
                html: Some("   \n\t  ".into()),
                text: Some("Actual plain text".into()),
            }],
            new_default: None,
            reply_default: None,
        },
    );
    let label_count = |h: &Harness<'static, MailApp>, text: &str| {
        h.query_all_by_label(text).filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Label).count()
    };
    let mut h = harness(app);
    assert_eq!(label_count(&h, "Plain text"), 1, "NB-CORR-1: whitespace-only html must display Plain text badge");
    assert_eq!(label_count(&h, "HTML"), 0, "NB-CORR-1: whitespace-only html must not display HTML badge");

    let imp = hit_rect(&h, "signatureOutlookImportCommit", 0);
    click(&mut h, imp.center());
    let stored = h.state().session.mailbox.signatures.iter().find(|s| s.name == "WS Fallback").expect("imported");
    assert!(stored.html().is_none(), "Part 3 stores whitespace-only html as plain text");
    assert_eq!(stored.plain(), "Actual plain text");

    // Control: non-whitespace HTML still displays HTML badge.
    h.state_mut().open_outlook_signatures_review_for_test(
        acct,
        FetchedOutlookSignatures {
            signatures: vec![FetchedOutlookSignature { name: "Rich".into(), html: Some("<p>Hi</p>".into()), text: None }],
            new_default: None,
            reply_default: None,
        },
    );
    h.run_steps(3);
    assert_eq!(label_count(&h, "HTML"), 1, "control: non-whitespace html must display HTML badge");
    assert_eq!(label_count(&h, "Plain text"), 0, "control: non-whitespace html must not display Plain text badge");
}

#[test]
fn nb_sec_p5_2_post_wipe_guards_and_unparseable_cmd_error_fallback() {
    // MS05: data_removed guard in poll_outlook_signatures drops pending result and never persists rotated token.
    let (mut app1, acct1, launched1) = eligible_app();
    assert!(app1.start_outlook_signatures_fetch(acct1));
    let (job1, tx1) = launched1.lock().unwrap().pop().unwrap();
    tx1.send(OutlookSignaturesResult {
        account: acct1,
        tokens: Some(Tokens { access: "acc".into(), refresh: "rt-post-wipe".into(), email: OWNER.into(), ..Default::default() }),
        outcome: OutlookSignaturesOutcome::Fetched(two_synthetic_signatures()),
    })
    .unwrap();
    app1.data_removed = true;
    app1.poll_outlook_signatures();
    assert!(job1.cancel.load(Ordering::Acquire), "MS05: poll after data_removed must cancel job");
    assert!(!app1.outlook_signatures_busy());
    assert_eq!(app1.outlook_signatures_phase_name(), "idle");
    assert_ne!(app1.tokens.get(&acct1).map(|t| t.refresh.as_str()), Some("rt-post-wipe"));

    // MS06: data_removed guard in start_outlook_signatures_fetch refuses new fetch with 0 launches.
    let (mut app2, acct2, launched2) = eligible_app();
    app2.data_removed = true;
    assert!(!app2.start_outlook_signatures_fetch(acct2), "MS06: start after data_removed must fail");
    assert!(launched2.lock().unwrap().is_empty());
    assert_eq!(app2.outlook_signatures_phase_name(), "error");

    // MS07: ui.removeAllData immediately cancels/forgets in-flight fetch and clears open Review (before any poll).
    let (mut app3, acct3, launched3) = eligible_app();
    app3.services.data_wipe = Some(Box::new(FakeWipe));
    assert!(app3.start_outlook_signatures_fetch(acct3));
    let cancel3 = launched3.lock().unwrap()[0].0.cancel.clone();
    app3.run("ui.removeAllData", json!({"confirmed": true})).unwrap();
    assert!(cancel3.load(Ordering::Acquire), "MS07: removeAllData must cancel in-flight job immediately");
    assert!(!app3.outlook_signatures_busy());
    assert_eq!(app3.outlook_signatures_phase_name(), "idle");

    let (mut app4, acct4, _) = eligible_app();
    app4.services.data_wipe = Some(Box::new(FakeWipe));
    app4.open_outlook_signatures_review_for_test(acct4, two_synthetic_signatures());
    app4.run("ui.removeAllData", json!({"confirmed": true})).unwrap();
    assert_eq!(app4.outlook_signatures_phase_name(), "idle", "MS07: removeAllData must clear open Review");

    // MS12: unparseable CmdError falls back to translated generic message and never leaks raw Display.
    let canary = "RAW_INTERNAL_DISPLAY_CANARY_9912";
    for err in [Some(CmdError::Failed(canary.into())), Some(CmdError::Params(canary.into())), None] {
        let msg = translate_cmd_error(err.as_ref());
        assert_eq!(msg, "Could not import the selected Outlook signatures.");
        assert!(!msg.contains(canary), "MS12: raw Display leaked: {msg}");
    }
}
