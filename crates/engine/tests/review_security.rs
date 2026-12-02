// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_engine::{
    Session,
    agent::{self, Access, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::{Message, Queued, proof::Language};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/reviewer-fixture".into();
    s.mailbox.signatures.clear();
    s
}
fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}
fn draft(s: &mut Session) {
    run(s, "mail.new", json!({}));
    run(s, "compose.set", json!({"body":"bad word"}));
}
fn snapshot(s: &Session) -> Value {
    let settings = if s.signature_edit.is_some() { s.prefs.proof.clone() } else { s.proof_settings_for(s.compose_id().unwrap()) };
    let mut p = json!({"expectedText":s.doc().unwrap().0.plain(),"mailboxOpening":s.openings(),"expectedSettings":settings});
    if s.signature_edit.is_some() {
        p["signature"] = json!(true);
        p["signatureId"] = json!(s.signature_id());
    } else {
        p["composeId"] = json!(s.compose_id());
    }
    p
}
fn correction(s: &Session) -> Value {
    let mut p = snapshot(s);
    p["from"] = json!(0);
    p["to"] = json!(3);
    p["text"] = json!("good");
    p
}
fn grammar(s: &Session) -> Value {
    let mut p = snapshot(s);
    p["again"] = json!(true);
    p["grammar"] = json!([{"start":0,"end":3,"kind":"grammar","suggestions":["good"],"rule":"REVIEW_RULE"}]);
    p
}
fn settings_variants(s: &Session) -> Vec<(&'static str, Value)> {
    vec![
        ("checkSpelling", json!(!s.prefs.proof.check_spelling)),
        ("checkGrammar", json!(!s.prefs.proof.check_grammar)),
        ("asYouType", json!(!s.prefs.proof.as_you_type)),
        ("languages", json!(["fr-FR"])),
        ("personal", json!(["PrivateWordCanary"])),
        ("ignoredRules", json!(["PRIVATE_RULE_CANARY"])),
        ("grammarUrl", json!("http://127.0.0.1:8081/PrivateUrlCanary")),
        ("managedServer", json!(!s.prefs.proof.managed_server)),
        ("allowRemote", json!(!s.prefs.proof.allow_remote)),
        ("dictionaryDir", json!(" /PrivatePathCanary ")),
    ]
}
#[test]
fn settings_matrix_gate_and_direct_mutation_fail_closed() {
    for (id, p) in [
        ("proof.set", json!({"checkSpelling":false})),
        ("proof.addWord", json!({"word":"ReviewWord"})),
        ("proof.removeWord", json!({"word":"ReviewWord"})),
        ("proof.ignoreRule", json!({"rule":"RULE"})),
        ("proof.forgetRules", json!({})),
        ("proof.ignore", json!({"rule":"RULE"})),
    ] {
        let mut s = session();
        draft(&mut s);
        if id == "proof.removeWord" {
            s.prefs.proof.personal.push("ReviewWord".into());
        }
        s.prefs.proof.ignored_rules.push("OLD".into());
        let before = s.prefs.proof.clone();
        assert_eq!(agent::classify(&s, id, &p), Access::Owner(Class::Settings));
        assert!(matches!(agent::check(&s, id, &p, &[]), Verdict::Ask(Class::Settings, _)));
        assert!(matches!(agent::check(&s, id, &p, &[Class::Settings]), Verdict::Run));
        s.agent = Some(vec![]);
        assert!(s.run(id, &p).is_err(), "{id}");
        assert_eq!(s.prefs.proof, before);
        s.agent = Some(vec![Class::Settings]);
        assert!(s.run(id, &p).is_ok(), "granted positive {id}");
        assert_ne!(s.prefs.proof, before, "non-vacuous {id}");
    }
    for p in [Value::Null, json!({}), json!({"rule":""})] {
        let mut s = session();
        draft(&mut s);
        s.agent = Some(vec![]);
        let before = s.prefs.proof.clone();
        assert_eq!(agent::classify(&s, "proof.ignore", &p), Access::Safe);
        assert!(s.run("proof.ignore", &p).is_ok());
        assert_eq!(s.prefs.proof, before);
    }
    for rule in [Value::Null, json!(false), json!(3), json!([]), json!({})] {
        let mut s = session();
        draft(&mut s);
        let p = json!({"rule":rule});
        let before = s.prefs.proof.clone();
        s.agent = Some(Class::ALL.to_vec());
        assert!(matches!(agent::check(&s, "proof.ignore", &p, &Class::ALL), Verdict::Refuse(_)));
        assert!(s.run("proof.ignore", &p).is_err());
        assert_eq!(s.prefs.proof, before);
    }
    for p in [
        json!({"checkSpelling":false,"unknown":true}),
        json!({"checkSpelling":false,"dictionaryDir":null}),
        json!({"checkSpelling":false,"allowRemote":true}),
        json!({"languages":["en-CA",false]}),
        json!([]),
        json!(false),
    ] {
        let mut s = session();
        let before = s.prefs.proof.clone();
        s.agent = Some(vec![Class::Settings]);
        assert!(s.run("proof.set", &p).is_err(), "{p}");
        assert_eq!(s.prefs.proof, before);
    }
}
#[test]
fn process_status_and_owner_actions_matrix_never_becomes_permission() {
    let s = session();
    for p in [Value::Null, json!({})] {
        assert!(matches!(agent::check(&s, "ui.proofServer", &p, &[]), Verdict::Run));
    }
    for p in [
        json!({"action":"check"}),
        json!({"action":"download"}),
        json!({"action":"cancel"}),
        json!({"action":"start"}),
        json!({"action":"stop"}),
        json!({"action":null}),
        json!({"action":false}),
        json!({"action":{}}),
        json!({"unknown":"start"}),
        json!({"action":"","status":true}),
        json!([]),
        json!(false),
        json!(0),
        json!("status"),
    ] {
        assert!(matches!(agent::check(&s, "ui.proofServer", &p, &Class::ALL), Verdict::Refuse(_)), "{p}");
    }
    for p in [Value::Null, json!({}), json!({"path":"/bogus"})] {
        assert!(matches!(agent::check(&s, "ui.proofDictionaryFolder", &p, &Class::ALL), Verdict::Refuse(_)));
    }
}
#[test]
fn every_snapshot_setting_and_hostile_binding_shape_is_checked() {
    let mut s = session();
    draft(&mut s);
    let valid = correction(&s);
    for key in ["expectedText", "composeId", "mailboxOpening", "expectedSettings"] {
        for v in [None, Some(Value::Null), Some(json!(false)), Some(json!([])), Some(json!("bad"))] {
            let mut p = valid.clone();
            if let Some(v) = v {
                p[key] = v;
            } else {
                p.as_object_mut().unwrap().remove(key);
            }
            assert!(s.run("proof.change", &p).is_err(), "{key}: {p}");
            assert_eq!(s.doc().unwrap().0.plain(), "bad word");
        }
    }
    for (key, value) in settings_variants(&s) {
        let mut p = valid.clone();
        p["expectedSettings"][key] = value;
        assert!(s.run("proof.change", &p).is_err(), "snapshot {key}");
        let mut p = valid.clone();
        p["expectedSettings"][key] = Value::Null;
        assert!(s.run("proof.change", &p).is_err(), "null {key}");
        let mut p = valid.clone();
        p["expectedSettings"].as_object_mut().unwrap().remove(key);
        assert!(s.run("proof.change", &p).is_err(), "missing {key}");
    }
    for (key, v) in
        [("signature", json!(true)), ("signature", json!("false")), ("signatureId", Value::Null), ("from", Value::Null), ("to", json!(-1))]
    {
        let mut p = valid.clone();
        p[key] = v;
        assert!(s.run("proof.change", &p).is_err());
    }
    let mut p = valid.clone();
    p["expectedSettings"]["unknownCapability"] = json!(true);
    assert!(s.run("proof.change", &p).is_err());
    run(&mut s, "proof.change", valid);
    assert_eq!(s.doc().unwrap().0.plain(), "good word");
    // dictionaryDir is legitimately absent only in the empty-string serialized representation.
    let mut s = session();
    s.prefs.proof.dictionary_dir.clear();
    draft(&mut s);
    let p = correction(&s);
    run(&mut s, "proof.change", p);
}
#[test]
fn grammar_only_results_require_all_bindings_and_walk_is_not_reused() {
    let mut s = session();
    draft(&mut s);
    let good = grammar(&s);
    for key in ["expectedText", "expectedSettings", "composeId", "mailboxOpening"] {
        let mut bad = good.clone();
        bad.as_object_mut().unwrap().remove(key);
        assert!(s.run("review.spelling", &bad).is_err());
    }
    let answer = run(&mut s, "review.spelling", good.clone());
    assert_eq!(answer["total"], 1);
    let mut stale = good.clone();
    stale["expectedText"] = json!("bad changed word");
    assert!(s.run("review.spelling", &stale).is_err());
    // Any effective setting changes the cached walk; no synchronous check is needed for refusal.
    for (key, v) in settings_variants(&s) {
        let mut t = session();
        draft(&mut t);
        let g = grammar(&t);
        run(&mut t, "review.spelling", g);
        let mut raw = serde_json::to_value(&t.prefs.proof).unwrap();
        raw[key] = v;
        t.prefs.proof = serde_json::from_value(raw).unwrap();
        if key == "languages" {
            t.compose.as_mut().unwrap().proof_languages = Some(vec![Language::FrFr]);
        }
        assert!(t.run("proof.change", &json!({})).is_err(), "stale walk {key}");
        assert_eq!(t.doc().unwrap().0.plain(), "bad word");
    }
    let mut other = session();
    draft(&mut other);
    let g = grammar(&other);
    run(&mut other, "review.spelling", g);
    draft(&mut other);
    assert!(other.run("proof.change", &json!({})).is_err());
    run(&mut s, "proof.change", json!({}));
    assert_eq!(s.doc().unwrap().0.plain(), "good word");
}
#[test]
fn approval_is_keyed_to_raw_params_every_setting_and_opening() {
    let mut s = session();
    draft(&mut s);
    s.prefs.proof.personal = vec!["ExistingPrivateWordCanary".into()];
    let p = correction(&s);
    let what = agent::describe(&s, "proof.change", &p);
    let shown = Shown::new(&s, "proof.change", &p, &what).unwrap();
    assert!(shown.check(&s, "proof.change", &p).is_ok());
    for secret in ["PrivateWordCanary", "/nonexistent/reviewer-fixture", "bad word"] {
        assert!(!what.contains(secret));
        assert!(!format!("{shown:?}").contains(secret));
    }
    for key in ["expectedText", "expectedSettings", "mailboxOpening", "composeId", "from", "text"] {
        let mut changed = p.clone();
        changed[key] = json!("PrivateChangedCanary");
        assert!(shown.check(&s, "proof.change", &changed).is_err(), "raw {key}");
    }
    for (key, value) in settings_variants(&s) {
        let mut t = session();
        draft(&mut t);
        t.prefs.proof.personal = vec!["ExistingPrivateWordCanary".into()];
        let shown = Shown::new(&t, "proof.change", &p, &agent::describe(&t, "proof.change", &p)).unwrap();
        let mut raw = serde_json::to_value(&t.prefs.proof).unwrap();
        raw[key] = value;
        t.prefs.proof = serde_json::from_value(raw).unwrap();
        assert!(shown.check(&t, "proof.change", &p).is_err(), "approval setting {key}");
    }
    let mut reopened = session();
    run(&mut reopened, "file.new", json!({"sample":true}));
    draft(&mut reopened);
    assert!(shown.check(&reopened, "proof.change", &p).is_err());
    // A prior grant is not a capability: after revocation direct mutation still refuses.
    let p = json!({"word":"NewWord"});
    s.agent = Some(vec![Class::Settings]);
    assert!(matches!(agent::check(&s, "proof.addWord", &p, &[Class::Settings]), Verdict::Run));
    let shown = Shown::new(&s, "proof.addWord", &p, &agent::describe(&s, "proof.addWord", &p)).unwrap();
    s.agent = Some(vec![]);
    assert!(shown.check(&s, "proof.addWord", &p).is_ok());
    assert!(!matches!(agent::check(&s, "proof.addWord", &p, &[]), Verdict::Run));
    assert!(s.run("proof.addWord", &p).is_err());
}
#[test]
fn signature_permission_generation_and_source_mode_have_positive_controls() {
    let mut s = session();
    run(&mut s, "signature.set", json!({"name":"Review","text":"bad word"}));
    run(&mut s, "signature.open", json!({"name":"Review"}));
    let p = correction(&s);
    assert_eq!(agent::classify(&s, "proof.change", &p), Access::Owner(Class::Settings));
    assert!(matches!(agent::check(&s, "proof.change", &p, &[Class::Settings]), agent::Verdict::Refuse(_)));
    s.agent = Some(vec![]);
    assert!(s.run("proof.change", &p).is_err());
    s.agent = Some(vec![Class::Settings]);
    assert!(s.run("proof.change", &p).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), "bad word");
    s.agent = None;
    run(&mut s, "proof.change", p);
    assert_eq!(s.doc().unwrap().0.plain(), "good word");
    s.agent = None;
    run(&mut s, "signature.set", json!({"name":"Review","text":"bad word"}));
    let p = correction(&s);
    let shown = Shown::new(&s, "proof.change", &p, &agent::describe(&s, "proof.change", &p)).unwrap();
    run(&mut s, "signature.set", json!({"name":"Review","text":"bad word"}));
    assert!(shown.check(&s, "proof.change", &p).is_err());
    assert!(s.run("proof.change", &p).is_err());
    let current = correction(&s);
    run(&mut s, "proof.change", current);
    let mut t = session();
    run(&mut t, "signature.import", json!({"name":"Source","html":"<p>bad word</p>","assets":[]}));
    run(&mut t, "signature.open", json!({"name":"Source"}));
    let before = t.signature_edit.clone();
    for (id, p) in [("proof.change", correction(&t)), ("review.spelling", grammar(&t))] {
        assert!(t.run(id, &p).is_err());
        assert_eq!(t.signature_edit, before);
    }
}
#[test]
fn owner_draft_backstop_and_named_other_draft_target_are_not_bypassed() {
    let mut s = session();
    draft(&mut s);
    let owner = s.compose_id().unwrap();
    let owner_text = s.doc().unwrap().0.plain();
    let p = correction(&s);
    s.agent = Some(Class::ALL.to_vec());
    assert!(s.run("proof.change", &p).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), owner_text);
    run(&mut s, "mail.new", json!({"body":"bad word"}));
    let agent_id = s.all_composing().find(|c| c.id != owner).unwrap().id;
    assert!(s.show_compose(agent_id));
    let mut p = correction(&s);
    p["compose"] = json!(agent_id);
    assert!(s.show_compose(owner));
    run(&mut s, "proof.change", p);
    assert_eq!(s.composing_by_id(agent_id).unwrap().body.plain(), "good word");
    assert_eq!(s.composing_by_id(owner).unwrap().body.plain(), owner_text);
}
#[test]
fn private_settings_stay_out_of_unrelated_core_json_and_errors() {
    let mut s = session();
    draft(&mut s);
    s.prefs.proof.personal = vec!["PrivateWordCanary".into()];
    s.prefs.proof.ignored_rules = vec!["PRIVATE_RULE_CANARY".into()];
    s.prefs.proof.dictionary_dir = "/PrivatePathCanary".into();
    s.prefs.proof.grammar_url = "http://127.0.0.1:8081/PrivateUrlCanary".into();
    let canaries = ["PrivateWordCanary", "PRIVATE_RULE_CANARY", "PrivatePathCanary", "PrivateUrlCanary"];
    for (id, p) in [
        ("view.inspect", json!({})),
        ("review.wordCount", json!({})),
        ("proof.close", json!({})),
        ("compose.select", json!({"from":0,"to":3})),
        ("edit.copy", json!({})),
        ("view.mail", json!({})),
    ] {
        let result = run(&mut s, id, p).to_string();
        for c in canaries {
            assert!(!result.contains(c), "{id} leaked {c}");
        }
    }
    let p = correction(&s);
    for id in ["proof.change", "review.spelling"] {
        let what = agent::describe(&s, id, &p);
        let shown = Shown::new(&s, id, &p, &what);
        let debug = format!("{shown:?}");
        for c in canaries {
            assert!(!what.contains(c));
            assert!(!debug.contains(c));
        }
    }
    let mut bad = correction(&s);
    bad["mailboxOpening"] = Value::Null;
    let e = s.run("proof.change", &bad).unwrap_err();
    for c in canaries {
        assert!(!e.to_string().contains(c));
        assert!(!format!("{e:?}").contains(c));
    }
    let local = serde_json::to_string(&s.prefs).unwrap();
    for c in canaries {
        assert!(local.contains(c), "persistence positive {c}");
    }
}
#[test]
fn both_local_metadata_fields_are_removed_from_real_nonempty_handoffs() {
    let mut s = session();
    let a=run(&mut s,"account.add",json!({"email":"test@review.example","incoming":{"host":"imap.review.example"},"outgoing":{"host":"smtp.review.example","port":587,"security":"starttls"}}))["id"].as_u64().unwrap();
    run(&mut s, "signature.import", json!({"name":"ReviewHtml","html":"<p>signature fixture</p>","assets":[]}));
    run(&mut s, "signature.defaults", json!({"account":a,"new":"ReviewHtml"}));
    run(&mut s, "sync.waitBeforeSending", json!({"seconds":0}));
    run(&mut s, "mail.new", json!({"account":a,"to":"other@review.example","body":"real body"}));
    run(&mut s, "compose.set", json!({"proofLanguages":["fr-CA","en-US"]}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    let original = s.mailbox.message(draft).unwrap().clone();
    assert!(original.draft_signature.is_some());
    assert!(original.proof_languages.is_some());
    // No direct helper assertion: privacy is proved at the actual queued request boundary.
    s.mailbox.queued.push(Queued::PlaceMessage { account: a, message: draft, marker: "review-placement".into(), copy: true, from: None });
    let request = mailcraft_engine::cmd::account::sync_request(&s, a).unwrap();
    assert_eq!(request.places.len(), 1);
    assert_clean(&request.places[0].message);
    assert_eq!(s.mailbox.message(draft).unwrap(), &original);
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    let queued = s.mailbox.message(id).unwrap().clone();
    assert!(s.mailbox.message(id).unwrap().draft_signature.is_some());
    assert_eq!(s.mailbox.message(id).unwrap().proof_languages, Some(vec![Language::FrCa, Language::EnUs]));
    let request = mailcraft_engine::cmd::account::sync_request(&s, a).unwrap();
    assert_eq!(request.outbox.len(), 1);
    assert_clean(&request.outbox[0]);
    let request_json = run(&mut s, "sync.request", json!({"account":a}));
    assert_eq!(request_json["outbox"].as_array().unwrap().len(), 1);
    let text = request_json.to_string();
    assert!(!text.contains("proofLanguages"));
    assert!(!text.contains("draftSignature"));
    assert_eq!(s.mailbox.message(id).unwrap(), &queued); // Local owner copy is not edited to sanitize a request.
}
fn assert_clean(m: &Message) {
    assert!(m.proof_languages.is_none(), "proof languages escaped in Message");
    assert!(m.draft_signature.is_none(), "signature snapshot escaped in Message");
}
