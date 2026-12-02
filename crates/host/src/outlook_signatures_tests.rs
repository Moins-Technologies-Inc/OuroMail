// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! End-to-end and contract tests for `crates/host/src/outlook_signatures.rs`.
//! Drives the real `crates/net` HTTP client against Part 2's loopback `StandIn` with zero live
//! network and synthetic `example.org` / `example.net` fixtures only.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mailcraft_model::sync::Tokens;
use mailcraft_model::{Account, AccountKind, Directory, OAuth, OAuthProvider};
use mailcraft_net::NetError;
use mailcraft_net::oauth::{OutlookSignatureAuth, Resource};
use mailcraft_net::outlook_signatures::standin::{Fault, OWNER, StandIn, StoredSignature, TOKEN};
use mailcraft_net::outlook_signatures::{MAX_SIGNATURE_BODY, OutlookSignatureError, fetch_signature, list_signatures};

use crate::outlook_signatures::{
    FetchedOutlookSignature, FetchedOutlookSignatures, OutlookSignatureFailure, OutlookSignaturesJob, OutlookSignaturesOutcome,
    OutlookSignaturesResult, run_with, run_with_client,
};

const STRANGER: &str = "mallory@example.net";
const TOKEN_2: &str = "standin.outlook-sig_tok.en-9876543210";

fn eligible_account() -> Account {
    Account {
        id: 7,
        kind: AccountKind::Microsoft,
        email: OWNER.into(),
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, client_id: "app".into(), ..Default::default() }),
        ..Default::default()
    }
}

fn job_for(account: Account) -> OutlookSignaturesJob {
    OutlookSignaturesJob {
        account,
        oauth: OAuth { provider: OAuthProvider::Microsoft, client_id: "app".into(), ..Default::default() },
        refresh: "rt-1".into(),
        cancel: Arc::new(AtomicBool::new(false)),
    }
}

fn tokens(access: &str, refresh: &str, email: &str) -> Tokens {
    Tokens { access: access.into(), refresh: refresh.into(), expires_at: mailcraft_time::now() + 3_600, email: email.into(), ..Default::default() }
}

/// Produce a real `NetError` with `is_refused_sign_in() == true` offline via `oauth::refresh_outlook_signatures`.
fn refused_sign_in_err() -> NetError {
    let oauth = OAuth { provider: OAuthProvider::Microsoft, client_id: "app".into(), ..Default::default() };
    let err = mailcraft_net::oauth::refresh_outlook_signatures(&oauth, "", Resource::Mail).unwrap_err();
    assert!(err.is_refused_sign_in());
    err
}

fn standin_with_two_signatures() -> StandIn {
    let server = StandIn::start().unwrap();
    {
        let mut st = server.state();
        st.add_signature(StoredSignature::synthetic("Work", "<p>Ada Lovelace</p>", "Ada Lovelace"));
        st.add_signature(StoredSignature::synthetic("Reply Short", "<p>Best, Ada</p>", "Best, Ada"));
        st.new_default = Some("Work".into());
        st.reply_default = Some("Reply Short".into());
    }
    server
}

#[test]
fn happy_path_via_standin_fetches_multiple_signatures_defaults_and_preserves_rotated_tokens() {
    let server = standin_with_two_signatures();
    let _route = server.route();
    let renew_calls = AtomicUsize::new(0);

    let out = run_with(job_for(eligible_account()), &|_, refresh| {
        renew_calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(refresh, "rt-1");
        Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", "ADA@example.org")))
    });

    assert_eq!(out.account, 7);
    assert_eq!(renew_calls.load(Ordering::SeqCst), 1);
    assert_eq!(out.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    assert_eq!(
        out.outcome,
        OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures {
            signatures: vec![
                FetchedOutlookSignature { name: "Work".into(), html: Some("<p>Ada Lovelace</p>".into()), text: Some("Ada Lovelace".into()) },
                FetchedOutlookSignature { name: "Reply Short".into(), html: Some("<p>Best, Ada</p>".into()), text: Some("Best, Ada".into()) },
            ],
            new_default: Some("Work".into()),
            reply_default: Some("Reply Short".into()),
        })
    );

    let reqs = server.requests();
    assert_eq!(reqs.len(), 3, "list GET + 2 item GETs");
    assert_eq!(reqs[0].header("x-islargesetting"), "false");
    assert_eq!(reqs[1].header("x-islargesetting"), "true");
    assert_eq!(reqs[2].header("x-islargesetting"), "true");
    assert!(reqs.iter().all(|r| r.status == 200));
}

