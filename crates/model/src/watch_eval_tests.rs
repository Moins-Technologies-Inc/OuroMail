// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Evaluation, thread tracking, retroactive scanning, and cursor tests for [`crate::watch`].

use proptest::prelude::*;

use crate::sync::ServerMessage;
use crate::watch::{
    DEFAULT_RETROACTIVE_LIMIT, DEFAULT_RETROACTIVE_WINDOW_SECS, MAX_EVENT_ATTACHMENTS, MAX_REFERENCES, MAX_RETROACTIVE_LIMIT, MAX_SEEN_IDS_PER_RULE,
    MAX_SNIPPET_CHARS, MAX_THREAD_IDS_PER_RULE, MAX_WATCH_EVENTS, MAX_WATCH_RULES, MatchReason, WatchAccount, WatchError, WatchFolder,
    WatchMatchMode, WatchState, WatchStatus, ack_events, evaluate_messages, evaluate_retroactive, query_events, record_fetched_thread_links,
};
use crate::watch_tests::{base_rule, make_mailbox};
use crate::{Account, Address, Attachment, Body, FolderKind, Id, Mailbox, Message};

#[test]
fn evaluate_any_and_all_modes_and_vacuous_rule_guard() {
    let (mut mb, _acct1, inbox1, _acct2, _inbox2) = make_mailbox();
    let now = 1_700_000_100;

    let id_from_only = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme Billing", "billing@acme.example"),
            subject: "Quarterly update".into(),
            message_id: "m-from@example.org".into(),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();
    let id_subj_only = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Random", "other@example.org"),
            subject: "Your INVOICE #42".into(),
            message_id: "m-subj@example.org".into(),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();
    let id_both = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Bob", "bob@acme.example"),
            subject: "Receipt attached".into(),
            message_id: "m-both@example.org".into(),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();

    let mut state_any = WatchState::new();
    let mut r_any = base_rule("any-rule");
    r_any.track_threads = false;
    state_any.add_rule(r_any).unwrap();
    let evs = evaluate_messages(&mut state_any, &mb, &[id_from_only, id_subj_only], now, MatchReason::Pattern);
    assert_eq!(evs.len(), 2);
    assert!(evs.iter().all(|e| e.match_reason == MatchReason::Pattern));

    let mut state_all = WatchState::new();
    let mut r_all = base_rule("all-rule");
    r_all.from_contains = vec!["billing@acme.example".into(), "bob@acme.example".into()];
    r_all.subject_contains = vec!["invoice".into(), "receipt".into()];
    r_all.match_mode = WatchMatchMode::All;
    r_all.track_threads = false;
    state_all.add_rule(r_all).unwrap();
    let evs_all = evaluate_messages(&mut state_all, &mb, &[id_from_only, id_subj_only, id_both], now, MatchReason::Pattern);
    assert_eq!(evs_all.len(), 1);
    assert_eq!(evs_all[0].message_id, id_both);

    let mut state_all_subj = WatchState::new();
    let mut r_all_subj = base_rule("all-subj-only");
    r_all_subj.from_contains.clear();
    r_all_subj.subject_contains = vec!["invoice".into()];
    r_all_subj.match_mode = WatchMatchMode::All;
    r_all_subj.track_threads = false;
    state_all_subj.add_rule(r_all_subj).unwrap();
    let evs_subj = evaluate_messages(&mut state_all_subj, &mb, &[id_from_only, id_subj_only], now, MatchReason::Pattern);
    assert_eq!(evs_subj.len(), 1);
    assert_eq!(evs_subj[0].message_id, id_subj_only);

    let mut state_vac = WatchState::new();
    for (id, mode) in [("vac-any", WatchMatchMode::Any), ("vac-all", WatchMatchMode::All)] {
        let mut r = base_rule(id);
        r.from_contains.clear();
        r.subject_contains.clear();
        r.match_mode = mode;
        r.track_threads = false;
        state_vac.rules.push(r);
    }
    let evs_vac = evaluate_messages(&mut state_vac, &mb, &[id_from_only, id_subj_only, id_both], now, MatchReason::Pattern);
    assert!(evs_vac.is_empty());
}

