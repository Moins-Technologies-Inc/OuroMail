// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Agent gate classification, approval binding, and fail-closed tests for `watch.*` (D2 A).

use mailcraft_model::Mailbox;
use serde_json::{Value, json};

use crate::Session;
use crate::agent::bind::{Object, Shown, object};
use crate::agent::{Access, Class, Verdict, access, check, classify, describe};

fn session() -> Session {
    Session::at(Mailbox::with_local_account("Owner", "owner@example.org"), 1_700_000_000, 0)
}

#[test]
fn watch_commands_match_d2a_classification_matrix() {
    let s = session();
    // Read + ack are SAFE
    for id in ["watch.list", "watch.events"] {
        assert_eq!(access(id), Some(Access::Safe), "{id} must be Access::Safe");
        assert_eq!(classify(&s, id, &json!({})), Access::Safe, "{id}");
        assert_eq!(check(&s, id, &json!({}), &[]), Verdict::Run, "{id} must run without --allow");
    }
    // Mutating rule commands are SETTINGS (Access::Owner(Class::Settings))
    let sample_params = [
        ("watch.add", json!({"id": "billing", "label": "Billing", "fromContains": ["billing@acme.example"], "exportDir": "billing/invoices"})),
        ("watch.update", json!({"id": "billing", "label": "Billing Updated", "exportDir": "billing/v2"})),
        ("watch.done", json!({"id": "billing"})),
        ("watch.remove", json!({"id": "billing", "pruneEvents": true})),
    ];
    for (id, params) in &sample_params {
        assert_eq!(access(id), Some(Access::Owner(Class::Settings)), "{id} must be SETTINGS");
        assert_eq!(classify(&s, id, params), Access::Owner(Class::Settings), "{id}");
        assert_eq!(object(id), Some(Object::Watch), "{id} must bind as Object::Watch");
        assert!(matches!(check(&s, id, params, &[]), Verdict::Ask(Class::Settings, _)), "{id} must ask without Settings");
        assert_eq!(check(&s, id, params, &[Class::Settings]), Verdict::Run, "{id} must run with Settings");
        // Unrelated classes never grant Settings
        assert!(
            matches!(
                check(&s, id, params, &[Class::Send, Class::Delete, Class::Accounts, Class::Mailbox, Class::Input]),
                Verdict::Ask(Class::Settings, _)
            ),
            "{id} must not be unlocked by non-Settings classes"
        );
    }
    // Webhook / host config commands are NEVER available to agents
    for forbidden in ["watch.webhook", "watch.setWebhook", "watch.config", "watch.exportRoot"] {
        assert_eq!(access(forbidden), None, "{forbidden} must not be classified");
        assert_eq!(classify(&s, forbidden, &json!({})), Access::Never, "{forbidden}");
        assert_eq!(object(forbidden), None, "{forbidden} must have no bind object");
        assert!(matches!(check(&s, forbidden, &json!({}), &Class::ALL), Verdict::Refuse(_)), "{forbidden} must be refused");
    }
}

#[test]
fn watch_describe_shows_id_label_and_export_dir_clearly() {
    let mut s = session();
    let add_params = json!({
        "id": "acme-bills",
        "label": "Acme Billing",
        "fromContains": ["billing@acme.example"],
        "exportDir": "finance/acme",
        "retroactive": false
    });
    let Verdict::Ask(Class::Settings, add_desc) = check(&s, "watch.add", &add_params, &[]) else {
        panic!("expected Ask for watch.add");
    };
    assert!(add_desc.contains("Acme Billing"), "missing label in: {add_desc}");
    assert!(add_desc.contains("acme-bills"), "missing id in: {add_desc}");
    assert!(add_desc.contains("finance/acme"), "missing exportDir in: {add_desc}");

    s.run("watch.add", &add_params).unwrap();

    let upd_params = json!({"id": "acme-bills", "exportDir": "finance/archived"});
    let upd_desc = describe(&s, "watch.update", &upd_params);
    assert!(upd_desc.contains("acme-bills"), "missing id in: {upd_desc}");
    assert!(upd_desc.contains("Acme Billing"), "missing label in: {upd_desc}");
    assert!(upd_desc.contains("finance/archived"), "missing new exportDir in: {upd_desc}");

    let done_desc = describe(&s, "watch.done", &json!({"id": "acme-bills"}));
    assert!(done_desc.contains("acme-bills") && done_desc.contains("Acme Billing"), "{done_desc}");

    let rem_desc = describe(&s, "watch.remove", &json!({"id": "acme-bills", "pruneEvents": true}));
    assert!(rem_desc.contains("acme-bills") && rem_desc.contains("Acme Billing"), "{rem_desc}");
}