#[test]
fn empty_signature_list_via_standin_succeeds_with_empty_vec_and_tokens() {
    let server = StandIn::start().unwrap();
    let _route = server.route();

    let out = run_with(job_for(eligible_account()), &|_, _| Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER))));

    assert_eq!(out.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    assert_eq!(out.outcome, OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures::default()));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn foreign_sign_in_on_initial_ready_sends_zero_requests_and_drops_tokens() {
    let server = standin_with_two_signatures();
    let _route = server.route();

    let out = run_with(job_for(eligible_account()), &|_, _| Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-foreign", STRANGER))));

    assert!(server.requests().is_empty(), "0 HTTP requests when initial renew is foreign");
    assert!(out.tokens.is_none(), "never return foreign tokens");
    match &out.outcome {
        OutlookSignaturesOutcome::ForeignSignIn(f) => assert_eq!(f.signed_in_as, STRANGER),
        other => panic!("expected ForeignSignIn, got {other:?}"),
    }
    let dbg = format!("{out:?}");
    assert!(!dbg.contains(STRANGER) && !dbg.contains("rt-foreign") && !dbg.contains(TOKEN));
}

#[test]
fn foreign_sign_in_on_consent_needed_rotated_drops_tokens_and_returns_foreign() {
    let server = standin_with_two_signatures();
    let _route = server.route();

    let out = run_with(job_for(eligible_account()), &|_, _| {
        Ok(OutlookSignatureAuth::ConsentNeeded { rotated: Some(tokens("acc-f", "rt-foreign", STRANGER)) })
    });

    assert!(server.requests().is_empty(), "0 HTTP requests on ConsentNeeded");
    assert!(out.tokens.is_none(), "foreign rotated tokens must be dropped");
    match &out.outcome {
        OutlookSignaturesOutcome::ForeignSignIn(f) => assert_eq!(f.signed_in_as, STRANGER),
        other => panic!("expected ForeignSignIn, got {other:?}"),
    }
}

#[test]
fn foreign_sign_in_on_401_retry_drops_prior_and_retry_tokens_with_zero_retry_http() {
    let server = standin_with_two_signatures();
    let _route = server.route();
    server.state().faults.push_back(Fault::Status(401));
    let calls = AtomicUsize::new(0);

    let out = run_with(job_for(eligible_account()), &|_, refresh| {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            assert_eq!(refresh, "rt-1");
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            assert_eq!(refresh, "rt-2");
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN_2, "rt-foreign", STRANGER)))
        }
    });

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(server.requests().len(), 1, "only the initial 401'd list GET; 0 retry HTTP calls");
    assert!(out.tokens.is_none(), "must drop even prior latest_tokens when 401 retry is foreign");
    match &out.outcome {
        OutlookSignaturesOutcome::ForeignSignIn(f) => assert_eq!(f.signed_in_as, STRANGER),
        other => panic!("expected ForeignSignIn, got {other:?}"),
    }
}

#[test]
fn foreign_sign_in_on_401_retry_consent_needed_rotated_drops_all_tokens() {
    let server = standin_with_two_signatures();
    let _route = server.route();
    server.state().faults.push_back(Fault::Status(401));
    let calls = AtomicUsize::new(0);

    let out = run_with(job_for(eligible_account()), &|_, _| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            Ok(OutlookSignatureAuth::ConsentNeeded { rotated: Some(tokens("acc-f", "rt-foreign", STRANGER)) })
        }
    });

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(server.requests().len(), 1);
    assert!(out.tokens.is_none());
    match &out.outcome {
        OutlookSignaturesOutcome::ForeignSignIn(f) => assert_eq!(f.signed_in_as, STRANGER),
        other => panic!("expected ForeignSignIn, got {other:?}"),
    }
}

