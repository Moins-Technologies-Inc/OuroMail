// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sync arrival, D7 A ordering (`sort_junk` -> watch -> `apply_rules`), and two-stage fetch
//! evaluation tests across ALL 5 providers (IMAP, Graph, Shared Mailboxes, JMAP, EWS).

use mailcraft_model::sync::{
    EwsFolderDeltas, EwsMailResult, EwsMessagePage, FolderDelta, FolderListing, GraphFetchResult, GraphFetched, GraphFolder, GraphMailResult,
    GraphMessage, JmapMailResult, MessagePage, ServerMessage, SyncResult,
};
use mailcraft_model::watch::MatchReason;
use mailcraft_model::{Address, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;
use crate::cmd::account::apply_sync;
use crate::cmd::ews_mail::{apply_ews_fetch, apply_ews_mail};
use crate::cmd::graph_mail::{apply_graph_fetch, apply_graph_mail};
use crate::cmd::jmap_mail::{apply_jmap_fetch, apply_jmap_mail};

const NOW: i64 = 1_750_000_000;

fn imap_session() -> (Session, Id, Id, Id) {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("Local", "local@example.org"), NOW, 0);
    let acct = s
        .run("account.add", &json!({"email": "me@imap.example", "incoming": {"host": "imap.example"}, "outgoing": {"host": "smtp.example"}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let inbox = s.mailbox.folder_of_kind(acct, FolderKind::Inbox).unwrap();
    let junk = s.mailbox.folder_of_kind(acct, FolderKind::Junk).unwrap();
    // Seed folder as already read once (uid_seen = 1, whole = true)
    let init = FolderDelta {
        id: Some(inbox),
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen: 1,
        complete: true,
        new: vec![Message { uid: 1, from: Address::new("Init", "init@example.org"), subject: "Init".into(), date: NOW - 100, ..Default::default() }],
        ..Default::default()
    };
    apply_sync(&mut s, SyncResult { account: acct, folders: vec![init], ..Default::default() }).unwrap();
    (s, acct, inbox, junk)
}

#[test]
fn imap_arrival_runs_after_sort_junk_and_before_apply_rules() {
    let (mut s, acct, inbox, junk) = imap_session();
    let sub = s.mailbox.add_folder(acct, None, "FiledInvoices").unwrap();

    // Inbox rule auto-files anything with "Invoice" in subject to subfolder
    s.run(
        "rules.add",
        &json!({
            "name": "File Invoices",
            "account": acct,
            "conditions": [{"type": "subjectContains", "value": "Invoice"}],
            "actions": [{"type": "moveTo", "value": sub}]
        }),
    )
    .unwrap();
    // Blocked sender goes to Junk via sort_junk
    s.run("junk.add", &json!({"account": acct, "list": "blocked", "entry": "spammer@evil.example"})).unwrap();

    // Inbox watch (default folder = Inbox) matching subject "Invoice"
    s.run(
        "watch.add",
        &json!({
            "id": "inbox-inv",
            "label": "Inbox Invoices",
            "subjectContains": ["Invoice"],
            "retroactive": false
        }),
    )
    .unwrap();
    // Explicit Junk watch matching "Invoice"
    s.run(
        "watch.add",
        &json!({
            "id": "junk-inv",
            "label": "Junk Invoices",
            "folder": "junk",
            "subjectContains": ["Invoice"],
            "retroactive": false
        }),
    )
    .unwrap();

    let delta = FolderDelta {
        id: Some(inbox),
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen: 3,
        complete: true,
        new: vec![
            Message {
                uid: 2,
                from: Address::new("Acme", "billing@acme.example"),
                subject: "Invoice Good".into(),
                message_id: "imap-good@acme.example".into(),
                date: NOW,
                received: NOW,
                ..Default::default()
            },
            Message {
                uid: 3,
                from: Address::new("Spam", "spammer@evil.example"),
                subject: "Invoice Spam".into(),
                message_id: "imap-spam@evil.example".into(),
                date: NOW,
                received: NOW,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    apply_sync(&mut s, SyncResult { account: acct, folders: vec![delta], ..Default::default() }).unwrap();

    // Verify mailbox rule filed the good message to subfolder AND sort_junk moved spam to Junk
    let (good_id, good_folder) = {
        let g = s.mailbox.messages.values().find(|m| m.subject == "Invoice Good").unwrap();
        (g.id, g.folder)
    };
    let (spam_id, spam_folder) = {
        let sp = s.mailbox.messages.values().find(|m| m.subject == "Invoice Spam").unwrap();
        (sp.id, sp.folder)
    };
    assert_eq!(good_folder, sub, "apply_rules must still file good invoice into subfolder");
    assert_eq!(spam_folder, junk, "sort_junk must move blocked sender to Junk");

    // D7 A ordering verification:
    // - inbox-inv caught Invoice Good (BEFORE apply_rules moved it out of Inbox!)
    // - inbox-inv SKIPPED Invoice Spam (AFTER sort_junk moved it to Junk!)
    // - junk-inv caught Invoice Spam (explicitly targets Junk!)
    let outbox = s.take_watch_outbox();
    assert_eq!(outbox.len(), 2, "expected exactly 2 watch events (zero double evaluation): {outbox:?}");
    assert!(outbox.iter().any(|e| e.rule_id == "inbox-inv" && e.message_id == good_id));
    assert!(!outbox.iter().any(|e| e.rule_id == "inbox-inv" && e.message_id == spam_id));
    assert!(outbox.iter().any(|e| e.rule_id == "junk-inv" && e.message_id == spam_id));
}

fn graph_msg(id: &str, from: &str, subject: &str, thread: &str) -> GraphMessage {
    GraphMessage {
        server: ServerMessage { id: id.into(), folder: "in".into(), thread: thread.into(), size: 1000, ..Default::default() },
        message_id: String::new(), // Unfetched stub may lack full RFC headers until fetch
        subject: subject.into(),
        from: Address::new("Sender", from),
        to: vec![Address::new("Owner", "owner@ms.example")],
        sent: NOW,
        received: NOW,
        preview: format!("Preview {subject}"),
        ..Default::default()
    }
}

#[test]
fn graph_arrival_ordering_and_two_stage_fetch_thread_continuation() {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("Local", "local@example.org"), NOW, 0);
    let acct = s.run("account.add", &json!({"email": "owner@ms.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let folders = vec![
        GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() },
        GraphFolder { id: "jk".into(), name: "Junk Email".into(), kind: FolderKind::Junk, ..Default::default() },
        GraphFolder { id: "sub".into(), name: "AutoFiled".into(), kind: FolderKind::Custom, ..Default::default() },
    ];
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            listing: Some(FolderListing { folders, complete: true }),
            ..Default::default()
        },
    )
    .unwrap();
    // Initial caught-up empty page so subsequent pages are incremental (`sorting == true`)
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage { folder: "in".into(), link: "d1".into(), caught_up: true, ..Default::default() }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();

    let sub = s.mailbox.folder_by_server(acct, "sub").unwrap();
    s.run(
        "rules.add",
        &json!({
            "name": "AutoFile",
            "account": acct,
            "server": false,
            "conditions": [{"type": "subjectContains", "value": "Contract"}],
            "actions": [{"type": "moveTo", "value": sub}]
        }),
    )
    .unwrap();
    s.run("junk.add", &json!({"account": acct, "list": "blocked", "entry": "blocked@evil.example"})).unwrap();

    s.run(
        "watch.add",
        &json!({
            "id": "contracts",
            "label": "Contracts",
            "subjectContains": ["Contract"],
            "exportDir": "legal/contracts",
            "trackThreads": true,
            "retroactive": false
        }),
    )
    .unwrap();

    // Stage 1: take_page arrives with:
    // - g1: matches "Contract" (unfetched stub -> exportPending=true), auto-filed by rule to `sub`
    // - g2: blocked sender with "Contract" -> moved to Junk by sort_junk -> skipped by inbox watch
    // - g3: reply from another person with unrelated subject & no server.thread (won't match until MIME fetch brings In-Reply-To!)
    let page = MessagePage {
        folder: "in".into(),
        messages: vec![
            graph_msg("g1", "counsel@acme.example", "Contract Draft", ""),
            graph_msg("g2", "blocked@evil.example", "Contract Spam", ""),
            graph_msg("g3", "bob@other.example", "Sounds good", ""),
        ],
        link: "d2".into(),
        caught_up: true,
        ..Default::default()
    };
    apply_graph_mail(
        &mut s,
        GraphMailResult { account: acct, email: "owner@ms.example".into(), pages: vec![page], whole: true, ..Default::default() },
    )
    .unwrap();

    let evs1 = s.take_watch_outbox();
    assert_eq!(evs1.len(), 1, "only g1 should match at take_page: {evs1:?}");
    assert_eq!(evs1[0].subject, "Contract Draft");
    assert!(evs1[0].export_pending, "unfetched match with exportDir must set exportPending=true");

    // Stage 2: take_fetched_as brings full MIME for g1 (Message-ID) and g3 (In-Reply-To g1)
    let mime_g1 = b"From: counsel@acme.example\r\nTo: owner@ms.example\r\nSubject: Contract Draft\r\nMessage-ID: <root-contract@acme.example>\r\nDate: Tue, 01 Jul 2025 10:00:00 +0000\r\n\r\nFull contract body.";
    let mime_g3 = b"From: bob@other.example\r\nTo: owner@ms.example\r\nSubject: Sounds good\r\nMessage-ID: <reply-contract@other.example>\r\nIn-Reply-To: <root-contract@acme.example>\r\nDate: Tue, 01 Jul 2025 10:05:00 +0000\r\n\r\nApproved!";
    apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![GraphFetched { id: "g1".into(), mime: mime_g1.to_vec() }, GraphFetched { id: "g3".into(), mime: mime_g3.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();

    // g1 MUST NOT emit a duplicate event (already in seen_ids), while g1's newly fetched Message-ID
    // seeds tracked_msg_ids so g3 matches via MatchReason::Thread!
    let evs2 = s.take_watch_outbox();
    assert_eq!(evs2.len(), 1, "g1 must not duplicate and g3 must match via thread on fetch: {evs2:?}");
    assert_eq!(evs2[0].subject, "Sounds good");
    assert_eq!(evs2[0].match_reason, MatchReason::Thread);
    assert!(!evs2[0].export_pending, "fetched message must have exportPending=false");
}

#[test]
fn shared_mailbox_jmap_and_ews_arrivals_and_fetches_trigger_watches_once() {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("Local", "local@example.org"), NOW, 0);
    // 1. Shared mailbox (via Graph)
    let owner = s.run("account.add", &json!({"email": "owner@ms.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let shared = s.run("account.addSharedMailbox", &json!({"address": "support@ms.example"})).unwrap()["id"].as_u64().unwrap();
    let _ = owner;
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: shared,
            email: "support@ms.example".into(),
            listing: Some(FolderListing {
                folders: vec![GraphFolder { id: "sin".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
                complete: true,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: shared,
            email: "support@ms.example".into(),
            pages: vec![MessagePage { folder: "sin".into(), link: "sd1".into(), caught_up: true, ..Default::default() }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();

    // 2. JMAP account
    let jmap_acct = s
        .run("account.add", &json!({"email": "me@jmap.example", "kind": "jmap", "jmap": {"session": "https://jmap.example/session", "bearer": true}}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    apply_jmap_mail(
        &mut s,
        JmapMailResult {
            account: jmap_acct,
            email: "me@jmap.example".into(),
            listing: Some(FolderListing {
                folders: vec![GraphFolder { id: "M1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
                complete: true,
            }),
            partial: true,
            ..Default::default()
        },
    )
    .unwrap();

    // 3. EWS account
    let ews_url = "https://exchange.example/EWS/Exchange.asmx";
    let ews_acct =
        s.run("account.add", &json!({"email": "me@ews.example", "kind": "exchange", "ews": {"url": ews_url}})).unwrap()["id"].as_u64().unwrap();
    apply_ews_mail(
        &mut s,
        EwsMailResult {
            account: ews_acct,
            email: "me@ews.example".into(),
            url: ews_url.into(),
            folders: Some(EwsFolderDeltas {
                changed: vec![GraphFolder { id: "E1".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
                afresh: true,
                ..Default::default()
            }),
            hierarchy: "H1".into(),
            partial: true,
            ..Default::default()
        },
    )
    .unwrap();
    apply_ews_mail(
        &mut s,
        EwsMailResult {
            account: ews_acct,
            email: "me@ews.example".into(),
            url: ews_url.into(),
            pages: vec![EwsMessagePage { folder: "E1".into(), state: "S1".into(), afresh: true, last: true, ..Default::default() }],
            partial: false,
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();

    // Watch matching "Escalation" across all accounts
    s.run("watch.add", &json!({"id": "esc", "label": "Escalations", "subjectContains": ["Escalation"], "retroactive": false})).unwrap();

    // Shared mailbox arrival
    let mut sm = graph_msg("sh-1", "client@acme.example", "Shared Escalation", "");
    sm.server.folder = "sin".into();
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: shared,
            email: "support@ms.example".into(),
            pages: vec![MessagePage { folder: "sin".into(), messages: vec![sm], link: "sd2".into(), caught_up: true, ..Default::default() }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    let evs_shared = s.take_watch_outbox();
    assert_eq!(evs_shared.len(), 1, "shared mailbox arrival must trigger watch once");
    assert_eq!(evs_shared[0].account, shared);

    // JMAP arrival (note afresh=true complete window!) + fetch reply
    let mut jm1 = graph_msg("jm-1", "ops@jmap.example", "JMAP Escalation", "");
    jm1.server.folder = "M1".into();
    let mut jm2 = graph_msg("jm-2", "bob@jmap.example", "Followup", "");
    jm2.server.folder = "M1".into();
    apply_jmap_mail(
        &mut s,
        JmapMailResult {
            account: jmap_acct,
            email: "me@jmap.example".into(),
            pages: vec![MessagePage { folder: "M1".into(), messages: vec![jm1, jm2], afresh: true, ..Default::default() }],
            partial: false,
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    let evs_jmap = s.take_watch_outbox();
    assert_eq!(evs_jmap.len(), 1, "JMAP arrival must trigger watch once");
    assert_eq!(evs_jmap[0].account, jmap_acct);

    let jmime1 = b"From: ops@jmap.example\r\nSubject: JMAP Escalation\r\nMessage-ID: <jm1@jmap.example>\r\n\r\nBody";
    let jmime2 = b"From: bob@jmap.example\r\nSubject: Followup\r\nMessage-ID: <jm2@jmap.example>\r\nIn-Reply-To: <jm1@jmap.example>\r\n\r\nReply";
    apply_jmap_fetch(
        &mut s,
        GraphFetchResult {
            account: jmap_acct,
            email: "me@jmap.example".into(),
            fetched: vec![GraphFetched { id: "jm-1".into(), mime: jmime1.to_vec() }, GraphFetched { id: "jm-2".into(), mime: jmime2.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();
    let evs_jmap_fetch = s.take_watch_outbox();
    assert_eq!(evs_jmap_fetch.len(), 1, "JMAP fetch must seed thread and match reply once without duplicating jm-1");
    assert_eq!(evs_jmap_fetch[0].match_reason, MatchReason::Thread);

    // EWS arrival + fetch reply
    let mut em1 = graph_msg("ew-1", "ops@ews.example", "EWS Escalation", "");
    em1.server.folder = "E1".into();
    em1.server.change_key = "CK1".into();
    let mut em2 = graph_msg("ew-2", "bob@ews.example", "EWS Followup", "");
    em2.server.folder = "E1".into();
    em2.server.change_key = "CK2".into();
    apply_ews_mail(
        &mut s,
        EwsMailResult {
            account: ews_acct,
            email: "me@ews.example".into(),
            url: ews_url.into(),
            pages: vec![EwsMessagePage {
                folder: "E1".into(),
                from: "S1".into(),
                state: "S2".into(),
                messages: vec![em1, em2],
                last: true,
                ..Default::default()
            }],
            partial: false,
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    let evs_ews = s.take_watch_outbox();
    assert_eq!(evs_ews.len(), 1, "EWS arrival must trigger watch once");
    assert_eq!(evs_ews[0].account, ews_acct);

    let emime1 = b"From: ops@ews.example\r\nSubject: EWS Escalation\r\nMessage-ID: <ew1@ews.example>\r\n\r\nBody";
    let emime2 = b"From: bob@ews.example\r\nSubject: EWS Followup\r\nMessage-ID: <ew2@ews.example>\r\nIn-Reply-To: <ew1@ews.example>\r\n\r\nReply";
    apply_ews_fetch(
        &mut s,
        GraphFetchResult {
            account: ews_acct,
            email: "me@ews.example".into(),
            fetched: vec![GraphFetched { id: "ew-1".into(), mime: emime1.to_vec() }, GraphFetched { id: "ew-2".into(), mime: emime2.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();
    let evs_ews_fetch = s.take_watch_outbox();
    assert_eq!(evs_ews_fetch.len(), 1, "EWS fetch must seed thread and match reply once without duplicating ew-1");
    assert_eq!(evs_ews_fetch[0].match_reason, MatchReason::Thread);
}

#[test]
fn corr_nb1_fetch_skips_original_wanted_and_old_stub_pattern_while_matching_thread_replies() {
    let mut s = Session::at(mailcraft_model::Mailbox::with_local_account("Local", "local@example.org"), NOW, 0);
    let acct = s.run("account.add", &json!({"email": "owner@ms.example", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            listing: Some(FolderListing {
                folders: vec![GraphFolder { id: "in".into(), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }],
                complete: true,
            }),
            ..Default::default()
        },
    )
    .unwrap();

    // Seed two pre-existing stubs BEFORE watch.add:
    // - old-stub: 30 days old, remains unfetched
    // - orig-msg: 30 days old, fetched whole before watch.add (later re-fetched with original_wanted=true)
    let mut old_stub = graph_msg("old-stub", "counsel@acme.example", "Contract 30d Old", "");
    old_stub.sent = NOW - 30 * 86_400;
    old_stub.received = NOW - 30 * 86_400;
    let mut orig_msg = graph_msg("orig-msg", "counsel@acme.example", "Contract CheckAgain", "");
    orig_msg.sent = NOW;
    orig_msg.received = NOW;

    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage {
                folder: "in".into(),
                messages: vec![old_stub, orig_msg],
                link: "d1".into(),
                caught_up: true,
                ..Default::default()
            }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();

    let mime_orig = b"From: counsel@acme.example\r\nSubject: Contract CheckAgain\r\nMessage-ID: <orig@acme.example>\r\n\r\nOrig body";
    apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![GraphFetched { id: "orig-msg".into(), mime: mime_orig.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();

    // Add watch rule at NOW with retroactive=false
    s.run(
        "watch.add",
        &json!({
            "id": "contracts-nb1",
            "label": "Contracts",
            "subjectContains": ["Contract"],
            "trackThreads": true,
            "retroactive": false
        }),
    )
    .unwrap();
    assert!(s.take_watch_outbox().is_empty());

    // 1. Fetching the 30-day-old stub on demand must NOT fire a live Pattern event!
    let mime_old = b"From: counsel@acme.example\r\nSubject: Contract 30d Old\r\nMessage-ID: <old30@acme.example>\r\n\r\nOld body";
    apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![GraphFetched { id: "old-stub".into(), mime: mime_old.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(s.take_watch_outbox().is_empty(), "CORR-NB-1: fetching pre-existing old stub must not emit live Pattern event");

    // 2. Re-fetching orig-msg via Check again (sets both original_wanted=true and unfetched=true,
    //    matching check_again::ask) must run take_fetched_as (fetched == 1) yet emit 0 watch events!
    let orig_id = s.mailbox.messages.values().find(|m| m.subject == "Contract CheckAgain").unwrap().id;
    {
        let m = s.mailbox.message_mut(orig_id).unwrap();
        m.original_wanted = true;
        m.unfetched = true;
    }
    let check_again_res = apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![GraphFetched { id: "orig-msg".into(), mime: mime_orig.to_vec() }],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(check_again_res["fetched"], 1, "control: original_wanted fetch must actually be taken");
    assert!(s.take_watch_outbox().is_empty(), "CORR-NB-1: original_wanted-only fetch must not emit watch event");

    // 3. Control: newly arrived stub + thread reply via In-Reply-To STILL matches cleanly!
    let new_root = graph_msg("new-root", "counsel@acme.example", "Contract Fresh", "");
    let new_reply = graph_msg("new-reply", "bob@other.example", "Sounds great", "");
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage {
                folder: "in".into(),
                messages: vec![new_root, new_reply],
                link: "d2".into(),
                caught_up: true,
                ..Default::default()
            }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(s.take_watch_outbox().len(), 1);

    let mime_root = b"From: counsel@acme.example\r\nSubject: Contract Fresh\r\nMessage-ID: <fresh-root@acme.example>\r\n\r\nBody";
    let mime_reply =
        b"From: bob@other.example\r\nSubject: Sounds great\r\nMessage-ID: <fresh-reply@other.example>\r\nIn-Reply-To: <fresh-root@acme.example>\r\n\r\nYes";
    apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![
                GraphFetched { id: "new-root".into(), mime: mime_root.to_vec() },
                GraphFetched { id: "new-reply".into(), mime: mime_reply.to_vec() },
            ],
            ..Default::default()
        },
    )
    .unwrap();
    let reply_evs = s.take_watch_outbox();
    assert_eq!(reply_evs.len(), 1, "control: thread reply on fetch must still match");
    assert_eq!(reply_evs[0].match_reason, MatchReason::Thread);

    // 4. CORR-R2-NB-1 / R2CM04: a pre-created_at reply stub (received < rule.created_at) fetched later
    //    must still match via MatchReason::Thread, while an equally old non-thread pattern stub does not!
    let mut old_reply = graph_msg("old-reply-stub", "carol@other.example", "Follow up", "");
    old_reply.sent = NOW - 86_400;
    old_reply.received = NOW - 86_400;
    let mut old_pat_only = graph_msg("old-pat-only", "counsel@acme.example", "Unrelated prev", "");
    old_pat_only.sent = NOW - 86_400;
    old_pat_only.received = NOW - 86_400;
    apply_graph_mail(
        &mut s,
        GraphMailResult {
            account: acct,
            email: "owner@ms.example".into(),
            pages: vec![MessagePage {
                folder: "in".into(),
                messages: vec![old_reply, old_pat_only],
                link: "d3".into(),
                caught_up: true,
                ..Default::default()
            }],
            whole: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(s.take_watch_outbox().is_empty());

    let mime_old_reply =
        b"From: carol@other.example\r\nSubject: Follow up\r\nMessage-ID: <old-reply@other.example>\r\nIn-Reply-To: <fresh-root@acme.example>\r\n\r\nOld reply body";
    let mime_old_pat = b"From: counsel@acme.example\r\nSubject: Contract Backdated\r\nMessage-ID: <old-pat@acme.example>\r\n\r\nOld pattern body";
    apply_graph_fetch(
        &mut s,
        GraphFetchResult {
            account: acct,
            email: "owner@ms.example".into(),
            fetched: vec![
                GraphFetched { id: "old-reply-stub".into(), mime: mime_old_reply.to_vec() },
                GraphFetched { id: "old-pat-only".into(), mime: mime_old_pat.to_vec() },
            ],
            ..Default::default()
        },
    )
    .unwrap();
    let old_evs = s.take_watch_outbox();
    assert_eq!(old_evs.len(), 1, "CORR-R2-NB-1: pre-created_at thread reply must match while old pattern stub must not: {old_evs:?}");
    assert_eq!(old_evs[0].match_reason, MatchReason::Thread);
    assert_eq!(old_evs[0].rfc_message_id, "old-reply@other.example");
}

#[test]
fn corr_nb3_imap_custom_folder_arrival_and_safe_sender_rescue_trigger_watches() {
    let (mut s, acct, inbox, junk) = imap_session();
    let projects = s.mailbox.add_folder(acct, None, "Projects").unwrap();
    // Seed Custom folder and Junk folder as already synced once
    let init_custom = FolderDelta {
        id: Some(projects),
        remote: "Projects".into(),
        kind: FolderKind::Custom,
        uid_validity: 11,
        uid_seen: 1,
        complete: true,
        new: vec![Message { uid: 1, from: Address::new("Init", "init@example.org"), subject: "Init".into(), date: NOW - 100, ..Default::default() }],
        ..Default::default()
    };
    let init_junk = FolderDelta {
        id: Some(junk),
        remote: "Junk".into(),
        kind: FolderKind::Junk,
        uid_validity: 12,
        uid_seen: 1,
        complete: true,
        new: vec![Message { uid: 1, from: Address::new("Init", "init@example.org"), subject: "Init".into(), date: NOW - 100, ..Default::default() }],
        ..Default::default()
    };
    apply_sync(&mut s, SyncResult { account: acct, folders: vec![init_custom, init_junk], ..Default::default() }).unwrap();

    // Mark vip@safe.example as safe sender (rescued from Junk -> Inbox by sort_junk)
    s.run("junk.add", &json!({"account": acct, "list": "safe", "entry": "vip@safe.example"})).unwrap();

    s.run(
        "watch.add",
        &json!({
            "id": "custom-proj",
            "label": "Projects Watch",
            "folder": projects,
            "subjectContains": ["Milestone"],
            "retroactive": false
        }),
    )
    .unwrap();
    s.run(
        "watch.add",
        &json!({
            "id": "inbox-rescue",
            "label": "Inbox Watch",
            "folder": "inbox",
            "subjectContains": ["VIP"],
            "retroactive": false
        }),
    )
    .unwrap();
    s.run(
        "watch.add",
        &json!({
            "id": "junk-watch",
            "label": "Junk Watch",
            "folder": "junk",
            "subjectContains": ["VIP"],
            "retroactive": false
        }),
    )
    .unwrap();

    let delta_custom = FolderDelta {
        id: Some(projects),
        remote: "Projects".into(),
        kind: FolderKind::Custom,
        uid_validity: 11,
        uid_seen: 2,
        complete: true,
        new: vec![Message {
            uid: 2,
            from: Address::new("PM", "pm@acme.example"),
            subject: "Milestone Alpha".into(),
            message_id: "proj-2@acme.example".into(),
            date: NOW,
            received: NOW,
            ..Default::default()
        }],
        ..Default::default()
    };
    let delta_junk = FolderDelta {
        id: Some(junk),
        remote: "Junk".into(),
        kind: FolderKind::Junk,
        uid_validity: 12,
        uid_seen: 2,
        complete: true,
        new: vec![Message {
            uid: 2,
            from: Address::new("VIP", "vip@safe.example"),
            subject: "VIP Notice".into(),
            message_id: "vip-2@safe.example".into(),
            date: NOW,
            received: NOW,
            ..Default::default()
        }],
        ..Default::default()
    };
    apply_sync(&mut s, SyncResult { account: acct, folders: vec![delta_custom, delta_junk], ..Default::default() }).unwrap();

    let rescued = s.mailbox.messages.values().find(|m| m.subject == "VIP Notice").unwrap();
    assert_eq!(rescued.folder, inbox, "safe sender must be rescued from Junk to Inbox");

    let outbox = s.take_watch_outbox();
    assert_eq!(outbox.len(), 2, "CORR-NB-3 / CM03b: expected custom folder event + rescued inbox event: {outbox:?}");
    assert!(outbox.iter().any(|e| e.rule_id == "custom-proj" && e.subject == "Milestone Alpha"));
    assert!(outbox.iter().any(|e| e.rule_id == "inbox-rescue" && e.subject == "VIP Notice"));
    assert!(!outbox.iter().any(|e| e.rule_id == "junk-watch"), "rescued safe-sender mail must not trigger Junk watch");
}