#[test]
fn watch_gate_refuses_webhook_params_and_hostile_export_dirs() {
    let s = session();
    let hostile: &[(&str, Value)] = &[
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "webhookUrl": "http://evil.example"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "webhookSecret": "s3cr3t"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "exportRoot": "/etc"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "path": "/etc/passwd"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "exportDir": "../escape"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "exportDir": "/etc/passwd"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "exportDir": "CON"})),
        ("watch.update", json!({"id": "r1", "exportDir": "../../pwn"})),
        ("watch.update", json!({"id": "r1", "webhookUrl": "https://attacker.example"})),
        ("watch.done", json!({"id": "r1", "webhookUrl": "https://attacker.example"})),
        ("watch.remove", json!({"id": "r1", "path": "/tmp/x"})),
    ];
    for (id, params) in hostile {
        assert!(matches!(check(&s, id, params, &[]), Verdict::Refuse(_)), "{id} with {params} must be refused before asking");
        assert!(
            matches!(check(&s, id, params, &[Class::Settings]), Verdict::Refuse(_)),
            "{id} with {params} must be refused even with Settings grant"
        );
    }
}

#[test]
fn watch_shown_binding_fails_closed_on_rule_change_param_change_or_mailbox_swap() {
    let mut s = session();
    s.run(
        "watch.add",
        &json!({
            "id": "legal",
            "label": "Legal Notices",
            "fromContains": ["legal@example.org"],
            "retroactive": false
        }),
    )
    .unwrap();

    let params = json!({"id": "legal", "exportDir": "legal/docs"});
    let Verdict::Ask(Class::Settings, what) = check(&s, "watch.update", &params, &[]) else {
        panic!("expected Ask");
    };
    let shown = Shown::new(&s, "watch.update", &params, &what).expect("Shown::new must succeed for watch.update");
    assert_eq!(shown.object(), Object::Watch);
    assert!(shown.check(&s, "watch.update", &params).is_ok());

    // Changing params (e.g. swapping exportDir) must fail closed.
    let swapped = json!({"id": "legal", "exportDir": "other/dir"});
    assert!(shown.check(&s, "watch.update", &swapped).is_err(), "swapped exportDir must fail Shown::check");

    // Mutating the underlying watch rule while dialog is up must fail closed (even if label stays same).
    s.watch_state_mut().rule_mut("legal").unwrap().from_contains.push("extra@example.org".into());
    assert!(shown.check(&s, "watch.update", &params).is_err(), "mutated rule must fail Shown::check");

    // Fresh Shown, then mailbox replacement (File > Open) must fail closed.
    let Verdict::Ask(Class::Settings, what2) = check(&s, "watch.done", &json!({"id": "legal"}), &[]) else {
        panic!("expected Ask");
    };
    let shown2 = Shown::new(&s, "watch.done", &json!({"id": "legal"}), &what2).unwrap();
    assert!(shown2.check(&s, "watch.done", &json!({"id": "legal"})).is_ok());
    s.replace_mailbox(Mailbox::with_local_account("Other", "other@example.org"), None);
    assert!(shown2.check(&s, "watch.done", &json!({"id": "legal"})).is_err(), "mailbox swap must fail Shown::check");
}

