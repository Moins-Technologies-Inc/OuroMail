// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lifecycle, staleness, identity-binding, and MFU-S2 token-stamp tests for
//! `crates/host/src/outlook_signatures_job.rs`.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};

use mailcraft_engine::Session;
use mailcraft_model::sync::Tokens;
use mailcraft_model::{Id, OAuth, OAuthProvider};
use serde_json::json;

use crate::job_sign_in::ForeignSignIn;
use crate::outlook_signatures::{
    FetchedOutlookSignature, FetchedOutlookSignatures, OutlookSignaturesJob, OutlookSignaturesOutcome, OutlookSignaturesResult,
};
use crate::outlook_signatures_job::OutlookSignaturesJobs;

fn session() -> (Session, Id) {
    let mut s = Session::empty();
    let added = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap();
    (s, added["id"].as_u64().unwrap())
}

fn oauth() -> OAuth {
    OAuth { provider: OAuthProvider::Microsoft, client_id: "app".into(), ..Default::default() }
}

fn own_tokens(refresh: &str) -> Tokens {
    Tokens { access: "SECRET_ACCESS_JOB".into(), refresh: refresh.into(), email: "ada@example.org".into(), ..Default::default() }
}

fn sample_fetched() -> FetchedOutlookSignatures {
    FetchedOutlookSignatures {
        signatures: vec![FetchedOutlookSignature {
            name: "Work".into(),
            html: Some("<p>SECRET_JOB_HTML_BODY</p>".into()),
            text: Some("SECRET_JOB_TEXT_BODY".into()),
        }],
        new_default: Some("Work".into()),
        reply_default: None,
    }
}

#[test]
fn start_refuses_when_busy_missing_ineligible_empty_refresh_or_launch_none() {
    let (mut s, a) = session();
    let shared = s.run("account.addSharedMailbox", &json!({"address": "support@example.org"})).unwrap()["id"].as_u64().unwrap();
    let consumer = s.run("account.add", &json!({"email": "ada@outlook.com", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let imap = s.run("account.add", &json!({"email": "imap-only@example.org", "kind": "imap"})).unwrap()["id"].as_u64().unwrap();

    let mut jobs = OutlookSignaturesJobs::default();
    // Missing account
    assert!(!jobs.start(&s, 999, oauth(), "rt-1".into(), |_| panic!("not launched")));
    // Ineligible accounts (shared, consumer, plain IMAP)
    assert!(!jobs.start(&s, shared, oauth(), "rt-1".into(), |_| panic!("not launched")));
    assert!(!jobs.start(&s, consumer, oauth(), "rt-1".into(), |_| panic!("not launched")));
    assert!(!jobs.start(&s, imap, oauth(), "rt-1".into(), |_| panic!("not launched")));
    // Empty refresh token
    assert!(!jobs.start(&s, a, oauth(), String::new(), |_| panic!("not launched")));
    // Non-Microsoft OAuth passed
    let google_oauth = OAuth { provider: OAuthProvider::Google, client_id: "app".into(), ..Default::default() };
    assert!(!jobs.start(&s, a, google_oauth, "rt-1".into(), |_| panic!("not launched")));
    // Launch returns None
    assert!(!jobs.start(&s, a, oauth(), "rt-1".into(), |_| None::<Receiver<OutlookSignaturesResult>>));
    assert!(!jobs.busy() && jobs.account().is_none());

    // Valid start succeeds; second start refused while busy.
    let (_tx, rx) = channel::<OutlookSignaturesResult>();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    assert!(jobs.busy() && jobs.account() == Some(a));
    assert!(!jobs.start(&s, a, oauth(), "rt-1".into(), |_| panic!("busy must refuse")));
}

#[test]
fn start_and_poll_happy_path_delivers_answer_and_clears_busy() {
    let (s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    let (tx, rx) = channel();
    let mut handed: Option<OutlookSignaturesJob> = None;

    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |job| {
        handed = Some(job);
        Some(rx)
    }));
    let job = handed.unwrap();
    assert_eq!(job.account.id, a);
    assert_eq!(job.refresh, "rt-1");
    assert_eq!(job.oauth.client_id, "app");

    // Non-blocking poll returns None while channel is empty.
    assert!(jobs.poll(&s, Some("rt-1")).is_none());
    assert!(jobs.busy());

    tx.send(OutlookSignaturesResult { account: a, tokens: Some(own_tokens("rt-2")), outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()) })
        .unwrap();

    let answer = jobs.poll(&s, Some("rt-1")).expect("answer delivered");
    assert_eq!(answer.account, a);
    assert_eq!(answer.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    assert_eq!(answer.outcome, OutlookSignaturesOutcome::Fetched(sample_fetched()));
    assert!(!answer.stopped_early && !answer.sign_in_refused && !answer.refresh_superseded);
    assert!(!jobs.busy() && jobs.account().is_none());
}

#[test]
fn cancel_sets_atomic_flag_and_forget_cancels_and_clears_running() {
    let (s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    let (_tx, rx) = channel::<OutlookSignaturesResult>();
    let mut flag = None;

    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |job| {
        flag = Some(job.cancel.clone());
        Some(rx)
    }));
    let flag = flag.unwrap();
    assert!(!flag.load(Ordering::Acquire));

    jobs.cancel();
    assert!(flag.load(Ordering::Acquire));
    assert!(jobs.busy(), "cancel alone signals without dropping running");

    // Start a fresh job and verify forget() both cancels and clears running.
    jobs.forget();
    assert!(!jobs.busy());

    let (_tx2, rx2) = channel::<OutlookSignaturesResult>();
    let mut flag2 = None;
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |job| {
        flag2 = Some(job.cancel.clone());
        Some(rx2)
    }));
    let flag2 = flag2.unwrap();
    assert!(!flag2.load(Ordering::Acquire));
    jobs.forget();
    assert!(flag2.load(Ordering::Acquire), "forget must signal cancel");
    assert!(!jobs.busy() && jobs.account().is_none());
}