#[test]
fn consent_needed_preserves_rotated_refresh_token_and_none_returns_none() {
    let server = standin_with_two_signatures();
    let _route = server.route();

    // Rotated valid tokens preserved.
    let out_rot =
        run_with(job_for(eligible_account()), &|_, _| Ok(OutlookSignatureAuth::ConsentNeeded { rotated: Some(tokens("acc-rot", "rt-rot", OWNER)) }));
    assert_eq!(out_rot.outcome, OutlookSignaturesOutcome::ConsentNeeded);
    assert_eq!(out_rot.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-rot"));

    // ConsentNeeded with rotated: None -> tokens: None.
    let out_none = run_with(job_for(eligible_account()), &|_, _| Ok(OutlookSignatureAuth::ConsentNeeded { rotated: None }));
    assert_eq!(out_none.outcome, OutlookSignaturesOutcome::ConsentNeeded);
    assert!(out_none.tokens.is_none());

    // Err(NetError::ConsentNeeded) -> ConsentNeeded with tokens: None.
    let out_err = run_with(job_for(eligible_account()), &|_, _| Err(NetError::ConsentNeeded("missing".into())));
    assert_eq!(out_err.outcome, OutlookSignaturesOutcome::ConsentNeeded);
    assert!(out_err.tokens.is_none());

    assert!(server.requests().is_empty(), "0 HTTP requests on any consent refusal");
}

#[test]
fn transient_renew_errors_map_to_failed_never_sign_in_refused_or_consent_needed() {
    let server = standin_with_two_signatures();
    let _route = server.route();

    let out_connect = run_with(job_for(eligible_account()), &|_, _| {
        Err(NetError::Connect { host: "login.microsoftonline.com".into(), reason: mailcraft_i18n::Text::from("down") })
    });
    assert_eq!(out_connect.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::Network));
    assert!(out_connect.tokens.is_none());

    let out_timeout = run_with(job_for(eligible_account()), &|_, _| Err(NetError::SignInTimedOut));
    assert_eq!(out_timeout.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::Timeout));

    let out_busy = run_with(job_for(eligible_account()), &|_, _| Err(NetError::Busy { text: "slow".into(), retry_after: Some(12) }));
    assert_eq!(out_busy.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::RateLimited { retry_after_secs: Some(12) }));

    let out_cfg = run_with(job_for(eligible_account()), &|_, _| Err(NetError::Config(mailcraft_i18n::Text::from("cfg"))));
    assert_eq!(out_cfg.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::EndpointUnavailable));

    let out_forb = run_with(job_for(eligible_account()), &|_, _| Err(NetError::Forbidden("policy".into())));
    assert_eq!(out_forb.outcome, OutlookSignaturesOutcome::Denied);

    let out_refused = run_with(job_for(eligible_account()), &|_, _| Err(refused_sign_in_err()));
    assert_eq!(out_refused.outcome, OutlookSignaturesOutcome::SignInRefused);

    assert!(server.requests().is_empty());
}

#[test]
fn retry_once_on_list_401_uses_newest_refresh_token_and_succeeds() {
    let server = standin_with_two_signatures();
    server.state().token = TOKEN_2.into();
    let _route = server.route();
    let seen_refreshes: Mutex<Vec<String>> = Mutex::new(Vec::new());

    let out = run_with(job_for(eligible_account()), &|_, refresh| {
        let mut seen = seen_refreshes.lock().unwrap();
        seen.push(refresh.to_string());
        if seen.len() == 1 {
            // Stale access token -> StandIn rejects with 401; rotated refresh token is rt-2.
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN_2, "rt-3", OWNER)))
        }
    });

    assert_eq!(*seen_refreshes.lock().unwrap(), vec!["rt-1", "rt-2"]);
    assert_eq!(out.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));
    match out.outcome {
        OutlookSignaturesOutcome::Fetched(fetched) => {
            assert_eq!(fetched.signatures.len(), 2);
            assert_eq!(fetched.new_default.as_deref(), Some("Work"));
            assert_eq!(fetched.reply_default.as_deref(), Some("Reply Short"));
        }
        other => panic!("expected Fetched, got {other:?}"),
    }
    let reqs = server.requests();
    assert_eq!(reqs.len(), 4, "list 401 + list 200 + 2 item 200s");
    assert_eq!(reqs[0].status, 401);
    assert_eq!(reqs[1].status, 200);
}