#[test]
fn evaluate_respects_status_done_draft_folder_and_account_filters() {
    let (mut mb, acct1, inbox1, _acct2, inbox2) = make_mailbox();
    let junk1 = mb.folder_of_kind(acct1, FolderKind::Junk).unwrap();
    let sent1 = mb.folder_of_kind(acct1, FolderKind::Sent).unwrap();
    let deleted1 = mb.folder_of_kind(acct1, FolderKind::Deleted).unwrap();
    let outbox1 = mb.folder_of_kind(acct1, FolderKind::Outbox).unwrap();
    let custom1 = mb.add_folder(acct1, None, "Invoices").unwrap();
    let now = 1_700_000_200;

    let add = |mb: &mut Mailbox, folder: Id, draft: bool, mid: &str| {
        mb.add_message(Message {
            folder,
            draft,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice".into(),
            message_id: mid.into(),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap()
    };

    let m_inbox1 = add(&mut mb, inbox1, false, "i1@ex");
    let m_draft = add(&mut mb, inbox1, true, "dr@ex");
    let m_junk = add(&mut mb, junk1, false, "jk@ex");
    let m_sent = add(&mut mb, sent1, false, "st@ex");
    let m_deleted = add(&mut mb, deleted1, false, "dl@ex");
    let m_outbox = add(&mut mb, outbox1, false, "ob@ex");
    let m_custom = add(&mut mb, custom1, false, "cu@ex");
    let m_inbox2 = add(&mut mb, inbox2, false, "i2@ex");
    let all_ids = [m_inbox1, m_draft, m_junk, m_sent, m_deleted, m_outbox, m_custom, m_inbox2];

    let mut state = WatchState::new();
    state.add_rule(base_rule("default-inbox")).unwrap();
    let mut done = base_rule("done-rule");
    done.status = WatchStatus::Done;
    state.add_rule(done).unwrap();
    let mut junk_rule = base_rule("junk-rule");
    junk_rule.folder = Some(WatchFolder::Kind(FolderKind::Junk));
    state.add_rule(junk_rule).unwrap();
    let mut custom_rule = base_rule("custom-rule");
    custom_rule.folder = Some(WatchFolder::Id(custom1));
    state.add_rule(custom_rule).unwrap();
    let mut acct_email = base_rule("acct2-email");
    acct_email.account = Some(WatchAccount::Email("WORK@EXAMPLE.COM".into()));
    state.add_rule(acct_email).unwrap();
    let mut acct_id = base_rule("acct1-id");
    acct_id.account = Some(WatchAccount::AccountId(acct1));
    state.add_rule(acct_id).unwrap();

    let evs = evaluate_messages(&mut state, &mb, &all_ids, now, MatchReason::Pattern);
    let pairs: Vec<(&str, Id)> = evs.iter().map(|e| (e.rule_id.as_str(), e.message_id)).collect();

    assert!(pairs.contains(&("default-inbox", m_inbox1)));
    assert!(pairs.contains(&("default-inbox", m_inbox2)));
    assert!(!pairs.iter().any(|(_, mid)| *mid == m_draft), "drafts must never match");
    assert!(!pairs.iter().any(|(r, _)| *r == "done-rule"), "done rules must never match");
    assert!(!pairs.iter().any(|(r, m)| *r == "default-inbox" && [m_junk, m_sent, m_deleted, m_outbox, m_custom].contains(m)));
    assert!(pairs.contains(&("junk-rule", m_junk)));
    assert!(pairs.contains(&("custom-rule", m_custom)));
    assert_eq!(pairs.iter().filter(|(r, _)| *r == "acct2-email").map(|(_, m)| *m).collect::<Vec<_>>(), vec![m_inbox2]);
    assert_eq!(pairs.iter().filter(|(r, _)| *r == "acct1-id").map(|(_, m)| *m).collect::<Vec<_>>(), vec![m_inbox1]);
}

#[test]
fn dedup_and_thread_tracking_rfc5322_references_cap_and_server_thread() {
    let (mut mb, acct1, inbox1, _acct2, inbox2) = make_mailbox();
    let now = 1_700_000_300;

    let root = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 100".into(),
            message_id: "<ROOT-1@Acme.Example>".into(),
            server: Some(ServerMessage { id: "srv-root".into(), thread: "CONV-42".into(), ..Default::default() }),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();

    let reply_irt = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Other", "person@other.example"),
            subject: "Re: follow up".into(),
            message_id: "reply-irt@other.example".into(),
            in_reply_to: "<root-1@acme.example>".into(),
            date: now + 10,
            received: now + 10,
            ..Default::default()
        })
        .unwrap();

    let mut refs_in_window: Vec<String> = (0..40).map(|i| format!("noise-{i}@example.org")).collect();
    refs_in_window[40 - MAX_REFERENCES] = "root-1@acme.example".into();
    let reply_refs_ok = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Other", "person@other.example"),
            subject: "Another reply".into(),
            message_id: "reply-refs-ok@other.example".into(),
            references: refs_in_window,
            date: now + 20,
            received: now + 20,
            ..Default::default()
        })
        .unwrap();

    let mut refs_too_old: Vec<String> = (0..40).map(|i| format!("ancient-{i}@example.org")).collect();
    refs_too_old[0] = "root-1@acme.example".into();
    let reply_refs_miss = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Other", "person@other.example"),
            subject: "Ancient ancestor".into(),
            message_id: "reply-refs-miss@other.example".into(),
            references: refs_too_old,
            date: now + 30,
            received: now + 30,
            ..Default::default()
        })
        .unwrap();

    let reply_srv_thread = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Other", "person@other.example"),
            subject: "Graph conversation reply".into(),
            message_id: "reply-srv@other.example".into(),
            server: Some(ServerMessage { id: "srv-reply".into(), thread: "CONV-42".into(), ..Default::default() }),
            date: now + 40,
            received: now + 40,
            ..Default::default()
        })
        .unwrap();

    let other_acct_thread = mb
        .add_message(Message {
            folder: inbox2,
            from: Address::new("Other", "person@other.example"),
            subject: "Cross account collision".into(),
            message_id: "cross-acct@other.example".into(),
            server: Some(ServerMessage { id: "srv-cross".into(), thread: "CONV-42".into(), ..Default::default() }),
            date: now + 50,
            received: now + 50,
            ..Default::default()
        })
        .unwrap();

    let mut state = WatchState::new();
    state.add_rule(base_rule("tracked")).unwrap();
    let mut untracked = base_rule("untracked");
    untracked.track_threads = false;
    state.add_rule(untracked).unwrap();

    let evs1 = evaluate_messages(
        &mut state,
        &mb,
        &[root, reply_irt, reply_refs_ok, reply_refs_miss, reply_srv_thread, other_acct_thread],
        now,
        MatchReason::Pattern,
    );

    let tracked_evs: Vec<(Id, MatchReason)> = evs1.iter().filter(|e| e.rule_id == "tracked").map(|e| (e.message_id, e.match_reason)).collect();
    assert_eq!(
        tracked_evs,
        vec![
            (root, MatchReason::Pattern),
            (reply_irt, MatchReason::Thread),
            (reply_refs_ok, MatchReason::Thread),
            (reply_srv_thread, MatchReason::Thread),
        ]
    );
    let untracked_evs: Vec<Id> = evs1.iter().filter(|e| e.rule_id == "untracked").map(|e| e.message_id).collect();
    assert_eq!(untracked_evs, vec![root]);
    assert_eq!(state.rule("tracked").unwrap().match_count, 4);
    assert!(state.rule("tracked").unwrap().tracked_threads.contains(&(acct1, "CONV-42".into())));

    let evs2 = evaluate_messages(&mut state, &mb, &[root, reply_irt, reply_srv_thread], now + 60, MatchReason::Pattern);
    assert!(evs2.is_empty());
    assert_eq!(state.rule("tracked").unwrap().match_count, 4);
}

