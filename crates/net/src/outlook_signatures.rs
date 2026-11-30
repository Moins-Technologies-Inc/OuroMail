// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Outlook on the web roaming signatures wire client (read-only, GET only).
//!
//! Talks strictly to `https://outlook.office.com` over TLS and never follows HTTP redirects.
//! In tests and under the `stand-in` feature, a thread may route to a loopback stand-in on
//! `http://127.0.0.1:<port>`.
//!
//! Wire contract (measured against Exchange Online in Spike A and Spike B):
//! - List: `GET /ows/v1/OutlookCloudSettings/settings/account?settingname=roaming_signature_list,roaming_new_signature,roaming_reply_signature`
//!   with `Authorization: Bearer <token>`, `x-anchormailbox: <address>`,
//!   `x-owa-explicitlogonuser: <address>`, and `x-islargesetting: false` (body cap 256 KiB).
//! - Item: `GET /ows/v1/OutlookCloudSettings/settings/account?settingname=<percent-encoded name>`
//!   with the same headers except `x-islargesetting: true` (body cap 2 MiB; `false` or omitted
//!   returns HTTP 404 on Exchange Online).
//! - Every JSON response is treated as hostile: `nameBase64Encoded` is ignored (the service sets
//!   it to `true` while `name` is plain text), `name` and `secondaryKey` are matched
//!   case-insensitively, `htm` and `txt` are kept, `rtf` is parsed within the 2 MiB streaming cap
//!   and discarded without retaining in [`RoamingSignatureBody`], and unknown
//!   `secondaryKey` or `type` values are skipped silently.

use std::collections::HashSet;
use std::time::Duration;

use mailcraft_model::{Account, AccountKind, OAuth, OAuthProvider};
use mailcraft_proto::ProtoError;
use serde_json::{Map, Value};

use crate::NetError;
use crate::http::{self, Request, Url};

/// Fixed production host for Outlook on the web roaming settings.
pub const OUTLOOK_HOST: &str = "outlook.office.com";
/// Fixed production base URL for Outlook on the web roaming settings.
pub const OUTLOOK_BASE: &str = "https://outlook.office.com";
/// Fixed endpoint path for account-level Outlook Cloud Settings.
pub const SETTINGS_PATH: &str = "/ows/v1/OutlookCloudSettings/settings/account";
/// Maximum response body size for the list request (256 KiB).
pub const MAX_LIST_BODY: usize = 256 * 1024;
/// Maximum response body size for a single-signature fetch (2 MiB).
pub const MAX_SIGNATURE_BODY: usize = 2 * 1024 * 1024;
/// Maximum number of distinct signature names retained from `roaming_signature_list`.
pub const MAX_SIGNATURES: usize = 64;
/// Maximum UTF-8 byte length of a single roaming signature name.
pub const MAX_SIGNATURE_NAME_BYTES: usize = 256;

/// Setting names requested in the list call (comma-separated, matching the OWS wire contract).
const LIST_SETTING_QUERY: &str = "roaming_signature_list,roaming_new_signature,roaming_reply_signature";
/// Maximum number of JSON array items inspected in one response.
const MAX_JSON_ITEMS: usize = 128;
/// Request connect + response timeout.
const TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum accepted bearer token length in bytes.
const MAX_TOKEN: usize = 16 * 1024;
/// Maximum accepted mailbox address length in bytes (RFC 5321).
const MAX_ADDRESS: usize = 254;
/// Maximum `Retry-After` delay honoured (24 hours).
const MAX_RETRY_WAIT: u64 = 24 * 3_600;

/// The list of Outlook on the web roaming signature names and optional account defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoamingSignatureList {
    /// Distinct signature names in order of first appearance.
    pub names: Vec<String>,
    /// Optional default signature name for new messages (`roaming_new_signature`).
    pub new_default: Option<String>,
    /// Optional default signature name for replies and forwards (`roaming_reply_signature`).
    pub reply_default: Option<String>,
}

