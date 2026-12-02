// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for `signature.importOutlook` (SIGIMPORT-P3): NEVER agent gate, happy-path HTML/PNG +
//! plain-text fallback, `keepBoth`/`replace`/`skip` conflict handling, atomic dirty open-signature
//! editor guard, atomic bad-item rollback, Microsoft 365 account eligibility, opt-in defaults
//! (including `keepBoth` rename resolution), typed `OutlookImportError` code mapping, and atomic
//! single-step undo/redo.

use std::collections::HashSet;

use mailcraft_html::ImageSourceError;
use mailcraft_mime_model::outlook_signature::{MAX_RAW_HTML, OutlookImportError};
use mailcraft_model::signature::{MAX_TEXT, Signature};
use mailcraft_model::{Account, AccountKind, Directory, Id, Mailbox, OAuth, OAuthProvider};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::agent::{self, Access, Class, Verdict};
use crate::cmd::outlook_signature::{
    ConflictPolicy, ImportBatchError, MAX_IMPORT_ITEMS, MAX_NAME_BYTES, OutlookImportCode, error_code, is_eligible_account, parse_cmd_error,
};
use crate::{Session, sample};

/// Valid 1x1 transparent PNG (67 bytes).
const PNG_1X1_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn now() -> i64 {
    DateTime::new(Date::new(2026, 11, 30).unwrap(), 12, 0, 0).unwrap().to_timestamp(0)
}

fn m365_session() -> (Session, Id) {
    let mut mb = sample::mailbox(now(), 0);
    let account = mb.add_account(Account {
        name: "Work M365".into(),
        email: "ana@contoso.example".into(),
        display_name: "Ana Example".into(),
        kind: AccountKind::Microsoft,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() }),
        signature: "Standard".into(),
        reply_signature: None,
        ..Default::default()
    });
    let s = Session::at(mb, now(), 0);
    (s, account)
}

fn data_png_html(greeting: &str) -> String {
    format!("<p>{greeting}</p><p><img src=\"data:image/png;base64,{PNG_1X1_B64}\" alt=\"Logo\"></p>")
}

#[test]
fn agent_gate_classifies_import_outlook_as_never_and_refuses_all_grants() {
    let (mut s, account) = m365_session();
    let params = json!({
        "account": account,
        "items": [{"name": "AgentAttempt", "text": "Should never run"}],
    });

    assert_eq!(agent::access("signature.importOutlook"), Some(Access::Never));
    assert_eq!(agent::classify(&s, "signature.importOutlook", &params), Access::Never);
    assert_eq!(agent::bind::object("signature.importOutlook"), None);

    // Refused with no grant, with Settings, and with ALL grants (never askable).
    for allow in [vec![], vec![Class::Settings], Class::ALL.to_vec()] {
        let verdict = agent::check(&s, "signature.importOutlook", &params, &allow);
        assert!(matches!(verdict, Verdict::Refuse(_)), "expected Refuse for allow={allow:?}, got {verdict:?}");
    }

    // Registry metadata advertises `"agent": "never"`.
    let described = s.registry.describe();
    let entry =
        described.as_array().unwrap().iter().find(|c| c["id"] == "signature.importOutlook").expect("signature.importOutlook must be registered");
    assert_eq!(entry["agent"], "never");

    // Defense-in-depth: even a direct Session::run marked as an agent/agents-only connection is refused.
    let before = s.mailbox.clone();
    s.agent = Some(Class::ALL.to_vec());
    let err = s.run("signature.importOutlook", &params).expect_err("marked agent must be refused");
    s.agent = None;
    assert_eq!(error_code(&err), Some(OutlookImportCode::AgentNotAllowed));
    assert_eq!(s.mailbox, before);
}

