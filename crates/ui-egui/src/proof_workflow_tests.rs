// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{MailApp, Services};
use mailcraft_engine::Session;
use serde_json::json;

#[test]
fn inspection_redacts_proof_only_without_changing_persisted_preferences() {
    let mut app = MailApp::new(Session::empty(), Services::default());
    let private = "private-u1-inspection-canary-954";
    app.session.prefs.proof.dictionary_dir = format!("/synthetic/{private}");
    app.session.prefs.proof.personal = vec![private.into()];
    app.session.prefs.proof.ignored_rules = vec![private.into()];
    app.session.prefs.proof.grammar_url = format!("http://127.0.0.1:18081/{private}");
    let saved = app.prefs();
    let bytes = serde_json::to_vec(&saved).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains(private));
    let reopened: crate::UiState = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(reopened.options.proof, app.session.prefs.proof);
    let ctx = egui::Context::default();
    let actual = crate::control::inspect(&mut app, &ctx);
    assert!(actual.pointer("/ui/options/proof").is_none(), "incidental inspection exposed private proof settings");
    assert!(!actual.to_string().contains(private));
    assert_eq!(app.prefs().options.proof, reopened.options.proof);
    let explicit = app.execute("proof.status", json!({})).unwrap();
    assert!(explicit.to_string().contains(private), "explicit requested local settings remain available");
}

#[derive(Default)]
struct Calls {
    rich: std::sync::atomic::AtomicUsize,
    native: std::sync::atomic::AtomicUsize,
}
struct Rich(std::sync::Arc<Calls>);
struct Native(std::sync::Arc<Calls>);
impl crate::proof_service::ProofService for Rich {
    fn spelling(&self, request: crate::proof_service::SpellingRequest) -> std::sync::mpsc::Receiver<crate::proof_service::SpellingReply> {
        use mailcraft_model::proof::{Diagnostic, Kind, Source, Span};
        self.0.rich.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel();
        let diagnostics = request
            .text
            .find("mispelt")
            .map(|start| Diagnostic::new(Span { start, end: start + 7 }, Kind::Spelling, Source::Local))
            .into_iter()
            .collect();
        tx.send(crate::proof_service::SpellingReply { diagnostics, ..Default::default() }).unwrap();
        rx
    }
    fn grammar(&self, _: crate::proof_service::GrammarRequest) -> std::sync::mpsc::Receiver<crate::proof_service::GrammarReply> {
        panic!("grammar is off in this synthetic fixture")
    }
    fn suggest(&self, _: crate::proof_service::SuggestionRequest) -> std::sync::mpsc::Receiver<crate::proof_service::SuggestionReply> {
        self.0.rich.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::proof_service::SuggestionReply { suggestions: vec!["fixed".into()], ..Default::default() }).unwrap();
        rx
    }
}
impl crate::spelling::HostChecker for Native {
    fn locales(&self) -> Vec<String> {
        self.0.native.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        vec!["en-CA".into()]
    }
    fn check(&self, _: &str, text: &str) -> Option<Vec<std::ops::Range<usize>>> {
        self.0.native.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(text.find("mispelt").map(|start| start..start + 7).into_iter().collect())
    }
    fn suggest(&self, _: &str, _: &str) -> Vec<String> {
        self.0.native.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        vec!["native-only".into()]
    }
}
fn draft(app: &mut MailApp) {
    app.execute("mail.new", json!({})).unwrap();
    let len = app.session.doc().unwrap().0.plain().chars().count();
    app.execute("compose.select", json!({"from":0,"to":len})).unwrap();
    app.execute("compose.type", json!({"text":"mispelt prose"})).unwrap();
}
fn editor_frames(app: &mut MailApp, ctx: &egui::Context, start: f64) {
    for n in 0..5 {
        let input = egui::RawInput {
            time: Some(start + f64::from(n) * 0.4),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            crate::compose::editor::show_doc(app, ui, crate::compose::editor::Which::Message, 150.0, false);
        })
        .drop_without_applying_deltas();
    }
}
#[test]
fn real_editor_rich_wins_without_native_calls_marks_or_review() {
    use std::sync::{Arc, atomic::Ordering};
    let calls = Arc::new(Calls::default());
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(Rich(calls.clone()))), spelling: Some(Box::new(Native(calls.clone()))), ..Default::default() },
    );
    draft(&mut app);
    let ctx = egui::Context::default();
    editor_frames(&mut app, &ctx, 0.0);
    assert!(calls.rich.load(Ordering::SeqCst) > 0);
    assert_eq!(calls.native.load(Ordering::SeqCst), 0, "rich editor must not even query native locales");
    let body = crate::proof::body_of(&app).unwrap();
    let text = crate::proof::text_of(&app, body).unwrap();
    assert_eq!(app.proof.places(body, &text).len(), 1);
    let before_menu = calls.rich.load(Ordering::SeqCst);
    crate::proof::right_click(&mut app, body, &text, Some(1), egui::pos2(40.0, 40.0));
    assert!(crate::proof::menu_open(&app, body));
    assert!(calls.rich.load(Ordering::SeqCst) > before_menu, "the selected Rich service supplies the menu suggestions");
    assert_eq!(calls.native.load(Ordering::SeqCst), 0, "native menus are not queried beside Rich");
    crate::proof::close_menu(&mut app, body);
    app.ctx = Some(ctx);
    app.run("review.spelling", json!({})).unwrap();
    assert_eq!(app.dialog.as_ref().map(|d| d.name()), Some("spelling"));
    assert_eq!(calls.native.load(Ordering::SeqCst), 0);
}
#[test]
fn service_replacement_changes_new_editors_only_not_existing_route() {
    use std::sync::{Arc, atomic::Ordering};
    let calls = Arc::new(Calls::default());
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(Rich(calls.clone()))), spelling: Some(Box::new(Native(calls.clone()))), ..Default::default() },
    );
    draft(&mut app);
    let ctx = egui::Context::default();
    editor_frames(&mut app, &ctx, 0.0);
    app.services.proof_native = None;
    editor_frames(&mut app, &ctx, 3.0);
    assert_eq!(calls.native.load(Ordering::SeqCst), 0, "missing rich service must not fall back to native");
    draft(&mut app);
    editor_frames(&mut app, &ctx, 6.0);
    assert!(calls.native.load(Ordering::SeqCst) > 0, "new editor selects the now-available native route");
}