/// The fetched HTML and/or plain-text bodies of a single Outlook roaming signature.
///
/// The `rtf` variant returned by the service is parsed within the 2 MiB streaming cap and
/// discarded without retaining in this struct.
/// [`std::fmt::Debug`] reports only byte lengths and never prints raw HTML or text bodies.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RoamingSignatureBody {
    /// The matched signature name.
    pub name: String,
    /// Optional HTML body (`secondaryKey: "htm"`).
    pub html: Option<String>,
    /// Optional plain-text fallback (`secondaryKey: "txt"`).
    pub text: Option<String>,
}

impl std::fmt::Debug for RoamingSignatureBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoamingSignatureBody")
            .field("name", &self.name)
            .field("html_bytes", &self.html.as_ref().map(String::len))
            .field("text_bytes", &self.text.as_ref().map(String::len))
            .finish()
    }
}

/// Why reading Outlook on the web roaming signatures failed.
///
/// Carries no bearer tokens, raw HTML/RTF bodies, or raw user addresses in either
/// [`std::fmt::Debug`] or [`std::fmt::Display`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlookSignatureError {
    /// The account is not an eligible Microsoft 365 mailbox.
    NotEligible,
    /// The mailbox address is invalid or contains characters disallowed in HTTP headers.
    InvalidAddress,
    /// The service rejected the access token (HTTP 401) or the token is unusable.
    Unauthorized,
    /// The service refused access (HTTP 403): consented permission is missing.
    ConsentNeeded,
    /// The signature was not found (HTTP 404 or no matching `htm`/`txt` item).
    NotFound,
    /// The service throttled the request (HTTP 429).
    RateLimited {
        /// Optional `Retry-After` delay in seconds, capped at 24 hours.
        retry_after_secs: Option<u32>,
    },
    /// The response exceeded the fixed byte cap.
    TooLarge,
    /// The response had malformed JSON, an unexpected shape/status, or attempted a redirect.
    UnexpectedShape,
    /// Transport, TLS, timeout, or disallowed host failure.
    Transport,
}

impl std::fmt::Display for OutlookSignatureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            OutlookSignatureError::NotEligible => "account is not eligible for Outlook roaming signature import",
            OutlookSignatureError::InvalidAddress => "mailbox address is invalid for Outlook roaming signature headers",
            OutlookSignatureError::Unauthorized => "Outlook roaming signatures service rejected the access token",
            OutlookSignatureError::ConsentNeeded => "Outlook roaming signatures service requires permission consent",
            OutlookSignatureError::NotFound => "Outlook roaming signature was not found",
            OutlookSignatureError::RateLimited { .. } => "Outlook roaming signatures service asked the client to slow down",
            OutlookSignatureError::TooLarge => "Outlook roaming signatures response exceeded the size limit",
            OutlookSignatureError::UnexpectedShape => "Outlook roaming signatures response had an unexpected format",
            OutlookSignatureError::Transport => "could not reach the Outlook roaming signatures service",
        };
        f.write_str(text)
    }
}

impl std::error::Error for OutlookSignatureError {}

/// Base URL spoken to in production: always `https://outlook.office.com`.
/// Only tests or the `stand-in` feature may route a thread to a loopback stand-in.
fn outlook_base() -> String {
    #[cfg(any(test, feature = "stand-in"))]
    if let Some(base) = standin::routed() {
        return base;
    }
    OUTLOOK_BASE.to_string()
}

/// Whether `account` is an eligible Microsoft 365 account (not shared, not personal consumer,
/// and authenticated with Microsoft OAuth via either Graph or IMAP).
pub fn is_eligible(account: &Account) -> bool {
    if account.is_shared() {
        return false;
    }
    match account.kind {
        AccountKind::Microsoft => account.oauth.as_ref().map_or_else(
            || !OAuth::default().is_personal(&account.email),
            |oauth| oauth.provider == OAuthProvider::Microsoft && !oauth.is_personal(&account.email),
        ),
        AccountKind::Imap => {
            account.oauth.as_ref().is_some_and(|oauth| oauth.provider == OAuthProvider::Microsoft && !oauth.is_personal(&account.email))
        }
        _ => false,
    }
}