#[test]
fn happy_path_imports_html_with_inline_data_png_and_txt_fallback_as_ordinary_local_signatures() {
    let (mut s, account) = m365_session();
    let before_count = s.mailbox.signatures.len();
    let html_body = data_png_html("Warm regards, Ana");

    let res = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    {"name": "  Primary Html  ", "html": html_body, "text": "Ignored when HTML present"},
                    {"name": "Plain Fallback", "html": null, "text": "Plain regards\r\nAna"},
                    {"name": "Empty Html Fallback", "html": "   \t\n ", "text": "Used when HTML blank"},
                ],
            }),
        )
        .expect("happy path batch import should succeed");

    assert_eq!(res["newDefault"], Value::Null);
    assert_eq!(res["replyDefault"], Value::Null);

    let imported = res["imported"].as_array().expect("imported array");
    assert_eq!(imported.len(), 3);
    assert_eq!(imported[0], json!({"sourceName": "Primary Html", "savedName": "Primary Html", "id": "Primary Html", "action": "added"}));
    assert_eq!(imported[1], json!({"sourceName": "Plain Fallback", "savedName": "Plain Fallback", "id": "Plain Fallback", "action": "added"}));
    assert_eq!(
        imported[2],
        json!({"sourceName": "Empty Html Fallback", "savedName": "Empty Html Fallback", "id": "Empty Html Fallback", "action": "added"})
    );

    assert_eq!(s.mailbox.signatures.len(), before_count + 3);

    // Item 1: ordinary HTML signature with inline PNG converted to bound cid: picture.
    let html_sig = s.mailbox.signature("Primary Html").expect("Primary Html present").clone();
    assert!(html_sig.html().is_some(), "HTML signature keeps html()");
    assert!(html_sig.html().unwrap().contains("cid:"), "inline data: PNG rewritten to cid:");
    assert!(!html_sig.html().unwrap().contains("data:image/png"), "raw data: URI removed");
    assert_eq!(html_sig.pictures().len(), 1);
    assert_eq!(html_sig.pictures()[0].mime, "image/png");
    assert!(html_sig.plain().contains("Warm regards, Ana"));
    assert!(!html_sig.plain().contains("Ignored when HTML present"));

    // Imported HTML signature opens and saves cleanly in the ordinary signature editor.
    s.run("signature.open", &json!({"name": "Primary Html"})).expect("open imported HTML sig");
    s.run("signature.save", &json!({})).expect("save imported HTML sig unchanged");
    s.run("signature.close", &json!({})).expect("close imported HTML sig");

    // Item 2: plain-text fallback (CRLF normalized to LF, no HTML).
    let plain_sig = s.mailbox.signature("Plain Fallback").expect("Plain Fallback present").clone();
    assert!(plain_sig.html().is_none());
    assert!(plain_sig.pictures().is_empty());
    assert_eq!(plain_sig.plain(), "Plain regards\nAna");

    // Item 3: whitespace-only HTML falls back cleanly to plain text.
    let blank_fallback = s.mailbox.signature("Empty Html Fallback").expect("Empty Html Fallback present");
    assert!(blank_fallback.html().is_none());
    assert_eq!(blank_fallback.plain(), "Used when HTML blank");

    // Account defaults untouched when omitted.
    let acct = s.mailbox.account(account).unwrap();
    assert_eq!(acct.signature, "Standard");
    assert_eq!(acct.reply_signature, None);

    // No schema change (OQ-6): Mailbox round-trips cleanly through serde_json.
    let encoded = serde_json::to_string(&s.mailbox).expect("serialize mailbox");
    let decoded: Mailbox = serde_json::from_str(&encoded).expect("deserialize mailbox");
    assert_eq!(decoded.signature("Primary Html"), Some(&html_sig));
    assert_eq!(decoded.signature("Plain Fallback"), Some(&plain_sig));
}

#[test]
fn keep_both_conflict_policy_is_default_and_allocates_unique_outlook_suffixes() {
    let (mut s, account) = m365_session();
    s.run("signature.set", &json!({"name": "Work", "text": "Local Work"})).unwrap();
    s.run("signature.set", &json!({"name": "Work (Outlook)", "text": "Existing Outlook Copy"})).unwrap();
    s.run("signature.set", &json!({"name": "Brand", "text": "Local Brand"})).unwrap();

    // Also seed a max-length (120-char) signature to verify suffix allocation never truncates back into collision.
    let long_name = "L".repeat(mailcraft_model::MAX_NAME);
    s.run("signature.set", &json!({"name": long_name, "text": "Local Long"})).unwrap();

    let res = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    // Conflict omitted -> defaults to keepBoth; clashes case-insensitively with Work and Work (Outlook).
                    {"name": "work", "text": "From Outlook 2"},
                    // Intra-batch clash with previous item too -> Work (Outlook 3).
                    {"name": "Work", "text": "From Outlook 3", "conflict": "keepBoth"},
                    // Single clash -> Brand (Outlook).
                    {"name": "Brand", "text": "From Outlook Brand", "conflict": "keepBoth"},
                    // Two brand-new items with the same name in one batch.
                    {"name": "Fresh", "text": "First Fresh"},
                    {"name": "fresh", "text": "Second Fresh"},
                    // Max-length clash -> fits within MAX_NAME and stays distinct.
                    {"name": long_name, "text": "From Outlook Long"},
                ],
            }),
        )
        .expect("keepBoth batch should succeed");

    let imported = res["imported"].as_array().unwrap();
    assert_eq!(imported.len(), 6);
    assert_eq!(imported[0]["action"], "renamed");
    assert_eq!(imported[0]["savedName"], "work (Outlook 2)");
    assert_eq!(imported[1]["action"], "renamed");
    assert_eq!(imported[1]["savedName"], "Work (Outlook 3)");
    assert_eq!(imported[2]["action"], "renamed");
    assert_eq!(imported[2]["savedName"], "Brand (Outlook)");
    assert_eq!(imported[3]["action"], "added");
    assert_eq!(imported[3]["savedName"], "Fresh");
    assert_eq!(imported[4]["action"], "renamed");
    assert_eq!(imported[4]["savedName"], "fresh (Outlook)");
    assert_eq!(imported[5]["action"], "renamed");
    let saved_long = imported[5]["savedName"].as_str().unwrap();
    assert!(saved_long.ends_with(" (Outlook)"));
    assert!(saved_long.chars().count() <= mailcraft_model::MAX_NAME);
    assert_ne!(saved_long, long_name);

    // Originals are completely untouched.
    assert_eq!(s.mailbox.signature("Work").unwrap().plain(), "Local Work");
    assert_eq!(s.mailbox.signature("Work (Outlook)").unwrap().plain(), "Existing Outlook Copy");
    assert_eq!(s.mailbox.signature("Brand").unwrap().plain(), "Local Brand");
    assert_eq!(s.mailbox.signature(&long_name).unwrap().plain(), "Local Long");
    assert_eq!(s.mailbox.signature("work (Outlook 2)").unwrap().plain(), "From Outlook 2");
    assert_eq!(s.mailbox.signature("Work (Outlook 3)").unwrap().plain(), "From Outlook 3");
    assert_eq!(s.mailbox.signature(saved_long).unwrap().plain(), "From Outlook Long");
}

