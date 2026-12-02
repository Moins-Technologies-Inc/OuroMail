// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round-2 security and correctness regression tests for `signature.importOutlook`
//! (SIGIMPORT-P3-FIX2):
//! - SEC F1: trailing-dot consumer domains, empty/malformed addresses, non-Microsoft OAuth.
//! - SEC F2 / CORR F3: unsaved open signature in `Session::signature_edit` (`replace` dirty/clean,
//!   `keepBoth`, `skip`).
//! - SEC F3: Unicode `Cf` bidi/zero-width/format and default-ignorable stripping & empty rejection.
//! - CORR F1: empty / whitespace-only plain-text fallback rejection.
//! - SEC F4 / CORR F2: `MAX_SIGNATURES` on `keepBoth` (`SM09`), unsaved dirty guard (`SM10`),
//!   CRLF `MAX_TEXT` boundary (`CM02`), and `resolve_default` fallback to skipped/existing (`CM07`).

use mailcraft_model::signature::{MAX_TEXT, Signature};
use mailcraft_model::{Account, AccountKind, Directory, Id, OAuth, OAuthProvider};
use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::cmd::outlook_signature::{MAX_NAME_BYTES, OutlookImportCode, error_code, is_eligible_account, parse_cmd_error};
use crate::{Session, sample};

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

/// Create an unsaved/orphaned open signature in `s.signature_edit` absent from `s.mailbox.signatures`
/// using pure engine commands (`signature.set` -> `signature.open` -> optional `compose.type` -> `edit.undo`).
fn make_unsaved_open_signature(s: &mut Session, name: &str, initial_text: &str, dirty_append: Option<&str>) {
    s.run("signature.set", &json!({"name": name, "text": initial_text})).expect("seed signature");
    s.run("signature.open", &json!({"name": name})).expect("open signature");
    if let Some(extra) = dirty_append {
        s.run("compose.type", &json!({"text": extra})).expect("dirty open signature");
    }
    s.run("edit.undo", &json!({})).expect("undo signature.set to leave open signature unsaved");
    assert!(s.mailbox.signature(name).is_none(), "{name} must be absent from mailbox");
    let open = s.signature_edit.as_ref().expect("signature_edit must remain open");
    assert_eq!(open.signature.name, name);
    assert_eq!(open.dirty, dirty_append.is_some());
}