#[test]
fn record_fetched_thread_links_populates_links_without_duplicate_event() {
    let (mut mb, _acct1, inbox1, _acct2, _inbox2) = make_mailbox();
    let now = 1_700_000_400;

    let stub_id = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice 200".into(),
            unfetched: true,
            server: Some(ServerMessage { id: "graph-msg-1".into(), ..Default::default() }),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();

    let other_id = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Nobody", "nobody@example.org"),
            subject: "Hello".into(),
            message_id: "unmatched@example.org".into(),
            server: Some(ServerMessage { id: "graph-msg-other".into(), ..Default::default() }),
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();

    let mut state = WatchState::new();
    let mut rule = base_rule("export-watch");
    rule.export_dir = Some("invoices/acme".into());
    state.add_rule(rule).unwrap();

    let evs = evaluate_messages(&mut state, &mb, &[stub_id], now, MatchReason::Pattern);
    assert_eq!(evs.len(), 1);
    assert!(evs[0].export_pending);

    if let Ok(m) = mb.message_mut(stub_id) {
        m.unfetched = false;
        m.message_id = "<fetched-200@acme.example>".into();
        m.in_reply_to = "<parent-199@acme.example>".into();
        m.references = vec!["<root-198@acme.example>".into()];
    }

    let added = record_fetched_thread_links(&mut state, &mb, &[stub_id, other_id]);
    assert_eq!(added, 3);
    assert_eq!(state.events.len(), 1);
    assert_eq!(state.rule("export-watch").unwrap().match_count, 1);
    assert!(!state.rule("export-watch").unwrap().tracked_msg_ids.contains(&"unmatched@example.org".to_string()));

    let reply_id = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Partner", "partner@other.example"),
            subject: "Re: thanks".into(),
            in_reply_to: "<fetched-200@acme.example>".into(),
            message_id: "reply-201@other.example".into(),
            date: now + 60,
            received: now + 60,
            ..Default::default()
        })
        .unwrap();
    let reply_evs = evaluate_messages(&mut state, &mb, &[reply_id], now + 60, MatchReason::Pattern);
    assert_eq!(reply_evs.len(), 1);
    assert_eq!(reply_evs[0].match_reason, MatchReason::Thread);
    assert!(!reply_evs[0].export_pending);
}