#[test]
fn replace_conflict_policy_overwrites_clean_existing_and_syncs_clean_open_editor() {
    let (mut s, account) = m365_session();
    s.run("signature.set", &json!({"name": "Work", "text": "Old Work"})).unwrap();
    s.run("signature.open", &json!({"name": "Work"})).unwrap();
    let gen_before = s.signature_edit.as_ref().unwrap().generation;
    assert!(!s.signature_edit.as_ref().unwrap().dirty);
    let count_before = s.mailbox.signatures.len();

    let res = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    {"name": "work", "html": data_png_html("New Work HTML"), "conflict": "replace"},
                ],
            }),
        )
        .expect("replace on clean open signature should succeed");

    let imported = res["imported"].as_array().unwrap();
    assert_eq!(imported.len(), 1);
    assert_eq!(imported[0], json!({"sourceName": "work", "savedName": "Work", "id": "Work", "action": "replaced"}));
    assert_eq!(s.mailbox.signatures.len(), count_before);

    let sig = s.mailbox.signature("Work").unwrap();
    assert!(sig.plain().contains("New Work HTML"));
    assert_eq!(sig.pictures().len(), 1);

    // Clean open editor was updated in sync with the replaced signature.
    let edit = s.signature_edit.as_ref().expect("editor remains open");
    assert!(!edit.dirty);
    assert_ne!(edit.generation, gen_before);
    assert_eq!(&edit.signature, sig);
    assert_eq!(edit.body.text(), sig.body());
}

#[test]
fn skip_conflict_policy_leaves_existing_signature_untouched() {
    let (mut s, account) = m365_session();
    s.run("signature.set", &json!({"name": "Work", "text": "Keep Local"})).unwrap();
    let count_before = s.mailbox.signatures.len();

    let res = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    {"name": "work", "text": "Do Not Overwrite", "conflict": "skip"},
                    {"name": "NewOne", "text": "Fresh Signature", "conflict": "skip"},
                ],
            }),
        )
        .expect("skip batch should succeed");

    let imported = res["imported"].as_array().unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[0], json!({"sourceName": "work", "savedName": "Work", "id": "Work", "action": "skipped"}));
    assert_eq!(imported[1], json!({"sourceName": "NewOne", "savedName": "NewOne", "id": "NewOne", "action": "added"}));

    assert_eq!(s.mailbox.signatures.len(), count_before + 1);
    assert_eq!(s.mailbox.signature("Work").unwrap().plain(), "Keep Local");
    assert_eq!(s.mailbox.signature("NewOne").unwrap().plain(), "Fresh Signature");
}