#[test]
fn sec_f1_rejects_trailing_dot_consumer_domains_and_malformed_addresses() {
    let mut mb = sample::mailbox(now(), 0);

    let ms_oauth = || Some(OAuth { provider: OAuthProvider::Microsoft, ..Default::default() });
    let ms_org_oauth = || Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Organisation, ..Default::default() });
    let google_oauth = || Some(OAuth { provider: OAuthProvider::Google, ..Default::default() });

    // Eligible controls (must continue to pass).
    let ok_ms_org =
        mb.add_account(Account { email: "ana@contoso.example".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() });
    let ok_ms_no_oauth =
        mb.add_account(Account { email: "carol@contoso.example".into(), kind: AccountKind::Microsoft, oauth: None, ..Default::default() });
    let ok_imap_ms =
        mb.add_account(Account { email: "ben@contoso.example".into(), kind: AccountKind::Imap, oauth: ms_org_oauth(), ..Default::default() });

    // All 8 `sec_probe_05` bypasses plus malformed/consumer/non-Microsoft OAuth cases.
    let overlong_email = format!("{}@contoso.example", "a".repeat(250));
    let ineligible_specs: Vec<(&str, Account)> = vec![
        (
            "outlook.com. trailing dot",
            Account { email: "pat@outlook.com.".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() },
        ),
        (
            "OUTLOOK.COM. uppercase trailing dot",
            Account { email: "pat@OUTLOOK.COM.".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() },
        ),
        (
            "hotmail.com. trailing dot",
            Account { email: "pat@hotmail.com.".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() },
        ),
        ("live.com. trailing dot", Account { email: "pat@live.com.".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() }),
        ("msn.com. trailing dot", Account { email: "pat@msn.com.".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() }),
        ("outlook.com. oauth=None", Account { email: "pat@outlook.com.".into(), kind: AccountKind::Microsoft, oauth: None, ..Default::default() }),
        ("imap outlook.com. oauth=None", Account { email: "pat@outlook.com.".into(), kind: AccountKind::Imap, oauth: None, ..Default::default() }),
        ("empty email", Account { email: "".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() }),
        (
            "work domain trailing dot",
            Account { email: "ana@contoso.example.".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        ("whitespace-only email", Account { email: "   ".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() }),
        ("missing at-sign", Account { email: "notanemail".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() }),
        ("empty local part", Account { email: "@contoso.example".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() }),
        ("empty domain part", Account { email: "ana@".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() }),
        ("dots-only domain", Account { email: "ana@...".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() }),
        (
            "leading dot domain",
            Account { email: "ana@.contoso.example".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        (
            "double dot domain",
            Account { email: "ana@contoso..example".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        (
            "multiple at-signs",
            Account { email: "a@b@contoso.example".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        (
            "embedded space",
            Account { email: "ana @contoso.example".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        (
            "embedded crlf",
            Account { email: "ana@contoso.example\r\n".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        ("overlong email >254 bytes", Account { email: overlong_email, kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() }),
        (
            "consumer gmail domain on Microsoft",
            Account { email: "pat@gmail.com".into(), kind: AccountKind::Microsoft, oauth: ms_oauth(), ..Default::default() },
        ),
        (
            "consumer outlook domain mis-tagged org",
            Account { email: "pat@outlook.com".into(), kind: AccountKind::Microsoft, oauth: ms_org_oauth(), ..Default::default() },
        ),
        ("imap work domain oauth=None", Account { email: "ben@contoso.example".into(), kind: AccountKind::Imap, oauth: None, ..Default::default() }),
        (
            "microsoft kind with google oauth",
            Account { email: "ana@contoso.example".into(), kind: AccountKind::Microsoft, oauth: google_oauth(), ..Default::default() },
        ),
        (
            "imap kind with google oauth",
            Account { email: "ben@contoso.example".into(), kind: AccountKind::Imap, oauth: google_oauth(), ..Default::default() },
        ),
    ];

    let mut bad_ids: Vec<(&str, Id)> = Vec::new();
    for (label, acct) in ineligible_specs {
        let id = mb.add_account(acct);
        bad_ids.push((label, id));
    }

    let mut s = Session::at(mb, now(), 0);

    for eligible_id in [ok_ms_org, ok_ms_no_oauth, ok_imap_ms] {
        assert!(is_eligible_account(s.mailbox.account(eligible_id).unwrap()), "id {eligible_id} must be eligible");
        s.run("signature.importOutlook", &json!({"account": eligible_id, "items": [{"name": format!("Ok-{eligible_id}"), "text": "Hi"}]}))
            .unwrap_or_else(|e| panic!("eligible account {eligible_id} failed: {e}"));
    }

    for (label, bad_id) in bad_ids {
        assert!(!is_eligible_account(s.mailbox.account(bad_id).unwrap()), "{label} must NOT be eligible");
        let before = s.mailbox.clone();
        let err = s.run("signature.importOutlook", &json!({"account": bad_id, "items": [{"name": "Rejected", "text": "Nope"}]})).unwrap_err();
        assert_eq!(error_code(&err), Some(OutlookImportCode::AccountNotEligible), "{label}: {err}");
        assert_eq!(s.mailbox, before, "{label} mutated mailbox");
    }
}

#[test]
fn sec_f2_unsaved_open_signature_handles_dirty_replace_keep_both_skip_and_clean_replace() {
    // 1. Dirty unsaved open signature + `replace` -> atomic DirtyEditorConflict (kills SM10).
    {
        let (mut s, account) = m365_session();
        make_unsaved_open_signature(&mut s, "DraftDirty", "Initial", Some(" UNSAVED"));
        let before_mailbox = s.mailbox.clone();
        let before_editor = s.signature_edit.as_ref().unwrap().body.text().clone();

        let err = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [
                        {"name": "FreshBeforeDirty", "text": "Must roll back"},
                        {"name": "draftdirty", "text": "Replacement", "conflict": "replace"},
                    ],
                }),
            )
            .expect_err("dirty unsaved open signature must refuse replace");
        let parsed = parse_cmd_error(&err).expect("structured error");
        assert_eq!(parsed.code, OutlookImportCode::DirtyEditorConflict);
        assert_eq!(parsed.item_index, Some(1));
        assert_eq!(parsed.signature_name.as_deref(), Some("DraftDirty"));
        assert_eq!(s.mailbox, before_mailbox);
        assert!(s.mailbox.signature("FreshBeforeDirty").is_none());
        let open = s.signature_edit.as_ref().unwrap();
        assert!(open.dirty);
        assert_eq!(open.body.text(), &before_editor);
    }

    // 2. Unsaved open signature + `keepBoth` -> renames to `<name> (Outlook)` so later `signature.save` does NOT overwrite it.
    {
        let (mut s, account) = m365_session();
        make_unsaved_open_signature(&mut s, "DraftNew", "Initial", Some(" UNSAVED"));

        let res = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [{"name": "draftnew", "text": "Imported From Outlook", "conflict": "keepBoth"}],
                    "applyNewDefault": "draftnew",
                }),
            )
            .expect("keepBoth against unsaved open signature should rename");
        assert_eq!(res["imported"][0]["action"], "renamed");
        assert_eq!(res["imported"][0]["savedName"], "draftnew (Outlook)");
        assert_eq!(res["newDefault"], "draftnew (Outlook)");
        assert!(s.mailbox.signature("DraftNew").is_none(), "unsaved open name must not be claimed");
        assert_eq!(s.mailbox.signature("draftnew (Outlook)").unwrap().plain(), "Imported From Outlook");

        // Saving the orphaned open dirty editor afterwards must NOT silently overwrite the imported
        // Outlook signature (it fails cleanly because `DraftNew` is absent from `s.mailbox.signatures`).
        let save_err = s.run("signature.save", &json!({})).expect_err("orphaned open signature has no mailbox entry to overwrite");
        assert!(save_err.to_string().contains("no longer there"), "unexpected save error: {save_err}");
        assert_eq!(s.mailbox.signature("draftnew (Outlook)").unwrap().plain(), "Imported From Outlook");
    }

    // 3. Unsaved open signature + `skip` -> skips cleanly without inserting into mailbox.
    {
        let (mut s, account) = m365_session();
        make_unsaved_open_signature(&mut s, "DraftSkip", "Initial", Some(" UNSAVED"));
        let before_mailbox = s.mailbox.clone();

        let res = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [{"name": "draftskip", "text": "Should Not Add", "conflict": "skip"}],
                }),
            )
            .expect("skip against unsaved open signature should succeed");
        assert_eq!(res["imported"][0]["action"], "skipped");
        assert_eq!(res["imported"][0]["savedName"], "DraftSkip");
        assert_eq!(s.mailbox, before_mailbox);
        assert!(s.mailbox.signature("DraftSkip").is_none());
    }

    // 4. Clean unsaved open signature + `replace` -> inserts into mailbox AND calls `signature::reopen`.
    {
        let (mut s, account) = m365_session();
        make_unsaved_open_signature(&mut s, "DraftClean", "Initial", None);
        let gen_before = s.signature_edit.as_ref().unwrap().generation;

        let res = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [{"name": "draftclean", "text": "Replaced Text", "conflict": "replace"}],
                }),
            )
            .expect("clean replace against unsaved open signature should succeed");
        assert_eq!(res["imported"][0]["action"], "replaced");
        assert_eq!(res["imported"][0]["savedName"], "DraftClean");
        assert_eq!(s.mailbox.signature("DraftClean").unwrap().plain(), "Replaced Text");

        let open = s.signature_edit.as_ref().expect("editor stays open after reopen");
        assert_ne!(open.generation, gen_before, "signature::reopen must bump editor generation");
        assert!(!open.dirty);
        assert_eq!(open.signature.name, "DraftClean");
        assert_eq!(open.body.plain(), "Replaced Text");
    }
}

