// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Schema, validation, deduplication, and hostile-input repair tests for [`crate::watch`].

use std::collections::VecDeque;

use proptest::prelude::*;

use crate::sync::ServerMessage;
use crate::watch::{
    MAX_EVENT_ATTACHMENTS, MAX_EXPORT_DIR_LEN, MAX_LABEL_LEN, MAX_LINK_ID, MAX_PATTERN_LEN, MAX_PATTERNS_PER_RULE, MAX_SEEN_IDS_PER_RULE,
    MAX_SNIPPET_CHARS, MAX_THREAD_IDS_PER_RULE, MAX_WATCH_EVENTS, MAX_WATCH_RULES, WATCH_STATE_VERSION, WatchError, WatchEvent, WatchMatchMode,
    WatchRule, WatchState, WatchStatus, dedup_key, normalize_link_id, validate_export_dir, validate_label, validate_patterns, validate_rule_id,
};
use crate::{Account, AccountKind, FolderKind, Id, Mailbox, Message};

pub(crate) fn make_mailbox() -> (Mailbox, Id, Id, Id, Id) {
    let mut mb = Mailbox::default();
    let acct1 = mb.add_account(Account { name: "Primary".into(), email: "alice@example.org".into(), kind: AccountKind::Imap, ..Default::default() });
    let acct2 = mb.add_account(Account { name: "Work".into(), email: "work@example.com".into(), kind: AccountKind::Microsoft, ..Default::default() });
    let inbox1 = mb.folder_of_kind(acct1, FolderKind::Inbox).unwrap();
    let inbox2 = mb.folder_of_kind(acct2, FolderKind::Inbox).unwrap();
    (mb, acct1, inbox1, acct2, inbox2)
}

pub(crate) fn base_rule(id: &str) -> WatchRule {
    WatchRule {
        id: id.into(),
        label: "Test Watch".into(),
        status: WatchStatus::Active,
        account: None,
        folder: None,
        from_contains: vec!["billing@acme.example".into()],
        subject_contains: vec!["invoice".into()],
        match_mode: WatchMatchMode::Any,
        track_threads: true,
        export_dir: None,
        match_count: 0,
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
        seen_ids: VecDeque::new(),
        tracked_msg_ids: VecDeque::new(),
        tracked_threads: VecDeque::new(),
    }
}

#[test]
fn validate_rule_id_enforces_slug_grammar() {
    assert_eq!(validate_rule_id("a").unwrap(), "a");
    assert_eq!(validate_rule_id("0").unwrap(), "0");
    assert_eq!(validate_rule_id("acme-invoices_2026").unwrap(), "acme-invoices_2026");
    let max_slug = "a".repeat(64);
    assert_eq!(validate_rule_id(&max_slug).unwrap(), max_slug);

    for bad in ["", "-lead", "_lead", "Upper", "has space", "a/b", "a.b", "café", "a\0b", &"a".repeat(65)] {
        assert!(matches!(validate_rule_id(bad), Err(WatchError::InvalidRuleId(_))), "expected error for {bad:?}");
    }
}

#[test]
fn validate_label_enforces_length_and_no_control_chars() {
    assert_eq!(validate_label("  Acme Billing  ").unwrap(), "Acme Billing");
    let max_lbl = "é".repeat(MAX_LABEL_LEN);
    assert_eq!(validate_label(&max_lbl).unwrap(), max_lbl);

    for bad in ["", "   ", &"x".repeat(MAX_LABEL_LEN + 1), "line1\nline2", "has\r", "nul\0byte", "\u{0007}bell"] {
        assert!(matches!(validate_label(bad), Err(WatchError::InvalidLabel(_))), "expected error for {bad:?}");
    }
}

#[test]
fn validate_patterns_enforces_non_empty_union_and_caps() {
    let (f, s) = validate_patterns(&["  alice  ".into()], &["  Invoice ".into()]).unwrap();
    assert_eq!(f, vec!["alice"]);
    assert_eq!(s, vec!["Invoice"]);
    assert!(validate_patterns(&["alice".into()], &[]).is_ok());
    assert!(validate_patterns(&[], &["invoice".into()]).is_ok());
    assert!(validate_patterns(&["a".repeat(MAX_PATTERN_LEN)], &[]).is_ok());

    assert!(matches!(validate_patterns(&[], &[]), Err(WatchError::InvalidPatterns(_))));
    assert!(matches!(validate_patterns(&["   ".into()], &[]), Err(WatchError::InvalidPatterns(_))));
    assert!(matches!(validate_patterns(&[], &["".into()]), Err(WatchError::InvalidPatterns(_))));
    assert!(matches!(validate_patterns(&["bad\0pat".into()], &[]), Err(WatchError::InvalidPatterns(_))));
    assert!(matches!(validate_patterns(&["a".repeat(MAX_PATTERN_LEN + 1)], &[]), Err(WatchError::InvalidPatterns(_))));

    let too_many: Vec<String> = (0..=MAX_PATTERNS_PER_RULE).map(|i| format!("p{i}")).collect();
    assert!(matches!(validate_patterns(&too_many, &[]), Err(WatchError::InvalidPatterns(_))));
    assert!(matches!(validate_patterns(&[], &too_many), Err(WatchError::InvalidPatterns(_))));
}