#[test]
fn retry_once_on_item_401_uses_newest_refresh_token_and_succeeds() {
    let server = standin_with_two_signatures();
    let _route = server.route();
    let seen_refreshes: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let server_ref = &server;

    let out = run_with(job_for(eligible_account()), &|_, refresh| {
        let mut seen = seen_refreshes.lock().unwrap();
        seen.push(refresh.to_string());
        if seen.len() == 1 {
            // List succeeds with TOKEN; then next request (item 1) gets 401 and StandIn rotates expected token to TOKEN_2.
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            server_ref.state().token = TOKEN_2.into();
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN_2, "rt-3", OWNER)))
        }
    });
    // First run had no 401 fault; verify with an explicit 401 injected on item 1.
    assert_eq!(seen_refreshes.lock().unwrap().len(), 1);
    assert!(matches!(out.outcome, OutlookSignaturesOutcome::Fetched(_)));

    // Now inject 401 specifically on item 1 (request #2 after list).
    let server2 = standin_with_two_signatures();
    let _route2 = server2.route();
    let seen2: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let injected = AtomicBool::new(false);

    let out2 = run_with_client(
        job_for(eligible_account()),
        &|_, refresh| {
            let mut seen = seen2.lock().unwrap();
            seen.push(refresh.to_string());
            if seen.len() == 1 {
                Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
            } else {
                server2.state().token = TOKEN_2.into();
                Ok(OutlookSignatureAuth::Ready(tokens(TOKEN_2, "rt-3", OWNER)))
            }
        },
        &|acct, tok| {
            let res = list_signatures(acct, tok);
            if !injected.swap(true, Ordering::SeqCst) {
                server2.state().faults.push_back(Fault::Status(401));
            }
            res
        },
        &fetch_signature,
    );

    assert_eq!(*seen2.lock().unwrap(), vec!["rt-1", "rt-2"]);
    assert_eq!(out2.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));
    match out2.outcome {
        OutlookSignaturesOutcome::Fetched(fetched) => assert_eq!(fetched.signatures.len(), 2),
        other => panic!("expected Fetched after item 401 retry, got {other:?}"),
    }
    let reqs = server2.requests();
    assert_eq!(reqs.len(), 4, "list 200 + item1 401 + item1 200 + item2 200");
    assert_eq!(reqs[0].status, 200);
    assert_eq!(reqs[1].status, 401);
    assert_eq!(reqs[2].status, 200);
    assert_eq!(reqs[3].status, 200);
}

#[test]
fn double_401_returns_sign_in_refused_after_strictly_one_retry_never_loops() {
    // Case A: list 401 -> retry -> list 401 again.
    let server = standin_with_two_signatures();
    let _route = server.route();
    server.state().faults.push_back(Fault::Status(401));
    server.state().faults.push_back(Fault::Status(401));
    server.state().faults.push_back(Fault::Status(401));
    let calls = AtomicUsize::new(0);

    let out = run_with(job_for(eligible_account()), &|_, _| {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, if n == 0 { "rt-2" } else { "rt-3" }, OWNER)))
    });

    assert_eq!(calls.load(Ordering::SeqCst), 2, "initial renew + strictly 1 retry renew");
    assert_eq!(server.requests().len(), 2, "list 401 + retried list 401");
    assert_eq!(out.outcome, OutlookSignaturesOutcome::SignInRefused);
    assert_eq!(out.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));

    // Case B: list 401 -> retry succeeds on list -> item 1 gets 401 -> NO second retry across job!
    let server_b = standin_with_two_signatures();
    let _route_b = server_b.route();
    server_b.state().faults.push_back(Fault::Status(401));
    let calls_b = AtomicUsize::new(0);
    let armed_item_401 = AtomicBool::new(false);

    let out_b = run_with_client(
        job_for(eligible_account()),
        &|_, _| {
            let n = calls_b.fetch_add(1, Ordering::SeqCst);
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, if n == 0 { "rt-2" } else { "rt-3" }, OWNER)))
        },
        &|acct, tok| {
            let res = list_signatures(acct, tok);
            if res.is_ok() && !armed_item_401.swap(true, Ordering::SeqCst) {
                server_b.state().faults.push_back(Fault::Status(401));
            }
            res
        },
        &fetch_signature,
    );

    assert_eq!(calls_b.load(Ordering::SeqCst), 2, "at most 1 retry across the entire job");
    assert_eq!(server_b.requests().len(), 3, "list 401 + list 200 + item1 401");
    assert_eq!(out_b.outcome, OutlookSignaturesOutcome::SignInRefused);
    assert_eq!(out_b.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));
}

