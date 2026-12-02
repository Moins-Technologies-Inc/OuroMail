// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Independent literal effect oracles for the pending-correction binding repair.
use mailcraft_engine::{
    Session,
    agent::{self, Access, Class, bind::Shown},
    sample,
};
use serde_json::{Value, json};

fn session(signature: bool) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/repair-fixture".into();
    s.prefs.proof.check_spelling = false;
    s.prefs.proof.check_grammar = true;
    let _ = signature;
    s.run("mail.new", &json!({"subject":"Repair"})).unwrap();
    s.run("compose.set", &json!({"body":"bad word"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}
fn guard(s: &Session) -> Value {
    let mut p = json!({"expectedText":s.doc().unwrap().0.plain(),"mailboxOpening":s.openings()});
    if let Some(id) = s.signature_id() {
        p["signature"] = json!(true);
        p["signatureId"] = json!(id);
        p["expectedSettings"] = json!(s.prefs.proof);
    } else {
        p["composeId"] = json!(s.compose_id());
        p["expectedSettings"] = json!(s.proof_settings_for(s.compose_id().unwrap()));
    }
    p
}
fn start(s: &mut Session) {
    let mut p = guard(s);
    p["again"] = json!(true);
    p["spelling"] = json!([]);
    p["grammar"] = json!([
        {"start":0,"end":3,"kind":"grammar","suggestions":["good"]},
        {"start":4,"end":8,"kind":"grammar","suggestions":["term"]}
    ]);
    let answer = s.run("review.spelling", &p).unwrap();
    assert_eq!(answer["total"], 2);
    assert_eq!(answer["at"]["word"], "bad");
}
fn shown(s: &Session, p: &Value) -> Shown {
    Shown::new(s, "proof.change", p, &agent::describe(s, "proof.change", p)).unwrap()
}
fn apply(s: &mut Session, p: &Value, expected: &str) {
    s.run("proof.change", p).unwrap();
    assert_eq!(s.doc().unwrap().0.plain(), expected);
}
fn named(s: &Session) -> Value {
    let mut p = guard(s);
    p["from"] = json!(0);
    p["to"] = json!(3);
    p["text"] = json!("good");
    p
}
#[test]
fn unchanged_signature_approval_executes_literal_first_effect() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    assert!(question.check(&s, "proof.change", &p).is_ok());
    s.agent = Some(vec![Class::Settings]);
    apply(&mut s, &p, "good word");
}
#[test]
fn unchanged_compose_approval_executes_literal_first_effect() {
    let mut s = session(false);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    assert!(question.check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "good word");
}
#[test]
fn explicit_text_implicit_range_approval_retracts_on_safe_ignore() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({"text":"fine"});
    let question = shown(&s, &p);
    assert!(question.check(&s, "proof.change", &p).is_ok());
    assert_eq!(agent::classify(&s, "proof.ignore", &json!({})), Access::Safe);
    s.agent = Some(vec![]);
    s.run("proof.ignore", &json!({})).unwrap();
    assert!(question.check(&s, "proof.change", &p).is_err());
    s.agent = Some(vec![Class::Settings]);
    apply(&mut s, &p, "bad fine");
}
#[test]
fn closed_walk_has_no_approvable_or_executable_implicit_effect() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    s.run("proof.close", &json!({})).unwrap();
    assert!(question.check(&s, "proof.change", &p).is_err());
    let invalid = shown(&s, &p);
    assert!(invalid.check(&s, "proof.change", &p).is_err());
    assert!(s.run("proof.change", &p).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), "bad word");
}
#[test]
fn identical_closed_and_restarted_review_is_not_the_approved_walk() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    s.run("proof.close", &json!({})).unwrap();
    start(&mut s);
    assert!(question.check(&s, "proof.change", &p).is_err());
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "good word");
}
#[test]
fn explicit_restart_with_identical_places_retracts_implicit_approval() {
    let mut s = session(false);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    start(&mut s);
    assert!(question.check(&s, "proof.change", &p).is_err());
    apply(&mut s, &p, "good word");
}
#[test]
fn default_replacement_is_pinned_even_when_span_and_walk_identity_stay_put() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    s.proof.walk.as_mut().unwrap().items[0].suggestions[0] = "nice".into();
    assert!(question.check(&s, "proof.change", &p).is_err());
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "nice word");
}
#[test]
fn range_is_pinned_even_when_index_replacement_and_review_identity_stay_put() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    s.proof.walk.as_mut().unwrap().items[0].span = mailcraft_model::proof::Span::of("bad word", 4, 8).unwrap();
    assert!(question.check(&s, "proof.change", &p).is_err());
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "bad good");
}
#[test]
fn explicit_replacement_does_not_depend_on_an_unused_default_suggestion() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({"text":"fine"});
    let question = shown(&s, &p);
    s.proof.walk.as_mut().unwrap().items[0].suggestions[0] = "nice".into();
    assert!(question.check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "fine word");
}
#[test]
fn named_signature_approval_survives_unrelated_walk_advance() {
    let mut s = session(true);
    start(&mut s);
    let p = named(&s);
    let question = shown(&s, &p);
    s.agent = Some(vec![]);
    s.run("proof.ignore", &json!({})).unwrap();
    assert!(question.check(&s, "proof.change", &p).is_ok());
    s.agent = Some(vec![Class::Settings]);
    apply(&mut s, &p, "good word");
}
#[test]
fn named_compose_approval_survives_review_close_and_restart() {
    let mut s = session(false);
    start(&mut s);
    let p = named(&s);
    let question = shown(&s, &p);
    s.run("proof.close", &json!({})).unwrap();
    start(&mut s);
    assert!(question.check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "good word");
}
#[test]
fn named_correction_without_any_review_still_executes() {
    let mut s = session(true);
    let p = named(&s);
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "good word");
}
#[test]
fn stale_cached_settings_fail_before_another_command_binds_them() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    s.prefs.proof.personal.push("PrivateNewWord".into());
    assert!(question.check(&s, "proof.change", &p).is_err());
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_err());
    assert!(s.run("proof.change", &p).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), "bad word");
}
#[test]
fn same_text_other_compose_cannot_reuse_an_implicit_walk() {
    let mut s = session(false);
    start(&mut s);
    let p = json!({});
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"body":"bad word"})).unwrap();
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_err());
    assert!(s.run("proof.change", &p).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), "bad word");
}
#[test]
fn routed_named_compose_uses_its_actual_body_settings_and_character_range() {
    let mut s = session(false);
    let a = s.compose_id().unwrap();
    s.run("compose.set", &json!({"proofLanguages":["fr-FR"]})).unwrap();
    let mut p = named(&s);
    p["compose"] = json!(a);
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"body":"current other body"})).unwrap();
    let b = s.compose_id();
    assert_ne!(b, Some(a));
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    s.run("proof.change", &p).unwrap();
    assert_eq!(s.composing_by_id(a).unwrap().body.plain(), "good word");
    assert_eq!(s.compose_id(), b);
    assert_eq!(s.doc().unwrap().0.plain(), "current other body");
}
#[test]
fn routed_implicit_compose_uses_its_cached_walk_not_the_current_editor() {
    let mut s = session(false);
    start(&mut s);
    let a = s.compose_id().unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"body":"other body"})).unwrap();
    let b = s.compose_id();
    let p = json!({"compose":a});
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    s.run("proof.change", &p).unwrap();
    assert_eq!(s.composing_by_id(a).unwrap().body.plain(), "good word");
    assert_eq!(s.compose_id(), b);
    assert_eq!(s.doc().unwrap().0.plain(), "other body");
}
#[test]
fn no_settings_grant_cannot_execute_signature_correction_directly() {
    let mut s = session(true);
    start(&mut s);
    let p = json!({});
    assert_eq!(agent::classify(&s, "proof.change", &p), Access::Owner(Class::Settings));
    s.agent = Some(vec![]);
    assert!(s.run("proof.change", &p).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), "bad word");
    s.agent = Some(vec![Class::Settings]);
    apply(&mut s, &p, "good word");
}
#[test]
fn signature_generation_replacement_invalidates_an_unnamed_walk_approval() {
    let mut s = session(true);
    s.run("signature.set", &json!({"name":"Repair","text":"bad word"})).unwrap();
    s.run("signature.open", &json!({"name":"Repair"})).unwrap();
    start(&mut s);
    let p = json!({});
    let question = shown(&s, &p);
    s.run("signature.set", &json!({"name":"Repair","text":"bad word"})).unwrap();
    assert!(question.check(&s, "proof.change", &p).is_err());
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_err());
    assert!(s.run("proof.change", &p).is_err());
    start(&mut s);
    apply(&mut s, &p, "good word");
}
#[test]
fn implicit_effect_uses_character_not_byte_coordinates() {
    let mut s = session(false);
    s.run("compose.set", &json!({"body":"😀 bad word"})).unwrap();
    let mut p = guard(&s);
    p["spelling"] = json!([]);
    p["grammar"] = json!([{"start":5,"end":8,"kind":"grammar","suggestions":["good"]}]);
    assert_eq!(s.run("review.spelling", &p).unwrap()["total"], 1);
    let p = json!({});
    assert!(shown(&s, &p).check(&s, "proof.change", &p).is_ok());
    apply(&mut s, &p, "😀 good word");
}
#[test]
fn description_is_bounded_editor_range_effect_metadata_not_private_snapshot_text() {
    let mut s = session(true);
    let canary = "PrivateEntireProofingSnapshotCanary";
    s.run("signature.set", &json!({"name":"Repair","text":format!("bad {canary}")})).unwrap();
    s.run("signature.open", &json!({"name":"Repair"})).unwrap();
    s.prefs.proof.personal.push(canary.into());
    s.prefs.proof.ignored_rules.push(canary.into());
    s.prefs.proof.dictionary_dir = format!("/{canary}");
    s.prefs.proof.grammar_url = format!("http://127.0.0.1:8081/{canary}");
    let mut p = guard(&s);
    p["from"] = json!(0);
    p["to"] = json!(3);
    p["text"] = json!(canary.repeat(1000));
    p["PrivateUnknownKey"] = json!(canary);
    let description = agent::describe(&s, "proof.change", &p);
    assert!(description.contains("signature"));
    assert!(description.contains("0..3"));
    assert!(description.contains("characters"));
    assert!(description.len() < 256);
    assert!(!description.contains(canary));
    let question = shown(&s, &p);
    assert!(!format!("{question:?}").contains(canary));
    let mut different = p.clone();
    different["PrivateUnknownKey"] = json!("different");
    assert!(question.check(&s, "proof.change", &different).is_err(), "raw non-display params remain privately bound");
}
#[test]
fn typed_grammar_kind_matrix_preserves_only_known_and_genuinely_omitted() {
    let mut s = session(false);
    let rows = [
        (Some(json!(false)), 0),
        (Some(Value::Null), 0),
        (Some(json!(3)), 0),
        (Some(json!({})), 0),
        (Some(json!([])), 0),
        (Some(json!("unknown")), 0),
        (Some(json!("grammar")), 1),
        (Some(json!("style")), 1),
        (None, 1),
        (Some(json!("spelling")), 0),
    ];
    for (kind, total) in rows {
        let mut p = guard(&s);
        p["again"] = json!(true);
        p["spelling"] = json!([]);
        let mut d = json!({"start":0,"end":3,"suggestions":["good"]});
        if let Some(k) = &kind {
            d["kind"] = k.clone();
        }
        p["grammar"] = json!([d]);
        let answer = s.run("review.spelling", &p).unwrap();
        assert_eq!(answer["total"], total, "kind={kind:?}");
        assert_eq!(s.doc().unwrap().0.plain(), "bad word");
    }
}
#[test]
fn typed_spelling_kind_matrix_requires_explicit_spelling() {
    let mut s = session(false);
    s.prefs.proof.check_spelling = true;
    for kind in [
        None,
        Some(Value::Null),
        Some(json!(false)),
        Some(json!(3)),
        Some(json!({})),
        Some(json!([])),
        Some(json!("unknown")),
        Some(json!("grammar")),
        Some(json!("style")),
        Some(json!("spelling")),
    ] {
        let mut p = guard(&s);
        p["again"] = json!(true);
        let mut d = json!({"start":0,"end":3,"suggestions":["good"]});
        if let Some(k) = &kind {
            d["kind"] = k.clone();
        }
        p["spelling"] = json!([d]);
        assert_eq!(s.run("review.spelling", &p).unwrap()["total"], usize::from(kind == Some(json!("spelling"))), "{kind:?}");
    }
}

#[test]
fn advancing_between_identical_effect_places_still_retracts_the_old_walk_item() {
    let mut s = session(true);
    let mut p = guard(&s);
    p["spelling"] = json!([]);
    p["grammar"] = json!([
        {"start":0,"end":3,"kind":"grammar","suggestions":["good"],"rule":"ONE"},
        {"start":0,"end":3,"kind":"style","suggestions":["good"],"rule":"TWO"}
    ]);
    assert_eq!(s.run("review.spelling", &p).unwrap()["total"], 2);
    let p = json!({});
    let question = shown(&s, &p);
    s.run("proof.ignore", &json!({})).unwrap();
    assert!(question.check(&s, "proof.change", &p).is_err());
    apply(&mut s, &p, "good word");
}
