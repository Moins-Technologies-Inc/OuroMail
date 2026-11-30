// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OAuth token refresh for Outlook on the web roaming signatures (`Resource::Mail`,
//! `aud = https://outlook.office.com`): distinguishes missing consent
//! ([`OutlookSignatureAuth::ConsentNeeded`]) from a dead refresh token (`ProtoError::Auth`),
//! preserves any rotated refresh token returned by the `GraphMail` liveness probe, and never
//! exposes tokens or Microsoft's raw `error_description` / UPN in `Debug` or `Display`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::*;
use crate::fake::{FakeHttp, json_answer};

const TOKENS: &str = r#"{"token_type":"Bearer","expires_in":3599,"access_token":"sig-access-1","refresh_token":"re-fresh-2"}"#;

fn oauth() -> OAuth {
    OAuth { provider: OAuthProvider::Microsoft, client_id: "client-1".into(), ..Default::default() }
}

fn endpoints_at(server: &FakeHttp, resource: Resource) -> Endpoints {
    Endpoints { authorize: server.url("/authorize"), token: server.url("/token"), ..Endpoints::for_resource(&oauth(), resource) }
}

fn form_of(server: &FakeHttp, n: usize) -> HashMap<String, String> {
    http::pairs(server.request(n).split_once("\r\n\r\n").unwrap().1).into_iter().collect()
}

#[test]
fn refresh_outlook_signatures_requests_mail_resource_scope_and_returns_tokens() {
    let server = FakeHttp::answering(json_answer("200 OK", TOKENS));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let auth = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), "re-fresh-1").unwrap();
    let dbg = format!("{auth:?}");
    assert!(!dbg.contains("sig-access-1"), "access token leaked in Debug: {dbg}");
    assert!(!dbg.contains("re-fresh-2"), "refresh token leaked in Debug: {dbg}");
    let OutlookSignatureAuth::Ready(got) = auth else {
        panic!("expected Ready, got {auth:?}");
    };
    assert_eq!(got.access, "sig-access-1");
    assert_eq!(got.refresh, "re-fresh-2");
    assert_eq!(server.asked(), 1);
    let form = form_of(&server, 0);
    assert_eq!(form["grant_type"], "refresh_token");
    assert_eq!(form["scope"], MICROSOFT_SCOPE);
    assert_eq!(form["refresh_token"], "re-fresh-1");
}

#[test]
fn consent_and_scope_errors_return_consent_needed_not_dead_refresh() {
    let cases = [
        r#"{"error":"interaction_required","error_description":"AADSTS50076: Interactive authentication is required."}"#,
        r#"{"error":"consent_required","error_description":"AADSTS65001: The user or administrator has not consented."}"#,
        r#"{"error":"invalid_scope","error_description":"AADSTS70011: The provided value for scope is not valid."}"#,
        r#"{"error":"invalid_grant","error_codes":[65001],"error_description":"AADSTS65001: The user or administrator has not consented to use the application."}"#,
        r#"{"error":"invalid_grant","suberror":"consent_required","error_description":"Consent is required."}"#,
        r#"{"error":"invalid_grant","error_codes":[90094],"error_description":"AADSTS90094: Admin consent required."}"#,
        r#"{"error":"invalid_grant","error_codes":[500207],"error_description":"AADSTS500207: Account policy blocks this resource."}"#,
    ];
    for body in cases {
        let server = FakeHttp::answering(json_answer("400 Bad Request", body));
        let sig_ep = endpoints_at(&server, Resource::Mail);
        let graph_ep = endpoints_at(&server, Resource::GraphMail);
        let auth = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), "re-fresh-1").unwrap();
        assert_eq!(
            auth,
            OutlookSignatureAuth::ConsentNeeded { rotated: None },
            "expected ConsentNeeded {{ rotated: None }} for {body}, got {auth:?}"
        );
        assert_eq!(server.asked(), 1, "direct consent error needs no GraphMail probe for {body}");
    }
}