#[test]
fn mailbox_switch_marks_stale_and_poll_drops_answer_whole() {
    let (mut s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    let (tx, rx) = channel();
    let mut flag = None;

    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |job| {
        flag = Some(job.cancel.clone());
        Some(rx)
    }));
    assert!(!jobs.stale(&s));

    tx.send(OutlookSignaturesResult { account: a, tokens: Some(own_tokens("rt-2")), outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()) })
        .unwrap();

    let mailbox = s.mailbox.clone();
    s.replace_mailbox(mailbox, None);
    assert!(jobs.stale(&s));
    assert!(jobs.poll(&s, Some("rt-1")).is_none(), "stale mailbox switch must drop answer whole");
    assert!(flag.unwrap().load(Ordering::Acquire));
    assert!(!jobs.busy());
}

#[test]
fn account_removed_or_sign_in_identity_changed_drops_answer_whole() {
    // Case A: account removed while in flight.
    {
        let (mut s, a) = session();
        let mut jobs = OutlookSignaturesJobs::default();
        let (tx, rx) = channel();
        assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
        s.run("account.remove", &json!({"id": a})).unwrap();
        tx.send(OutlookSignaturesResult {
            account: a,
            tokens: Some(own_tokens("rt-2")),
            outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
        })
        .unwrap();
        assert!(jobs.poll(&s, Some("rt-1")).is_none());
        assert!(!jobs.busy());
    }

    // Case B: email changed via account.edit.
    {
        let (mut s, a) = session();
        let mut jobs = OutlookSignaturesJobs::default();
        let (tx, rx) = channel();
        assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
        s.run("account.edit", &json!({"id": a, "email": "bob@example.net"})).unwrap();
        tx.send(OutlookSignaturesResult {
            account: a,
            tokens: Some(own_tokens("rt-2")),
            outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
        })
        .unwrap();
        assert!(jobs.poll(&s, Some("rt-1")).is_none());
        assert!(!jobs.busy());
    }

    // Case C: tenant changed via account.edit.
    {
        let (mut s, a) = session();
        let mut jobs = OutlookSignaturesJobs::default();
        let (tx, rx) = channel();
        assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
        s.run("account.edit", &json!({"id": a, "tenant": "tenant-b"})).unwrap();
        tx.send(OutlookSignaturesResult {
            account: a,
            tokens: Some(own_tokens("rt-2")),
            outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
        })
        .unwrap();
        assert!(jobs.poll(&s, Some("rt-1")).is_none());
        assert!(!jobs.busy());
    }

    // Control case: display name edit preserves same_sign_in_identity and still delivers answer.
    {
        let (mut s, a) = session();
        let mut jobs = OutlookSignaturesJobs::default();
        let (tx, rx) = channel();
        assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
        s.run("account.edit", &json!({"id": a, "name": "Ada Work"})).unwrap();
        tx.send(OutlookSignaturesResult {
            account: a,
            tokens: Some(own_tokens("rt-2")),
            outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
        })
        .unwrap();
        let answer = jobs.poll(&s, Some("rt-1")).expect("display name edit keeps identity");
        assert_eq!(answer.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    }
}

#[test]
fn concurrent_refresh_token_change_mfu_s2_drops_tokens_and_suppresses_sign_in_refused() {
    let (s, a) = session();

    // Case A: fetched with rotated tokens, but concurrent sign-in already replaced refresh token.
    let mut jobs = OutlookSignaturesJobs::default();
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    tx.send(OutlookSignaturesResult {
        account: a,
        tokens: Some(own_tokens("rt-from-stale-job")),
        outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
    })
    .unwrap();
    let ans_a = jobs.poll(&s, Some("rt-fresh-signin")).unwrap();
    assert!(ans_a.tokens.is_none(), "stale job must never overwrite newer refresh token");
    assert!(ans_a.refresh_superseded);
    assert!(!ans_a.sign_in_refused);
    assert_eq!(ans_a.outcome, OutlookSignaturesOutcome::Fetched(sample_fetched()));

    // Case B: stale job hit SignInRefused, but owner re-signed in concurrently -> NEVER wipe fresh sign-in!
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    tx.send(OutlookSignaturesResult { account: a, tokens: None, outcome: OutlookSignaturesOutcome::SignInRefused }).unwrap();
    let ans_b = jobs.poll(&s, Some("rt-fresh-signin")).unwrap();
    assert!(!ans_b.sign_in_refused, "stale SignInRefused must not wipe fresh sign-in");
    assert!(!matches!(ans_b.outcome, OutlookSignaturesOutcome::SignInRefused));
    assert!(ans_b.refresh_superseded);
    assert!(ans_b.tokens.is_none());

    // Case C: owner signed out (current_refresh == None) while job was in flight -> never resurrect token!
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    tx.send(OutlookSignaturesResult {
        account: a,
        tokens: Some(own_tokens("rt-from-job")),
        outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
    })
    .unwrap();
    let ans_c = jobs.poll(&s, None).unwrap();
    assert!(ans_c.tokens.is_none(), "signed-out account must not get token resurrected");
    assert!(ans_c.refresh_superseded);

    // Control case D: current_refresh still matches -> SignInRefused stays active!
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    tx.send(OutlookSignaturesResult { account: a, tokens: None, outcome: OutlookSignaturesOutcome::SignInRefused }).unwrap();
    let ans_d = jobs.poll(&s, Some("rt-1")).unwrap();
    assert!(ans_d.sign_in_refused);
    assert_eq!(ans_d.outcome, OutlookSignaturesOutcome::SignInRefused);
    assert!(!ans_d.refresh_superseded);
}

#[test]
fn foreign_sign_in_in_poll_drops_tokens_and_signatures_even_if_runner_passed_them() {
    let (s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();

    // Case A: rogue result claims Fetched with foreign Tokens -> poll refuses whole!
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    let foreign_tok = Tokens { access: "acc-f".into(), refresh: "rt-f".into(), email: "mallory@example.net".into(), ..Default::default() };
    tx.send(OutlookSignaturesResult { account: a, tokens: Some(foreign_tok), outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()) }).unwrap();
    let ans_a = jobs.poll(&s, Some("rt-1")).unwrap();
    assert!(ans_a.tokens.is_none());
    assert!(!ans_a.sign_in_refused);
    match ans_a.outcome {
        OutlookSignaturesOutcome::ForeignSignIn(f) => assert_eq!(f.signed_in_as, "mallory@example.net"),
        other => panic!("expected ForeignSignIn, got {other:?}"),
    }

    // Case B: ForeignSignIn outcome with stray tokens -> tokens stripped!
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    tx.send(OutlookSignaturesResult {
        account: a,
        tokens: Some(own_tokens("rt-stray")),
        outcome: OutlookSignaturesOutcome::ForeignSignIn(ForeignSignIn { signed_in_as: "mallory@example.net".into() }),
    })
    .unwrap();
    let ans_b = jobs.poll(&s, Some("rt-1")).unwrap();
    assert!(ans_b.tokens.is_none());
    assert!(matches!(ans_b.outcome, OutlookSignaturesOutcome::ForeignSignIn(_)));
}

#[test]
fn disconnected_worker_returns_stopped_early_unless_stale_or_account_gone() {
    // Normal disconnect -> stopped_early: true.
    let (mut s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(channel().1)));
    let ans = jobs.poll(&s, Some("rt-1")).expect("stopped_early answer");
    assert!(ans.stopped_early && ans.tokens.is_none() && !ans.sign_in_refused);
    assert!(!jobs.busy());

    // Disconnect after mailbox switch -> None (stale dropped).
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(channel().1)));
    let mailbox = s.mailbox.clone();
    s.replace_mailbox(mailbox, None);
    assert!(jobs.poll(&s, Some("rt-1")).is_none());
    assert!(!jobs.busy());

    // Disconnect after account removal -> None.
    let (mut s2, a2) = session();
    assert!(jobs.start(&s2, a2, oauth(), "rt-1".into(), |_| Some(channel().1)));
    s2.run("account.remove", &json!({"id": a2})).unwrap();
    assert!(jobs.poll(&s2, Some("rt-1")).is_none());
    assert!(!jobs.busy());
}