#[test]
fn sec1_describe_discloses_all_watch_add_and_update_scope_fields_and_active_export_dir() {
    let mut s = session();
    // watch.add with explicit scope fields
    let add_explicit = json!({
        "id": "billing",
        "label": "Billing",
        "account": "work@co.example",
        "folder": "sent",
        "fromContains": ["billing@acme.example"],
        "subjectContains": ["Invoice"],
        "matchMode": "all",
        "trackThreads": false,
        "exportDir": "finance/billing",
        "retroactive": false
    });
    let add_desc = describe(&s, "watch.add", &add_explicit);
    for needle in ["billing", "Billing", "work@co.example", "sent", "all", "off", "billing@acme.example", "Invoice", "finance/billing"] {
        assert!(add_desc.contains(needle), "watch.add describe missing `{needle}`: {add_desc}");
    }

    // watch.add with default account/folder/exportDir explicitly discloses defaults
    let add_default = json!({
        "label": "Simple Watch",
        "fromContains": ["alerts@acme.example"],
        "retroactive": false
    });
    let def_desc = describe(&s, "watch.add", &add_default);
    for needle in ["simple-watch", "Simple Watch", "all accounts", "inbox", "any", "on", "no export"] {
        assert!(def_desc.contains(needle), "watch.add default describe missing `{needle}`: {def_desc}");
    }

    // Create rule with exportDir, then widen it via watch.update WITHOUT naming exportDir
    s.run("watch.add", &add_explicit).unwrap();
    let widen = json!({
        "id": "billing",
        "account": null,
        "folder": "junk",
        "fromContains": ["@"],
        "subjectContains": ["secret"],
        "matchMode": "any",
        "trackThreads": true
    });
    let Verdict::Ask(Class::Settings, upd_desc) = check(&s, "watch.update", &widen, &[]) else {
        panic!("expected Ask for watch.update");
    };
    for needle in ["billing", "Billing", "all accounts", "junk", "@", "secret", "any", "on", "finance/billing"] {
        assert!(upd_desc.contains(needle), "watch.update describe hid `{needle}`: {upd_desc}");
    }

    // R2-SEC-NB-2 / DM04: watch.done and watch.remove must disclose id, label, and active exportDir (plus prune on remove)
    let Verdict::Ask(Class::Settings, done_desc) = check(&s, "watch.done", &json!({"id": "billing"}), &[]) else {
        panic!("expected Ask for watch.done");
    };
    for needle in ["billing", "Billing", "finance/billing"] {
        assert!(done_desc.contains(needle), "watch.done describe hid `{needle}`: {done_desc}");
    }
    let Verdict::Ask(Class::Settings, rm_desc) = check(&s, "watch.remove", &json!({"id": "billing", "pruneEvents": true}), &[]) else {
        panic!("expected Ask for watch.remove");
    };
    for needle in ["billing", "Billing", "finance/billing", "prune"] {
        assert!(rm_desc.contains(needle), "watch.remove describe hid `{needle}`: {rm_desc}");
    }
}

