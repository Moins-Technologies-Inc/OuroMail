// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_engine::{Session, sample};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/proof-fixture".into();
    s
}
fn draft(s: &mut Session) {
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"body":"the documet"})).unwrap();
}
fn settings(s: &mut Session) -> Value {
    s.run("proof.status", &json!({})).unwrap()["settings"].clone()
}
fn correction(s: &mut Session) -> Value {
    let expected = s.doc().unwrap().0.plain();
    let prefs = settings(s);
    json!({"from":4,"to":11,"text":"document","expectedText":expected,
      "composeId":s.compose_id(),"mailboxOpening":s.openings(),"expectedSettings":prefs})
}
#[test]
fn all_twelve_commands_are_real_and_enabled() {
    let mut s = session();
    draft(&mut s);
    for (id, params) in [
        ("proof.status", json!({})),
        ("proof.set", json!({"dictionaryDir":"/nonexistent/proof-fixture"})),
        ("proof.check", json!({})),
        ("proof.suggest", json!({"word":"documet"})),
        ("proof.addWord", json!({"word":"SyntheticWord"})),
        ("proof.removeWord", json!({"word":"SyntheticWord"})),
        ("proof.ignoreRule", json!({"rule":"SYNTHETIC_RULE"})),
        ("proof.forgetRules", json!({})),
        ("review.spelling", json!({})),
        ("proof.ignore", json!({})),
        ("proof.close", json!({})),
    ] {
        s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    let params = correction(&mut s);
    s.run("proof.change", &params).unwrap();
    assert_eq!(s.doc().unwrap().0.plain(), "the document");
}
#[test]
fn strict_settings_are_atomic_even_for_unknown_and_unsafe_fields() {
    let mut s = session();
    let before = settings(&mut s);
    for value in [
        json!({"grammarUrl":true}),
        json!({"dictionaryDir":3}),
        json!({"allowRemote":true}),
        json!({"languages":vec!["en-CA";33]}),
        json!({"unknownCapability":true}),
        json!({"personal":["injected"]}),
    ] {
        let mut bad = value.clone();
        bad["checkSpelling"] = json!(false);
        assert!(s.run("proof.set", &bad).is_err(), "{bad}");
        assert_eq!(settings(&mut s), before, "{bad}");
    }
}
#[test]
fn named_corrections_require_every_snapshot_and_reject_wrong_types() {
    let mut s = session();
    draft(&mut s);
    let valid = correction(&mut s);
    for key in ["expectedText", "composeId", "mailboxOpening", "expectedSettings"] {
        for replacement in [None, Some(json!(null)), Some(json!("wrong"))] {
            let mut params = valid.clone();
            if let Some(v) = replacement {
                params[key] = v;
            } else {
                params.as_object_mut().unwrap().remove(key);
            }
            assert!(s.run("proof.change", &params).is_err(), "{params}");
            assert_eq!(s.doc().unwrap().0.plain(), "the documet");
        }
    }
    let mut late = valid.clone();
    late["mailboxOpening"] = json!(u64::MAX);
    assert!(s.run("proof.change", &late).is_err());
    s.run("proof.addWord", &json!({"word":"SyntheticWord"})).unwrap();
    assert!(s.run("proof.change", &valid).is_err(), "settings changed with same text");
    let current = correction(&mut s);
    s.run("proof.change", &current).unwrap();
}
#[test]
fn supplied_grammar_alone_requires_complete_binding() {
    let mut s = session();
    draft(&mut s);
    let mut valid = correction(&mut s);
    for k in ["from", "to", "text"] {
        valid.as_object_mut().unwrap().remove(k);
    }
    valid["grammar"] = json!([{"start":4,"end":11,"kind":"grammar","suggestions":["document"]}]);
    valid["again"] = json!(true);
    for key in ["expectedText", "composeId", "mailboxOpening", "expectedSettings"] {
        let mut bad = valid.clone();
        bad.as_object_mut().unwrap().remove(key);
        assert!(s.run("review.spelling", &bad).is_err(), "missing {key}");
    }
    assert!(s.run("review.spelling", &valid).is_ok());
}
#[test]
fn no_agent_grant_operates_processes_or_browses() {
    use mailcraft_engine::agent::{self, Access};
    let s = session();
    for action in [json!("start"), json!("download"), json!(null), json!({}), json!(false)] {
        assert_eq!(agent::classify(&s, "ui.proofServer", &json!({"action":action})), Access::Never);
    }
    assert_eq!(agent::classify(&s, "ui.proofDictionaryFolder", &json!({})), Access::Never);
}
#[test]
fn settings_direct_dispatch_never_bypasses_grant() {
    let mut s = session();
    draft(&mut s);
    let before = settings(&mut s);
    s.agent = Some(vec![]);
    for (id, params) in [
        ("proof.set", json!({"checkSpelling":false})),
        ("proof.addWord", json!({"word":"Name"})),
        ("proof.ignore", json!({"rule":"RULE"})),
        ("proof.ignoreRule", json!({"rule":"RULE"})),
    ] {
        assert!(s.run(id, &params).is_err(), "{id}");
    }
    s.agent = None;
    assert_eq!(settings(&mut s), before);
}

#[test]
fn proof_status_is_cached_and_never_loads_dictionaries() {
    let mut s = session();
    let dir = std::env::temp_dir().join(format!("proof-status-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("en_CA.dic"), "2\nthe\ndocument\n").unwrap();
    s.run("proof.set", &json!({"dictionaryDir":dir.to_string_lossy(),"languages":["en-CA"]})).unwrap();
    let status = s.run("proof.status", &json!({})).unwrap();
    assert_eq!(status["loaded"], false);
    assert!(s.proof.read.is_empty());
    draft(&mut s);
    let checked = s.run("proof.check", &json!({"text":"document"})).unwrap();
    assert_eq!(checked["loaded"], true);
    // Status doesn't touch the dictionary even after the fixture is removed.
    std::fs::remove_dir_all(&dir).unwrap();
    let cached = s.run("proof.status", &json!({})).unwrap();
    assert_eq!(cached["loaded"], true);
}
#[test]
fn all_four_dictionary_variants_are_independent_and_union_is_accept_any() {
    let dir = std::env::temp_dir().join(format!("proof-four-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rows = [("en-CA", "en_CA", "maple"), ("fr-CA", "fr_CA", "courriel"), ("en-US", "en_US", "color"), ("fr-FR", "fr_FR", "hexagone")];
    for (_, file, word) in rows {
        std::fs::write(dir.join(format!("{file}.dic")), format!("1\n{word}\n")).unwrap();
        std::fs::write(dir.join(format!("{file}.aff")), "SET UTF-8\n").unwrap();
    }
    let mut s = session();
    for (code, _, word) in rows {
        s.run("proof.set", &json!({"dictionaryDir":dir.to_string_lossy(),"languages":[code]})).unwrap();
        draft(&mut s);
        // Open a new draft after each default change; old drafts deliberately retain their choices.
        let answer = s.run("proof.check", &json!({"text":"maple courriel color hexagone"})).unwrap();
        assert_eq!(answer["languages"], json!([code]));
        let text = answer["text"].as_str().unwrap();
        let wrong: Vec<&str> = answer["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| &text[d["span"]["start"].as_u64().unwrap() as usize..d["span"]["end"].as_u64().unwrap() as usize])
            .collect();
        assert_eq!(wrong.len(), 3);
        assert!(!wrong.contains(&word));
        let suggestions = s.run("proof.suggest", &json!({"word":format!("{word}x")})).unwrap();
        assert!(suggestions["suggestions"].as_array().unwrap().contains(&json!(word)), "{code}: {suggestions}");
    }
    s.run("compose.set", &json!({"proofLanguages":["en-CA","fr-CA","en-US","fr-FR"]})).unwrap();
    let answer = s.run("proof.check", &json!({"text":"maple courriel color hexagone"})).unwrap();
    assert!(answer["diagnostics"].as_array().unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn approval_pins_params_settings_opening_and_signature_generation() {
    use mailcraft_engine::agent::bind::Shown;
    let mut s = session();
    let params = json!({"checkSpelling":false});
    let what = mailcraft_engine::agent::describe(&s, "proof.set", &params);
    let shown = Shown::new(&s, "proof.set", &params, &what).unwrap();
    assert!(shown.check(&s, "proof.set", &params).is_ok());
    assert!(shown.check(&s, "proof.set", &json!({"checkSpelling":true})).is_err());
    s.run("proof.addWord", &json!({"word":"DifferentWord"})).unwrap();
    assert!(shown.check(&s, "proof.set", &params).is_err());
    let what = mailcraft_engine::agent::describe(&s, "proof.set", &params);
    let shown = Shown::new(&s, "proof.set", &params, &what).unwrap();
    s.run("file.new", &json!({})).unwrap();
    assert!(shown.check(&s, "proof.set", &params).is_err());
}
#[test]
fn authored_html_signature_cannot_be_changed_as_hidden_prose() {
    let mut s = session();
    s.run("signature.import", &json!({"name":"Source","html":"<b>the documet</b>","assets":[]})).unwrap();
    s.run("signature.open", &json!({"name":"Source"})).unwrap();
    let snapshot = s.doc().unwrap().0.plain();
    let prefs = settings(&mut s);
    let params = json!({"signature":true,"signatureId":s.signature_id(),"expectedText":snapshot,"mailboxOpening":s.openings(),"expectedSettings":prefs,"from":4,"to":11,"text":"document"});
    assert!(s.run("review.spelling", &json!({})).is_err());
    assert!(s.run("proof.change", &params).is_err());
    assert_eq!(s.doc().unwrap().0.plain(), snapshot);
}

#[test]
fn same_text_reopened_mailbox_refuses_old_snapshot_even_with_current_editor_id() {
    let mut s = session();
    draft(&mut s);
    let old = correction(&mut s);
    let old_opening = s.openings();
    s.run("file.new", &json!({"sample":true})).unwrap();
    draft(&mut s);
    let mut stale = correction(&mut s);
    stale["mailboxOpening"] = json!(old_opening);
    assert_eq!(stale["expectedText"], old["expectedText"]);
    assert!(s.run("proof.change", &stale).is_err());
    let current = correction(&mut s);
    s.run("proof.change", &current).unwrap();
}
#[test]
fn signature_generation_is_pinned_by_both_approval_and_named_correction() {
    use mailcraft_engine::agent::bind::Shown;
    let mut s = session();
    s.run("signature.set", &json!({"name":"Same","text":"the documet"})).unwrap();
    s.run("signature.open", &json!({"name":"Same"})).unwrap();
    let generation = s.signature_id().unwrap();
    let prefs = settings(&mut s);
    let params = json!({"signature":true,"signatureId":generation,"mailboxOpening":s.openings(),"expectedSettings":prefs,"expectedText":s.doc().unwrap().0.plain(),"from":4,"to":11,"text":"document"});
    let what = mailcraft_engine::agent::describe(&s, "proof.change", &params);
    let shown = Shown::new(&s, "proof.change", &params, &what).unwrap();
    let before = s.signature_edit.clone().unwrap();
    s.run("signature.set", &json!({"name":"Same","text":"the documet"})).unwrap();
    let after = s.signature_edit.as_ref().unwrap();
    assert_ne!(after.generation, before.generation);
    assert_eq!(after.signature, before.signature);
    assert_eq!(after.body, before.body);
    assert!(shown.check(&s, "proof.change", &params).is_err());
    assert!(s.run("proof.change", &params).is_err());
}
#[test]
fn proofing_debug_redacts_private_settings_and_checked_words() {
    let mut s = session();
    draft(&mut s);
    let canary = "PrivateProofCanary";
    s.prefs.proof.personal.push(canary.into());
    s.prefs.proof.ignored_rules.push(canary.into());
    s.prefs.proof.dictionary_dir = canary.into();
    s.prefs.proof.grammar_url = format!("http://127.0.0.1:8081/{canary}");
    let span = mailcraft_model::proof::Span::of(canary, 0, canary.len()).unwrap();
    let mut diagnostic = mailcraft_model::proof::Diagnostic::new(span, mailcraft_model::proof::Kind::Spelling, mailcraft_model::proof::Source::Local);
    diagnostic.message = canary.into();
    diagnostic.suggestions = vec![canary.into()];
    diagnostic.rule = Some(canary.into());
    s.proof.bind_settings(&s.prefs.proof);
    s.proof.start(canary, vec![diagnostic]);
    assert!(!format!("{:?}", s.proof).contains(canary));
    assert!(!format!("{:?}", s.proof.current_walk(canary).unwrap()).contains(canary));
}
#[test]
fn hostile_rule_and_provider_identity_variants_are_never_permissions() {
    use mailcraft_engine::agent::{self, Access, Class};
    let mut s = session();
    draft(&mut s);
    let valid = correction(&mut s);
    for bad in [Value::Null, json!(false), json!(0), json!([]), json!({})] {
        let params = json!({"rule":bad});
        assert_eq!(agent::classify(&s, "proof.ignore", &params), Access::Never);
        s.agent = Some(Class::ALL.to_vec());
        assert!(s.run("proof.ignore", &params).is_err());
        s.agent = None;
    }
    for (field, value) in [
        ("signature", json!("true")),
        ("signature", json!(true)),
        ("signatureId", json!(1)),
        ("from", Value::Null),
        ("to", Value::Null),
        ("expectedSettings", json!({})),
    ] {
        let mut params = valid.clone();
        params[field] = value;
        assert!(s.run("proof.change", &params).is_err(), "{params}");
        assert_eq!(s.doc().unwrap().0.plain(), "the documet");
    }
    for params in [json!(false), json!([]), json!({"unknownAction":"start"}), json!({"status":true})] {
        assert_eq!(agent::classify(&s, "ui.proofServer", &params), Access::Never);
    }
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
#[test]
fn proof_approval_description_and_debug_do_not_print_binding_only_snapshots() {
    use mailcraft_engine::agent::{self, bind::Shown};
    let mut s = session();
    draft(&mut s);
    let canary = "PrivateApprovalCanary";
    let mut params = correction(&mut s);
    params["expectedText"] = json!(canary.repeat(1000));
    params["expectedSettings"]["personal"] = json!([canary]);
    let what = agent::describe(&s, "proof.change", &params);
    assert!(!what.contains(canary), "approval describes the action, not the private snapshot");
    let shown = Shown::new(&s, "proof.change", &params, &what).unwrap();
    assert!(!format!("{shown:?}").contains(canary));
    let mut other = params.clone();
    other["expectedText"] = json!("another snapshot");
    assert!(shown.check(&s, "proof.change", &other).is_err(), "the omitted display fields are still bound");
}