#[test]
fn event_fields_caps_fifo_eviction_and_cursor_ack() {
    let (mut mb, _acct1, inbox1, _acct2, _inbox2) = make_mailbox();
    let now = 1_700_000_500;

    let mut atts = Vec::new();
    for i in 0..(MAX_EVENT_ATTACHMENTS + 5) {
        atts.push(Attachment::new(format!("file-{i}.pdf"), "application/pdf", vec![1]));
    }
    let long_body = format!("  hello\n\t{}  ", "é".repeat(MAX_SNIPPET_CHARS + 50));
    let m1 = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            to: vec![Address::new("Alice", "alice@example.org")],
            subject: "Invoice details".into(),
            message_id: "m-fields@acme.example".into(),
            date: now,
            received: now + 5,
            body: Body { text: long_body, html: None },
            attachments: atts,
            ..Default::default()
        })
        .unwrap();

    let mut state = WatchState::new();
    state.add_rule(base_rule("fields")).unwrap();
    let evs = evaluate_messages(&mut state, &mb, &[m1], now + 10, MatchReason::Pattern);
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].seq, 1);
    assert_eq!(evs[0].snippet.chars().count(), MAX_SNIPPET_CHARS);
    assert!(evs[0].snippet.starts_with("hello "));
    assert_eq!(evs[0].attachments.len(), MAX_EVENT_ATTACHMENTS);
    assert_eq!(evs[0].date, mailcraft_time::format_iso_utc(now));
    assert_eq!(evs[0].received, mailcraft_time::format_iso_utc(now + 5));
    assert!(evs[0].from.contains("billing@acme.example"));
    assert!(evs[0].to.contains("alice@example.org"));

    let mut cap_state = WatchState::new();
    let mut rule = base_rule("caps");
    rule.track_threads = true;
    for i in 0..MAX_SEEN_IDS_PER_RULE {
        rule.seen_ids.push_back(format!("pre-{i}"));
    }
    for i in 0..MAX_THREAD_IDS_PER_RULE {
        rule.tracked_msg_ids.push_back(format!("pre-mid-{i}@ex"));
    }
    cap_state.add_rule(rule).unwrap();

    let mut ids = Vec::new();
    for i in 0..(MAX_WATCH_EVENTS + 5) {
        let mid = mb
            .add_message(Message {
                folder: inbox1,
                from: Address::new("Acme", "billing@acme.example"),
                subject: format!("Invoice #{i}"),
                message_id: format!("ev-{i}@acme.example"),
                date: now + i as i64,
                received: now + i as i64,
                ..Default::default()
            })
            .unwrap();
        ids.push(mid);
    }
    let emitted = evaluate_messages(&mut cap_state, &mb, &ids, now + 5000, MatchReason::Pattern);
    assert_eq!(emitted.len(), MAX_WATCH_EVENTS + 5);
    assert_eq!(cap_state.events.len(), MAX_WATCH_EVENTS);
    assert_eq!(cap_state.dropped_events, 5);
    assert_eq!(cap_state.events.front().unwrap().seq, 6);
    assert_eq!(cap_state.events.back().unwrap().seq, (MAX_WATCH_EVENTS + 5) as u64);
    assert_eq!(cap_state.next_seq, (MAX_WATCH_EVENTS + 6) as u64);

    let r = cap_state.rule("caps").unwrap();
    assert_eq!(r.seen_ids.len(), MAX_SEEN_IDS_PER_RULE);
    assert!(!r.seen_ids.contains(&"pre-0".to_string()));
    assert!(r.seen_ids.contains(&format!("pre-{}", MAX_SEEN_IDS_PER_RULE - 1)));
    assert_eq!(r.tracked_msg_ids.len(), MAX_THREAD_IDS_PER_RULE);
    assert!(!r.tracked_msg_ids.contains(&"pre-mid-0@ex".to_string()));

    let page = query_events(&cap_state, Some(10), Some("caps"), Some(3));
    assert_eq!(page.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![11, 12, 13]);
    assert!(query_events(&cap_state, None, Some("other"), None).is_empty());

    let acked = ack_events(&mut cap_state, 12);
    assert_eq!(acked, 7);
    assert_eq!(cap_state.events.front().unwrap().seq, 13);
    assert_eq!(cap_state.dropped_events, 5);
    assert_eq!(cap_state.next_seq, (MAX_WATCH_EVENTS + 6) as u64);
}

