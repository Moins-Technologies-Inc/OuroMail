// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Strict loopback stand-in for Outlook on the web's roaming signatures endpoint
//! (`/ows/v1/OutlookCloudSettings/settings/account`), for tests only.
//!
//! Verifies every wire contract detail measured in Spike A & Spike B:
//! - method `GET`, exact path `/ows/v1/OutlookCloudSettings/settings/account`,
//! - exact `Authorization: Bearer <token>`, `x-anchormailbox`, `x-owa-explicitlogonuser`,
//! - `x-islargesetting: false` on the list request and `x-islargesetting: true` on a
//!   single-signature fetch (returning HTTP 404 when `false` or omitted, matching Spike B),
//! - percent-encoded `settingname`,
//! - returns synthetic `example.org` data including a ~100 KiB synthetic `rtf` item and
//!   `nameBase64Encoded: true` with plain `name`,
//! - supports per-request fault injection (401, 403, 404, 429 with optional `Retry-After`,
//!   302 redirect, raw/malformed/oversized body).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};

use crate::http;

/// Default access token accepted by the stand-in.
pub const TOKEN: &str = "standin.outlook-sig_tok.en-0123456789";
/// Default synthetic mailbox address accepted by the stand-in.
pub const OWNER: &str = "ada@example.org";
/// Approximate size in bytes of the synthetic RTF payload attached to default test signatures.
pub const SYNTHETIC_RTF_BYTES: usize = 100 * 1024;
/// Exact list `settingname` value expected by the stand-in.
const LIST_SETTING: &str = "roaming_signature_list,roaming_new_signature,roaming_reply_signature";
/// Maximum recorded requests kept for inspection.
const MAX_KEPT: usize = 2_000;
/// Maximum header lines accepted in one request.
const MAX_HEADERS: usize = 128;

thread_local! {
    static ROUTE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Where this thread's Outlook roaming signature calls go when routed to a stand-in.
pub(crate) fn routed() -> Option<String> {
    ROUTE.with(|route| route.borrow().clone())
}

/// Guard routing this thread's Outlook roaming signature calls to a loopback stand-in.
pub struct Routed(Option<String>);

/// Route this thread's Outlook roaming signature calls to `base` (`http://127.0.0.1:<port>`).
pub fn route(base: &str) -> Routed {
    Routed(ROUTE.with(|route| route.borrow_mut().replace(base.to_string())))
}

impl Drop for Routed {
    fn drop(&mut self) {
        let before = self.0.take();
        ROUTE.with(|route| *route.borrow_mut() = before);
    }
}

/// One HTTP request observed by the stand-in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// HTTP method (`GET`, ...).
    pub method: String,
    /// Full request target including query string.
    pub target: String,
    /// Path component before `?`.
    pub path: String,
    /// Raw percent-encoded query string after `?`.
    pub raw_query: String,
    /// Lowercased header `(name, value)` pairs.
    pub headers: Vec<(String, String)>,
    /// HTTP status code returned by the stand-in.
    pub status: u16,
}

impl Asked {
    /// Value of header `name` (matched case-insensitively), or empty string if absent.
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.as_str())
    }
}

/// One stored synthetic roaming signature served by the stand-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSignature {
    /// Plain signature name listed in `roaming_signature_list`.
    pub name: String,
    /// Optional HTML body (`secondaryKey: "htm"`).
    pub html: Option<String>,
    /// Optional plain-text body (`secondaryKey: "txt"`).
    pub text: Option<String>,
    /// Optional synthetic RTF body (`secondaryKey: "rtf"`).
    pub rtf: Option<String>,
    /// Optional override for the JSON item's `name` field (to inject mismatched names).
    pub returned_name: Option<String>,
    /// Value of `nameBase64Encoded` in returned JSON items (default `true`, per Spike B).
    pub name_base64_encoded: bool,
    /// Extra unknown `secondaryKey` / unknown `type` items appended to the response.
    pub include_unknown_items: bool,
}

