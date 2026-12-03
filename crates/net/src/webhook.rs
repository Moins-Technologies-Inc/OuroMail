// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hardened loopback/SSRF-filtered webhook transport and HMAC-SHA256 signer.
//!
//! Enforces owner decision D3 A:
//! - Default loopback-only (`127.0.0.1`, `[::1]`, or `localhost`), with resolved-IP filtering on
//!   BOTH `http://` and `https://` so DNS rebinding cannot redirect loopback HTTPS to a private
//!   or public host.
//! - Remote `https://` requires explicit opt-in (`allow_remote_https`), rejects plain `http://`,
//!   and dials ONLY public addresses (`crate::pictures::is_public`).
//! - Follows zero HTTP redirects (`3xx` is treated as a non-retryable failure).
//! - Signs every payload with `HMAC-SHA256` (`ring::hmac`) over `"{timestamp}.{delivery_id}."`
//!   plus the exact UTF-8 JSON body bytes, and frames all untrusted message/export fields.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{Ordering, compiler_fence};
use std::time::Duration;

use mailcraft_model::untrusted::{UNTRUSTED_NOTE, wrap_text};
use mailcraft_model::watch::{MatchReason, WatchEvent};
use ring::rand::SecureRandom;

use crate::pictures::is_public;

/// Maximum serialized webhook JSON body size (64 KiB).
pub const MAX_WEBHOOK_BODY_BYTES: usize = 65_536;
/// Maximum HTTP response body bytes read from a webhook endpoint (4 KiB).
pub const MAX_RESPONSE_BYTES: usize = 4_096;
/// Default connect and I/O patience per HTTP attempt.
pub const REQUEST_PATIENCE: Duration = Duration::from_secs(5);
/// Maximum number of delivery attempts (initial + 4 retries).
pub const MAX_ATTEMPTS: usize = 5;
/// Maximum accepted webhook URL length in bytes.
pub const MAX_URL_BYTES: usize = 2_000;
/// Maximum accepted webhook delivery ID length in bytes.
pub const MAX_DELIVERY_ID_BYTES: usize = 128;
/// Maximum resolved socket addresses tried per delivery attempt.
pub const MAX_DIAL_ADDRESSES: usize = 8;
/// Webhook event type header and JSON field value.
pub const WEBHOOK_EVENT_NAME: &str = "watch.match";
/// Current webhook JSON payload schema version.
pub const WEBHOOK_PAYLOAD_VERSION: u32 = 1;

const TRUNCATED_SNIPPET_CHARS: usize = 255;
const TRUNCATED_ATTACHMENT_CHARS: usize = 128;

/// Owned HMAC secret bytes for signing watch webhook requests.
///
/// Redacted in [`fmt::Debug`], not `Display`, not `Serialize`/`Deserialize`, and wiped on [`Drop`].
#[derive(Clone)]
pub struct WebhookSecret {
    bytes: Vec<u8>,
}

impl WebhookSecret {
    /// Construct a validated secret from raw bytes, rejecting empty or whitespace-only values.
    pub fn new(bytes: impl AsRef<[u8]>) -> Result<Self, DeliveryError> {
        let raw = bytes.as_ref();
        if is_blank_secret(raw) {
            return Err(DeliveryError::MissingSecret);
        }
        Ok(Self { bytes: raw.to_vec() })
    }

    /// Construct a validated secret taking ownership of a [`String`] (wiping it on rejection).
    pub fn from_string(mut raw: String) -> Result<Self, DeliveryError> {
        if raw.trim().is_empty() {
            wipe_bytes(unsafe_free_string_bytes(&mut raw));
            return Err(DeliveryError::MissingSecret);
        }
        Ok(Self { bytes: raw.into_bytes() })
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

fn is_blank_secret(raw: &[u8]) -> bool {
    if raw.is_empty() {
        return true;
    }
    match std::str::from_utf8(raw) {
        Ok(text) => text.trim().is_empty(),
        Err(_) => raw.iter().all(u8::is_ascii_whitespace),
    }
}

fn unsafe_free_string_bytes(s: &mut String) -> Vec<u8> {
    std::mem::take(s).into_bytes()
}

fn wipe_bytes(mut bytes: Vec<u8>) {
    bytes.fill(0);
    std::hint::black_box(bytes.as_mut_slice());
    compiler_fence(Ordering::SeqCst);
    bytes.clear();
}

impl PartialEq for WebhookSecret {
    fn eq(&self, other: &Self) -> bool {
        // `ring` 0.17 marks `verify_slices_are_equal` deprecated while `subtle` is not a dependency.
        #[allow(deprecated)]
        ring::constant_time::verify_slices_are_equal(&self.bytes, &other.bytes).is_ok()
    }
}

impl Eq for WebhookSecret {}

impl fmt::Debug for WebhookSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebhookSecret([REDACTED])")
    }
}