#[test]
fn sec_f3_strips_unicode_format_bidi_and_ignorable_chars_and_rejects_empty_names() {
    let (mut s, account) = m365_session();

    // 1. Names consisting solely of bidi/format/ignorable chars (or > MAX_NAME_BYTES raw padding) are rejected as BadName.
    let padded_over_cap = format!("{}Work", " ".repeat(MAX_NAME_BYTES));
    let invalid_names: Vec<(&str, String)> = vec![
        ("RLO only", "\u{202E}".into()),
        ("ZWSP only", "\u{200B}".into()),
        ("LRI+PDI isolate only", "\u{2066}\u{2069}".into()),
        ("mixed Cf format chars", "\u{202A}\u{202B}\u{202C}\u{202D}\u{200E}\u{200F}\u{061C}\u{200C}\u{200D}\u{FEFF}\u{00AD}".into()),
        ("spaces + format + ignorable", "  \u{200B}\u{FEFF}\u{3164}  ".into()),
        ("whitespace padding over MAX_NAME_BYTES", padded_over_cap.clone()),
    ];

    for (label, bad_name) in &invalid_names {
        let before = s.mailbox.clone();
        let err = s.run("signature.importOutlook", &json!({"account": account, "items": [{"name": bad_name, "text": "Body"}]})).unwrap_err();
        let parsed = parse_cmd_error(&err).expect("structured error");
        assert_eq!(parsed.code, OutlookImportCode::BadName, "{label}: {err}");
        assert_eq!(parsed.item_index, Some(0));
        assert_eq!(s.mailbox, before);

        // Same hostile strings in applyNewDefault and applyReplyDefault fail with DefaultNotFound.
        for key in ["applyNewDefault", "applyReplyDefault"] {
            let err_def = s.run("signature.importOutlook", &json!({"account": account, "items": [], key: bad_name})).unwrap_err();
            assert_eq!(error_code(&err_def), Some(OutlookImportCode::DefaultNotFound), "{label} ({key}): {err_def}");
        }
    }

    // 2. Embedded Cf bidi/zero-width/BOM/soft-hyphen chars are stripped from names and defaults,
    //    and ordinary CJK / accented / emoji names remain completely intact.
    s.run("signature.set", &json!({"name": "Work", "text": "Local Work"})).unwrap();

    let res = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [
                    {"name": "gnp.\u{202E}txt", "text": "RLO spoof"},
                    {"name": "Work\u{200B}", "text": "ZWSP spoof clashes with Work"},
                    {"name": "\u{2066}Isolated\u{2069}", "text": "Isolate stripped"},
                    {"name": "\u{FEFF}Bom\u{00AD}Name\u{061C}\u{200D}", "text": "BOM+SHY+ALM+ZWJ stripped"},
                    {"name": "\u{55B6}\u{696D}\u{90E8}", "text": "CJK name"},
                    {"name": "\u{00C9}quipe Caf\u{00E9}", "text": "Accented name"},
                    {"name": "Team \u{1F600}", "text": "Emoji name"},
                ],
                "applyNewDefault": "\u{2066}Isolated\u{2069}",
                "applyReplyDefault": "Bom\u{200B}Name",
            }),
        )
        .expect("stripped and ordinary unicode names should succeed");

    let imported = res["imported"].as_array().unwrap();
    assert_eq!(imported[0]["savedName"], "gnp.txt");
    assert_eq!(imported[1]["savedName"], "Work (Outlook)");
    assert_eq!(imported[1]["action"], "renamed");
    assert_eq!(imported[2]["savedName"], "Isolated");
    assert_eq!(imported[3]["savedName"], "BomName");
    assert_eq!(imported[4]["savedName"], "\u{55B6}\u{696D}\u{90E8}");
    assert_eq!(imported[5]["savedName"], "\u{00C9}quipe Caf\u{00E9}");
    assert_eq!(imported[6]["savedName"], "Team \u{1F600}");

    assert_eq!(res["newDefault"], "Isolated");
    assert_eq!(res["replyDefault"], "BomName");
    let acct = s.mailbox.account(account).unwrap();
    assert_eq!(acct.signature, "Isolated");
    assert_eq!(acct.reply_signature(), "BomName");
}