#[test]
fn named_ui_snapshot_contains_complete_effective_binding_and_preserves_unicode() {
    use std::sync::Arc;
    let calls = Arc::new(Calls::default());
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(Rich(calls))), ..Default::default() },
    );
    draft(&mut app);
    let len = app.session.doc().unwrap().0.plain().chars().count();
    app.execute("compose.select", json!({"from":0,"to":len})).unwrap();
    app.execute("compose.type", json!({"text":"\u{1f600} mispelt prose"})).unwrap();
    let body = crate::proof::body_of(&app).unwrap();
    let snapshot = crate::proof::snapshot(&app, body).unwrap();
    let mut params = snapshot.params();
    assert_eq!(params["mailboxOpening"], json!(app.session.openings()));
    assert_eq!(params["expectedSettings"], serde_json::to_value(app.session.proof_settings_for(app.session.compose_id().unwrap())).unwrap());
    params["from"] = json!(2);
    params["to"] = json!(9);
    params["text"] = json!("fixed");
    app.session.prefs.proof.personal.push("changed-with-same-text".into());
    assert!(!snapshot.is_current(&app));
    assert!(app.execute("proof.change", params.clone()).is_err());
    assert_eq!(app.session.doc().unwrap().0.plain(), "\u{1f600} mispelt prose");
    app.session.prefs.proof.personal.clear();
    assert!(snapshot.is_current(&app));
    app.execute("proof.change", params).unwrap();
    assert_eq!(app.session.doc().unwrap().0.plain(), "\u{1f600} fixed prose");
}

#[test]
fn inspection_control_route_omits_private_proof_settings() {
    let mut app = MailApp::new(Session::empty(), Services::default());
    let secret = "private-u1-control-canary-954";
    app.session.prefs.proof.dictionary_dir = secret.into();
    app.session.prefs.proof.personal = vec![secret.into()];
    app.session.prefs.proof.ignored_rules = vec![secret.into()];
    app.session.prefs.proof.grammar_url = format!("http://127.0.0.1:18081/{secret}");
    let (request, _) = crate::control::ControlRequest::new("ui.inspect", json!({}));
    let crate::control::Outcome::Done(value) = crate::control::handle(&mut app, &egui::Context::default(), &request) else {
        panic!("inspection is immediate")
    };
    assert_eq!(value["ok"], true);
    assert!(value.pointer("/result/ui/options/proof").is_none());
    assert!(!value.to_string().contains(secret));
    assert!(serde_json::to_string(&app.prefs()).unwrap().contains(secret));
}