#[test]
fn dirty_open_signature_guard_refuses_replace_atomically() {
    let (mut s, account) = m365_session();
    s.run("signature.set", &json!({"name": "Work", "text": "Saved Work"})).unwrap();
    s.run("signature.open", &json!({"name": "Work"})).unwrap();
    s.run("compose.type", &json!({"text": " UNSAVED"})).unwrap();
    assert!(s.signature_edit.as_ref().unwrap().dirty);

    // Clear prior setup undo steps so we can verify 0 undo steps are pushed on failure.
    let history_before_can_undo = s.can_undo();
    let mb_before = s.mailbox.clone();
    let edit_before = s.signature_edit.as_ref().unwrap().body.text().clone();

    let err = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    {"name": "FirstValid", "text": "Must NOT be written"},
                    {"name": "work", "text": "Attempted Overwrite", "conflict": "replace"},
                ],
                "applyNewDefault": "FirstValid",
            }),
        )
        .expect_err("replace targeting dirty open signature must fail atomically");

    let parsed = parse_cmd_error(&err).expect("structured error expected");
    assert_eq!(parsed.code, OutlookImportCode::DirtyEditorConflict);
    assert_eq!(parsed.item_index, Some(1));
    assert_eq!(parsed.signature_name.as_deref(), Some("Work"));

    // Atomic: zero signatures added/modified, defaults untouched, dirty editor preserved.
    assert_eq!(s.mailbox, mb_before);
    assert!(s.mailbox.signature("FirstValid").is_none());
    assert_eq!(s.mailbox.account(account).unwrap().signature, "Standard");
    assert!(s.signature_edit.as_ref().unwrap().dirty);
    assert_eq!(s.signature_edit.as_ref().unwrap().body.text(), &edit_before);
    assert_eq!(s.can_undo(), history_before_can_undo);

    // Meanwhile, keepBoth and skip on the dirty open signature MUST succeed without disturbing it!
    let ok = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    {"name": "work", "text": "Safe KeepBoth", "conflict": "keepBoth"},
                    {"name": "work", "text": "Safe Skip", "conflict": "skip"},
                ],
            }),
        )
        .expect("keepBoth and skip do not touch the dirty open signature");
    assert_eq!(ok["imported"][0]["savedName"], "work (Outlook)");
    assert_eq!(ok["imported"][1]["action"], "skipped");
    assert!(s.signature_edit.as_ref().unwrap().dirty);
    assert_eq!(s.signature_edit.as_ref().unwrap().body.text(), &edit_before);
}

#[test]
fn atomicity_on_bad_item_leaves_mailbox_and_defaults_unchanged() {
    let (mut s, account) = m365_session();
    let cases: Vec<(&str, Value, OutlookImportCode)> = vec![
        ("foreign cid", json!({"name": "BadCid", "html": "<p><img src=\"cid:foreign@example.org\"></p>"}), OutlookImportCode::BadReference),
        (
            "oversized raw html",
            json!({"name": "Huge", "html": format!("<p>{}</p>", "a".repeat(MAX_RAW_HTML + 1))}),
            OutlookImportCode::RawHtmlTooLarge,
        ),
        ("malformed data uri", json!({"name": "BadData", "html": "<p><img src=\"data:image/png;base64\"></p>"}), OutlookImportCode::BadDataUri),
        ("non-base64 data uri", json!({"name": "NonB64", "html": "<p><img src=\"data:image/png,raw\"></p>"}), OutlookImportCode::NonBase64DataUri),
        ("invalid base64", json!({"name": "BadB64", "html": "<p><img src=\"data:image/png;base64,!!!\"></p>"}), OutlookImportCode::InvalidBase64),
        (
            "unsupported picture bytes",
            json!({"name": "BadPic", "html": "<p><img src=\"data:image/png;base64,aGVsbG8=\"></p>"}),
            OutlookImportCode::UnsupportedPicture,
        ),
        (
            "template with data uri",
            json!({"name": "TmplData", "html": format!("<p>Hi</p><template><img src=\"data:image/png;base64,{PNG_1X1_B64}\"></template>")}),
            OutlookImportCode::TemplatePictureUnkeepable,
        ),
        ("plain text over MAX_TEXT", json!({"name": "HugeText", "text": "x".repeat(MAX_TEXT + 1)}), OutlookImportCode::TextTooLarge),
        ("missing html and text", json!({"name": "NoBody"}), OutlookImportCode::EmptyBody),
        ("name over 256 bytes", json!({"name": "n".repeat(MAX_NAME_BYTES + 1), "text": "Hi"}), OutlookImportCode::BadName),
    ];

    for (label, bad_item, expected_code) in cases {
        let before = s.mailbox.clone();
        let err = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [
                        {"name": "GoodItemOne", "text": "Valid first item"},
                        bad_item,
                    ],
                    "applyNewDefault": "GoodItemOne",
                }),
            )
            .unwrap_err();
        let parsed = parse_cmd_error(&err).unwrap_or_else(|| panic!("case '{label}' must return structured error: {err}"));
        assert_eq!(parsed.code, expected_code, "case '{label}' wrong code");
        assert_eq!(parsed.item_index, Some(1), "case '{label}' wrong item index");
        assert_eq!(s.mailbox, before, "case '{label}' mutated mailbox on error");
        assert!(s.mailbox.signature("GoodItemOne").is_none(), "case '{label}' leaked item 0");
        assert!(!s.can_undo(), "case '{label}' pushed undo step on failure");
    }
}