#[test]
fn corr_f1_rejects_empty_and_whitespace_only_text_fallback() {
    let (mut s, account) = m365_session();

    let empty_cases: Vec<(&str, Value)> = vec![
        ("empty html and empty text", json!({"name": "EmptyBoth", "html": "", "text": ""})),
        ("null html and whitespace text", json!({"name": "NullHtmlWsText", "html": null, "text": "   \r\n\t "})),
        ("whitespace html and whitespace text", json!({"name": "WsBoth", "html": "  \n ", "text": " \t\r\n "})),
        ("omitted html and empty text", json!({"name": "EmptyTextOnly", "text": ""})),
    ];

    for (label, bad_item) in empty_cases {
        let before = s.mailbox.clone();
        let err = s
            .run(
                "signature.importOutlook",
                &json!({
                    "account": account,
                    "items": [
                        {"name": "ValidFirst", "text": "Valid body"},
                        bad_item,
                    ],
                }),
            )
            .unwrap_err();
        let parsed = parse_cmd_error(&err).expect("structured error");
        assert_eq!(parsed.code, OutlookImportCode::EmptyBody, "{label}: {err}");
        assert_eq!(parsed.item_index, Some(1), "{label}");
        assert_eq!(s.mailbox, before, "{label} mutated mailbox");
    }

    // Control: valid HTML with whitespace-only text still succeeds (HTML takes precedence).
    s.run("signature.importOutlook", &json!({"account": account, "items": [{"name": "HtmlWins", "html": "<p>Hello</p>", "text": "   "}]}))
        .expect("valid HTML with blank text must succeed");
    assert!(s.mailbox.signature("HtmlWins").unwrap().html().is_some());
}