#[test]
fn private_place_debug_remains_redacted_in_wrapped_caches() {
    use mailcraft_model::proof::{Kind, Source};
    let private = "private-u1-place-canary-954";
    let place = crate::proof::Place {
        from: 0,
        to: 1,
        kind: Kind::Grammar,
        source: Source::Server,
        language: None,
        word: private.into(),
        message: private.into(),
        rule: Some(private.into()),
        suggestions: vec![private.into()],
    };
    assert!(!format!("{:?}", Some(vec![place])).contains(private));
}

struct PaintProvider;
impl crate::proof_service::ProofService for PaintProvider {
    fn spelling(&self, request: crate::proof_service::SpellingRequest) -> std::sync::mpsc::Receiver<crate::proof_service::SpellingReply> {
        use mailcraft_model::proof::{Diagnostic, Kind, Source, Span};
        let diagnostics = request
            .text
            .find("mispelt")
            .map(|start| Diagnostic::new(Span { start, end: start + 7 }, Kind::Spelling, Source::Local).suggesting(["misspelt".into()]))
            .into_iter()
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::proof_service::SpellingReply { diagnostics, ..Default::default() }).unwrap();
        rx
    }
    fn grammar(&self, request: crate::proof_service::GrammarRequest) -> std::sync::mpsc::Receiver<crate::proof_service::GrammarReply> {
        use mailcraft_model::proof::{Diagnostic, Kind, Source, Span};
        let diagnostics = [("have", Kind::Grammar, "has"), ("verbose", Kind::Style, "clear")]
            .into_iter()
            .filter_map(|(word, kind, with)| {
                request.text.find(word).map(|start| {
                    Diagnostic::new(Span { start, end: start + word.len() }, kind, Source::Server)
                        .saying("Synthetic explanation for this example.")
                        .suggesting([with.into()])
                })
            })
            .collect();
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::proof_service::GrammarReply { diagnostics, checked_segments: 1, ..Default::default() }).unwrap();
        rx
    }
    fn suggest(&self, _: crate::proof_service::SuggestionRequest) -> std::sync::mpsc::Receiver<crate::proof_service::SuggestionReply> {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::proof_service::SuggestionReply { suggestions: vec!["misspelt".into()], ..Default::default() }).unwrap();
        rx
    }
}
struct PaintManaged(crate::proof_server::Status);
impl crate::proof_server::ManagedServer for PaintManaged {
    fn status(&self) -> crate::proof_server::Status {
        self.0.clone()
    }
    fn request(&self, _: crate::proof_server::Action) -> Result<(), crate::proof_server::Issue> {
        panic!("a screenshot must not request a managed operation")
    }
}
struct PaintState {
    app: MailApp,
    separate: bool,
    styled: bool,
}
fn painted_app(scene: &str, dark: bool) -> MailApp {
    use std::sync::Arc;
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(PaintProvider)), ..Default::default() },
    );
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.headless_shots = true;
    app.ui.theme = if dark { crate::theme::Appearance::Dark } else { crate::theme::Appearance::Light };
    app.session.prefs.proof.check_grammar = true;
    app.session.prefs.proof.personal = vec!["MailCraft".into(), "Exampleword".into()];
    app.session.prefs.proof.ignored_rules = vec!["EXAMPLE_RULE".into()];
    app.session.prefs.proof.dictionary_dir = "/synthetic/dictionaries".into();
    if scene.starts_with("options") {
        app.ui.backstage = true;
        app.ui.backstage_page = "options".into();
        app.session.prefs.proof.managed_server = scene != "options-manual";
        if scene == "options-error" {
            app.services.proof_server = Some(Arc::new(PaintManaged(crate::proof_server::Status {
                phase: crate::proof_server::Phase::Failed,
                issue: Some(crate::proof_server::Issue::IntegrityFailed),
                ..Default::default()
            })));
        }
        if scene == "options-installed" || scene == "options-running" {
            let running = scene == "options-running";
            app.services.proof_server = Some(Arc::new(PaintManaged(crate::proof_server::Status {
                phase: if running { crate::proof_server::Phase::Running } else { crate::proof_server::Phase::Installed },
                java: crate::proof_server::Java::Available,
                version: "synthetic-test-only".into(),
                epoch: 1,
                endpoint: running.then(|| "http://127.0.0.1:18444".into()),
                ..Default::default()
            })));
        }
        return app;
    }
    if scene.starts_with("signature") {
        if scene == "signature-html" {
            let mark = image::RgbaImage::from_fn(12, 12, |x, y| image::Rgba([0x36u8, if (x + y) % 2 == 0 { 0x8f } else { 0x70 }, 0xd9, 0xff]));
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(mark).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            let data = crate::files::base64_lite::encode(bytes.get_ref());
            app.execute("signature.import",json!({"name":"Synthetic HTML signature","html":"<p><strong>Synthetic signature</strong></p><p>HTML source remains <em>mispelt</em> data.</p><p><img src=\"original-mark.png\" alt=\"Original procedural test mark\" width=\"12\" height=\"12\"></p>","assets":[{"name":"original-mark.png","data":data}]})).unwrap();
            app.execute("signature.open", json!({"name":"Synthetic HTML signature"})).unwrap();
        } else {
            app.execute("signature.set", json!({"name":"Synthetic signature","text":""})).unwrap();
            app.execute("signature.open", json!({"name":"Synthetic signature"})).unwrap();
            app.execute("compose.type", json!({"text":"mispelt signature have verbose prose."})).unwrap();
        }
        app.ui.backstage = true;
        app.ui.backstage_page = "signatures".into();
        return app;
    }
    draft(&mut app);
    let len = app.session.doc().unwrap().0.plain().chars().count();
    app.execute("compose.select", json!({"from":0,"to":len})).unwrap();
    let text = if scene == "compose-long" {
        format!(
            "mispelt editors have verbose prose.\n{}",
            (0..80).map(|_| "A synthetic paragraph that can scroll without displacing the language footer.").collect::<Vec<_>>().join("\n")
        )
    } else {
        "mispelt editors have verbose prose.".into()
    };
    app.execute("compose.type", json!({"text":text})).unwrap();
    app
}
fn paint_click(h: &mut egui_kittest::Harness<'static, PaintState>, at: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.step();
}
#[test]
#[ignore = "explicit headless rendering only; requires MAILCRAFT_U1_SHOT_DIR"]
fn render_u1_component_scenes() {
    let _language = crate::i18n::RestoreLanguage::hold();
    let dir = std::path::PathBuf::from(std::env::var_os("MAILCRAFT_U1_SHOT_DIR").expect("explicit artifact output directory"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut inventory = Vec::new();
    for dark in [false, true] {
        for narrow in [false, true] {
            for scene in [
                "compose-long",
                "separate",
                "languages",
                "menu",
                "review",
                "options-manual",
                "options-unavailable",
                "options-error",
                "options-installed",
                "options-running",
                "signature-rich",
                "signature-html",
            ] {
                let width = if narrow { 800.0 } else { 1440.0 };
                let height = 900.0;
                let app = painted_app(scene, dark);
                let mut h = egui_kittest::Harness::builder()
                    .with_accessibility_check(false)
                    .allow_missing_glyphs()
                    .with_size(egui::vec2(width, height))
                    .with_pixels_per_point(1.0)
                    .with_step_dt(0.4)
                    .with_max_steps(10000)
                    .wgpu()
                    .build_ui_state(
                        |ui, state: &mut PaintState| {
                            let ctx = ui.ctx().clone();
                            state.app.logic(&ctx);
                            if state.separate {
                                if !state.styled {
                                    crate::theme::install_fonts(&ctx);
                                    let appearance = state.app.ui.theme;
                                    let preference = if appearance == crate::theme::Appearance::Dark {
                                        egui::ThemePreference::Dark
                                    } else {
                                        egui::ThemePreference::Light
                                    };
                                    crate::theme::apply(&ctx, preference, &crate::theme::ThemeChoice { appearance, ..Default::default() });
                                    state.styled = true;
                                }
                                let compose = state.app.session.compose_id();
                                crate::compose::show_in(&mut state.app, ui, compose, true);
                            } else {
                                state.app.ui(ui);
                            }
                        },
                        PaintState { app, separate: scene == "separate", styled: false },
                    );
                h.run_steps(12);
                h.state_mut().app.execute("ui.dismissReminder", json!({"all":true})).unwrap();
                h.run_steps(4);
                if scene.starts_with("options") {
                    let field = h.state().app.hit.rect("proofDictionaryDir", 0).unwrap();
                    let scroll = (field.center().y - 350.0).max(0.0);
                    // Inside the page's scroll area: the panel keeps a 36-point margin on its right.
                    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(width - 60.0, 450.0)));
                    h.step();
                    h.input_mut().events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        delta: egui::vec2(0.0, -scroll),
                        modifiers: egui::Modifiers::NONE,
                    });
                    h.run_steps(12);
                    let viewport = h.ctx.content_rect();
                    let field = h.state().app.hit.rect("proofDictionaryDir", 0).unwrap();
                    assert!(
                        field.min.y >= 120.0 && field.max.y <= viewport.max.y - 100.0,
                        "scroll must bring real proof fields into the normal-height window: {field:?} in {viewport:?}"
                    );
                    for key in ["proofDictionaryDir", "proofDictionaryBrowse", "proofDictionarySave", "proofServer"] {
                        let rect = h.state().app.hit.rect(key, 0).unwrap();
                        assert!(viewport.contains_rect(rect), "real proof control must fit the captured viewport: {key} {rect:?} in {viewport:?}");
                    }
                }
                if scene == "languages" {
                    let id = h.state().app.session.compose_id().unwrap();
                    let at = h.state().app.hit.rect(&format!("proofComposeLanguages:{id}"), 0).unwrap().center();
                    paint_click(&mut h, at);
                }
                if scene == "menu" {
                    let body = crate::proof::body_of(&h.state().app).unwrap();
                    let at = h.ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::unique(("proof-body-first-word", body)))).unwrap();
                    assert!(h.ctx.content_rect().contains(at), "real body target must be visible");
                    h.input_mut().events.push(egui::Event::PointerMoved(at));
                    h.step();
                    for pressed in [true, false] {
                        h.input_mut().events.push(egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Secondary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                        h.step();
                    }
                    h.run_steps(5);
                    assert!(crate::proof::menu_open(&h.state().app, body), "real editor right-click must open Rich suggestions");
                    assert_eq!(crate::proof::menu_suggestions(&h.state().app, body), Some(vec!["misspelt".into()]));
                }
                if scene == "review" {
                    h.state_mut().app.run("review.spelling", json!({})).unwrap();
                    h.run_steps(6);
                }
                let theme = if dark { "dark" } else { "light" };
                let size = if narrow { "narrow" } else { "wide" };
                let filename = format!("{scene}-{theme}-{size}.png");
                h.render().unwrap().save(dir.join(&filename)).unwrap();
                inventory.push(json!({"file":filename,"scene":scene,"theme":theme,"width":width,"height":height,"separate_content_not_os_chrome":scene=="separate","managed_status_is_synthetic_no_runtime":scene.starts_with("options"),"menu_uses_real_editor_right_click":scene=="menu"}));
            }
        }
    }
    std::fs::write(dir.join("SHOTS.json"), serde_json::to_vec_pretty(&inventory).unwrap()).unwrap();
    assert_eq!(inventory.len(), 48);
}