#[test]
fn retry_401_handles_consent_needed_with_and_without_rotated_and_renew_errors() {
    // 401 -> retry returns ConsentNeeded { rotated: None }: preserves prior latest_tokens!
    let server = standin_with_two_signatures();
    let _route = server.route();
    server.state().faults.push_back(Fault::Status(401));
    let calls = AtomicUsize::new(0);
    let out_none = run_with(job_for(eligible_account()), &|_, _| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            Ok(OutlookSignatureAuth::ConsentNeeded { rotated: None })
        }
    });
    assert_eq!(out_none.outcome, OutlookSignaturesOutcome::ConsentNeeded);
    assert_eq!(out_none.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));

    // 401 -> retry returns ConsentNeeded { rotated: Some(rt-3) }: returns rt-3!
    server.state().faults.push_back(Fault::Status(401));
    let calls2 = AtomicUsize::new(0);
    let out_rot = run_with(job_for(eligible_account()), &|_, _| {
        if calls2.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            Ok(OutlookSignatureAuth::ConsentNeeded { rotated: Some(tokens("acc-3", "rt-3", OWNER)) })
        }
    });
    assert_eq!(out_rot.outcome, OutlookSignaturesOutcome::ConsentNeeded);
    assert_eq!(out_rot.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));

    // 401 -> retry returns Err(refused_sign_in): SignInRefused, drops dead tokens.
    server.state().faults.push_back(Fault::Status(401));
    let calls3 = AtomicUsize::new(0);
    let out_dead = run_with(job_for(eligible_account()), &|_, _| {
        if calls3.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            Err(refused_sign_in_err())
        }
    });
    assert_eq!(out_dead.outcome, OutlookSignaturesOutcome::SignInRefused);
    assert!(out_dead.tokens.is_none());

    // 401 -> retry returns transient Connect error: Failed(Network) and keeps prior rt-2!
    server.state().faults.push_back(Fault::Status(401));
    let calls4 = AtomicUsize::new(0);
    let out_net = run_with(job_for(eligible_account()), &|_, _| {
        if calls4.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        } else {
            Err(NetError::Connect { host: "login.microsoftonline.com".into(), reason: mailcraft_i18n::Text::from("offline") })
        }
    });
    assert_eq!(out_net.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::Network));
    assert_eq!(out_net.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
}

#[test]
fn pre_start_cancel_makes_zero_renew_and_zero_http_calls() {
    let server = standin_with_two_signatures();
    let _route = server.route();
    let job = job_for(eligible_account());
    job.cancel.store(true, Ordering::Release);
    let renew_calls = AtomicUsize::new(0);

    let out = run_with(job, &|_, _| {
        renew_calls.fetch_add(1, Ordering::SeqCst);
        Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
    });

    assert_eq!(out.outcome, OutlookSignaturesOutcome::Cancelled);
    assert!(out.tokens.is_none());
    assert_eq!(renew_calls.load(Ordering::SeqCst), 0);
    assert!(server.requests().is_empty());
}