impl Drop for WebhookSecret {
    fn drop(&mut self) {
        let owned = std::mem::take(&mut self.bytes);
        wipe_bytes(owned);
    }
}

/// Typed, non-sensitive webhook delivery errors (never embeds secrets, URLs, or mail content).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeliveryError {
    #[error("webhook secret is missing or empty")]
    MissingSecret,
    #[error("invalid webhook URL: {0}")]
    InvalidUrl(&'static str),
    #[error("invalid webhook delivery id")]
    InvalidDeliveryId,
    #[error("webhook target address is blocked by network policy")]
    BlockedAddress,
    #[error("webhook payload exceeds 64 KiB limit")]
    PayloadTooLarge,
    #[error("failed to generate cryptographic delivery nonce")]
    RandomFailed,
    #[error("failed to serialize webhook payload")]
    SerializeFailed,
    #[error("webhook DNS lookup failed")]
    DnsLookup,
    #[error("webhook connection failed")]
    Connect,
    #[error("webhook TLS handshake failed")]
    Tls,
    #[error("webhook request timed out")]
    Timeout,
    #[error("webhook I/O failed")]
    Io,
    #[error("webhook server returned an invalid HTTP response")]
    InvalidResponse,
    #[error("webhook endpoint returned HTTP {0}")]
    HttpStatus(u16),
    #[error("webhook delivery cancelled")]
    Cancelled,
}

impl DeliveryError {
    /// Whether this failure is transient and eligible for bounded retry/backoff.
    pub fn is_retryable(&self) -> bool {
        match self {
            DeliveryError::DnsLookup | DeliveryError::Connect | DeliveryError::Tls | DeliveryError::Timeout | DeliveryError::Io => true,
            DeliveryError::HttpStatus(code) => matches!(*code, 408 | 429 | 500..=599),
            DeliveryError::MissingSecret
            | DeliveryError::InvalidUrl(_)
            | DeliveryError::InvalidDeliveryId
            | DeliveryError::BlockedAddress
            | DeliveryError::PayloadTooLarge
            | DeliveryError::RandomFailed
            | DeliveryError::SerializeFailed
            | DeliveryError::InvalidResponse
            | DeliveryError::Cancelled => false,
        }
    }

    /// Stable, non-sensitive error category for worker counters and logs.
    pub fn kind(&self) -> &'static str {
        match self {
            DeliveryError::MissingSecret => "missing_secret",
            DeliveryError::InvalidUrl(_) => "invalid_url",
            DeliveryError::InvalidDeliveryId => "invalid_delivery_id",
            DeliveryError::BlockedAddress => "blocked_address",
            DeliveryError::PayloadTooLarge => "payload_too_large",
            DeliveryError::RandomFailed => "random_failed",
            DeliveryError::SerializeFailed => "serialize_failed",
            DeliveryError::DnsLookup => "dns_lookup",
            DeliveryError::Connect => "connect",
            DeliveryError::Tls => "tls",
            DeliveryError::Timeout => "timeout",
            DeliveryError::Io => "io",
            DeliveryError::InvalidResponse => "invalid_response",
            DeliveryError::HttpStatus(_) => "http_status",
            DeliveryError::Cancelled => "cancelled",
        }
    }
}

/// Owner-configured webhook endpoint policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebhookConfig {
    pub url: String,
    pub allow_remote_https: bool,
}

impl WebhookConfig {
    /// Validate this endpoint configuration against loopback/remote SSRF rules.
    pub fn validate(&self) -> Result<ValidatedWebhookUrl, DeliveryError> {
        validate_webhook_url(&self.url, self.allow_remote_https)
    }

    /// Normalized `scheme://host:port` origin for keyring key binding.
    pub fn origin(&self) -> Result<String, DeliveryError> {
        Ok(self.validate()?.origin())
    }
}

/// Whether a validated webhook URL targets loopback or an opted-in remote HTTPS host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Loopback,
    RemoteHttps,
}

/// Parsed and validated webhook target URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedWebhookUrl {
    host: String,
    port: u16,
    secure: bool,
    path_and_query: String,
    kind: TargetKind,
}