#[test]
fn retroactive_evaluation_window_limit_ordering_and_errors() {
    let (mut mb, _acct1, inbox1, _acct2, _inbox2) = make_mailbox();
    let now = 1_700_000_000;

    let old_msg = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Old Invoice".into(),
            message_id: "old@acme.example".into(),
            date: now - DEFAULT_RETROACTIVE_WINDOW_SECS - 10,
            received: now - DEFAULT_RETROACTIVE_WINDOW_SECS - 10,
            ..Default::default()
        })
        .unwrap();
    let root = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice A".into(),
            message_id: "retro-root@acme.example".into(),
            date: now - 100,
            received: now - 100,
            ..Default::default()
        })
        .unwrap();
    let reply = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Bob", "bob@other.example"),
            subject: "Re: thanks".into(),
            message_id: "retro-reply@other.example".into(),
            in_reply_to: "retro-root@acme.example".into(),
            date: now - 50,
            received: now - 50,
            ..Default::default()
        })
        .unwrap();
    let newest = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice B".into(),
            message_id: "retro-newest@acme.example".into(),
            date: now - 10,
            received: now - 10,
            ..Default::default()
        })
        .unwrap();
    let draft_msg = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice Draft".into(),
            message_id: "retro-draft@acme.example".into(),
            date: now - 5,
            received: now - 5,
            draft: true,
            ..Default::default()
        })
        .unwrap();

    let mut state = WatchState::new();
    state.add_rule(base_rule("retro")).unwrap();

    assert!(matches!(evaluate_retroactive(&mut state, &mb, "missing", now, None, None), Err(WatchError::RuleNotFound(_))));
    assert!(matches!(evaluate_retroactive(&mut state, &mb, "retro", now, None, Some(-1)), Err(WatchError::InvalidRetroactiveWindow(_))));

    let evs = evaluate_retroactive(&mut state, &mb, "retro", now, None, None).unwrap();
    assert_eq!(evs.iter().map(|e| e.message_id).collect::<Vec<_>>(), vec![newest, reply, root]);
    assert!(evs.iter().all(|e| e.match_reason == MatchReason::Retroactive));
    assert!(!evs.iter().any(|e| e.message_id == old_msg));
    assert!(!evs.iter().any(|e| e.message_id == draft_msg), "drafts must be excluded from retroactive scans");
    let evs_again = evaluate_retroactive(&mut state, &mb, "retro", now, None, None).unwrap();
    assert!(evs_again.is_empty(), "second retroactive scan must dedup via seen_ids");
    assert_eq!(state.rule("retro").unwrap().match_count, 3);

    let mut big_mb = Mailbox::default();
    let acct = big_mb.add_account(Account { email: "u@example.org".into(), ..Default::default() });
    let inbox = big_mb.folder_of_kind(acct, FolderKind::Inbox).unwrap();
    for i in 0..(MAX_RETROACTIVE_LIMIT + 50) {
        big_mb
            .add_message(Message {
                folder: inbox,
                from: Address::new("Acme", "billing@acme.example"),
                subject: format!("Invoice {i}"),
                message_id: format!("bulk-{i}@acme.example"),
                date: now - (i as i64),
                received: now - (i as i64),
                ..Default::default()
            })
            .unwrap();
    }
    let mut s_default = WatchState::new();
    s_default.add_rule(base_rule("def")).unwrap();
    let evs_def = evaluate_retroactive(&mut s_default, &big_mb, "def", now, None, None).unwrap();
    assert_eq!(evs_def.len(), DEFAULT_RETROACTIVE_LIMIT);

    let mut s_max = WatchState::new();
    s_max.add_rule(base_rule("max")).unwrap();
    let evs_max = evaluate_retroactive(&mut s_max, &big_mb, "max", now, Some(MAX_RETROACTIVE_LIMIT + 100), None).unwrap();
    assert_eq!(evs_max.len(), MAX_RETROACTIVE_LIMIT);
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn evaluate_and_repair_never_panic_on_hostile_rfc5322_headers(
        mid in ".*",
        irt in ".*",
        refs in proptest::collection::vec(".*", 0..48),
        srv_thread in ".*",
        subject in ".*",
        body in ".*",
    ) {
        let (mut mb, _acct1, inbox1, _acct2, _inbox2) = make_mailbox();
        let now = 1_700_000_000;
        let msg_id = mb
            .add_message(Message {
                folder: inbox1,
                from: Address::new("Sender", "billing@acme.example"),
                subject,
                message_id: mid,
                in_reply_to: irt,
                references: refs,
                body: Body { text: body, html: None },
                server: Some(ServerMessage { id: "srv-prop".into(), thread: srv_thread, ..Default::default() }),
                date: now,
                received: now,
                ..Default::default()
            })
            .unwrap();

        let mut state = WatchState::new();
        state.add_rule(base_rule("prop-rule")).unwrap();
        let evs = evaluate_messages(&mut state, &mb, &[msg_id], now, MatchReason::Pattern);
        prop_assert!(evs.len() <= 1);
        for ev in &evs {
            prop_assert!(ev.snippet.chars().count() <= MAX_SNIPPET_CHARS);
            prop_assert!(ev.attachments.len() <= MAX_EVENT_ATTACHMENTS);
        }
        state.repair();
        prop_assert!(state.rules.len() <= MAX_WATCH_RULES);
        prop_assert!(state.events.len() <= MAX_WATCH_EVENTS);
        prop_assert!(state.next_seq >= 1);
    }
}