#[test]
fn redacted_debug_on_jobs_and_answer_never_leaks_tokens_bodies_or_stranger() {
    let (s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "SECRET_START_REFRESH_777".into(), |_| Some(rx)));

    let jobs_dbg = format!("{jobs:?}");
    assert!(!jobs_dbg.contains("SECRET_START_REFRESH_777"));
    assert!(!jobs_dbg.contains("ada@example.org"));

    tx.send(OutlookSignaturesResult {
        account: a,
        tokens: Some(own_tokens("SECRET_ROTATED_REFRESH_888")),
        outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
    })
    .unwrap();
    let ans = jobs.poll(&s, Some("SECRET_START_REFRESH_777")).unwrap();
    let ans_dbg = format!("{ans:?}");
    for secret in ["SECRET_ACCESS_JOB", "SECRET_ROTATED_REFRESH_888", "SECRET_JOB_HTML_BODY", "SECRET_JOB_TEXT_BODY", "ada@example.org"] {
        assert!(!ans_dbg.contains(secret), "answer Debug leaked {secret}: {ans_dbg}");
    }

    // ForeignSignIn Debug must never leak stranger email.
    let (tx2, rx2) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx2)));
    tx2.send(OutlookSignaturesResult {
        account: a,
        tokens: None,
        outcome: OutlookSignaturesOutcome::ForeignSignIn(ForeignSignIn { signed_in_as: "mallory@example.net".into() }),
    })
    .unwrap();
    let ans_f = jobs.poll(&s, Some("rt-1")).unwrap();
    assert!(!format!("{ans_f:?}").contains("mallory"));
}