impl ValidatedWebhookUrl {
    pub fn scheme(&self) -> &'static str {
        if self.secure { "https" } else { "http" }
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn path_and_query(&self) -> &str {
        &self.path_and_query
    }

    pub fn is_secure(&self) -> bool {
        self.secure
    }

    pub fn is_loopback(&self) -> bool {
        self.kind == TargetKind::Loopback
    }

    pub fn target_kind(&self) -> TargetKind {
        self.kind
    }

    /// Normalized `scheme://host:port` origin (IPv6 bracketed, explicit port).
    pub fn origin(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("{}://{host}:{}", self.scheme(), self.port)
    }

    /// HTTP `Host` header value (omits standard port 80/443).
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let default_port = if self.secure { 443 } else { 80 };
        if self.port == default_port { host } else { format!("{host}:{}", self.port) }
    }
}

/// Strictly validate a webhook URL under D3 A loopback-only or remote HTTPS opt-in policy.
pub fn validate_webhook_url(url: &str, allow_remote_https: bool) -> Result<ValidatedWebhookUrl, DeliveryError> {
    if url.is_empty() {
        return Err(DeliveryError::InvalidUrl("empty URL"));
    }
    if url.len() > MAX_URL_BYTES {
        return Err(DeliveryError::InvalidUrl("URL exceeds maximum length"));
    }
    if !url.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(DeliveryError::InvalidUrl("URL contains whitespace, control, or non-ASCII characters"));
    }
    if url.contains('\\') {
        return Err(DeliveryError::InvalidUrl("URL contains backslash"));
    }
    if url.contains('#') {
        return Err(DeliveryError::InvalidUrl("URL must not contain a fragment"));
    }
    let (secure, rest) = match url.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (true, rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (false, rest),
        _ => return Err(DeliveryError::InvalidUrl("URL must use http:// or https://")),
    };
    let (authority, tail) = match rest.find(['/', '?']) {
        Some(at) => match rest.split_at_checked(at) {
            Some(pair) => pair,
            None => return Err(DeliveryError::InvalidUrl("malformed URL authority")),
        },
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err(DeliveryError::InvalidUrl("missing host"));
    }
    if authority.contains('@') {
        return Err(DeliveryError::InvalidUrl("URL must not contain embedded credentials"));
    }
    let (raw_host, bracketed_v6, port_str) = split_authority(authority)?;
    let port = parse_port(port_str, secure)?;

    let (host, kind) = if !bracketed_v6 && raw_host == "127.0.0.1" {
        ("127.0.0.1".to_string(), TargetKind::Loopback)
    } else if bracketed_v6 && raw_host == "::1" {
        ("::1".to_string(), TargetKind::Loopback)
    } else if !bracketed_v6 && raw_host.eq_ignore_ascii_case("localhost") {
        ("localhost".to_string(), TargetKind::Loopback)
    } else {
        if !allow_remote_https {
            return Err(DeliveryError::InvalidUrl("non-loopback webhook URLs require remote opt-in"));
        }
        if !secure {
            return Err(DeliveryError::InvalidUrl("remote webhook URLs must use https://"));
        }
        let canonical = validate_remote_host(raw_host, bracketed_v6)?;
        (canonical, TargetKind::RemoteHttps)
    };

    let path_and_query = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_string()
    };

    Ok(ValidatedWebhookUrl { host, port, secure, path_and_query, kind })
}

fn split_authority(authority: &str) -> Result<(&str, bool, Option<&str>), DeliveryError> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((host, after_close)) = after_open.split_once(']') else {
            return Err(DeliveryError::InvalidUrl("unclosed IPv6 bracket"));
        };
        if host.is_empty() {
            return Err(DeliveryError::InvalidUrl("empty IPv6 host"));
        }
        if after_close.is_empty() {
            Ok((host, true, None))
        } else if let Some(port) = after_close.strip_prefix(':') {
            Ok((host, true, Some(port)))
        } else {
            Err(DeliveryError::InvalidUrl("unexpected characters after IPv6 host"))
        }
    } else if let Some((host, port)) = authority.split_once(':') {
        if host.is_empty() || port.contains(':') {
            return Err(DeliveryError::InvalidUrl("invalid host or unbracketed IPv6"));
        }
        Ok((host, false, Some(port)))
    } else {
        Ok((authority, false, None))
    }
}

fn parse_port(port_str: Option<&str>, secure: bool) -> Result<u16, DeliveryError> {
    match port_str {
        None => Ok(if secure { 443 } else { 80 }),
        Some(p) => {
            if p.is_empty() || p.starts_with('0') || !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(DeliveryError::InvalidUrl("invalid port"));
            }
            p.parse::<u16>().ok().filter(|n| *n != 0).ok_or(DeliveryError::InvalidUrl("port out of range"))
        }
    }
}