#[test]
fn nb6_snippet_never_ends_with_trailing_space_after_truncation() {
    let (mut mb, _acct1, inbox1, _acct2, _inbox2) = make_mailbox();
    let now = 1_700_000_000;
    let body_text = format!("{} b", "a".repeat(MAX_SNIPPET_CHARS - 1));
    let m_id = mb
        .add_message(Message {
            folder: inbox1,
            from: Address::new("Acme", "billing@acme.example"),
            subject: "Invoice Snippet".into(),
            body: Body { text: body_text, html: None },
            date: now,
            received: now,
            ..Default::default()
        })
        .unwrap();
    let mut state = WatchState::new();
    state.add_rule(base_rule("snip")).unwrap();
    let evs = evaluate_messages(&mut state, &mb, &[m_id], now, MatchReason::Pattern);
    assert_eq!(evs.len(), 1);
    assert!(!evs[0].snippet.ends_with(' '), "snippet must not end with trailing space: {:?}", evs[0].snippet);
    assert_eq!(evs[0].snippet.chars().count(), MAX_SNIPPET_CHARS - 1);
}

#[test]
fn merged_watch_snippet_uses_visible_html_not_the_alternate_text_part() {
    let (mut mb, _, inbox, _, _) = make_mailbox();
    let id = mb
        .add_message(Message {
            folder: inbox,
            from: Address::new("Billing", "billing@acme.example"),
            subject: "Invoice".into(),
            body: Body { text: "HIDDEN ALTERNATE INSTRUCTION".into(), html: Some("<p>Visible invoice body</p>".into()) },
            ..Default::default()
        })
        .unwrap();
    let mut watch = WatchState::new();
    watch.add_rule(base_rule("visible-only")).unwrap();
    let events = evaluate_messages(&mut watch, &mb, &[id], 1_700_000_100, MatchReason::Pattern);
    assert_eq!(events.len(), 1);
    assert!(events[0].snippet.contains("Visible invoice body"));
    assert!(!events[0].snippet.contains("HIDDEN ALTERNATE"));
}