impl StoredSignature {
    /// Build a synthetic `example.org` signature with HTML, plain text, and a ~100 KiB synthetic
    /// RTF payload, plus `nameBase64Encoded: true` with plain `name`.
    pub fn synthetic(name: &str, html: &str, text: &str) -> StoredSignature {
        StoredSignature {
            name: name.to_string(),
            html: Some(html.to_string()),
            text: Some(text.to_string()),
            rtf: Some(synthetic_rtf(SYNTHETIC_RTF_BYTES)),
            returned_name: None,
            name_base64_encoded: true,
            include_unknown_items: true,
        }
    }
}

/// Generate a deterministic synthetic RTF payload of approximately `target_bytes`.
pub fn synthetic_rtf(target_bytes: usize) -> String {
    let prefix = "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Calibri;}}SYNTHETIC_RTF_CANARY ";
    let chunk = "Example Corp synthetic roaming signature rich text filler line.\\par ";
    let suffix = "}";
    let mut out = String::with_capacity(target_bytes.saturating_add(chunk.len()));
    out.push_str(prefix);
    while out.len().saturating_add(suffix.len()) < target_bytes {
        out.push_str(chunk);
    }
    out.push_str(suffix);
    out
}

/// Fault injected for the next request handled by the stand-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Answer with an arbitrary HTTP status and a short JSON body.
    Status(u16),
    /// Answer with HTTP 429 and an optional `Retry-After` header value.
    RateLimited(Option<String>),
    /// Answer with HTTP 302 Found redirecting to `location`.
    Redirect(String),
    /// Answer with an explicit 3xx redirect status (e.g. 301/302/303/307/308) to `location`.
    RedirectStatus(u16, String),
    /// Answer with HTTP 200 and raw bytes (e.g., malformed JSON or oversized body > 2 MiB).
    RawBody(Vec<u8>),
}

/// Internal HTTP reply produced by [`State::answer`].
struct Reply {
    status: u16,
    reason: &'static str,
    extra_headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn json(status: u16, reason: &'static str, body: Value) -> Reply {
        Reply { status, reason, extra_headers: Vec::new(), body: body.to_string().into_bytes() }
    }
}

/// Mutable state of the Outlook roaming signatures stand-in.
#[derive(Debug, Default)]
pub struct State {
    /// Expected bearer token.
    pub token: String,
    /// Expected mailbox address for `x-anchormailbox` and `x-owa-explicitlogonuser`.
    pub mailbox: String,
    /// Stored roaming signatures.
    pub signatures: Vec<StoredSignature>,
    /// Optional default signature for new messages (`roaming_new_signature`).
    pub new_default: Option<String>,
    /// Optional default signature for replies (`roaming_reply_signature`).
    pub reply_default: Option<String>,
    /// Optional raw override for the `roaming_signature_list` value string.
    pub list_value_override: Option<String>,
    /// Queued faults consumed one per request.
    pub faults: VecDeque<Fault>,
    /// Recorded requests.
    pub requests: Vec<Asked>,
}

impl State {
    /// Add a stored signature.
    pub fn add_signature(&mut self, sig: StoredSignature) {
        self.signatures.push(sig);
    }