fn validate_remote_host(raw_host: &str, bracketed_v6: bool) -> Result<String, DeliveryError> {
    if bracketed_v6 {
        let ip = raw_host.parse::<Ipv6Addr>().map_err(|_| DeliveryError::InvalidUrl("invalid IPv6 literal"))?;
        if !is_public(IpAddr::V6(ip)) {
            return Err(DeliveryError::BlockedAddress);
        }
        return Ok(ip.to_string());
    }
    if let Ok(ip) = raw_host.parse::<Ipv4Addr>() {
        if !is_public(IpAddr::V4(ip)) {
            return Err(DeliveryError::BlockedAddress);
        }
        return Ok(ip.to_string());
    }
    if !is_valid_dns_hostname(raw_host) {
        return Err(DeliveryError::InvalidUrl("invalid hostname"));
    }
    Ok(raw_host.to_ascii_lowercase())
}

fn is_valid_dns_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let mut last_label = "";
    let mut all_numeric_or_hex = true;
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        let starts_or_ends_dash = label.starts_with('-') || label.ends_with('-');
        if starts_or_ends_dash || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        let is_hex_prefixed = label.len() > 2
            && (label.starts_with("0x") || label.starts_with("0X"))
            && label.get(2..).is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_hexdigit()));
        let is_digits = label.bytes().all(|b| b.is_ascii_digit());
        if !(is_digits || is_hex_prefixed) {
            all_numeric_or_hex = false;
        }
        last_label = label;
    }
    if all_numeric_or_hex || last_label.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    true
}

fn is_strict_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.to_ipv4_mapped().is_none() && v6.is_loopback(),
    }
}

/// Filter resolved socket addresses against the target's SSRF / loopback policy before TCP connect.
pub fn filter_dial_addrs(addrs: &[SocketAddr], target: &ValidatedWebhookUrl) -> Result<Vec<SocketAddr>, DeliveryError> {
    let mut out = Vec::new();
    for &addr in addrs {
        let allowed = match target.target_kind() {
            TargetKind::Loopback => is_strict_loopback(addr.ip()),
            TargetKind::RemoteHttps => is_public(addr.ip()),
        };
        if allowed && !out.contains(&addr) {
            out.push(addr);
            if out.len() >= MAX_DIAL_ADDRESSES {
                break;
            }
        }
    }
    if out.is_empty() {
        return Err(DeliveryError::BlockedAddress);
    }
    Ok(out)
}

/// Generate a 16-byte cryptographic delivery nonce formatted as 32 lowercase hex characters.
pub fn generate_delivery_id() -> Result<String, DeliveryError> {
    let mut raw = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut raw).map_err(|_| DeliveryError::RandomFailed)?;
    Ok(encode_hex_lower(&raw))
}

/// Compute `X-OuroMail-Signature-256` (`sha256=<64-lowercase-hex>`) over `"{timestamp}.{delivery_id}."` + `body`.
pub fn sign_payload(secret: &WebhookSecret, timestamp: i64, delivery_id: &str, body: &[u8]) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    let mut ctx = ring::hmac::Context::with_key(&key);
    ctx.update(format!("{timestamp}.{delivery_id}.").as_bytes());
    ctx.update(body);
    let tag = ctx.sign();
    format!("sha256={}", encode_hex_lower(tag.as_ref()))
}

/// Validate a webhook delivery ID (`1..=128` bytes of ASCII `[A-Za-z0-9_-]`).
///
/// Rejects `.`, whitespace, control characters, and non-ASCII bytes to preserve HMAC domain
/// separation (`"{timestamp}.{delivery_id}."`) and HTTP header integrity.
pub fn is_valid_delivery_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_DELIVERY_ID_BYTES && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'-' | b'_'))
}

/// Verify an `X-OuroMail-Signature-256` header in constant time using `ring::hmac::verify`.
pub fn verify_signature(secret: &WebhookSecret, timestamp: i64, delivery_id: &str, body: &[u8], signature_header: &str) -> bool {
    if !is_valid_delivery_id(delivery_id) {
        return false;
    }
    let Some(hex) = signature_header.strip_prefix("sha256=") else {
        return false;
    };
    let Some(tag) = decode_hex_32(hex) else {
        return false;
    };
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    let mut msg = format!("{timestamp}.{delivery_id}.").into_bytes();
    msg.extend_from_slice(body);
    ring::hmac::verify(&key, &msg, &tag).is_ok()
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        let hi = usize::from(b >> 4);
        let lo = usize::from(b & 0x0f);
        if let (Some(&h), Some(&l)) = (HEX.get(hi), HEX.get(lo)) {
            out.push(char::from(h));
            out.push(char::from(l));
        }
    }
    out
}