#[test]
fn account_eligibility_enforces_m365_work_non_shared_only() {
    let mut mb = sample::mailbox(now(), 0);
    let m365_org = mb.add_account(Account {
        email: "ana@contoso.example".into(),
        kind: AccountKind::Microsoft,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() }),
        ..Default::default()
    });
    let m365_imap = mb.add_account(Account {
        email: "ben@contoso.example".into(),
        kind: AccountKind::Imap,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() }),
        ..Default::default()
    });
    let shared = mb.add_shared_mailbox(m365_org, "team@contoso.example").unwrap();
    let consumer_outlook = mb.add_account(Account {
        email: "pat@outlook.com".into(),
        kind: AccountKind::Microsoft,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, ..Default::default() }),
        ..Default::default()
    });
    let consumer_hotmail = mb.add_account(Account {
        email: "pat@hotmail.co.uk".into(),
        kind: AccountKind::Microsoft,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, ..Default::default() }),
        ..Default::default()
    });
    let consumer_dir = mb.add_account(Account {
        email: "custom@example.org".into(),
        kind: AccountKind::Microsoft,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Personal, ..Default::default() }),
        ..Default::default()
    });
    let consumer_tenant = mb.add_account(Account {
        email: "custom2@example.org".into(),
        kind: AccountKind::Microsoft,
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, tenant: "consumers".into(), ..Default::default() }),
        ..Default::default()
    });
    let local_acct = mb.add_account(Account { email: "local@example.org".into(), kind: AccountKind::Local, ..Default::default() });
    let plain_imap = mb.add_account(Account { email: "imap@example.org".into(), kind: AccountKind::Imap, ..Default::default() });
    let gmail = mb.add_account(Account {
        email: "g@example.org".into(),
        kind: AccountKind::Imap,
        oauth: Some(OAuth { provider: OAuthProvider::Google, ..Default::default() }),
        ..Default::default()
    });
    let exchange = mb.add_account(Account { email: "ews@contoso.example".into(), kind: AccountKind::Exchange, ..Default::default() });
    let jmap = mb.add_account(Account { email: "jmap@example.org".into(), kind: AccountKind::Jmap, ..Default::default() });
    let unknown = mb.add_account(Account { email: "unk@contoso.example".into(), kind: AccountKind::Unknown, ..Default::default() });

    let mut s = Session::at(mb, now(), 0);

    for eligible_id in [m365_org, m365_imap] {
        assert!(is_eligible_account(s.mailbox.account(eligible_id).unwrap()), "id {eligible_id} should be eligible");
        s.run("signature.importOutlook", &json!({"account": eligible_id, "items": [{"name": format!("Sig-{eligible_id}"), "text": "Hello"}]}))
            .unwrap_or_else(|e| panic!("eligible account {eligible_id} refused: {e}"));
    }

    for (label, bad_id) in [
        ("shared mailbox", shared),
        ("outlook.com consumer", consumer_outlook),
        ("hotmail.co.uk consumer", consumer_hotmail),
        ("personal directory", consumer_dir),
        ("consumers tenant", consumer_tenant),
        ("local account", local_acct),
        ("plain imap", plain_imap),
        ("gmail oauth", gmail),
        ("on-prem exchange", exchange),
        ("jmap", jmap),
        ("unknown kind", unknown),
    ] {
        assert!(!is_eligible_account(s.mailbox.account(bad_id).unwrap()), "{label} must not be eligible");
        let before = s.mailbox.clone();
        let err = s.run("signature.importOutlook", &json!({"account": bad_id, "items": [{"name": "Nope", "text": "x"}]})).unwrap_err();
        assert_eq!(error_code(&err), Some(OutlookImportCode::AccountNotEligible), "{label}: {err}");
        assert_eq!(s.mailbox, before, "{label} mutated mailbox");
    }

    // Missing account id -> AccountNotFound.
    let err = s.run("signature.importOutlook", &json!({"account": 999_999, "items": []})).expect_err("missing account must be refused");
    assert_eq!(error_code(&err), Some(OutlookImportCode::AccountNotFound));
}