#[test]
fn bare_invalid_grant_distinguishes_dead_refresh_from_graph_mail_only_consent() {
    let bare_invalid = r#"{"error":"invalid_grant","error_codes":[70000],"error_description":"AADSTS70000: The grant is expired or revoked."}"#;

    // 1. GraphMail account: Resource::Mail returns bare invalid_grant, but GraphMail probe succeeds -> ConsentNeeded with rotated tokens!
    let server = FakeHttp::start(move |n, _| if n == 0 { json_answer("400 Bad Request", bare_invalid) } else { json_answer("200 OK", TOKENS) });
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let auth = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), "re-fresh-1").unwrap();
    let dbg = format!("{auth:?}");
    assert!(!dbg.contains("sig-access-1"), "access token leaked in Debug: {dbg}");
    assert!(!dbg.contains("re-fresh-2"), "refresh token leaked in Debug: {dbg}");
    match auth {
        OutlookSignatureAuth::ConsentNeeded { rotated: Some(tokens) } => {
            assert_eq!(tokens.access, "sig-access-1");
            assert_eq!(tokens.refresh, "re-fresh-2");
        }
        other => panic!("alive GraphMail token must yield ConsentNeeded {{ rotated: Some(_) }}, got {other:?}"),
    }
    assert_eq!(server.asked(), 2);

    // 2. GraphMail account: BOTH Resource::Mail and GraphMail return bare invalid_grant -> dead refresh!
    let server = FakeHttp::answering(json_answer("400 Bad Request", bare_invalid));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let err = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), "re-fresh-1").unwrap_err();
    assert!(err.is_refused_sign_in(), "dead refresh must report refused sign-in, got {err:?}");
    assert!(!err.is_consent_needed(), "dead refresh must NOT report ConsentNeeded, got {err:?}");
    assert_eq!(server.asked(), 2);

    // 3. IMAP/Mail account: Resource::Mail bare invalid_grant -> dead refresh in 1 request (no duplicate probe).
    let server = FakeHttp::answering(json_answer("400 Bad Request", bare_invalid));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let err = refresh_outlook_signatures_at(&sig_ep, (&sig_ep, Resource::Mail), &oauth(), "re-fresh-1").unwrap_err();
    assert!(err.is_refused_sign_in(), "dead Mail refresh must report refused sign-in, got {err:?}");
    assert!(!err.is_consent_needed());
    assert_eq!(server.asked(), 1);

    // 4. GraphMail account: probe fails transiently (server_error) -> neither dead refresh nor ConsentNeeded.
    let server_err = r#"{"error":"server_error","error_description":"Temporary outage."}"#;
    let server =
        FakeHttp::start(
            move |n, _| {
                if n == 0 { json_answer("400 Bad Request", bare_invalid) } else { json_answer("500 Internal Server Error", server_err) }
            },
        );
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let err = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), "re-fresh-1").unwrap_err();
    assert!(!err.is_refused_sign_in(), "transient probe failure must NOT wipe sign-in, got {err:?}");
    assert!(!err.is_consent_needed(), "transient probe failure must NOT claim ConsentNeeded, got {err:?}");
    assert_eq!(server.asked(), 2);
}

#[test]
fn sec01_graphmail_probe_preserves_rotated_refresh_token_for_subsequent_sync() {
    let bare_invalid = r#"{"error":"invalid_grant","error_codes":[70000],"error_description":"AADSTS70000: grant rejected for resource"}"#;
    let current_rt = Arc::new(Mutex::new(String::from("rt-1")));
    let rt_ref = current_rt.clone();

    let server = FakeHttp::start(move |_n, req| {
        let body = req.split_once("\r\n\r\n").map_or("", |(_, b)| b);
        let form: HashMap<String, String> = http::pairs(body).into_iter().collect();
        let scope = form.get("scope").map_or("", String::as_str);
        let sent_rt = form.get("refresh_token").map_or("", String::as_str);
        let mut active = rt_ref.lock().unwrap();
        if sent_rt != *active {
            return json_answer("400 Bad Request", bare_invalid);
        }
        if scope == MICROSOFT_SCOPE {
            return json_answer("400 Bad Request", bare_invalid);
        }
        // Single-use refresh token rotation on GraphMail: rt-1 -> rt-2 -> rt-3, invalidating prior token.
        let next = if *active == "rt-1" { "rt-2" } else { "rt-3" };
        *active = next.to_string();
        let payload = format!(r#"{{"token_type":"Bearer","expires_in":3599,"access_token":"graph-access-{next}","refresh_token":"{next}"}}"#);
        json_answer("200 OK", &payload)
    });

    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);

    let auth = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), "rt-1").unwrap();
    let dbg = format!("{auth:?}");
    assert!(!dbg.contains("rt-1"), "Debug must redact tokens: {dbg}");
    assert!(!dbg.contains("rt-2"), "Debug must redact rotated refresh token: {dbg}");
    assert!(!dbg.contains("graph-access-rt-2"), "Debug must redact access token: {dbg}");

    let OutlookSignatureAuth::ConsentNeeded { rotated: Some(rotated) } = auth else {
        panic!("expected ConsentNeeded with rotated tokens, got {auth:?}");
    };
    assert_eq!(rotated.refresh, "rt-2");
    assert_eq!(rotated.access, "graph-access-rt-2");

    // Prove the old single-use token rt-1 is truly burned on the server.
    let stale_err = refresh_for_at(&graph_ep, &oauth(), "rt-1", Resource::GraphMail).unwrap_err();
    assert!(stale_err.is_refused_sign_in(), "rt-1 must be burned after rotation, got {stale_err:?}");

    // Using the returned rotated refresh token rt-2 keeps the GraphMail sign-in alive!
    let next_sync = refresh_for_at(&graph_ep, &oauth(), &rotated.refresh, Resource::GraphMail).unwrap();
    assert_eq!(next_sync.refresh, "rt-3");
    assert_eq!(next_sync.access, "graph-access-rt-3");
}

