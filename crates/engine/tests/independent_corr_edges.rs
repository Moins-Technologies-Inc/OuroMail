// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_engine::{CmdError, Session, sample};
use mailcraft_model::proof::Language;
use serde_json::{Value, json};
fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/corr-edge".into();
    s
}
fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}
fn guard(s: &Session) -> Value {
    json!({"expectedText":s.doc().unwrap().0.plain(),"composeId":s.compose_id(),"expectedSettings":s.proof_settings_for(s.compose_id().unwrap()),"mailboxOpening":s.openings()})
}
#[test]
fn real_registry_enabled_conditions_distinguish_no_doc_prose_and_source() {
    let mut s = session();
    let document = ["proof.check", "proof.suggest", "review.spelling", "proof.change", "proof.ignore"];
    let global = ["proof.status", "proof.set", "proof.addWord", "proof.removeWord", "proof.ignoreRule", "proof.forgetRules", "proof.close"];
    for id in document {
        let spec = s.registry.get(id).unwrap();
        assert!((spec.enabled)(&s).is_some(), "{id}");
        assert!(spec.writing);
    }
    for id in global {
        let spec = s.registry.get(id).unwrap();
        assert!((spec.enabled)(&s).is_none(), "{id}");
    }
    run(&mut s, "mail.new", json!({"body":"documet"}));
    for id in document {
        assert!((s.registry.get(id).unwrap().enabled)(&s).is_none(), "{id}");
    }
    run(&mut s, "signature.import", json!({"name":"Source","html":"<b>documet</b>","assets":[]}));
    run(&mut s, "signature.open", json!({"name":"Source"}));
    let before = s.signature_edit.clone();
    for id in document {
        assert!((s.registry.get(id).unwrap().enabled)(&s).is_some(), "{id}");
        assert!(matches!(s.run(id, &json!({"text":"document","word":"documet"})), Err(CmdError::Disabled(_))));
    }
    assert_eq!(s.signature_edit, before);
}
#[test]
fn authored_signature_paragraph_never_receives_named_or_walk_correction() {
    let mut s = session();
    let a = s.mailbox.accounts[0].id;
    run(&mut s, "signature.import", json!({"name":"Source","html":"<b>documet</b>","assets":[]}));
    run(&mut s, "signature.defaults", json!({"account":a,"new":"Source"}));
    run(&mut s, "mail.new", json!({"account":a,"body":"owner documet"}));
    let c = s.compose.as_ref().unwrap();
    assert!(c.signature_html_shown().is_some());
    let start = c.body.text().signature_start().unwrap();
    let before = c.clone();
    let whole = c.body.plain();
    assert!(whole.chars().count() > start);
    let mut bad = guard(&s);
    bad["from"] = json!(start);
    bad["to"] = json!(whole.chars().count());
    bad["text"] = json!("changed");
    assert!(s.run("proof.change", &bad).is_err());
    assert_eq!(s.compose.as_ref(), Some(&before));
    let start_byte = whole.char_indices().nth(start).unwrap().0;
    let mut found = guard(&s);
    found["spelling"] = json!([{"start":start_byte,"end":whole.len(),"kind":"spelling","suggestions":["changed"]}]);
    let r = run(&mut s, "review.spelling", found);
    assert_eq!(r["done"], true);
    assert!(s.run("proof.change", &json!({})).is_err());
    assert_eq!(s.compose.as_ref(), Some(&before));
    let mut good = guard(&s);
    good["from"] = json!(6);
    good["to"] = json!(13);
    good["text"] = json!("document");
    run(&mut s, "proof.change", good);
    assert_eq!(s.compose.as_ref().unwrap().signature_html_shown(), before.signature_html_shown());
    assert!(s.compose.as_ref().unwrap().body.plain().starts_with("owner document"));
}
#[test]
fn malformed_or_oversized_saved_languages_normalize_only_on_bounded_open() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"body":"documet"}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    run(&mut s, "compose.close", json!({}));
    let mut hostile = vec![Language::EnCa; 32];
    hostile.push(Language::FrFr);
    s.mailbox.message_mut(draft).unwrap().proof_languages = Some(hostile);
    run(&mut s, "mail.editDraft", json!({"id":draft}));
    assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::EnCa]));
    run(&mut s, "compose.close", json!({}));
    s.mailbox.message_mut(draft).unwrap().proof_languages = None;
    run(&mut s, "proof.set", json!({"languages":["fr-FR"]}));
    run(&mut s, "mail.editDraft", json!({"id":draft}));
    assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::FrFr]));
}
#[test]
fn supplied_diagnostic_kinds_bounds_and_walk_ignore_use_real_commands() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"body":"😀 café documet"}));
    let before = s.doc().unwrap().0.plain();
    let mut found = guard(&s);
    found["spelling"] = json!([{"start":11,"end":18,"kind":"spelling","suggestions":["document"]},{"start":1,"end":3,"kind":"spelling"},{"start":0,"end":1,"kind":"future"},{"start":11,"end":999999,"kind":"spelling"}]);
    assert_eq!(run(&mut s, "review.spelling", found)["at"]["word"], "documet");
    run(&mut s, "proof.ignore", json!({}));
    assert!(s.run("proof.change", &json!({})).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), before);
    assert!(s.prefs.proof.ignored_rules.is_empty());
}

#[test]
fn explicitly_malformed_grammar_kind_is_not_promoted_to_grammar() {
    let mut s = session();
    run(&mut s, "mail.new", json!({"body":"one two"}));
    run(&mut s, "proof.set", json!({"checkGrammar":true}));
    let mut request = guard(&s);
    request["spelling"] = json!([]);
    request["grammar"] = json!([
 {"start":0,"end":3,"kind":false,"suggestions":["changed"]},
 {"start":0,"end":3,"kind":null,"suggestions":["changed"]},
 {"start":4,"end":7,"kind":"grammar","suggestions":["three"]}]);
    let answer = run(&mut s, "review.spelling", request);
    println!("malformed-kind answer: {answer}");
    assert_eq!(answer["total"], 1, "only the known grammar enum is an offered finding");
}