#[test]
fn opt_in_defaults_preserve_existing_when_omitted_and_follow_keep_both_renames() {
    let (mut s, account) = m365_session();
    s.run("signature.set", &json!({"name": "Work", "text": "Existing Work"})).unwrap();

    // 1. Omitted defaults leave account defaults byte-identical (including reply_signature == None).
    let res1 = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [{"name": "Standalone", "text": "Standalone text"}],
            }),
        )
        .unwrap();
    assert_eq!(res1["newDefault"], Value::Null);
    assert_eq!(res1["replyDefault"], Value::Null);
    assert_eq!(s.mailbox.account(account).unwrap().signature, "Standard");
    assert_eq!(s.mailbox.account(account).unwrap().reply_signature, None);

    // 2. Setting ONLY applyNewDefault resolves keepBoth rename AND pins prior reply default so it does NOT drift.
    let res2 = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [{"name": "Work", "text": "Outlook Work", "conflict": "keepBoth"}],
                "applyNewDefault": "work",
            }),
        )
        .unwrap();
    assert_eq!(res2["imported"][0]["savedName"], "Work (Outlook)");
    assert_eq!(res2["newDefault"], "Work (Outlook)");
    assert_eq!(res2["replyDefault"], Value::Null);
    let acct = s.mailbox.account(account).unwrap();
    assert_eq!(acct.signature, "Work (Outlook)");
    assert_eq!(acct.reply_signature(), "Standard", "omitted reply default must stay Standard");

    // 3. Setting ONLY applyReplyDefault leaves new default untouched and sets reply default.
    let res3 = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [{"name": "QuickReply", "text": "Best, Ana"}],
                "applyReplyDefault": "quickreply",
            }),
        )
        .unwrap();
    assert_eq!(res3["newDefault"], Value::Null);
    assert_eq!(res3["replyDefault"], "QuickReply");
    let acct = s.mailbox.account(account).unwrap();
    assert_eq!(acct.signature, "Work (Outlook)");
    assert_eq!(acct.reply_signature(), "QuickReply");

    // 4. Default pointing to a non-existent signature fails atomically (nothing imported, defaults unchanged).
    let before = s.mailbox.clone();
    let err = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [{"name": "ShouldRollBack", "text": "Never saved"}],
                "applyNewDefault": "NoSuchSignature",
            }),
        )
        .expect_err("unknown default target must fail atomically");
    let parsed = parse_cmd_error(&err).expect("structured error");
    assert_eq!(parsed.code, OutlookImportCode::DefaultNotFound);
    assert_eq!(s.mailbox, before);
}

