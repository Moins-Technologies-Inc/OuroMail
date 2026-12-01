// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Outlook on the web roaming signatures host job: WASM-safe data types and non-WASM runner.
//!
//! Enforces:
//! - pre-start cancellation and dual eligibility checks (`mailcraft_net` + `mailcraft_engine`)
//!   before any OAuth refresh or network call,
//! - `foreign_sign_in` pre-flight on initial `Ready`, on `ConsentNeeded { rotated }`, and on a
//!   401 retry (dropping all tokens and issuing zero requests with foreign tokens),
//! - strictly at most one 401 retry across the entire job using the newest refresh token,
//! - mid-fetch cancellation checks before the list GET and before every per-signature GET while
//!   preserving any valid rotated refresh token,
//! - redacted `Debug` implementations that never print tokens, signature bodies, or addresses.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(target_arch = "wasm32"))]
use mailcraft_model::OAuthProvider;
use mailcraft_model::sync::Tokens;
use mailcraft_model::{Account, Id, OAuth};
#[cfg(not(target_arch = "wasm32"))]
use mailcraft_net::NetError;
#[cfg(not(target_arch = "wasm32"))]
use mailcraft_net::oauth::OutlookSignatureAuth;
#[cfg(not(target_arch = "wasm32"))]
use mailcraft_net::outlook_signatures::{MAX_SIGNATURES, OutlookSignatureError, RoamingSignatureBody, RoamingSignatureList};

use crate::job_sign_in::ForeignSignIn;

/// Input to an Outlook roaming signature import fetch job.
///
/// [`std::fmt::Debug`] is redacted and never prints the refresh token or account address.
pub struct OutlookSignaturesJob {
    /// Target Microsoft 365 work/school account.
    pub account: Account,
    /// Account OAuth settings with the application client id filled in.
    pub oauth: OAuth,
    /// Current refresh token used to obtain an `outlook.office.com` access token.
    pub refresh: String,
    /// Cooperative cancellation flag checked before OAuth refresh and before every HTTP GET.
    pub cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for OutlookSignaturesJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutlookSignaturesJob")
            .field("account_id", &self.account.id)
            .field("account_kind", &self.account.kind)
            .field("has_refresh", &(!self.refresh.is_empty()))
            .field("cancelled", &self.cancel.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

/// One fetched Outlook roaming signature (HTML and/or plain-text fallback).
///
/// [`std::fmt::Debug`] reports only byte lengths and never prints HTML or plain-text bodies.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FetchedOutlookSignature {
    /// Cleaned signature name returned by Outlook Cloud Settings.
    pub name: String,
    /// Optional HTML body (`secondaryKey: "htm"`).
    pub html: Option<String>,
    /// Optional plain-text fallback (`secondaryKey: "txt"`).
    pub text: Option<String>,
}

impl std::fmt::Debug for FetchedOutlookSignature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchedOutlookSignature")
            .field("name", &self.name)
            .field("html_bytes", &self.html.as_ref().map(String::len))
            .field("text_bytes", &self.text.as_ref().map(String::len))
            .finish()
    }
}

/// All fetched Outlook roaming signatures and optional account defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FetchedOutlookSignatures {
    /// Fetched signatures in the order listed by `roaming_signature_list`.
    pub signatures: Vec<FetchedOutlookSignature>,
    /// Optional default signature name for new messages (`roaming_new_signature`).
    pub new_default: Option<String>,
    /// Optional default signature name for replies and forwards (`roaming_reply_signature`).
    pub reply_default: Option<String>,
}

/// Typed non-auth failure class so the UI translates every error cleanly without raw `Display`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlookSignatureFailure {
    /// Connection, TLS, certificate, or I/O transport failure.
    Network,
    /// Request or sign-in renewal timed out.
    Timeout,
    /// Service throttled the request (HTTP 429 / Busy).
    RateLimited {
        /// Optional `Retry-After` delay in seconds, when provided by the service.
        retry_after_secs: Option<u32>,
    },
    /// Outlook Cloud Settings endpoint or sign-in server is unavailable for this mailbox.
    EndpointUnavailable,
    /// Response had malformed JSON, an unexpected HTTP status, or an attempted redirect.
    UnexpectedShape,
    /// Response exceeded the fixed streaming size cap (256 KiB list / 2 MiB signature).
    TooLarge,
    /// A listed signature could not be found on fetch (HTTP 404 or no `htm`/`txt` item).
    ItemNotFound,
}