#[test]
fn sec2_describe_strips_bidi_ignorable_escapes_quotes_and_bounds_length_under_max_question() {
    let mut s = session();
    let hostile_label = "Acme\u{202E}gnilliB\u{2066}X\u{200F}\u{2028}line2\u{2029}line3\u{FE0F} \"forged\" `tick`";
    let hostile_pat = "pay\u{202E}@evil\u{2028}\"exportDir\"";
    let add_hostile = json!({
        "id": "bidi-test",
        "label": hostile_label,
        "fromContains": [hostile_pat],
        "exportDir": "sensitive/dir",
        "retroactive": false
    });
    let Verdict::Ask(Class::Settings, desc) = check(&s, "watch.add", &add_hostile, &[]) else {
        panic!("expected Ask for hostile-label watch.add");
    };
    for forbidden in ['\u{202E}', '\u{2066}', '\u{200F}', '\u{2028}', '\u{2029}', '\u{FE0F}', '"', '`'] {
        assert!(!desc.contains(forbidden), "forbidden char U+{:04X} leaked into describe: {desc:?}", forbidden as u32);
    }
    assert!(desc.contains("sensitive/dir"), "exportDir must stay visible: {desc}");
    assert!(desc.contains("bidi-test"), "id must stay visible: {desc}");

    // Max-cap rule (64 x 256-char patterns in BOTH from and subject + 200-char label + 64-char id + 128-char exportDir)
    let long_id = "r".repeat(64);
    let long_label = "L".repeat(200);
    let long_export = format!("{}/{}/{}", "a".repeat(40), "b".repeat(40), "c".repeat(46));
    assert_eq!(long_export.len(), 128);
    let from_64: Vec<String> = (0..64).map(|i| format!("f{i:02}-{}", "x".repeat(252))).collect();
    let subj_64: Vec<String> = (0..64).map(|i| format!("s{i:02}-{}", "y".repeat(252))).collect();
    let max_add = json!({
        "id": long_id,
        "label": long_label,
        "account": format!("{}@example.org", "u".repeat(200)),
        "folder": "sent",
        "fromContains": from_64,
        "subjectContains": subj_64,
        "matchMode": "all",
        "trackThreads": false,
        "exportDir": long_export,
        "notifyRetroactive": true,
        "retroactive": false
    });
    let Verdict::Ask(Class::Settings, max_desc) = check(&s, "watch.add", &max_add, &[]) else {
        panic!("max-cap valid watch.add must stay Ask, not Refuse due to MAX_QUESTION");
    };
    let len = max_desc.chars().count();
    assert!(len <= 700, "watch.add max-cap describe too long ({len} chars > 700): {max_desc}");
    assert!(max_desc.contains(&long_id), "max-cap watch.add must show full id");
    assert!(max_desc.contains(&long_export), "max-cap watch.add must show full exportDir");
    assert!(max_desc.contains("+61 more"), "max-cap watch.add must show overflow count: {max_desc}");

    s.run("watch.add", &max_add).unwrap();
    let max_upd = json!({
        "id": long_id,
        "label": "N".repeat(200),
        "status": "done",
        "account": format!("{}@other.org", "v".repeat(200)),
        "folder": "junk",
        "fromContains": (0..64).map(|i| format!("g{i:02}-{}", "z".repeat(252))).collect::<Vec<_>>(),
        "subjectContains": (0..64).map(|i| format!("t{i:02}-{}", "w".repeat(252))).collect::<Vec<_>>(),
        "matchMode": "any",
        "trackThreads": true
    });
    let Verdict::Ask(Class::Settings, upd_max_desc) = check(&s, "watch.update", &max_upd, &[]) else {
        panic!("max-cap valid watch.update must stay Ask, not Refuse due to MAX_QUESTION");
    };
    let ulen = upd_max_desc.chars().count();
    assert!(ulen <= 700, "watch.update max-cap describe too long ({ulen} chars > 700): {upd_max_desc}");
    assert!(upd_max_desc.contains(&long_id));
    assert!(upd_max_desc.contains(&long_export), "watch.update must still show active exportDir");
}