#[test]
fn cancel_before_list_mid_fetch_and_before_401_retry_preserves_rotated_tokens() {
    // Case A: cancelled after initial renew, before list GET.
    let server_a = standin_with_two_signatures();
    let _route_a = server_a.route();
    let job_a = job_for(eligible_account());
    let cancel_a = job_a.cancel.clone();
    let out_a = run_with(job_a, &|_, _| {
        cancel_a.store(true, Ordering::Release);
        Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
    });
    assert_eq!(out_a.outcome, OutlookSignaturesOutcome::Cancelled);
    assert_eq!(out_a.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    assert!(server_a.requests().is_empty(), "list GET must not fire when cancelled after renew");

    // Case B: mid-fetch cancel after item 1 stops before item 2 and preserves rotated tokens.
    let server_b = standin_with_two_signatures();
    let _route_b = server_b.route();
    let job_b = job_for(eligible_account());
    let cancel_b = job_b.cancel.clone();
    let fetched_names: Mutex<Vec<String>> = Mutex::new(Vec::new());

    let out_b =
        run_with_client(job_b, &|_, _| Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER))), &list_signatures, &|acct, tok, name| {
            fetched_names.lock().unwrap().push(name.to_string());
            let body = fetch_signature(acct, tok, name)?;
            cancel_b.store(true, Ordering::Release);
            Ok(body)
        });
    assert_eq!(out_b.outcome, OutlookSignaturesOutcome::Cancelled);
    assert_eq!(out_b.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    assert_eq!(*fetched_names.lock().unwrap(), vec!["Work"], "must stop before item 2");
    assert_eq!(server_b.requests().len(), 2, "list + item 1 only");

    // Case C: cancelled when 401 arrives, before retry renew.
    let server_c = standin_with_two_signatures();
    let _route_c = server_c.route();
    server_c.state().faults.push_back(Fault::Status(401));
    let job_c = job_for(eligible_account());
    let cancel_c = job_c.cancel.clone();
    let renew_c = AtomicUsize::new(0);

    let out_c = run_with_client(
        job_c,
        &|_, _| {
            renew_c.fetch_add(1, Ordering::SeqCst);
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        },
        &|acct, tok| {
            let res = list_signatures(acct, tok);
            cancel_c.store(true, Ordering::Release);
            res
        },
        &fetch_signature,
    );
    assert_eq!(out_c.outcome, OutlookSignaturesOutcome::Cancelled);
    assert_eq!(out_c.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
    assert_eq!(renew_c.load(Ordering::SeqCst), 1, "must not retry renew when cancelled");
    assert_eq!(server_c.requests().len(), 1);
}

#[test]
fn ineligible_accounts_return_ineligible_with_zero_renew_and_zero_http_calls() {
    let server = standin_with_two_signatures();
    let _route = server.route();

    let shared = Account { shared_of: Some(1), ..eligible_account() };
    let consumer = Account { email: "ada@outlook.com".into(), ..eligible_account() };
    let consumer_dot = Account { email: "ada@outlook.com.".into(), ..eligible_account() };
    let consumer_dir = Account {
        oauth: Some(OAuth { provider: OAuthProvider::Microsoft, directory: Directory::Personal, ..Default::default() }),
        ..eligible_account()
    };
    let imap_plain = Account { id: 8, kind: AccountKind::Imap, email: OWNER.into(), oauth: None, ..Default::default() };
    let google = Account {
        id: 9,
        kind: AccountKind::Imap,
        email: OWNER.into(),
        oauth: Some(OAuth { provider: OAuthProvider::Google, ..Default::default() }),
        ..Default::default()
    };
    let header_inject = Account { email: "ada@example.org\r\nX-Inject: 1".into(), ..eligible_account() };

    for acct in [shared, consumer, consumer_dot, consumer_dir, imap_plain, google, header_inject] {
        let calls = AtomicUsize::new(0);
        let out = run_with(job_for(acct), &|_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        });
        assert_eq!(out.outcome, OutlookSignaturesOutcome::Ineligible);
        assert!(out.tokens.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
    assert!(server.requests().is_empty());
}

#[test]
fn http_errors_from_standin_map_to_typed_outcomes_and_preserve_tokens() {
    let server = standin_with_two_signatures();
    let _route = server.route();
    let ok_renew = |_: &OAuth, _: &str| Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)));

    // 403 -> Denied
    server.state().faults.push_back(Fault::Status(403));
    let out_403 = run_with(job_for(eligible_account()), &ok_renew);
    assert_eq!(out_403.outcome, OutlookSignaturesOutcome::Denied);
    assert_eq!(out_403.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));

    // 404 on list -> EndpointUnavailable
    server.state().faults.push_back(Fault::Status(404));
    let out_404_list = run_with(job_for(eligible_account()), &ok_renew);
    assert_eq!(out_404_list.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::EndpointUnavailable));
    assert_eq!(out_404_list.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));

    // 404 on item -> ItemNotFound
    let out_404_item = run_with_client(job_for(eligible_account()), &ok_renew, &list_signatures, &|_, _, _| Err(OutlookSignatureError::NotFound));
    assert_eq!(out_404_item.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::ItemNotFound));
    assert_eq!(out_404_item.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));

    // 429 with Retry-After -> RateLimited
    server.state().faults.push_back(Fault::RateLimited(Some("45".into())));
    let out_429 = run_with(job_for(eligible_account()), &ok_renew);
    assert_eq!(out_429.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::RateLimited { retry_after_secs: Some(45) }));

    // 302 redirect -> UnexpectedShape (refused, never followed)
    server.state().faults.push_back(Fault::Redirect("https://evil.example/steal".into()));
    let out_302 = run_with(job_for(eligible_account()), &ok_renew);
    assert_eq!(out_302.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::UnexpectedShape));

    // Malformed JSON -> UnexpectedShape
    server.state().faults.push_back(Fault::RawBody(b"{not-an-array".to_vec()));
    let out_bad_json = run_with(job_for(eligible_account()), &ok_renew);
    assert_eq!(out_bad_json.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::UnexpectedShape));

    // Oversized item body (> 2 MiB) -> TooLarge
    let oversized = vec![b'a'; MAX_SIGNATURE_BODY + 64];
    let armed = AtomicBool::new(false);
    let out_big = run_with_client(
        job_for(eligible_account()),
        &ok_renew,
        &|acct, tok| {
            let res = list_signatures(acct, tok);
            if !armed.swap(true, Ordering::SeqCst) {
                server.state().faults.push_back(Fault::RawBody(oversized.clone()));
            }
            res
        },
        &fetch_signature,
    );
    assert_eq!(out_big.outcome, OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::TooLarge));
    assert_eq!(out_big.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-2"));
}