#[test]
fn google_oauth_refused_and_refresh_token_or_upn_never_leaks_in_result_or_error() {
    let server = FakeHttp::answering(json_answer("200 OK", TOKENS));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let google = OAuth { provider: OAuthProvider::Google, client_id: "g-1".into(), ..Default::default() };
    let err = refresh_outlook_signatures_at(&sig_ep, (&sig_ep, Resource::Mail), &google, "secret-rt").unwrap_err();
    assert!(matches!(err, NetError::Config(_)), "{err:?}");
    assert_eq!(server.asked(), 0);

    let secret = "refresh-secret-canary-98765";
    let upn = "ada.lovelace@example.org";

    // 1. Direct consent refusal: raw UPN and secret in error_description never appear in Debug.
    let consent_echo = format!(r#"{{"error":"consent_required","error_description":"AADSTS65001: user {upn} failed for {secret}"}}"#);
    let server = FakeHttp::answering(json_answer("400 Bad Request", &consent_echo));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let auth = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), secret).unwrap();
    assert_eq!(auth, OutlookSignatureAuth::ConsentNeeded { rotated: None });
    let dbg = format!("{auth:?}");
    assert!(!dbg.contains(secret), "{dbg}");
    assert!(!dbg.contains(upn), "{dbg}");

    // 2. Dead refresh on GraphMail account: raw UPN and secret never appear in Debug or Display.
    let dead_echo =
        format!(r#"{{"error":"invalid_grant","error_codes":[70000],"error_description":"AADSTS70000: revoked for {upn} token {secret}"}}"#);
    let server = FakeHttp::answering(json_answer("400 Bad Request", &dead_echo));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let err = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), secret).unwrap_err();
    assert!(err.is_refused_sign_in(), "{err:?}");
    assert!(!err.to_string().contains(secret), "{err}");
    assert!(!err.to_string().contains(upn), "{err}");
    assert!(!format!("{err:?}").contains(secret), "{err:?}");
    assert!(!format!("{err:?}").contains(upn), "{err:?}");

    // 3. Transient server_error on GraphMail probe: raw UPN and secret never appear in Debug or Display.
    let transient_echo = format!(r#"{{"error":"server_error","error_description":"Temporary outage for {upn} ({secret})"}}"#);
    let dead_for_closure = dead_echo.clone();
    let server = FakeHttp::start(move |n, _| {
        if n == 0 { json_answer("400 Bad Request", &dead_for_closure) } else { json_answer("500 Internal Server Error", &transient_echo) }
    });
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let graph_ep = endpoints_at(&server, Resource::GraphMail);
    let err = refresh_outlook_signatures_at(&sig_ep, (&graph_ep, Resource::GraphMail), &oauth(), secret).unwrap_err();
    assert!(!err.is_refused_sign_in() && !err.is_consent_needed(), "{err:?}");
    assert!(!err.to_string().contains(secret), "{err}");
    assert!(!err.to_string().contains(upn), "{err}");
    assert!(!format!("{err:?}").contains(secret), "{err:?}");
    assert!(!format!("{err:?}").contains(upn), "{err:?}");

    // 4. Dead refresh on IMAP/Mail account: raw UPN and secret never appear in Debug or Display.
    let server = FakeHttp::answering(json_answer("400 Bad Request", &dead_echo));
    let sig_ep = endpoints_at(&server, Resource::Mail);
    let err = refresh_outlook_signatures_at(&sig_ep, (&sig_ep, Resource::Mail), &oauth(), secret).unwrap_err();
    assert!(err.is_refused_sign_in(), "{err:?}");
    assert!(!err.to_string().contains(secret), "{err}");
    assert!(!err.to_string().contains(upn), "{err}");
    assert!(!format!("{err:?}").contains(secret), "{err:?}");
    assert!(!format!("{err:?}").contains(upn), "{err:?}");
}