#[test]
fn sec_f4_keep_both_enforces_max_signatures_cap() {
    let (mut s, account) = m365_session();
    s.mailbox.signatures.clear();
    for i in 0..100 {
        s.mailbox.signatures.push(Signature::plain_text(format!("Cap-{i}"), "local"));
    }
    let before = s.mailbox.clone();

    // Clashing keepBoth at MAX_SIGNATURES (100) must refuse atomically (kills SM09).
    let err = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [{"name": "Cap-0", "text": "Overflow keepBoth", "conflict": "keepBoth"}],
            }),
        )
        .expect_err("keepBoth at MAX_SIGNATURES must fail");
    let parsed = parse_cmd_error(&err).expect("structured error");
    assert_eq!(parsed.code, OutlookImportCode::TooManySignatures);
    assert_eq!(parsed.item_index, Some(0));
    assert_eq!(s.mailbox, before);
    assert_eq!(s.mailbox.signatures.len(), 100);
}

#[test]
fn corr_f2_crlf_normalization_counts_at_max_text_boundary() {
    let (mut s, account) = m365_session();

    // 1 'a' + (MAX_TEXT - 1) CRLF pairs = 19,999 raw chars -> exactly MAX_TEXT (10,000) normalized chars (kills CM02).
    let exact_crlf = format!("a{}", "\r\n".repeat(MAX_TEXT - 1));
    let exact_cr = format!("a{}", "\r".repeat(MAX_TEXT - 1));
    s.run(
        "signature.importOutlook",
        &json!({
            "account": account,
            "items": [
                {"name": "ExactCrlf", "text": exact_crlf},
                {"name": "ExactCr", "text": exact_cr},
            ],
        }),
    )
    .expect("exact MAX_TEXT after CRLF/CR normalization must pass");

    let sig_crlf = s.mailbox.signature("ExactCrlf").unwrap();
    assert_eq!(sig_crlf.plain().chars().count(), MAX_TEXT);
    assert!(!sig_crlf.plain().contains('\r'));
    let sig_cr = s.mailbox.signature("ExactCr").unwrap();
    assert_eq!(sig_cr.plain().chars().count(), MAX_TEXT);
    assert!(!sig_cr.plain().contains('\r'));

    // One more CRLF -> MAX_TEXT + 1 normalized chars -> TextTooLarge.
    let over_crlf = format!("a{}", "\r\n".repeat(MAX_TEXT));
    let err = s
        .run("signature.importOutlook", &json!({"account": account, "items": [{"name": "OverCrlf", "text": over_crlf}]}))
        .expect_err("MAX_TEXT + 1 normalized chars must fail");
    assert_eq!(error_code(&err), Some(OutlookImportCode::TextTooLarge));
}

#[test]
fn corr_f2_resolve_default_falls_back_to_skipped_and_existing_local_signatures() {
    let (mut s, account) = m365_session();
    s.run("signature.set", &json!({"name": "SkippedLocal", "text": "Keep local body"})).unwrap();
    s.run("signature.set", &json!({"name": "ExistingLocal", "text": "Other local"})).unwrap();

    // applyNewDefault targets a `skip`ped signature and applyReplyDefault targets an untouched local signature (kills CM07).
    let res = s
        .run(
            "signature.importOutlook",
            &json!({
                "account": account,
                "items": [{"name": "skippedlocal", "text": "Ignored incoming", "conflict": "skip"}],
                "applyNewDefault": "skippedlocal",
                "applyReplyDefault": "existinglocal",
            }),
        )
        .expect("defaults targeting skipped and existing local signatures should resolve");

    assert_eq!(res["imported"][0]["action"], "skipped");
    assert_eq!(res["newDefault"], "SkippedLocal");
    assert_eq!(res["replyDefault"], "ExistingLocal");
    assert_eq!(s.mailbox.signature("SkippedLocal").unwrap().plain(), "Keep local body");

    let acct = s.mailbox.account(account).unwrap();
    assert_eq!(acct.signature, "SkippedLocal");
    assert_eq!(acct.reply_signature(), "ExistingLocal");
}