/// Typed outcome of an Outlook roaming signature fetch job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutlookSignaturesOutcome {
    /// Roaming signatures (possibly empty) were fetched cleanly.
    Fetched(FetchedOutlookSignatures),
    /// The job was cancelled before starting or mid-fetch.
    Cancelled,
    /// The Microsoft sign-in is still alive, but lacks consented permission for Outlook roaming signatures.
    ConsentNeeded,
    /// The sign-in itself was refused (dead refresh token, or HTTP 401 persisted after one retry).
    SignInRefused,
    /// A renewed or rotated token belonged to a different account; refused whole with zero tokens kept.
    ForeignSignIn(ForeignSignIn),
    /// The account is not an eligible Microsoft 365 work/school mailbox.
    Ineligible,
    /// The service refused access with HTTP 403 (`OutlookSignatureError::ConsentNeeded` or `NetError::Forbidden`).
    Denied,
    /// A typed non-auth network, throttle, size, or shape failure occurred.
    Failed(OutlookSignatureFailure),
}

/// Final result returned by an Outlook roaming signature fetch job.
///
/// [`std::fmt::Debug`] never prints tokens, signature bodies, or user addresses.
pub struct OutlookSignaturesResult {
    /// The account id the job ran for.
    pub account: Id,
    /// Valid rotated/renewed tokens to persist when the live refresh token has not been superseded,
    /// or `None` when none were produced or when a foreign sign-in was detected.
    pub tokens: Option<Tokens>,
    /// Typed outcome of the fetch job.
    pub outcome: OutlookSignaturesOutcome,
}

impl std::fmt::Debug for OutlookSignaturesResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutlookSignaturesResult")
            .field("account", &self.account)
            .field("has_tokens", &self.tokens.is_some())
            .field("outcome", &self.outcome)
            .finish()
    }
}

/// Run the Outlook roaming signatures fetch job using the real OAuth token renewer
/// (`mailcraft_net::oauth::refresh_outlook_signatures`) and `https://outlook.office.com`
/// (or a thread-routed loopback stand-in in tests).
#[cfg(not(target_arch = "wasm32"))]
pub fn run(job: OutlookSignaturesJob) -> OutlookSignaturesResult {
    let mail = crate::tasks::mail_resource(&job.account);
    run_with(job, &move |oauth, refresh| mailcraft_net::oauth::refresh_outlook_signatures(oauth, refresh, mail))
}

/// [`run`], with an injectable token renewer `renew`, driving the real
/// `mailcraft_net::outlook_signatures` HTTP client (which routes to `https://outlook.office.com`
/// or a thread-routed loopback `StandIn` in tests).
#[cfg(not(target_arch = "wasm32"))]
pub fn run_with(job: OutlookSignaturesJob, renew: &dyn Fn(&OAuth, &str) -> Result<OutlookSignatureAuth, NetError>) -> OutlookSignaturesResult {
    run_with_client(job, renew, &mailcraft_net::outlook_signatures::list_signatures, &mailcraft_net::outlook_signatures::fetch_signature)
}

/// [`run_with`], with injectable `list` and `fetch` client functions for deterministic tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_with_client(
    job: OutlookSignaturesJob,
    renew: &dyn Fn(&OAuth, &str) -> Result<OutlookSignatureAuth, NetError>,
    list: &dyn Fn(&Account, &str) -> Result<RoamingSignatureList, OutlookSignatureError>,
    fetch: &dyn Fn(&Account, &str, &str) -> Result<RoamingSignatureBody, OutlookSignatureError>,
) -> OutlookSignaturesResult {
    let account_id = job.account.id;

    // 1. Pre-start cancel check: 0 renew calls, 0 HTTP calls.
    if job.cancel.load(Ordering::Acquire) {
        return OutlookSignaturesResult { account: account_id, tokens: None, outcome: OutlookSignaturesOutcome::Cancelled };
    }

    // 2. Dual eligibility pre-check: 0 renew calls, 0 HTTP calls.
    if !mailcraft_net::outlook_signatures::is_eligible(&job.account)
        || !mailcraft_engine::cmd::outlook_signature::is_eligible_account(&job.account)
        || job.oauth.provider != OAuthProvider::Microsoft
        || job.oauth.is_personal(&job.account.email)
    {
        return OutlookSignaturesResult { account: account_id, tokens: None, outcome: OutlookSignaturesOutcome::Ineligible };
    }

    // 3. Initial token refresh + foreign_sign_in pre-flight.
    let mut latest_tokens = match renew_tokens(&job, &job.refresh, None, renew) {
        Ok(tokens) => Some(tokens),
        Err(early) => return *early,
    };

    let mut retried_401 = false;

    // 4. List roaming signatures (with cancel pre-check and at-most-once 401 retry).
    let listed = match call_with_retry_once(&job, &mut latest_tokens, &mut retried_401, true, renew, |access| list(&job.account, access)) {
        Ok(listed) => listed,
        Err(early) => return *early,
    };

    // 5. Fetch each signature body (bounded by MAX_SIGNATURES, checking cancel before every GET).
    let mut signatures = Vec::with_capacity(listed.names.len().min(MAX_SIGNATURES));
    for name in listed.names.into_iter().take(MAX_SIGNATURES) {
        let body = match call_with_retry_once(&job, &mut latest_tokens, &mut retried_401, false, renew, |access| fetch(&job.account, access, &name)) {
            Ok(body) => body,
            Err(early) => return *early,
        };
        signatures.push(FetchedOutlookSignature { name: body.name, html: body.html, text: body.text });
    }

    OutlookSignaturesResult {
        account: account_id,
        tokens: latest_tokens,
        outcome: OutlookSignaturesOutcome::Fetched(FetchedOutlookSignatures {
            signatures,
            new_default: listed.new_default,
            reply_default: listed.reply_default,
        }),
    }
}

