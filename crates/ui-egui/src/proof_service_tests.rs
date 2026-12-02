// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mailcraft_model::proof::{Diagnostic, Kind, Language, ProofSettings, Source, Span};

use crate::proof_service::*;

#[test]
fn provider_request_debug_never_contains_draft_settings_or_suggestion_word() {
    let secret = "synthetic-private-canary-954";
    let cancelled = Arc::new(AtomicBool::new(false));
    let settings = ProofSettings {
        dictionary_dir: secret.to_string(),
        personal: vec![secret.to_string()],
        grammar_url: format!("http://127.0.0.1:18081/{secret}"),
        ..Default::default()
    };
    let spelling = SpellingRequest { text: secret.to_string(), settings: settings.clone(), cancelled: cancelled.clone() };
    let grammar = GrammarRequest {
        url: settings.grammar_url.clone(),
        text: secret.to_string(),
        languages: vec![Language::EnCa],
        ignored_rules: vec![secret.to_string()],
        cancelled: cancelled.clone(),
    };
    let suggestion = SuggestionRequest { word: secret.to_string(), settings, limit: 5, cancelled };
    for debug in [format!("{spelling:?}"), format!("{grammar:?}"), format!("{suggestion:?}")] {
        assert!(!debug.contains(secret), "request Debug leaked the synthetic canary");
        assert!(!debug.contains("127.0.0.1"), "request Debug leaked an endpoint");
    }
}

#[test]
fn provider_reply_debug_never_contains_diagnostics_notes_or_suggestions() {
    let secret = "synthetic-private-canary-954";
    let diagnostic = Diagnostic::new(Span { start: 0, end: 1 }, Kind::Grammar, Source::Server).saying(secret).suggesting([secret.to_string()]);
    let spelling = SpellingReply { diagnostics: vec![diagnostic.clone()], note: Some(secret.to_string()), error: None };
    let grammar = GrammarReply { diagnostics: vec![diagnostic], partial: true, checked_segments: 1, ..Default::default() };
    let suggestion = SuggestionReply { suggestions: vec![secret.to_string()], error: None };
    for debug in [format!("{spelling:?}"), format!("{grammar:?}"), format!("{suggestion:?}")] {
        assert!(!debug.contains(secret), "reply Debug leaked the synthetic canary");
    }
}

#[test]
fn requests_clone_private_snapshots_but_share_cancellation() {
    use std::sync::atomic::Ordering;
    let flag: Cancellation = Arc::new(AtomicBool::new(false));
    let settings = ProofSettings { personal: vec!["original".into()], ..Default::default() };
    let spelling = SpellingRequest { text: "original".into(), settings: settings.clone(), cancelled: flag.clone() };
    let grammar = GrammarRequest {
        url: "http://127.0.0.1:18081".into(),
        text: "original".into(),
        languages: Language::ALL.to_vec(),
        ignored_rules: vec!["original".into()],
        cancelled: flag.clone(),
    };
    let suggestion = SuggestionRequest { word: "original".into(), settings, limit: 8, cancelled: flag.clone() };
    let mut spelling_copy = spelling.clone();
    let mut grammar_copy = grammar.clone();
    let mut suggestion_copy = suggestion.clone();
    spelling_copy.text.clear();
    spelling_copy.settings.personal.clear();
    grammar_copy.text.clear();
    grammar_copy.languages.clear();
    grammar_copy.ignored_rules.clear();
    suggestion_copy.word.clear();
    suggestion_copy.settings.personal.clear();
    assert_eq!(spelling.text, "original");
    assert_eq!(spelling.settings.personal, ["original"]);
    assert_eq!(grammar.text, "original");
    assert_eq!(grammar.languages, Language::ALL);
    assert_eq!(grammar.ignored_rules, ["original"]);
    assert_eq!(suggestion.word, "original");
    assert_eq!(suggestion.settings.personal, ["original"]);
    assert!(!flag.load(Ordering::Acquire));
    spelling_copy.cancelled.store(true, Ordering::Release);
    for cancelled in [&spelling.cancelled, &grammar.cancelled, &grammar_copy.cancelled, &suggestion.cancelled, &suggestion_copy.cancelled] {
        assert!(Arc::ptr_eq(&flag, cancelled));
        assert!(cancelled.load(Ordering::Acquire));
    }
}

#[test]
fn cancelled_replies_remain_distinct_from_default_clean_replies() {
    let spelling = SpellingReply { error: Some(Failure::Cancelled), ..Default::default() };
    let grammar = GrammarReply { error: Some(Failure::Cancelled), partial: true, skipped_segments: 1, ..Default::default() };
    let suggestion = SuggestionReply { error: Some(Failure::Cancelled), ..Default::default() };
    assert_eq!(spelling.clone().error, Some(Failure::Cancelled));
    assert_eq!(grammar.clone().error, Some(Failure::Cancelled));
    assert_eq!(suggestion.clone().error, Some(Failure::Cancelled));
    assert!(grammar.partial);
    assert_eq!(grammar.skipped_segments, 1);
    assert_eq!(SpellingReply::default().error, None);
    assert_eq!(GrammarReply::default().error, None);
    assert_eq!(SuggestionReply::default().error, None);
}