#[test]
fn redacted_debug_never_leaks_tokens_bodies_or_stranger_email() {
    let mut job = job_for(eligible_account());
    job.refresh = "SECRET_REFRESH_CANARY_999".into();
    let job_dbg = format!("{job:?}");
    assert!(!job_dbg.contains("SECRET_REFRESH_CANARY_999"));
    assert!(!job_dbg.contains(OWNER));

    let sig = FetchedOutlookSignature {
        name: "Work".into(),
        html: Some("<p>SECRET_HTML_CANARY_111</p>".into()),
        text: Some("SECRET_TEXT_CANARY_222".into()),
    };
    let sig_dbg = format!("{sig:?}");
    assert!(!sig_dbg.contains("SECRET_HTML_CANARY_111"));
    assert!(!sig_dbg.contains("SECRET_TEXT_CANARY_222"));

    let res = OutlookSignaturesResult {
        account: 7,
        tokens: Some(tokens("SECRET_ACCESS_CANARY_333", "SECRET_REFRESH_CANARY_444", OWNER)),
        outcome: OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures {
            signatures: vec![sig],
            new_default: Some("Work".into()),
            reply_default: None,
        }),
    };
    let res_dbg = format!("{res:?}");
    for secret in ["SECRET_ACCESS_CANARY_333", "SECRET_REFRESH_CANARY_444", "SECRET_HTML_CANARY_111", "SECRET_TEXT_CANARY_222", OWNER] {
        assert!(!res_dbg.contains(secret), "result Debug leaked {secret}: {res_dbg}");
    }
}