/// Run one token renewal with `foreign_sign_in` pre-flight on both `Ready` and
/// `ConsentNeeded { rotated }`. Always returns `tokens: None` on `ForeignSignIn`, dropping any
/// `prior_tokens` as well.
#[cfg(not(target_arch = "wasm32"))]
fn renew_tokens(
    job: &OutlookSignaturesJob,
    refresh_token: &str,
    prior_tokens: Option<Tokens>,
    renew: &dyn Fn(&OAuth, &str) -> Result<OutlookSignatureAuth, NetError>,
) -> Result<Tokens, Box<OutlookSignaturesResult>> {
    let account_id = job.account.id;
    match renew(&job.oauth, refresh_token) {
        Ok(OutlookSignatureAuth::Ready(tokens)) => {
            if let Some(foreign) = crate::job_sign_in::foreign_sign_in(&job.account, Some(&tokens)) {
                log::warn!("outlook_signatures: renewed sign-in belongs to another account; nothing requested and tokens dropped");
                return Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: None,
                    outcome: OutlookSignaturesOutcome::ForeignSignIn(foreign),
                }));
            }
            Ok(tokens)
        }
        Ok(OutlookSignatureAuth::ConsentNeeded { rotated }) => {
            if let Some(rot) = rotated {
                if let Some(foreign) = crate::job_sign_in::foreign_sign_in(&job.account, Some(&rot)) {
                    log::warn!("outlook_signatures: rotated sign-in on consent check belongs to another account; tokens dropped");
                    return Err(Box::new(OutlookSignaturesResult {
                        account: account_id,
                        tokens: None,
                        outcome: OutlookSignaturesOutcome::ForeignSignIn(foreign),
                    }));
                }
                Err(Box::new(OutlookSignaturesResult { account: account_id, tokens: Some(rot), outcome: OutlookSignaturesOutcome::ConsentNeeded }))
            } else {
                Err(Box::new(OutlookSignaturesResult { account: account_id, tokens: prior_tokens, outcome: OutlookSignaturesOutcome::ConsentNeeded }))
            }
        }
        Err(err) => {
            if err.is_consent_needed() {
                Err(Box::new(OutlookSignaturesResult { account: account_id, tokens: prior_tokens, outcome: OutlookSignaturesOutcome::ConsentNeeded }))
            } else if err.is_refused_sign_in() {
                Err(Box::new(OutlookSignaturesResult { account: account_id, tokens: None, outcome: OutlookSignaturesOutcome::SignInRefused }))
            } else if matches!(err, NetError::Forbidden(_)) {
                Err(Box::new(OutlookSignaturesResult { account: account_id, tokens: prior_tokens, outcome: OutlookSignaturesOutcome::Denied }))
            } else {
                Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: prior_tokens,
                    outcome: OutlookSignaturesOutcome::Failed(map_net_error(&err)),
                }))
            }
        }
    }
}