#[test]
fn authored_html_source_is_never_sent_to_either_checker_or_corrected_as_prose() {
    use std::sync::{Arc, atomic::Ordering};
    let calls = Arc::new(Calls::default());
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(Rich(calls.clone()))), spelling: Some(Box::new(Native(calls.clone()))), ..Default::default() },
    );
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.execute("signature.set", json!({"name":"Source example","text":""})).unwrap();
    app.execute("signature.open", json!({"name":"Source example"})).unwrap();
    app.execute("compose.type", json!({"text":"mispelt rich signature"})).unwrap();
    let before = crate::proof::snapshot(&app, crate::proof::body_of(&app).unwrap()).unwrap();
    let source = "<p><strong>mispelt HTML source</strong></p>";
    app.execute("signature.html", json!({"html":source})).unwrap();
    app.ui.backstage = true;
    app.ui.backstage_page = "signatures".into();
    let ctx = egui::Context::default();
    for n in 0..4 {
        ctx.run_ui(
            egui::RawInput {
                time: Some(f64::from(n)),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 900.0))),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
        )
        .drop_without_applying_deltas();
    }
    assert_eq!(calls.rich.load(Ordering::SeqCst), 0);
    assert_eq!(calls.native.load(Ordering::SeqCst), 0);
    assert!(!before.is_current(&app));
    assert!(app.run("review.spelling", json!({})).is_err());
    assert_eq!(app.session.signature_edit.as_ref().unwrap().signature.html(), Some(source));
}