#[test]
fn typed_outlook_import_error_code_mapping_covers_every_variant_without_display() {
    let mime_variants: Vec<(OutlookImportError, OutlookImportCode)> = vec![
        (OutlookImportError::BadName, OutlookImportCode::BadName),
        (OutlookImportError::RawHtmlTooLarge, OutlookImportCode::RawHtmlTooLarge),
        (OutlookImportError::HtmlTooLarge, OutlookImportCode::HtmlTooLarge),
        (OutlookImportError::Source(ImageSourceError::OverInput), OutlookImportCode::SourceOverInput),
        (OutlookImportError::Source(ImageSourceError::TooManySources), OutlookImportCode::SourceTooManySources),
        (OutlookImportError::Source(ImageSourceError::AttributeOverflow), OutlookImportCode::SourceAttributeOverflow),
        (OutlookImportError::Source(ImageSourceError::UnclosedTag), OutlookImportCode::SourceUnclosedTag),
        (OutlookImportError::Source(ImageSourceError::BadRange), OutlookImportCode::SourceBadRange),
        (OutlookImportError::Source(ImageSourceError::UnsupportedBase), OutlookImportCode::SourceUnsupportedBase),
        (OutlookImportError::BadReference, OutlookImportCode::BadReference),
        (OutlookImportError::BadDataUri, OutlookImportCode::BadDataUri),
        (OutlookImportError::NonBase64DataUri, OutlookImportCode::NonBase64DataUri),
        (OutlookImportError::InvalidBase64, OutlookImportCode::InvalidBase64),
        (OutlookImportError::TooManyPictures, OutlookImportCode::TooManyPictures),
        (OutlookImportError::PictureTooLarge, OutlookImportCode::PictureTooLarge),
        (OutlookImportError::PicturesTooLarge, OutlookImportCode::PicturesTooLarge),
        (OutlookImportError::UnsupportedPicture, OutlookImportCode::UnsupportedPicture),
        (OutlookImportError::TextTooLarge, OutlookImportCode::TextTooLarge),
        (OutlookImportError::UnsupportedRepresentation, OutlookImportCode::UnsupportedRepresentation),
        (OutlookImportError::ModelRejected, OutlookImportCode::ModelRejected),
    ];

    let mut seen_mime_codes = HashSet::new();
    for (err, expected) in mime_variants {
        let got = OutlookImportCode::from_mime_error(err);
        assert_eq!(got, expected, "variant {err:?}");
        assert!(seen_mime_codes.insert(got), "duplicate code for {err:?}");

        let batch_err = ImportBatchError::for_item(got, 2);
        let cmd_err = batch_err.to_cmd_error();
        let display_english = err.to_string();
        assert!(
            !cmd_err.to_string().contains(&display_english),
            "CmdError must not rely on raw OutlookImportError::Display ({display_english:?}): {cmd_err}"
        );
        assert_eq!(parse_cmd_error(&cmd_err), Some(batch_err));
    }

    // Every OutlookImportCode has a unique code string and round-trips through parse_code & to_cmd_error.
    let mut all_strings = HashSet::new();
    for &code in OutlookImportCode::ALL {
        let s = code.code();
        assert!(!s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'), "bad code string: {s}");
        assert!(all_strings.insert(s), "duplicate code string: {s}");
        assert_eq!(OutlookImportCode::parse_code(s), Some(code));
        let cmd_err = ImportBatchError::new(code).with_name("Sample Sig").to_cmd_error();
        assert_eq!(parse_cmd_error(&cmd_err), Some(ImportBatchError { code, item_index: None, signature_name: Some("Sample Sig".into()) }));
    }
    assert_eq!(OutlookImportCode::parse_code("not_a_real_code"), None);
    assert_eq!(ConflictPolicy::parse("keepBoth"), Some(ConflictPolicy::KeepBoth));
    assert_eq!(ConflictPolicy::parse("replace"), Some(ConflictPolicy::Replace));
    assert_eq!(ConflictPolicy::parse("skip"), Some(ConflictPolicy::Skip));
    assert_eq!(ConflictPolicy::parse("overwrite"), None);
}

#[test]
fn undo_and_redo_are_atomic_single_step_for_batch_import_and_defaults() {
    let (mut s, account) = m365_session();
    // Seed an existing signature directly in mailbox so undo history starts empty.
    s.mailbox.signatures.push(Signature::plain_text("ReplaceMe", "Original Content"));
    assert!(!s.can_undo());
    let before = s.mailbox.clone();

    s.run(
        "signature.importOutlook",
        &json!({
            "account": account,
            "items": [
                {"name": "AddedA", "text": "Body A"},
                {"name": "AddedB", "html": data_png_html("Body B")},
                {"name": "ReplaceMe", "text": "Replaced Content", "conflict": "replace"},
            ],
            "applyNewDefault": "AddedA",
            "applyReplyDefault": "ReplaceMe",
        }),
    )
    .expect("batch import should succeed");

    let after = s.mailbox.clone();
    assert!(s.can_undo());
    assert!(s.mailbox.signature("AddedA").is_some());
    assert!(s.mailbox.signature("AddedB").is_some());
    assert_eq!(s.mailbox.signature("ReplaceMe").unwrap().plain(), "Replaced Content");
    assert_eq!(s.mailbox.account(account).unwrap().signature, "AddedA");
    assert_eq!(s.mailbox.account(account).unwrap().reply_signature(), "ReplaceMe");

    // One single edit.undo reverts the entire batch and both defaults.
    s.run("edit.undo", &json!({})).expect("undo batch");
    assert_eq!(s.mailbox, before);
    assert!(!s.can_undo(), "batch import must occupy exactly one undo step");

    // One single edit.redo restores the entire batch and both defaults.
    s.run("edit.redo", &json!({})).expect("redo batch");
    assert_eq!(s.mailbox, after);
}

#[test]
fn strict_param_validation_caps_and_hostile_inputs() {
    let (mut s, account) = m365_session();

    // Unknown top-level key refused.
    let err = s.run("signature.importOutlook", &json!({"account": account, "items": [], "extra": 1})).expect_err("unknown top-level param refused");
    assert_eq!(error_code(&err), Some(OutlookImportCode::InvalidParams));

    // Unknown item key refused.
    let err = s
        .run("signature.importOutlook", &json!({"account": account, "items": [{"name": "A", "text": "B", "bogus": true}]}))
        .expect_err("unknown item param refused");
    assert_eq!(error_code(&err), Some(OutlookImportCode::InvalidParams));

    // Invalid conflict policy refused.
    let err = s
        .run("signature.importOutlook", &json!({"account": account, "items": [{"name": "A", "text": "B", "conflict": "overwrite"}]}))
        .expect_err("invalid conflict policy refused");
    assert_eq!(error_code(&err), Some(OutlookImportCode::InvalidParams));

    // Exact MAX_IMPORT_ITEMS (64) accepted when mailbox has room.
    {
        let (mut s64, acct64) = m365_session();
        s64.mailbox.signatures.clear();
        let exact: Vec<Value> = (0..MAX_IMPORT_ITEMS).map(|i| json!({"name": format!("Exact-{i}"), "text": "ok"})).collect();
        let res64 = s64.run("signature.importOutlook", &json!({"account": acct64, "items": exact})).expect("exact cap 64 must pass");
        assert_eq!(res64["imported"].as_array().unwrap().len(), MAX_IMPORT_ITEMS);
        assert_eq!(s64.mailbox.signatures.len(), MAX_IMPORT_ITEMS);
    }

    // <base href> inside HTML maps to SourceUnsupportedBase atomically.
    {
        let before = s.mailbox.clone();
        let err = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [
                        {"name": "ValidBeforeBase", "text": "ok"},
                        {"name": "WithBase", "html": "<base href=\"https://evil.example/\"><p>Hi</p>"},
                    ],
                }),
            )
            .expect_err("<base href> must be refused");
        let parsed = parse_cmd_error(&err).expect("structured error");
        assert_eq!(parsed.code, OutlookImportCode::SourceUnsupportedBase);
        assert_eq!(parsed.item_index, Some(1));
        assert_eq!(s.mailbox, before);
    }

    // > MAX_IMPORT_ITEMS (65) refused.
    let too_many: Vec<Value> = (0..=MAX_IMPORT_ITEMS).map(|i| json!({"name": format!("S{i}"), "text": "x"})).collect();
    let err = s.run("signature.importOutlook", &json!({"account": account, "items": too_many})).expect_err("65 items must exceed cap");
    assert_eq!(error_code(&err), Some(OutlookImportCode::TooManyItems));

    // Mailbox cap (100 signatures): 101st refused atomically, while replace at 100 succeeds.
    s.mailbox.signatures.clear();
    for i in 0..100 {
        s.mailbox.signatures.push(Signature::plain_text(format!("Cap-{i}"), "x"));
    }
    let before_cap = s.mailbox.clone();
    let err = s
        .run("signature.importOutlook", &json!({"account": account, "items": [{"name": "Cap-100", "text": "overflow"}]}))
        .expect_err("101st signature must be refused");
    assert_eq!(error_code(&err), Some(OutlookImportCode::TooManySignatures));
    assert_eq!(s.mailbox, before_cap);

    // Replace at 100 signatures succeeds without exceeding the cap.
    s.run("signature.importOutlook", &json!({"account": account, "items": [{"name": "Cap-0", "text": "updated", "conflict": "replace"}]}))
        .expect("replace at mailbox cap should succeed");
    assert_eq!(s.mailbox.signatures.len(), 100);
    assert_eq!(s.mailbox.signature("Cap-0").unwrap().plain(), "updated");
}