/// Execute one Outlook Cloud Settings GET with cancel check and at-most-once 401 retry across the
/// entire job.
#[cfg(not(target_arch = "wasm32"))]
fn call_with_retry_once<T>(
    job: &OutlookSignaturesJob,
    latest_tokens: &mut Option<Tokens>,
    retried_401: &mut bool,
    is_list: bool,
    renew: &dyn Fn(&OAuth, &str) -> Result<OutlookSignatureAuth, NetError>,
    op: impl Fn(&str) -> Result<T, OutlookSignatureError>,
) -> Result<T, Box<OutlookSignaturesResult>> {
    let account_id = job.account.id;
    if job.cancel.load(Ordering::Acquire) {
        return Err(Box::new(OutlookSignaturesResult {
            account: account_id,
            tokens: latest_tokens.take(),
            outcome: OutlookSignaturesOutcome::Cancelled,
        }));
    }
    let access = latest_tokens.as_ref().map(|t| t.access.as_str()).unwrap_or_default();
    match op(access) {
        Ok(value) => Ok(value),
        Err(OutlookSignatureError::Unauthorized) => {
            if *retried_401 {
                return Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: latest_tokens.take(),
                    outcome: OutlookSignaturesOutcome::SignInRefused,
                }));
            }
            *retried_401 = true;

            if job.cancel.load(Ordering::Acquire) {
                return Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: latest_tokens.take(),
                    outcome: OutlookSignaturesOutcome::Cancelled,
                }));
            }

            let retry_refresh = latest_tokens.as_ref().map(|t| t.refresh.as_str()).filter(|r| !r.is_empty()).unwrap_or(&job.refresh).to_string();
            let prior = latest_tokens.take();
            let new_tokens = renew_tokens(job, &retry_refresh, prior, renew)?;
            *latest_tokens = Some(new_tokens);

            if job.cancel.load(Ordering::Acquire) {
                return Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: latest_tokens.take(),
                    outcome: OutlookSignaturesOutcome::Cancelled,
                }));
            }
            let retry_access = latest_tokens.as_ref().map(|t| t.access.as_str()).unwrap_or_default();
            match op(retry_access) {
                Ok(value) => Ok(value),
                Err(OutlookSignatureError::Unauthorized) => Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: latest_tokens.take(),
                    outcome: OutlookSignaturesOutcome::SignInRefused,
                })),
                Err(err) => Err(Box::new(OutlookSignaturesResult {
                    account: account_id,
                    tokens: latest_tokens.take(),
                    outcome: map_signature_error(err, is_list),
                })),
            }
        }
        Err(err) => {
            Err(Box::new(OutlookSignaturesResult { account: account_id, tokens: latest_tokens.take(), outcome: map_signature_error(err, is_list) }))
        }
    }
}

/// Map a non-auth `NetError` from token renewal to a typed [`OutlookSignatureFailure`].
#[cfg(not(target_arch = "wasm32"))]
fn map_net_error(err: &NetError) -> OutlookSignatureFailure {
    match err {
        NetError::Busy { retry_after, .. } => OutlookSignatureFailure::RateLimited { retry_after_secs: *retry_after },
        NetError::SignInTimedOut => OutlookSignatureFailure::Timeout,
        NetError::Certificate(_) => OutlookSignatureFailure::Network,
        _ if err.is_unreachable() => OutlookSignatureFailure::Network,
        _ => OutlookSignatureFailure::EndpointUnavailable,
    }
}

/// Map an [`OutlookSignatureError`] from `outlook.office.com` to a typed [`OutlookSignaturesOutcome`].
///
/// Note: Part 2 (`crates/net/src/outlook_signatures.rs`) maps HTTP 403 from `outlook.office.com`
/// to [`OutlookSignatureError::ConsentNeeded`]; because an `outlook.office.com` access token was
/// already issued by OAuth before reaching the endpoint, HTTP 403 maps here to
/// [`OutlookSignaturesOutcome::Denied`].
#[cfg(not(target_arch = "wasm32"))]
fn map_signature_error(err: OutlookSignatureError, is_list: bool) -> OutlookSignaturesOutcome {
    match err {
        OutlookSignatureError::NotEligible | OutlookSignatureError::InvalidAddress => OutlookSignaturesOutcome::Ineligible,
        OutlookSignatureError::Unauthorized => OutlookSignaturesOutcome::SignInRefused,
        OutlookSignatureError::ConsentNeeded => OutlookSignaturesOutcome::Denied,
        OutlookSignatureError::NotFound => OutlookSignaturesOutcome::Failed(if is_list {
            OutlookSignatureFailure::EndpointUnavailable
        } else {
            OutlookSignatureFailure::ItemNotFound
        }),
        OutlookSignatureError::RateLimited { retry_after_secs } => {
            OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::RateLimited { retry_after_secs })
        }
        OutlookSignatureError::TooLarge => OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::TooLarge),
        OutlookSignatureError::UnexpectedShape => OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::UnexpectedShape),
        OutlookSignatureError::Transport => OutlookSignaturesOutcome::Failed(OutlookSignatureFailure::Network),
    }
}