/// Validate a mailbox address before placing it in `x-anchormailbox` and
/// `x-owa-explicitlogonuser` headers. Rejects CR, LF, NUL, control characters, whitespace,
/// non-ASCII bytes, and malformed addresses before any network call.
pub fn validate_address(address: &str) -> Result<&str, OutlookSignatureError> {
    if address.is_empty() || address.len() > MAX_ADDRESS || !address.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(OutlookSignatureError::InvalidAddress);
    }
    let Some((local, domain)) = address.split_once('@') else {
        return Err(OutlookSignatureError::InvalidAddress);
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') || domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return Err(OutlookSignatureError::InvalidAddress);
    }
    Ok(address)
}

/// Verify `account` is eligible and its mailbox address is safe for HTTP headers.
pub fn check_eligible(account: &Account) -> Result<&str, OutlookSignatureError> {
    if !is_eligible(account) {
        return Err(OutlookSignatureError::NotEligible);
    }
    validate_address(&account.email)
}

/// List the account's Outlook on the web roaming signature names and optional defaults.
///
/// Always sends `GET` to `https://outlook.office.com` (or the thread-routed loopback stand-in
/// in tests) and never follows HTTP redirects.
pub fn list_signatures(account: &Account, token: &str) -> Result<RoamingSignatureList, OutlookSignatureError> {
    list_signatures_inner(&outlook_base(), account, token)
}

/// Fetch one Outlook on the web roaming signature by `name`.
///
/// Always sends `GET` with `x-islargesetting: true` to `https://outlook.office.com` (or the
/// thread-routed loopback stand-in in tests), caps the response at [`MAX_SIGNATURE_BODY`] (2 MiB),
/// parses and discards `rtf` without retaining it in [`RoamingSignatureBody`], and never follows HTTP redirects.
pub fn fetch_signature(account: &Account, token: &str, name: &str) -> Result<RoamingSignatureBody, OutlookSignatureError> {
    fetch_signature_inner(&outlook_base(), account, token, name)
}

/// [`list_signatures`] against an explicit base URL (only `https://outlook.office.com` or a
/// loopback `http://127.0.0.1:<port>` stand-in is accepted).
#[cfg(any(test, feature = "stand-in"))]
pub fn list_signatures_at(base: &str, account: &Account, token: &str) -> Result<RoamingSignatureList, OutlookSignatureError> {
    list_signatures_inner(base, account, token)
}

/// [`fetch_signature`] against an explicit base URL (only `https://outlook.office.com` or a
/// loopback `http://127.0.0.1:<port>` stand-in is accepted).
#[cfg(any(test, feature = "stand-in"))]
pub fn fetch_signature_at(base: &str, account: &Account, token: &str, name: &str) -> Result<RoamingSignatureBody, OutlookSignatureError> {
    fetch_signature_inner(base, account, token, name)
}

fn list_signatures_inner(base: &str, account: &Account, token: &str) -> Result<RoamingSignatureList, OutlookSignatureError> {
    let address = check_eligible(account)?;
    let body = get_setting(base, address, token, LIST_SETTING_QUERY, false, MAX_LIST_BODY)?;
    parse_list_response(&body)
}

fn fetch_signature_inner(base: &str, account: &Account, token: &str, name: &str) -> Result<RoamingSignatureBody, OutlookSignatureError> {
    let address = check_eligible(account)?;
    let clean = clean_signature_name(name).ok_or(OutlookSignatureError::NotFound)?;
    let encoded = http::encode(clean);
    let body = get_setting(base, address, token, &encoded, true, MAX_SIGNATURE_BODY)?;
    parse_signature_response(&body, clean)
}

/// Validate a bearer token before placing it in an `Authorization` header.
fn usable_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= MAX_TOKEN && token.bytes().all(|b| b.is_ascii_graphic())
}

/// Enforce the fixed-host boundary: only `https://outlook.office.com` (default HTTPS port) is
/// allowed in production. Under `#[cfg(test)]` or `feature = "stand-in"`, loopback
/// `http://127.0.0.1:<port>` is also permitted for contract tests.
pub(crate) fn may_go_to(url: &Url) -> Result<(), OutlookSignatureError> {
    let host = url.host.strip_suffix('.').unwrap_or(&url.host);
    if url.secure && matches!(url.port, 0 | 443) && host.eq_ignore_ascii_case(OUTLOOK_HOST) {
        return Ok(());
    }
    #[cfg(any(test, feature = "stand-in"))]
    if !url.secure && url.port != 0 && host == "127.0.0.1" {
        return Ok(());
    }
    Err(OutlookSignatureError::Transport)
}