#[test]
fn request_debug_reports_only_bounded_metadata_not_cancellation_state() {
    let cancelled = Arc::new(AtomicBool::new(true));
    let spelling = SpellingRequest { text: "abc".into(), settings: ProofSettings::default(), cancelled: cancelled.clone() };
    let grammar = GrammarRequest {
        url: "http://127.0.0.1:18081".into(),
        text: "abc".into(),
        languages: Language::ALL.to_vec(),
        ignored_rules: vec!["private-rule".into()],
        cancelled: cancelled.clone(),
    };
    let suggestion = SuggestionRequest { word: "abc".into(), settings: ProofSettings::default(), limit: usize::MAX, cancelled };
    assert_eq!(format!("{spelling:?}"), "SpellingRequest { bytes: 3, .. }");
    assert_eq!(format!("{grammar:?}"), "GrammarRequest { bytes: 3, languages: 4, ignored_rules: 1, .. }");
    assert_eq!(format!("{suggestion:?}"), format!("SuggestionRequest {{ bytes: 3, limit: {}, .. }}", usize::MAX));
}

#[test]
fn reply_debug_reports_counts_and_fixed_failure_only() {
    let diagnostic = Diagnostic::new(Span { start: 0, end: 1 }, Kind::Grammar, Source::Server).saying("private");
    let spelling = SpellingReply { diagnostics: vec![diagnostic.clone()], note: Some("private".into()), error: Some(Failure::Busy) };
    let grammar =
        GrammarReply { diagnostics: vec![diagnostic], checked_segments: 2, skipped_segments: 1, partial: true, error: Some(Failure::TooSlow) };
    let suggestion = SuggestionReply { suggestions: vec!["private".into()], error: Some(Failure::Refused) };
    assert_eq!(format!("{spelling:?}"), "SpellingReply { diagnostics: 1, has_note: true, error: Some(Busy) }");
    assert_eq!(
        format!("{grammar:?}"),
        "GrammarReply { diagnostics: 1, checked_segments: 2, skipped_segments: 1, partial: true, error: Some(TooSlow) }"
    );
    assert_eq!(format!("{suggestion:?}"), "SuggestionReply { suggestions: 1, error: Some(Refused) }");
}

#[test]
fn service_contracts_are_object_safe_send_sync_with_exact_receiver_shapes() {
    use crate::proof_server::{Action, Issue, ManagedServer, Status};
    use std::sync::mpsc::Receiver;
    fn send_sync<T: Send + Sync + ?Sized>() {}
    send_sync::<dyn ProofService>();
    send_sync::<dyn ManagedServer>();
    let _: fn(&dyn ProofService, SpellingRequest) -> Receiver<SpellingReply> = |service, request| service.spelling(request);
    let _: fn(&dyn ProofService, GrammarRequest) -> Receiver<GrammarReply> = |service, request| service.grammar(request);
    let _: fn(&dyn ProofService, SuggestionRequest) -> Receiver<SuggestionReply> = |service, request| service.suggest(request);
    let _: fn(&dyn ManagedServer) -> Status = |service| service.status();
    let _: fn(&dyn ManagedServer, Action) -> Result<(), Issue> = |service, request| service.request(request);
}

#[test]
fn services_default_adds_no_provider_and_preserves_legacy_spelling() {
    let services = crate::Services::default();
    let _: &Option<Arc<dyn ProofService>> = &services.proof_native;
    let _: &Option<Arc<dyn crate::proof_server::ManagedServer>> = &services.proof_server;
    let _: &Option<crate::spelling::Host> = &services.spelling;
    assert!(services.proof_native.is_none());
    assert!(services.proof_server.is_none());
    assert!(services.spelling.is_none());
    assert!(!services.can_sync());
}

#[test]
fn managed_status_default_is_unavailable_without_endpoint_or_epoch() {
    use crate::proof_server::{Java, Phase, Status};
    let status = Status::default();
    assert_eq!(status.phase, Phase::Unavailable);
    assert_eq!(status.java, Java::Unknown);
    assert!(status.version.is_empty());
    assert_eq!(status.downloaded_bytes, 0);
    assert_eq!(status.total_bytes, 0);
    assert_eq!(status.endpoint, None);
    assert_eq!(status.epoch, 0);
    assert_eq!(status.issue, None);
    assert_eq!(status.clone(), status);
}