#[test]
fn sec3_gate_refuses_null_missing_required_nested_smuggling_and_wrong_types_before_asking() {
    let s = session();
    let invalid: &[(&str, Value)] = &[
        ("watch.add", json!(null)),
        ("watch.add", json!([])),
        ("watch.add", json!({})),
        ("watch.add", json!({"label": "Missing Patterns"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "account": {"webhookUrl": "https://evil.example"}})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "folder": {"exportRoot": "/etc"}})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "matchMode": "bogus"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "trackThreads": "yes"})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "retroactiveLimit": 999})),
        ("watch.add", json!({"label": "X", "fromContains": ["a@b"], "retroactiveWindowDays": 0})),
        ("watch.add", json!({"label": "X", "fromContains": [123]})),
        ("watch.update", json!(null)),
        ("watch.update", json!({})),
        ("watch.update", json!({"id": "r1", "label": null})),
        ("watch.update", json!({"id": "r1", "status": "bogus"})),
        ("watch.update", json!({"id": "r1", "trackThreads": "yes"})),
        ("watch.update", json!({"id": "r1", "account": {"webhookUrl": "https://evil.example"}})),
        ("watch.update", json!({"id": "r1", "folder": {"exportRoot": "/etc"}})),
        ("watch.update", json!({"id": "r1", "fromContains": "not-an-array"})),
        ("watch.update", json!({"id": "r1", "fromContains": [], "subjectContains": []})),
        ("watch.done", json!(null)),
        ("watch.done", json!({})),
        ("watch.done", json!({"id": 42})),
        ("watch.remove", json!(null)),
        ("watch.remove", json!({})),
        ("watch.remove", json!({"id": "r1", "pruneEvents": "yes"})),
    ];
    for (id, params) in invalid {
        assert!(matches!(check(&s, id, params, &[]), Verdict::Refuse(_)), "{id} with {params} must Refuse before asking");
        assert!(matches!(check(&s, id, params, &[Class::Settings]), Verdict::Refuse(_)), "{id} with {params} must Refuse even with Settings");
    }
}

#[test]
fn sec7_sm05_and_sm07_shown_binding_pins_opening_and_params_independently() {
    // Kill SM05: replace_mailbox then restore byte-identical WatchState (same target, ruleCount, what)
    // so ONLY `opening` changed.
    let mut s = session();
    s.run(
        "watch.add",
        &json!({
            "id": "pin-open",
            "label": "Pin Opening",
            "fromContains": ["a@example.org"],
            "retroactive": false
        }),
    )
    .unwrap();
    let done_params = json!({"id": "pin-open"});
    let Verdict::Ask(Class::Settings, what) = check(&s, "watch.done", &done_params, &[]) else {
        panic!("expected Ask");
    };
    let shown = Shown::new(&s, "watch.done", &done_params, &what).unwrap();
    let cloned_watch = s.watch_state().clone();
    let prev_sel = s.sel.clone();
    let prev_view = s.view.clone();
    s.replace_mailbox(Mailbox::with_local_account("Owner", "owner@example.org"), None);
    *s.watch_state_mut() = cloned_watch;
    s.sel = prev_sel;
    s.view = prev_view;
    assert_eq!(describe(&s, "watch.done", &done_params), what, "control: description is identical");
    assert!(
        shown.check(&s, "watch.done", &done_params).is_err(),
        "SM05: opening increment alone must fail Shown::check even with identical WatchState"
    );

    // Kill SM07: two watch.add params with identical describe() output (differing only in retroactive)
    let p1 = json!({
        "id": "pin-params",
        "label": "Pin Params",
        "fromContains": ["a@example.org"],
        "retroactive": false
    });
    let p2 = json!({
        "id": "pin-params",
        "label": "Pin Params",
        "fromContains": ["a@example.org"],
        "retroactive": true,
        "retroactiveLimit": 500
    });
    let Verdict::Ask(Class::Settings, w1) = check(&s, "watch.add", &p1, &[]) else {
        panic!("expected Ask");
    };
    let w2 = describe(&s, "watch.add", &p2);
    assert_eq!(w1, w2, "control: p1 and p2 must have identical describe() so only params pin catches drift");
    let shown_p = Shown::new(&s, "watch.add", &p1, &w1).unwrap();
    assert!(shown_p.check(&s, "watch.add", &p1).is_ok());
    assert!(shown_p.check(&s, "watch.add", &p2).is_err(), "SM07: param drift with identical description must fail Shown::check");
}