/// Issue one bounded `GET` to `/ows/v1/OutlookCloudSettings/settings/account`.
fn get_setting(
    base: &str,
    address: &str,
    token: &str,
    encoded_setting: &str,
    is_large_setting: bool,
    max_body: usize,
) -> Result<Vec<u8>, OutlookSignatureError> {
    if !usable_token(token) {
        return Err(OutlookSignatureError::Unauthorized);
    }
    let parsed_base = Url::parse(base).map_err(|_| OutlookSignatureError::Transport)?;
    may_go_to(&parsed_base)?;

    let url = Url { path: format!("{SETTINGS_PATH}?settingname={encoded_setting}"), ..parsed_base };
    let bearer = format!("Bearer {token}");
    let large = if is_large_setting { "true" } else { "false" };
    let headers = [
        ("Authorization", bearer.as_str()),
        ("Accept", "application/json"),
        ("x-anchormailbox", address),
        ("x-owa-explicitlogonuser", address),
        ("x-islargesetting", large),
    ];

    let reply = http::request(&url, &Request { method: "GET", headers: &headers, body: None, patience: TIMEOUT, max_body }).map_err(|err| {
        if http::is_too_long(&err) {
            OutlookSignatureError::TooLarge
        } else if matches!(err, NetError::Proto(ProtoError::Protocol(_))) {
            OutlookSignatureError::UnexpectedShape
        } else {
            OutlookSignatureError::Transport
        }
    })?;

    match reply.status {
        200 => Ok(reply.body),
        401 => Err(OutlookSignatureError::Unauthorized),
        403 => Err(OutlookSignatureError::ConsentNeeded),
        404 => Err(OutlookSignatureError::NotFound),
        429 => Err(OutlookSignatureError::RateLimited { retry_after_secs: parse_retry_after(reply.retry_after.as_deref(), mailcraft_time::now()) }),
        // Redirects (3xx) are explicitly refused and never followed; any other non-200 status is unexpected.
        _ => Err(OutlookSignatureError::UnexpectedShape),
    }
}

/// Parse an HTTP `Retry-After` header (delta-seconds or RFC 5322 date), clamped to 24 hours.
fn parse_retry_after(retry_after: Option<&str>, now: mailcraft_time::Timestamp) -> Option<u32> {
    let text = retry_after?.trim();
    let seconds = match text.parse::<u64>() {
        Ok(seconds) => seconds,
        Err(_) => u64::try_from(mailcraft_time::parse_rfc5322(text)?.0.saturating_sub(now)).unwrap_or(0),
    };
    u32::try_from(seconds.min(MAX_RETRY_WAIT)).ok()
}

/// Clean and validate one signature name: trimmed, non-empty, <= [`MAX_SIGNATURE_NAME_BYTES`],
/// and free of control characters.
fn clean_signature_name(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SIGNATURE_NAME_BYTES || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed)
}

/// Whether an item's optional `type` field is one of the known OutlookCloudSettings string/blob
/// types (unknown or non-string `type` values are skipped silently).
fn is_allowed_item_type(obj: &Map<String, Value>) -> bool {
    match obj.get("type") {
        None | Some(Value::Null) => true,
        Some(Value::String(kind)) => {
            kind.eq_ignore_ascii_case("string") || kind.eq_ignore_ascii_case("blob") || kind.eq_ignore_ascii_case("blobarray")
        }
        Some(_) => false,
    }
}

