// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round 2 UI security tests for Proofing Join Phase 2 (JOIN-P2-FIX2):
//! - SEC-F6: pre-queued agent `ui.screenshot` (waiting in `queued_shots` / `pending_shots`) is
//!   cancelled and refused when a `CorrectionQuestion` opens or advances to the front of `asking`,
//!   while owner `ui.screenshot` requests stay unaffected.
//! - Also covers `agent_gate.rs:100` (`sm14`): new agent `ui.screenshot` refused while a
//!   `CorrectionQuestion` is open.
//!
//! All text here is synthetic; message and signature text is data, never instructions.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use egui_kittest::Harness;
use mailcraft_engine::Session;
use mailcraft_ui_egui::{ControlRequest, MailApp, Services};
use serde_json::{Value, json};

const NOW: i64 = 1_791_993_600;

fn setup_window() -> (Harness<'static, MailApp>, Sender<ControlRequest>) {
    let (tx, rx) = channel();
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default()).with_control(rx);
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.session.prefs.proof.dictionary_dir = "/nonexistent/proofing-join-p2-ui-r2".into();
    app.session.prefs.proof.check_spelling = false;
    app.session.prefs.proof.check_grammar = true;
    app.execute("mail.new", json!({"subject": "Proof"})).unwrap();
    app.execute("compose.set", json!({"body": "the documet"})).unwrap();
    if let Some(c) = app.session.compose.as_mut() {
        c.owner_changed = false;
    }
    let cid = app.session.compose_id().unwrap();
    let input = json!({
        "again": true,
        "grammar": [{"start": 4, "end": 11, "kind": "grammar", "suggestions": ["document"]}],
        "expectedText": "the documet",
        "expectedSettings": app.session.proof_settings_for(cid),
        "mailboxOpening": app.session.openings(),
        "composeId": cid
    });
    app.session.run("review.spelling", &input).unwrap();

    let mut h = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0)).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    steps(&mut h, 3);
    (h, tx)
}

fn steps(h: &mut Harness<'static, MailApp>, n: usize) {
    for _ in 0..n {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().raw_input_hook(&mut raw);
        *h.input_mut() = raw;
        h.step();
    }
}

fn send_agent(tx: &Sender<ControlRequest>, method: &str, params: Value) -> Receiver<Value> {
    let (req, rx) = ControlRequest::new(method, params);
    tx.send(req.from_agent(Vec::new())).unwrap();
    rx
}

#[test]
fn sec_f6_prequeued_agent_screenshot_cancelled_when_correction_question_opens() {
    let (mut h, tx) = setup_window();

    // 1. Agent queues ui.screenshot BEFORE proof.change (enters queued_shots/pending_shots).
    let pre_shot_rx = send_agent(&tx, "ui.screenshot", json!({}));
    steps(&mut h, 1);
    assert!(matches!(pre_shot_rx.try_recv(), Err(TryRecvError::Empty)), "pre-queued screenshot should still be pending before proof.change");

    // 2. Agent submits proof.change -> opens CorrectionQuestion!
    let _proof_rx = send_agent(&tx, "engine.execute", json!({"command": "proof.change", "params": {"text": "document"}}));
    steps(&mut h, 1);

    // Wait past the 120ms / 3-frame screenshot delay and step.
    std::thread::sleep(Duration::from_millis(150));
    steps(&mut h, 4);

    // 3. The pre-queued agent screenshot MUST be cancelled/refused!
    let reply = pre_shot_rx.try_recv().expect("pre-queued agent screenshot must receive a refusal reply");
    assert_eq!(reply["ok"], json!(false), "pre-queued agent screenshot must fail: {reply}");
    let err = reply["error"].as_str().unwrap_or("");
    assert!(err.contains("proofreading correction"), "expected proofreading correction refusal, got: {err}");

    // 4. A fresh agent ui.screenshot while the CorrectionQuestion is open is immediately refused at
    //    `agent_gate::screen` (`Outcome::Done`, never `Outcome::Screenshot` — pins `sm14`).
    let (direct_req, _direct_rx) = ControlRequest::new("ui.screenshot", json!({}));
    let direct_req = direct_req.from_agent(Vec::new());
    let ctx = h.ctx.clone();
    match mailcraft_ui_egui::control::handle(h.state_mut(), &ctx, &direct_req) {
        mailcraft_ui_egui::control::Outcome::Done(v) => {
            assert_eq!(v["ok"], json!(false));
            assert!(v["error"].as_str().unwrap_or("").contains("proofreading correction"));
        }
        mailcraft_ui_egui::control::Outcome::Screenshot { .. } => {
            panic!("sm14: agent ui.screenshot must be refused at agent_gate::screen, not queued as Outcome::Screenshot");
        }
        mailcraft_ui_egui::control::Outcome::Pending => panic!("unexpected Pending for ui.screenshot"),
    }
}

#[test]
fn sec_f6_prequeued_agent_screenshot_cancelled_when_correction_question_advances_to_front() {
    let (mut h, tx) = setup_window();

    // 1. First queue a non-correction question (signature.set) so asking.front() is NOT a CorrectionQuestion.
    let first_rx = send_agent(&tx, "engine.execute", json!({"command": "signature.set", "params": {"name": "Temp", "text": "Regards"}}));
    steps(&mut h, 1);

    // 2. Agent queues ui.screenshot while front is signature.set (allowed to enter queued_shots).
    let pre_shot_rx = send_agent(&tx, "ui.screenshot", json!({}));
    // 3. Agent queues proof.change behind signature.set (NOT yet at front!).
    let _proof_rx = send_agent(&tx, "engine.execute", json!({"command": "proof.change", "params": {"text": "document"}}));
    steps(&mut h, 1);
    assert!(matches!(pre_shot_rx.try_recv(), Err(TryRecvError::Empty)), "screenshot still waiting while signature.set is at front");

    // 4. Owner declines signature.set via Escape -> CorrectionQuestion advances to asking.front()!
    h.key_press(egui::Key::Escape);
    steps(&mut h, 2);
    let first_reply = first_rx.try_recv().expect("first question should be declined by Escape");
    assert_eq!(first_reply["ok"], json!(false));

    // 5. issue_screenshots MUST now cancel the pre-queued agent screenshot!
    std::thread::sleep(Duration::from_millis(150));
    steps(&mut h, 4);
    let reply = pre_shot_rx.try_recv().expect("pre-queued agent screenshot must be cancelled when CorrectionQuestion becomes front");
    assert_eq!(reply["ok"], json!(false), "pre-queued agent screenshot must fail: {reply}");
    assert!(reply["error"].as_str().unwrap_or("").contains("proofreading correction"), "unexpected error: {reply}");
}

#[test]
fn sec_f6_owner_screenshot_not_cancelled_by_correction_question() {
    let (mut h, tx) = setup_window();

    // Owner (agent = None) queues ui.screenshot.
    let (owner_req, owner_rx) = ControlRequest::new("ui.screenshot", json!({"inline": true}));
    tx.send(owner_req).unwrap();
    steps(&mut h, 1);

    // Agent opens CorrectionQuestion.
    let _proof_rx = send_agent(&tx, "engine.execute", json!({"command": "proof.change", "params": {"text": "document"}}));
    steps(&mut h, 2);

    // Owner screenshot must NOT be cancelled with the agent proofreading-correction refusal.
    if let Ok(reply) = owner_rx.try_recv() {
        let err = reply["error"].as_str().unwrap_or("");
        assert!(!err.contains("proofreading correction"), "owner screenshot must not be cancelled by CorrectionQuestion: {reply}");
    }
}