#[test]
fn validate_export_dir_blocks_traversal_hidden_bidi_control_and_windows_reserved() {
    for ok in ["invoices", "clients/acme-2026", "a/b/c/d", &"x".repeat(MAX_EXPORT_DIR_LEN)] {
        assert_eq!(validate_export_dir(ok).unwrap(), ok);
    }

    let hostile = [
        "",
        "/abs",
        "trailing/",
        "/",
        "a//b",
        "a/b/c/d/e",
        r"a\b",
        ".",
        "..",
        "a/./b",
        "a/../b",
        ".hidden",
        "a/.env",
        "bad\0nul",
        "bad\nline",
        "bad\ttab",
        "bidi\u{202e}txt",
        "bidi\u{2066}iso",
        "zwsp\u{200b}dir",
        "bom\u{feff}dir",
        "alm\u{061c}dir",
        "shy\u{00ad}dir",
        "CON",
        "con",
        "PRN",
        "aux",
        "NuL",
        "COM1",
        "com9",
        "LPT1",
        "lpt9",
        "com\u{00b9}",
        "lpt\u{00b3}",
        "conin$",
        "conout$",
        "con.txt",
        "clients/NUL.md",
        "trail ",
        "trail.",
        " lead",
        "a:b",
        "a*b",
        "a?b",
        "a\"b",
        "a<b",
        "a>b",
        "a|b",
    ];
    for bad in hostile {
        assert!(matches!(validate_export_dir(bad), Err(WatchError::InvalidExportDir(_))), "expected error for {bad:?}");
    }
    assert!(matches!(validate_export_dir(&"a".repeat(MAX_EXPORT_DIR_LEN + 1)), Err(WatchError::InvalidExportDir(_))));
}

#[test]
fn normalize_link_id_and_dedup_key_priority() {
    assert_eq!(normalize_link_id("  <Msg-1@Example.ORG>  ").as_deref(), Some("msg-1@example.org"));
    assert_eq!(normalize_link_id("plain@host").as_deref(), Some("plain@host"));
    assert_eq!(normalize_link_id(""), None);
    assert_eq!(normalize_link_id("<>"), None);
    assert_eq!(normalize_link_id("   "), None);
    assert_eq!(normalize_link_id("bad\0id"), None);
    assert_eq!(normalize_link_id(&"a".repeat(MAX_LINK_ID)).map(|s| s.len()), Some(MAX_LINK_ID));
    assert_eq!(normalize_link_id(&"a".repeat(MAX_LINK_ID + 1)), None);

    let (mut mb, acct1, inbox1, _acct2, _inbox2) = make_mailbox();
    if let Ok(f) = mb.folder_mut(inbox1) {
        f.remote = "INBOX".into();
        f.uid_validity = 77;
    }

    let m_imap = Message {
        id: 10,
        account: acct1,
        folder: inbox1,
        uid: 42,
        message_id: "<M1@Example.ORG>".into(),
        server: Some(ServerMessage { id: "SRV-1".into(), ..Default::default() }),
        ..Default::default()
    };
    assert_eq!(dedup_key(&mb, &m_imap), format!("imap:{acct1}:INBOX:77:42"));

    let m_srv = Message {
        id: 11,
        account: acct1,
        folder: inbox1,
        uid: 0,
        message_id: "<M2@Example.ORG>".into(),
        server: Some(ServerMessage { id: "SRV-99".into(), ..Default::default() }),
        ..Default::default()
    };
    assert_eq!(dedup_key(&mb, &m_srv), format!("srv:{acct1}:SRV-99"));

    let m_mid = Message { id: 12, account: acct1, folder: inbox1, message_id: " <M3@Example.ORG> ".into(), ..Default::default() };
    assert_eq!(dedup_key(&mb, &m_mid), format!("mid:{acct1}:m3@example.org"));

    let m_local = Message { id: 13, account: acct1, folder: inbox1, ..Default::default() };
    assert_eq!(dedup_key(&mb, &m_local), "local:13");
}