    fn answer(&mut self, asked: &Asked) -> Reply {
        if let Some(fault) = self.faults.pop_front() {
            return match fault {
                Fault::Status(status) => Reply::json(status, status_reason(status), json!({ "error": status })),
                Fault::RateLimited(retry_after) => {
                    let mut extra_headers = Vec::new();
                    if let Some(val) = retry_after {
                        extra_headers.push(("Retry-After".to_string(), val));
                    }
                    Reply { status: 429, reason: "Too Many Requests", extra_headers, body: b"{\"error\":429}".to_vec() }
                }
                Fault::Redirect(location) => {
                    Reply { status: 302, reason: "Found", extra_headers: vec![("Location".to_string(), location)], body: b"[]".to_vec() }
                }
                Fault::RedirectStatus(status, location) => {
                    Reply { status, reason: status_reason(status), extra_headers: vec![("Location".to_string(), location)], body: b"[]".to_vec() }
                }
                Fault::RawBody(body) => Reply { status: 200, reason: "OK", extra_headers: Vec::new(), body },
            };
        }

        if asked.method != "GET" {
            return Reply::json(405, "Method Not Allowed", json!({ "error": "method_not_allowed" }));
        }
        if asked.path != super::SETTINGS_PATH {
            return Reply::json(404, "Not Found", json!({ "error": "not_found" }));
        }
        if asked.header("authorization") != format!("Bearer {}", self.token) {
            return Reply::json(401, "Unauthorized", json!({ "error": "unauthorized" }));
        }
        let anchor = asked.header("x-anchormailbox");
        let explicit = asked.header("x-owa-explicitlogonuser");
        if anchor.is_empty() || explicit.is_empty() || !anchor.eq_ignore_ascii_case(&self.mailbox) || !explicit.eq_ignore_ascii_case(&self.mailbox) {
            return Reply::json(400, "Bad Request", json!({ "error": "mailbox_header_mismatch" }));
        }

        // Strict query validation: exactly one `settingname=...` pair.
        let Some((raw_key, raw_val)) = asked.raw_query.split_once('=') else {
            return Reply::json(400, "Bad Request", json!({ "error": "missing_settingname" }));
        };
        if raw_key != "settingname" || raw_val.contains('&') || raw_val.is_empty() {
            return Reply::json(400, "Bad Request", json!({ "error": "invalid_query" }));
        }
        let is_large = asked.header("x-islargesetting");

        // Match the comma-separated list query against the raw unencoded query value (literal commas, not `%2C`).
        if raw_val.eq_ignore_ascii_case(LIST_SETTING) {
            if !is_large.eq_ignore_ascii_case("false") {
                return Reply::json(400, "Bad Request", json!({ "error": "list_requires_islargesetting_false" }));
            }
            let list_value = match &self.list_value_override {
                Some(v) => v.clone(),
                None => self.signatures.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(","),
            };
            let mut items = vec![json!({
                "name": "roaming_signature_list",
                "type": "BlobArray",
                "value": list_value,
                "parentSetting": Value::Null,
                "secondaryKey": Value::Null,
                "itemClass": "IPM.Configuration.RoamingSetting",
            })];
            if let Some(new_default) = &self.new_default {
                items.push(json!({
                    "name": "roaming_new_signature",
                    "type": "String",
                    "value": new_default,
                    "parentSetting": Value::Null,
                    "secondaryKey": Value::Null,
                    "itemClass": "IPM.Configuration.RoamingSetting",
                }));
            }
            if let Some(reply_default) = &self.reply_default {
                items.push(json!({
                    "name": "roaming_reply_signature",
                    "type": "String",
                    "value": reply_default,
                    "parentSetting": Value::Null,
                    "secondaryKey": Value::Null,
                    "itemClass": "IPM.Configuration.RoamingSetting",
                }));
            }
            return Reply::json(200, "OK", Value::Array(items));
        }

        // Single-signature fetch: Spike B proved `x-islargesetting: false` or omitted returns 404.
        if !is_large.eq_ignore_ascii_case("true") {
            return Reply { status: 404, reason: "Not Found", extra_headers: Vec::new(), body: b"{\"error\":404}".to_vec() };
        }
        let setting_name = http::decode(raw_val);
        let wanted_lower = setting_name.to_lowercase();
        let Some(sig) = self.signatures.iter().find(|s| s.name.to_lowercase() == wanted_lower) else {
            return Reply { status: 404, reason: "Not Found", extra_headers: Vec::new(), body: b"{\"error\":404}".to_vec() };
        };

        let item_name = sig.returned_name.as_deref().unwrap_or(&sig.name);
        let mut items = Vec::new();
        if let Some(htm) = &sig.html {
            items.push(json!({
                "name": item_name,
                "nameBase64Encoded": sig.name_base64_encoded,
                "parentSetting": "roaming_signature_list",
                "type": "String",
                "secondaryKey": "htm",
                "value": htm,
                "Timestamp": 1_764_200_000_i64,
                "@odata.etag": "\"W/example-htm\"",
                "lastModifiedDateTime": "2026-11-26T12:00:00Z",
            }));
        }
        if let Some(rtf) = &sig.rtf {
            items.push(json!({
                "name": item_name,
                "nameBase64Encoded": sig.name_base64_encoded,
                "parentSetting": "roaming_signature_list",
                "type": "Blob",
                "secondaryKey": "rtf",
                "value": rtf,
                "Timestamp": 1_764_200_000_i64,
                "@odata.etag": "\"W/example-rtf\"",
                "lastModifiedDateTime": "2026-11-26T12:00:00Z",
            }));
        }
        if let Some(txt) = &sig.text {
            items.push(json!({
                "name": item_name,
                "nameBase64Encoded": sig.name_base64_encoded,
                "parentSetting": "roaming_signature_list",
                "type": "String",
                "secondaryKey": "txt",
                "value": txt,
                "Timestamp": 1_764_200_000_i64,
                "@odata.etag": "\"W/example-txt\"",
                "lastModifiedDateTime": "2026-11-26T12:00:00Z",
            }));
        }
        if sig.include_unknown_items {
            items.push(json!({
                "name": item_name,
                "nameBase64Encoded": sig.name_base64_encoded,
                "parentSetting": "roaming_signature_list",
                "type": "String",
                "secondaryKey": "xml",
                "value": "<ignored/>",
            }));
            items.push(json!({
                "name": item_name,
                "nameBase64Encoded": sig.name_base64_encoded,
                "parentSetting": "roaming_signature_list",
                "type": "UnknownBinaryType",
                "secondaryKey": "htm",
                "value": "<p>MUST_BE_SKIPPED_UNKNOWN_TYPE</p>",
            }));
        }
        Reply::json(200, "OK", Value::Array(items))
    }
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Other",
    }
}