fn decode_lower_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    let (pairs, rem) = hex.as_bytes().as_chunks::<2>();
    if pairs.len() != 32 || !rem.is_empty() {
        return None;
    }
    let mut out = [0u8; 32];
    for (slot, &[hi_b, lo_b]) in out.iter_mut().zip(pairs) {
        let hi = decode_lower_hex_nibble(hi_b)?;
        let lo = decode_lower_hex_nibble(lo_b)?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn match_reason_str(reason: MatchReason) -> &'static str {
    match reason {
        MatchReason::Pattern => "pattern",
        MatchReason::Thread => "thread",
        MatchReason::Retroactive => "retroactive",
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn serialize_framed_payload(
    event: &WatchEvent,
    delivery_id: &str,
    timestamp: i64,
    snippet: &str,
    attachments: &[String],
) -> Result<Vec<u8>, DeliveryError> {
    let framed_attachments: Vec<String> = attachments.iter().map(|a| wrap_text(a)).collect();
    let export_md = event.export_md.as_deref().map(wrap_text);
    let export_eml = event.export_eml.as_deref().map(wrap_text);

    let payload = serde_json::json!({
        "version": WEBHOOK_PAYLOAD_VERSION,
        "event": WEBHOOK_EVENT_NAME,
        "delivery": delivery_id,
        "timestamp": timestamp,
        "untrusted": true,
        "untrustedNote": UNTRUSTED_NOTE,
        "watchId": &event.rule_id,
        "seq": event.seq,
        "matchReason": match_reason_str(event.match_reason),
        "message": {
            "id": event.message_id,
            "account": event.account,
            "folder": event.folder,
            "messageId": wrap_text(&event.rfc_message_id),
            "from": wrap_text(&event.from),
            "to": wrap_text(&event.to),
            "subject": wrap_text(&event.subject),
            "date": &event.date,
            "received": &event.received,
            "snippet": wrap_text(snippet),
            "attachments": framed_attachments,
        },
        "export": {
            "md": export_md,
            "eml": export_eml,
            "pending": event.export_pending,
        }
    });
    serde_json::to_vec(&payload).map_err(|_| DeliveryError::SerializeFailed)
}

/// Build the framed JSON webhook payload, enforcing [`MAX_WEBHOOK_BODY_BYTES`] (`64 KiB`).
///
/// Every sender-controlled string (`messageId`, `from`, `to`, `subject`, `snippet`, each element
/// of `attachments`, and `export.md` / `export.eml` when `Some`) is framed through
/// [`mailcraft_model::untrusted::wrap_text`]. Oversized payloads first truncate `snippet` and
/// `attachments` cleanly before re-framing; if still above 64 KiB, fails closed with
/// [`DeliveryError::PayloadTooLarge`].
pub fn build_webhook_body(event: &WatchEvent, delivery_id: &str, timestamp: i64) -> Result<Vec<u8>, DeliveryError> {
    let bytes = serialize_framed_payload(event, delivery_id, timestamp, &event.snippet, &event.attachments)?;
    if bytes.len() <= MAX_WEBHOOK_BODY_BYTES {
        return Ok(bytes);
    }

    let short_snippet = truncate_chars(&event.snippet, TRUNCATED_SNIPPET_CHARS);
    let short_attachments: Vec<String> = event.attachments.iter().take(16).map(|a| truncate_chars(a, TRUNCATED_ATTACHMENT_CHARS)).collect();
    let trimmed = serialize_framed_payload(event, delivery_id, timestamp, &short_snippet, &short_attachments)?;
    if trimmed.len() <= MAX_WEBHOOK_BODY_BYTES {
        return Ok(trimmed);
    }

    let minimal = serialize_framed_payload(event, delivery_id, timestamp, "", &[])?;
    if minimal.len() <= MAX_WEBHOOK_BODY_BYTES {
        return Ok(minimal);
    }

    Err(DeliveryError::PayloadTooLarge)
}

#[path = "webhook_transport.rs"]
mod transport;

#[cfg(test)]
pub(crate) use transport::CancellableStream;
pub use transport::{BackoffPolicy, deliver_once, deliver_with_backoff, deliver_with_backoff_wait};