#[test]
fn repair_enforces_all_caps_and_sanitizes_hostile_state() {
    let mut state = WatchState { version: 0, rules: Vec::new(), events: VecDeque::new(), next_seq: 0, dropped_events: 0 };

    let mut bad_id = base_rule("../BAD");
    bad_id.label = "Bad".into();
    state.rules.push(bad_id);

    let mut hostile = base_rule("good-1");
    hostile.label = format!("  bad\0label\n{}  ", "a".repeat(MAX_LABEL_LEN + 50));
    hostile.export_dir = Some("../escape".into());
    hostile.from_contains = (0..(MAX_PATTERNS_PER_RULE + 10)).map(|i| format!("p{i}_{}", "x".repeat(MAX_PATTERN_LEN + 10))).collect();
    hostile.seen_ids = (0..(MAX_SEEN_IDS_PER_RULE + 25)).map(|i| format!("seen-{i}")).collect();
    hostile.tracked_msg_ids = (0..(MAX_THREAD_IDS_PER_RULE + 25)).map(|i| format!("<ID-{i}@Example.ORG>")).collect();
    hostile.tracked_threads = (0..(MAX_THREAD_IDS_PER_RULE + 25)).map(|i| (1, format!("T-{i}"))).collect();
    state.rules.push(hostile);

    state.rules.push(base_rule("good-1"));
    for i in 2..(MAX_WATCH_RULES + 20) {
        state.rules.push(base_rule(&format!("rule-{i}")));
    }

    for i in 1..=(MAX_WATCH_EVENTS as u64 + 15) {
        state.events.push_back(WatchEvent {
            seq: i * 10,
            rule_id: "good-1".into(),
            snippet: "z".repeat(MAX_SNIPPET_CHARS + 50),
            attachments: (0..(MAX_EVENT_ATTACHMENTS + 5)).map(|k| format!("a{k}.txt")).collect(),
            ..Default::default()
        });
    }

    state.repair();

    assert_eq!(state.version, WATCH_STATE_VERSION);
    assert_eq!(state.rules.len(), MAX_WATCH_RULES);
    assert_eq!(state.rules[0].id, "good-1");
    assert_eq!(state.rules.iter().filter(|r| r.id == "good-1").count(), 1);
    assert!(!state.rules[0].label.chars().any(char::is_control));
    assert!(state.rules[0].label.chars().count() <= MAX_LABEL_LEN);
    assert_eq!(state.rules[0].export_dir, None);
    assert_eq!(state.rules[0].from_contains.len(), MAX_PATTERNS_PER_RULE);
    assert!(state.rules[0].from_contains.iter().all(|p| p.chars().count() <= MAX_PATTERN_LEN));
    assert_eq!(state.rules[0].seen_ids.len(), MAX_SEEN_IDS_PER_RULE);
    assert_eq!(state.rules[0].tracked_msg_ids.len(), MAX_THREAD_IDS_PER_RULE);
    assert!(state.rules[0].tracked_msg_ids.iter().all(|id| !id.contains('<') && id == &id.to_ascii_lowercase()));
    assert_eq!(state.rules[0].tracked_threads.len(), MAX_THREAD_IDS_PER_RULE);

    assert_eq!(state.events.len(), MAX_WATCH_EVENTS);
    assert_eq!(state.dropped_events, 15);
    assert_eq!(state.next_seq, (MAX_WATCH_EVENTS as u64 + 15) * 10 + 1);
    assert!(state.events.iter().all(|e| e.snippet.chars().count() <= MAX_SNIPPET_CHARS));
    assert!(state.events.iter().all(|e| e.attachments.len() <= MAX_EVENT_ATTACHMENTS));

    let json = serde_json::to_string(&state).unwrap();
    assert!(json.contains("\"nextSeq\""));
    assert!(json.contains("\"droppedEvents\""));
    let back: WatchState = serde_json::from_str(&json).unwrap();
    assert_eq!(back, state);
}

#[test]
fn add_rule_enforces_uniqueness_and_max_watch_rules() {
    let mut state = WatchState::new();
    for i in 0..MAX_WATCH_RULES {
        state.add_rule(base_rule(&format!("r-{i}"))).unwrap();
    }
    assert!(matches!(state.add_rule(base_rule("r-0")), Err(WatchError::DuplicateRuleId(_))));
    assert!(matches!(state.add_rule(base_rule("r-overflow")), Err(WatchError::TooManyRules { max: MAX_WATCH_RULES })));
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn validators_and_json_repair_never_panic_on_hostile_strings(raw in ".*") {
        let _ = validate_rule_id(&raw);
        let _ = validate_label(&raw);
        let _ = validate_patterns(std::slice::from_ref(&raw), &[]);
        if let Ok(valid_dir) = validate_export_dir(&raw) {
            prop_assert!(valid_dir.chars().count() <= MAX_EXPORT_DIR_LEN);
            prop_assert!(!valid_dir.starts_with('/'));
            prop_assert!(!valid_dir.ends_with('/'));
            prop_assert!(!valid_dir.contains('\\'));
            prop_assert!(!valid_dir.contains('\0'));
            prop_assert!(valid_dir.split('/').count() <= 4);
            for seg in valid_dir.split('/') {
                prop_assert!(!seg.is_empty());
                prop_assert!(!seg.starts_with('.'));
                prop_assert!(seg != "." && seg != "..");
            }
        }
        if let Some(norm) = normalize_link_id(&raw) {
            prop_assert!(!norm.is_empty());
            prop_assert!(norm.len() <= MAX_LINK_ID);
            prop_assert!(!norm.chars().any(char::is_control));
        }
        if let Ok(mut parsed) = serde_json::from_str::<WatchState>(&raw) {
            parsed.repair();
            prop_assert!(parsed.rules.len() <= MAX_WATCH_RULES);
            prop_assert!(parsed.events.len() <= MAX_WATCH_EVENTS);
            prop_assert!(parsed.next_seq >= 1);
        }
    }
}