/// Read one HTTP/1.x request line and headers from `stream`.
fn read_request(stream: &TcpStream) -> Option<Asked> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok().filter(|n| *n > 0)?;
    let mut words = line.split_whitespace();
    let method = words.next()?.to_string();
    let target = words.next()?.to_string();
    let (path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let mut headers = Vec::new();
    for _ in 0..MAX_HEADERS {
        let mut hline = String::new();
        if reader.read_line(&mut hline).ok()? == 0 || hline.trim().is_empty() {
            break;
        }
        let (name, value) = hline.split_once(':')?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    Some(Asked { method, target, path, raw_query, headers, status: 0 })
}

/// Loopback stand-in server for Outlook on the web roaming signatures.
pub struct StandIn {
    /// Bound ephemeral loopback port.
    pub port: u16,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StandIn {
    /// Start an empty stand-in on `127.0.0.1:0` accepting [`TOKEN`] and [`OWNER`].
    pub fn start() -> std::io::Result<StandIn> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let state = Arc::new(Mutex::new(State { token: TOKEN.into(), mailbox: OWNER.into(), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let shared = state.clone();
        let halt = stop.clone();
        let thread = std::thread::Builder::new().name("outlook-sig stand-in".into()).spawn(move || {
            for mut stream in listener.incoming().flatten() {
                if halt.load(Ordering::SeqCst) {
                    return;
                }
                let Some(mut asked) = read_request(&stream) else { continue };
                let reply = {
                    let mut st = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let reply = st.answer(&asked);
                    asked.status = reply.status;
                    if st.requests.len() >= MAX_KEPT {
                        st.requests.drain(..MAX_KEPT / 2);
                    }
                    st.requests.push(asked);
                    reply
                };
                let mut head = format!(
                    "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.reason,
                    reply.body.len()
                );
                for (k, v) in &reply.extra_headers {
                    head.push_str(&format!("{k}: {v}\r\n"));
                }
                head.push_str("\r\n");
                if stream.write_all(head.as_bytes()).is_ok() {
                    let _ = stream.write_all(&reply.body);
                }
            }
        })?;
        Ok(StandIn { port, state, stop, thread: Some(thread) })
    }

    /// `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Lock and inspect or mutate stand-in state.
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Snapshot of every request observed so far.
    pub fn requests(&self) -> Vec<Asked> {
        self.state().requests.clone()
    }

    /// Route this thread's Outlook roaming signature calls to this stand-in.
    pub fn route(&self) -> Routed {
        route(&self.url())
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