/// Parse the hostile JSON array returned by the list request.
///
/// Matches setting `name` case-insensitively and ignores `nameBase64Encoded` (Spike B proved the
/// service sets it to `true` while `name` is plain text).
pub(crate) fn parse_list_response(bytes: &[u8]) -> Result<RoamingSignatureList, OutlookSignatureError> {
    let root = serde_json::from_slice::<Value>(bytes).map_err(|_| OutlookSignatureError::UnexpectedShape)?;
    let Some(items) = root.as_array() else {
        return Err(OutlookSignatureError::UnexpectedShape);
    };

    let mut list = RoamingSignatureList::default();
    let mut seen: HashSet<String> = HashSet::new();

    for item in items.iter().take(MAX_JSON_ITEMS) {
        let Some(obj) = item.as_object() else { continue };
        if !is_allowed_item_type(obj) {
            continue;
        }
        // `nameBase64Encoded` is intentionally ignored (Spike B).
        let Some(name) = obj.get("name").and_then(Value::as_str).map(str::trim) else { continue };
        let Some(value) = obj.get("value").and_then(Value::as_str) else { continue };

        if name.eq_ignore_ascii_case("roaming_signature_list") {
            for part in value.split(',') {
                if list.names.len() >= MAX_SIGNATURES {
                    break;
                }
                let Some(clean) = clean_signature_name(part) else { continue };
                if seen.insert(clean.to_lowercase()) {
                    list.names.push(clean.to_string());
                }
            }
        } else if name.eq_ignore_ascii_case("roaming_new_signature") {
            if list.new_default.is_none() {
                list.new_default = clean_signature_name(value).map(str::to_string);
            }
        } else if name.eq_ignore_ascii_case("roaming_reply_signature") && list.reply_default.is_none() {
            list.reply_default = clean_signature_name(value).map(str::to_string);
        }
    }

    Ok(list)
}

/// Parse the hostile JSON array returned by a single-signature fetch.
///
/// Matches `name` case-insensitively against `requested_name`, ignores `nameBase64Encoded`, keeps
/// `htm` and `txt` by case-insensitive `secondaryKey`, discards `rtf` without retaining it in
/// [`RoamingSignatureBody`] (bounded by the 2 MiB streaming cap), and skips unknown
/// `secondaryKey` / `type` entries silently. Returns [`OutlookSignatureError::NotFound`] when no
/// matching `htm` or `txt` item is present.
pub(crate) fn parse_signature_response(bytes: &[u8], requested_name: &str) -> Result<RoamingSignatureBody, OutlookSignatureError> {
    let root = serde_json::from_slice::<Value>(bytes).map_err(|_| OutlookSignatureError::UnexpectedShape)?;
    let Some(items) = root.as_array() else {
        return Err(OutlookSignatureError::UnexpectedShape);
    };

    let canonical = requested_name.trim();
    let wanted = canonical.to_lowercase();
    let mut html: Option<String> = None;
    let mut text: Option<String> = None;

    for item in items.iter().take(MAX_JSON_ITEMS) {
        let Some(obj) = item.as_object() else { continue };
        if !is_allowed_item_type(obj) {
            continue;
        }
        // `nameBase64Encoded` is intentionally ignored (Spike B).
        let Some(name) = obj.get("name").and_then(Value::as_str).map(str::trim) else { continue };
        if name.to_lowercase() != wanted {
            continue;
        }
        let Some(secondary) = obj.get("secondaryKey").and_then(Value::as_str).map(str::trim) else { continue };
        match secondary.to_ascii_lowercase().as_str() {
            "rtf" => {
                // Parsed within the 2 MiB streaming cap and discarded without retaining in `RoamingSignatureBody`.
            }
            "htm" => {
                if html.is_none()
                    && let Some(val) = obj.get("value").and_then(Value::as_str)
                    && !val.is_empty()
                {
                    html = Some(val.to_string());
                }
            }
            "txt" => {
                if text.is_none()
                    && let Some(val) = obj.get("value").and_then(Value::as_str)
                    && !val.is_empty()
                {
                    text = Some(val.to_string());
                }
            }
            _ => {
                // Unknown secondaryKey skipped silently.
            }
        }
    }

    if html.is_none() && text.is_none() {
        return Err(OutlookSignatureError::NotFound);
    }

    Ok(RoamingSignatureBody { name: canonical.to_string(), html, text })
}

#[cfg(any(test, feature = "stand-in"))]
pub mod standin;

#[cfg(test)]
#[path = "outlook_signatures_tests.rs"]
mod tests;