#[test]
fn legacy_options_request_and_reply_debug_hide_all_private_strings() {
    use mailcraft_model::proof::{Diagnostic, Kind, Language, Source, Span};
    let private = "private-u1-legacy-debug-canary-954";
    let request = crate::proof::Request {
        url: private.into(),
        text: private.into(),
        language: Language::EnCa,
        languages: vec![Language::EnCa],
        ignored: vec![private.into()],
    };
    let mut diagnostic = Diagnostic::new(Span { start: 0, end: 1 }, Kind::Grammar, Source::Server).saying(private).suggesting([private.into()]);
    diagnostic.rule = Some(private.into());
    let reply = crate::proof::Reply { text: private.into(), diagnostics: vec![diagnostic], error: Some(private.into()) };
    assert!(!format!("{request:?} {reply:?}").contains(private));
}
#[test]
fn inspection_of_a_live_private_cache_still_preserves_only_explicit_settings_access() {
    use std::sync::Arc;
    let private = "private-u1-live-cache-canary-954";
    let calls = Arc::new(Calls::default());
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(Rich(calls))), ..Default::default() },
    );
    draft(&mut app);
    let len = app.session.doc().unwrap().0.plain().chars().count();
    app.execute("compose.select", json!({"from":0,"to":len})).unwrap();
    app.execute("compose.type", json!({"text":private})).unwrap();
    app.session.prefs.proof.dictionary_dir = format!("/synthetic/{private}");
    app.session.prefs.proof.personal = vec![private.into()];
    app.session.prefs.proof.ignored_rules = vec![private.into()];
    app.session.prefs.proof.grammar_url = format!("http://127.0.0.1:18081/{private}");
    let ctx = egui::Context::default();
    editor_frames(&mut app, &ctx, 0.0);
    assert!(crate::proof::snapshot(&app, crate::proof::body_of(&app).unwrap()).unwrap().params().to_string().contains(private));
    assert!(!format!("{:?}", app.proof).contains(private));
    let (request, _) = crate::control::ControlRequest::new("ui.inspect", json!({}));
    let crate::control::Outcome::Done(value) = crate::control::handle(&mut app, &ctx, &request) else { panic!("immediate inspection") };
    assert_eq!(value["ok"], true);
    assert!(value.pointer("/result/ui/options/proof").is_none());
    assert!(!value.to_string().contains(private));
    let saved = serde_json::to_string(&app.prefs()).unwrap();
    assert!(saved.contains(private));
    let restored: crate::UiState = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored.options.proof, app.session.prefs.proof);
    assert!(app.execute("proof.status", json!({})).unwrap().to_string().contains(private));
}
#[test]
fn same_text_signature_replacement_still_invalidates_the_old_editor_snapshot() {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0), Services::default());
    app.execute("signature.set", json!({"name":"Same words","text":"mispelt signature"})).unwrap();
    app.execute("signature.open", json!({"name":"Same words"})).unwrap();
    let before = crate::proof::snapshot(&app, crate::proof::body_of(&app).unwrap()).unwrap();
    assert!(before.is_current(&app));
    app.execute("signature.set", json!({"name":"Same words","text":"mispelt signature"})).unwrap();
    let after = crate::proof::snapshot(&app, crate::proof::body_of(&app).unwrap()).unwrap();
    assert!(after.is_current(&app));
    assert!(!before.is_current(&app));
    let mut params = before.params();
    params["from"] = json!(0);
    params["to"] = json!(7);
    params["text"] = json!("misspelt");
    assert!(app.execute("proof.change", params).is_err());
    assert_eq!(app.session.signature_edit.as_ref().unwrap().body.plain(), "mispelt signature");
}
struct UnhappyRich {
    calls: std::sync::Arc<Calls>,
    failure: Option<crate::proof_service::Failure>,
}
impl crate::proof_service::ProofService for UnhappyRich {
    fn spelling(&self, _: crate::proof_service::SpellingRequest) -> std::sync::mpsc::Receiver<crate::proof_service::SpellingReply> {
        self.calls.rich.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::proof_service::SpellingReply {
            error: self.failure,
            note: self.failure.is_none().then(|| "Synthetic missing dictionary".into()),
            ..Default::default()
        })
        .unwrap();
        rx
    }
    fn grammar(&self, _: crate::proof_service::GrammarRequest) -> std::sync::mpsc::Receiver<crate::proof_service::GrammarReply> {
        panic!("grammar is disabled in this spelling fixture")
    }
    fn suggest(&self, _: crate::proof_service::SuggestionRequest) -> std::sync::mpsc::Receiver<crate::proof_service::SuggestionReply> {
        panic!("an unavailable check offers no suggestions")
    }
}
#[test]
fn rich_missing_dictionary_busy_error_and_off_never_fall_back_to_native() {
    use std::sync::{Arc, atomic::Ordering};
    for (enabled, failure) in
        [(true, None), (true, Some(crate::proof_service::Failure::Busy)), (true, Some(crate::proof_service::Failure::Failed)), (false, None)]
    {
        let calls = Arc::new(Calls::default());
        let mut app = MailApp::new(
            Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
            Services {
                proof_native: Some(Arc::new(UnhappyRich { calls: calls.clone(), failure })),
                spelling: Some(Box::new(Native(calls.clone()))),
                ..Default::default()
            },
        );
        draft(&mut app);
        app.session.prefs.proof.check_spelling = enabled;
        app.session.prefs.proof.check_grammar = false;
        let ctx = egui::Context::default();
        editor_frames(&mut app, &ctx, 0.0);
        let body = crate::proof::body_of(&app).unwrap();
        let text = crate::proof::text_of(&app, body).unwrap();
        assert!(app.proof.places(body, &text).is_empty());
        if enabled {
            assert!(calls.rich.load(Ordering::SeqCst) > 0);
            assert!(app.proof.spelling_note(body).is_some());
        } else {
            assert_eq!(calls.rich.load(Ordering::SeqCst), 0);
        }
        assert_eq!(calls.native.load(Ordering::SeqCst), 0);
        app.ctx = Some(ctx);
        let _ = app.run("review.spelling", json!({}));
        assert_eq!(calls.native.load(Ordering::SeqCst), 0);
    }
}
#[test]
fn explicit_rich_review_checks_when_as_you_type_is_off_without_native_calls() {
    use std::sync::{Arc, atomic::Ordering};
    let calls = Arc::new(Calls::default());
    let mut app = MailApp::new(
        Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0),
        Services { proof_native: Some(Arc::new(Rich(calls.clone()))), spelling: Some(Box::new(Native(calls.clone()))), ..Default::default() },
    );
    draft(&mut app);
    app.session.prefs.proof.as_you_type = false;
    let ctx = egui::Context::default();
    editor_frames(&mut app, &ctx, 0.0);
    assert_eq!(calls.rich.load(Ordering::SeqCst), 0);
    app.ctx = Some(ctx.clone());
    app.run("review.spelling", json!({})).unwrap();
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    // The explicit review initiates work from its real dialog, not the body alone.
    for n in 0..6 {
        ctx.run_ui(
            egui::RawInput {
                time: Some(3.0 + f64::from(n) * 0.4),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 900.0))),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
        )
        .drop_without_applying_deltas();
    }
    assert!(calls.rich.load(Ordering::SeqCst) > 0);
    assert_eq!(calls.native.load(Ordering::SeqCst), 0);
    let body = crate::proof::body_of(&app).unwrap();
    let text = crate::proof::text_of(&app, body).unwrap();
    assert_eq!(app.proof.places(body, &text).len(), 1);
}