#[test]
fn direct_handler_is_atomic_without_session_rollback_guard() {
    let (mut s, account) = m365_session();
    s.mailbox.signatures.push(Signature::plain_text("OpenDirty", "Saved"));
    s.run("signature.open", &json!({"name": "OpenDirty"})).unwrap();
    s.run("compose.type", &json!({"text": " UNSAVED"})).unwrap();
    let before = s.mailbox.clone();

    // Bad item 2 after valid item 1: calling handler directly (no Session::run snapshot restore) must leave mailbox untouched.
    let err = crate::cmd::outlook_signature::run(
        &mut s,
        &json!({
            "account": account,
            "items": [
                {"name": "DirectValid1", "text": "Should never leak"},
                {"name": "DirectBad2", "html": "<p><img src=\"cid:foreign@example.org\"></p>"},
            ],
            "applyNewDefault": "DirectValid1",
        }),
    )
    .expect_err("direct handler must fail on bad item 2");
    assert_eq!(error_code(&err), Some(OutlookImportCode::BadReference));
    assert_eq!(s.mailbox, before, "direct handler must not mutate mailbox before validating all items");

    // Dirty editor conflict on item 2 after valid item 1: direct handler leaves mailbox untouched.
    let err2 = crate::cmd::outlook_signature::run(
        &mut s,
        &json!({
            "account": account,
            "items": [
                {"name": "DirectValid2", "text": "Should never leak"},
                {"name": "opendirty", "text": "Overwrite", "conflict": "replace"},
            ],
        }),
    )
    .expect_err("direct handler must fail on dirty open signature");
    assert_eq!(error_code(&err2), Some(OutlookImportCode::DirtyEditorConflict));
    assert_eq!(s.mailbox, before);
}