#[test]
fn s04_empty_rotated_refresh_falls_back_to_job_refresh_on_401_retry() {
    let seen_refresh: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen_clone = seen_refresh.clone();
    let list_calls = AtomicUsize::new(0);
    let out = run_with_client(
        job_for(eligible_account()),
        &|_, refresh| {
            let n = {
                let mut guard = seen_clone.lock().unwrap();
                guard.push(refresh.to_string());
                guard.len()
            };
            if n == 1 {
                Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "", OWNER)))
            } else {
                Ok(OutlookSignatureAuth::Ready(tokens(TOKEN_2, "rt-3", OWNER)))
            }
        },
        &|_, _| {
            if list_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(OutlookSignatureError::Unauthorized)
            } else {
                Ok(mailcraft_net::outlook_signatures::RoamingSignatureList::default())
            }
        },
        &|_, _, _| panic!("empty list fetches no items"),
    );
    assert_eq!(out.outcome, OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures::default()));
    assert_eq!(*seen_refresh.lock().unwrap(), vec!["rt-1".to_string(), "rt-1".to_string()]);
    assert_eq!(out.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));
}

#[test]
fn s05_cancel_after_401_retry_renew_stops_before_second_get() {
    let job = job_for(eligible_account());
    let cancel = job.cancel.clone();
    let renew_calls = AtomicUsize::new(0);
    let list_calls = AtomicUsize::new(0);
    let out = run_with_client(
        job,
        &|_, _| {
            let n = renew_calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
            } else {
                cancel.store(true, Ordering::Release);
                Ok(OutlookSignatureAuth::Ready(tokens(TOKEN_2, "rt-3", OWNER)))
            }
        },
        &|_, _| {
            list_calls.fetch_add(1, Ordering::SeqCst);
            Err(OutlookSignatureError::Unauthorized)
        },
        &|_, _, _| panic!("cancelled before fetch"),
    );
    assert_eq!(out.outcome, OutlookSignaturesOutcome::Cancelled);
    assert_eq!(renew_calls.load(Ordering::SeqCst), 2);
    assert_eq!(list_calls.load(Ordering::SeqCst), 1);
    assert_eq!(out.tokens.as_ref().map(|t| t.refresh.as_str()), Some("rt-3"));
}

#[test]
fn s06_fetch_loop_caps_at_max_signatures() {
    let fetch_calls = AtomicUsize::new(0);
    let cap = mailcraft_net::outlook_signatures::MAX_SIGNATURES;
    let names: Vec<String> = (0..(cap + 5)).map(|i| format!("Sig {i}")).collect();
    let out = run_with_client(
        job_for(eligible_account()),
        &|_, _| Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER))),
        &|_, _| Ok(mailcraft_net::outlook_signatures::RoamingSignatureList { names: names.clone(), new_default: None, reply_default: None }),
        &|_, _, name| {
            fetch_calls.fetch_add(1, Ordering::SeqCst);
            Ok(mailcraft_net::outlook_signatures::RoamingSignatureBody { name: name.to_string(), html: Some("<p>Hi</p>".into()), text: None })
        },
    );
    assert_eq!(fetch_calls.load(Ordering::SeqCst), cap);
    match out.outcome {
        OutlookSignaturesOutcome::Fetched(f) => assert_eq!(f.signatures.len(), cap),
        other => panic!("expected Fetched, got {other:?}"),
    }
}

#[test]
fn s07_run_with_client_rejects_personal_job_oauth() {
    let mut job = job_for(eligible_account());
    job.oauth.directory = Directory::Personal;
    let renew_calls = AtomicUsize::new(0);
    let list_calls = AtomicUsize::new(0);
    let out = run_with_client(
        job,
        &|_, _| {
            renew_calls.fetch_add(1, Ordering::SeqCst);
            Ok(OutlookSignatureAuth::Ready(tokens(TOKEN, "rt-2", OWNER)))
        },
        &|_, _| {
            list_calls.fetch_add(1, Ordering::SeqCst);
            Ok(mailcraft_net::outlook_signatures::RoamingSignatureList::default())
        },
        &|_, _, _| panic!("ineligible must not fetch"),
    );
    assert_eq!(out.outcome, OutlookSignaturesOutcome::Ineligible);
    assert_eq!(renew_calls.load(Ordering::SeqCst), 0);
    assert_eq!(list_calls.load(Ordering::SeqCst), 0);
}