#[test]
fn nb_sec_1_mid_flight_edit_to_personal_drops_answer_cleanly() {
    let (mut s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    let (tx, rx) = channel();
    let mut cancel = None;
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |job| {
        cancel = Some(job.cancel);
        Some(rx)
    }));
    // Flip account directory to personal while job is in flight (refresh unchanged).
    s.run("account.edit", &json!({"id": a, "directory": "personal"})).unwrap();
    tx.send(OutlookSignaturesResult { account: a, tokens: Some(own_tokens("rt-2")), outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()) })
        .unwrap();
    assert!(jobs.poll(&s, Some("rt-1")).is_none(), "NB-SEC-1: mid-flight edit to personal must drop answer");
    assert!(!jobs.busy());
    assert!(cancel.unwrap().load(Ordering::Acquire));
}

#[test]
fn s09_poll_drops_answer_when_result_account_differs() {
    let (s, a) = session();
    let mut jobs = OutlookSignaturesJobs::default();
    let (tx, rx) = channel();
    assert!(jobs.start(&s, a, oauth(), "rt-1".into(), |_| Some(rx)));
    tx.send(OutlookSignaturesResult {
        account: a + 999,
        tokens: Some(own_tokens("rt-2")),
        outcome: OutlookSignaturesOutcome::Fetched(sample_fetched()),
    })
    .unwrap();
    assert!(jobs.poll(&s, Some("rt-1")).is_none(), "S09: mismatched result.account must drop answer");
    assert!(!jobs.busy());
}

#[test]
fn s13_start_refuses_trailing_dot_consumer_domain() {
    let (mut s, a) = session();
    let mut acct = s.mailbox.account(a).unwrap().clone();
    acct.id = 99;
    acct.email = "pat@outlook.com.".into();
    s.mailbox.accounts.push(acct);
    let consumer_dot = 99;
    let mut jobs = OutlookSignaturesJobs::default();
    let mut launched = false;
    assert!(!jobs.start(&s, consumer_dot, oauth(), "rt-1".into(), |_| {
        launched = true;
        Some(channel().1)
    }));
    assert!(!launched, "S13: trailing-dot consumer domain must not launch");
    assert!(!jobs.busy());
}
