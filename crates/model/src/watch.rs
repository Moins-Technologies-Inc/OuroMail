// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure WASM-safe data model, caps, validation, and evaluation for email watch rules.

use std::collections::{HashSet, VecDeque};

use mailcraft_time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{FolderKind, Id, Mailbox, Message};

#[path = "watch_eval.rs"]
mod eval;

pub use eval::{ack_events, evaluate_fetched_messages, evaluate_messages, evaluate_retroactive, query_events, record_fetched_thread_links};

/// Current schema version for serialized [`WatchState`].
pub const WATCH_STATE_VERSION: u32 = 1;
/// Maximum number of watch rules kept per mailbox.
pub const MAX_WATCH_RULES: usize = 100;
/// Maximum number of patterns per field (`from_contains` or `subject_contains`) on a rule.
pub const MAX_PATTERNS_PER_RULE: usize = 64;
/// Maximum length of a single pattern, in Unicode scalar values.
pub const MAX_PATTERN_LEN: usize = 256;
/// Maximum length of a watch rule label, in Unicode scalar values.
pub const MAX_LABEL_LEN: usize = 200;
/// Maximum length of a watch rule slug id, in bytes.
pub const MAX_RULE_ID_LEN: usize = 64;
/// Maximum length of a relative `export_dir`, in Unicode scalar values.
pub const MAX_EXPORT_DIR_LEN: usize = 128;
/// Maximum path segments in a relative `export_dir`.
pub const MAX_EXPORT_DIR_SEGMENTS: usize = 4;
/// Maximum UTF-8 byte length of one `export_dir` path segment (`NAME_MAX`).
pub const MAX_EXPORT_SEGMENT_BYTES: usize = 255;
/// Maximum length of a [`WatchAccount::Email`] filter, in Unicode scalar values.
pub const MAX_ACCOUNT_EMAIL_LEN: usize = 320;
/// Maximum deduplication keys kept per rule (FIFO eviction).
pub const MAX_SEEN_IDS_PER_RULE: usize = 10_000;
/// Maximum tracked RFC 5322 message IDs or server thread keys per rule (FIFO eviction).
pub const MAX_THREAD_IDS_PER_RULE: usize = 2_000;
/// Maximum queued watch events kept per mailbox (FIFO eviction).
pub const MAX_WATCH_EVENTS: usize = 1_000;
/// Maximum trailing `References` entries inspected per message.
pub const MAX_REFERENCES: usize = crate::thread_index::MAX_REFERENCES;
/// Maximum byte length of a normalized RFC 5322 link id.
pub const MAX_LINK_ID: usize = crate::thread_index::MAX_LINK_ID;
/// Maximum length of a watch event body snippet, in Unicode scalar values.
pub const MAX_SNIPPET_CHARS: usize = 255;
/// Maximum attachment names recorded on a watch event.
pub const MAX_EVENT_ATTACHMENTS: usize = 32;
/// Default maximum candidate messages scanned by retroactive evaluation.
pub const DEFAULT_RETROACTIVE_LIMIT: usize = 200;
/// Default lookback window for retroactive evaluation (7 days, in seconds).
pub const DEFAULT_RETROACTIVE_WINDOW_SECS: i64 = 7 * mailcraft_time::DAY;
/// Hard ceiling on retroactive evaluation candidate messages.
pub const MAX_RETROACTIVE_LIMIT: usize = 500;

/// Maximum length of a stored dedup key in `seen_ids`, in Unicode scalar values.
const MAX_SEEN_KEY_CHARS: usize = MAX_LINK_ID + 64;
/// Maximum length of a stored relative export path on a [`WatchEvent`].
const MAX_EXPORT_PATH_CHARS: usize = MAX_EXPORT_DIR_LEN + crate::MAX_NAME + 16;

/// Windows reserved device names (matching `mailcraft-engine::opening`).
const RESERVED_WIN_NAMES: &[&str] = &[
    "con",
    "prn",
    "aux",
    "nul",
    "com1",
    "com2",
    "com3",
    "com4",
    "com5",
    "com6",
    "com7",
    "com8",
    "com9",
    "com\u{00b9}",
    "com\u{00b2}",
    "com\u{00b3}",
    "lpt1",
    "lpt2",
    "lpt3",
    "lpt4",
    "lpt5",
    "lpt6",
    "lpt7",
    "lpt8",
    "lpt9",
    "lpt\u{00b9}",
    "lpt\u{00b2}",
    "lpt\u{00b3}",
    "conin$",
    "conout$",
];

/// Lifecycle state of a [`WatchRule`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchStatus {
    #[default]
    Active,
    Done,
}

/// How `from_contains` and `subject_contains` combine on a [`WatchRule`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchMatchMode {
    #[default]
    Any,
    All,
}

/// Optional account filter on a [`WatchRule`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchAccount {
    AccountId(Id),
    Email(String),
}

/// Optional folder filter on a [`WatchRule`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchFolder {
    Kind(FolderKind),
    Id(Id),
}

/// Why a message produced a [`WatchEvent`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchReason {
    #[default]
    Pattern,
    Thread,
    Retroactive,
}

/// Typed validation and evaluation errors for watch rules.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum WatchError {
    #[error("invalid watch rule id: {0}")]
    InvalidRuleId(String),
    #[error("invalid watch rule label: {0}")]
    InvalidLabel(String),
    #[error("invalid watch rule patterns: {0}")]
    InvalidPatterns(String),
    #[error("invalid watch export_dir: {0}")]
    InvalidExportDir(String),
    #[error("invalid watch account: {0}")]
    InvalidAccount(String),
    #[error("watch rule not found: {0}")]
    RuleNotFound(String),
    #[error("duplicate watch rule id: {0}")]
    DuplicateRuleId(String),
    #[error("maximum number of watch rules ({max}) reached")]
    TooManyRules { max: usize },
    #[error("invalid retroactive window: {0}")]
    InvalidRetroactiveWindow(String),
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One watch rule configured on a mailbox.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WatchRule {
    pub id: String,
    pub label: String,
    pub status: WatchStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<WatchAccount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<WatchFolder>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub from_contains: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subject_contains: Vec<String>,
    pub match_mode: WatchMatchMode,
    pub track_threads: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_dir: Option<String>,
    pub match_count: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub seen_ids: VecDeque<String>,
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub tracked_msg_ids: VecDeque<String>,
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub tracked_threads: VecDeque<(Id, String)>,
}

/// One recorded match produced by a [`WatchRule`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WatchEvent {
    pub seq: u64,
    pub rule_id: String,
    pub matched_at: Timestamp,
    pub match_reason: MatchReason,
    pub message_id: Id,
    pub account: Id,
    pub folder: Id,
    pub rfc_message_id: String,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub date: String,
    pub received: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_md: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_eml: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub export_pending: bool,
}

/// Per-mailbox watch rules and bounded event queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WatchState {
    pub version: u32,
    pub rules: Vec<WatchRule>,
    pub events: VecDeque<WatchEvent>,
    pub next_seq: u64,
    pub dropped_events: u64,
}

impl Default for WatchState {
    fn default() -> Self {
        Self { version: WATCH_STATE_VERSION, rules: Vec::new(), events: VecDeque::new(), next_seq: 1, dropped_events: 0 }
    }
}

impl WatchState {
    /// Create an empty v1 watch state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Look up a rule by id.
    pub fn rule(&self, id: &str) -> Option<&WatchRule> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// Look up a mutable rule by id.
    pub fn rule_mut(&mut self, id: &str) -> Option<&mut WatchRule> {
        self.rules.iter_mut().find(|r| r.id == id)
    }

    /// Validate and append a rule, enforcing uniqueness and [`MAX_WATCH_RULES`].
    pub fn add_rule(&mut self, mut rule: WatchRule) -> Result<(), WatchError> {
        rule.id = validate_rule_id(&rule.id)?;
        if self.rules.iter().any(|existing| existing.id == rule.id) {
            return Err(WatchError::DuplicateRuleId(rule.id));
        }
        if self.rules.len() >= MAX_WATCH_RULES {
            return Err(WatchError::TooManyRules { max: MAX_WATCH_RULES });
        }
        rule.label = validate_label(&rule.label)?;
        let (from, subject) = validate_patterns(&rule.from_contains, &rule.subject_contains)?;
        rule.from_contains = from;
        rule.subject_contains = subject;
        if let Some(acct) = &rule.account {
            rule.account = Some(validate_account(acct)?);
        }
        if let Some(dir) = &rule.export_dir {
            rule.export_dir = Some(validate_export_dir(dir)?);
        }
        repair_rule_tracking(&mut rule);
        self.rules.push(rule);
        Ok(())
    }

    /// Repair hostile or oversized state in place without panicking.
    pub fn repair(&mut self) {
        self.version = WATCH_STATE_VERSION;

        let mut seen_rule_ids = HashSet::new();
        let mut repaired_rules = Vec::with_capacity(self.rules.len().min(MAX_WATCH_RULES));
        for mut rule in std::mem::take(&mut self.rules) {
            if repaired_rules.len() >= MAX_WATCH_RULES {
                break;
            }
            if validate_rule_id(&rule.id).is_err() || !seen_rule_ids.insert(rule.id.clone()) {
                continue;
            }
            rule.label = sanitize_single_line(&rule.label, MAX_LABEL_LEN);
            if rule.label.is_empty() {
                rule.label = rule.id.clone();
            }
            rule.from_contains = repair_pattern_list(std::mem::take(&mut rule.from_contains));
            rule.subject_contains = repair_pattern_list(std::mem::take(&mut rule.subject_contains));
            if let Some(dir) = &rule.export_dir
                && validate_export_dir(dir).is_err()
            {
                rule.export_dir = None;
            }
            if let Some(acct) = &rule.account {
                match validate_account(acct) {
                    Ok(clean) => rule.account = Some(clean),
                    Err(_) => continue,
                }
            }
            repair_rule_tracking(&mut rule);
            repaired_rules.push(rule);
        }
        self.rules = repaired_rules;

        while self.events.len() > MAX_WATCH_EVENTS {
            self.events.pop_front();
            self.dropped_events = self.dropped_events.saturating_add(1);
        }
        for event in &mut self.events {
            repair_event(event);
        }

        let max_seq = self.events.iter().map(|e| e.seq).max().unwrap_or(0);
        let saturation_threshold = u64::MAX.saturating_sub(MAX_WATCH_EVENTS as u64);
        if max_seq >= saturation_threshold || self.next_seq >= saturation_threshold {
            for (idx, event) in self.events.iter_mut().enumerate() {
                event.seq = (idx as u64).saturating_add(1);
            }
            self.next_seq = (self.events.len() as u64).saturating_add(1);
        } else {
            let min_next = max_seq.saturating_add(1).max(1);
            if self.next_seq < min_next {
                self.next_seq = min_next;
            }
        }
    }
}

/// Validate a [`WatchAccount`] filter (`Email` must be non-blank, control-free, and `<= 320` chars).
pub fn validate_account(account: &WatchAccount) -> Result<WatchAccount, WatchError> {
    match account {
        WatchAccount::AccountId(id) => {
            if *id == 0 {
                return Err(WatchError::InvalidAccount("account id must be non-zero".into()));
            }
            Ok(WatchAccount::AccountId(*id))
        }
        WatchAccount::Email(raw) => {
            if raw.chars().any(char::is_control) {
                return Err(WatchError::InvalidAccount("account email must not contain control characters".into()));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(WatchError::InvalidAccount("account email must not be empty".into()));
            }
            if trimmed.chars().count() > MAX_ACCOUNT_EMAIL_LEN {
                return Err(WatchError::InvalidAccount(format!("account email exceeds {MAX_ACCOUNT_EMAIL_LEN} characters")));
            }
            Ok(WatchAccount::Email(trimmed.to_string()))
        }
    }
}

/// Validate a watch rule slug id (`[a-z0-9][a-z0-9_-]{0,63}`).
pub fn validate_rule_id(id: &str) -> Result<String, WatchError> {
    if id.is_empty() || id.len() > MAX_RULE_ID_LEN {
        return Err(WatchError::InvalidRuleId(format!("id must be 1..={MAX_RULE_ID_LEN} ASCII bytes")));
    }
    let bytes = id.as_bytes();
    let Some(&first) = bytes.first() else {
        return Err(WatchError::InvalidRuleId("id must not be empty".into()));
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(WatchError::InvalidRuleId("id must start with lowercase ASCII letter or digit".into()));
    }
    if !bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-') {
        return Err(WatchError::InvalidRuleId("id may contain only lowercase ASCII letters, digits, '_' or '-'".into()));
    }
    Ok(id.to_string())
}

/// Validate a watch rule label (`1..=200` chars, no control characters).
pub fn validate_label(label: &str) -> Result<String, WatchError> {
    if label.chars().any(char::is_control) {
        return Err(WatchError::InvalidLabel("label must not contain control characters".into()));
    }
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return Err(WatchError::InvalidLabel("label must not be empty".into()));
    }
    if trimmed.chars().count() > MAX_LABEL_LEN {
        return Err(WatchError::InvalidLabel(format!("label exceeds {MAX_LABEL_LEN} characters")));
    }
    Ok(trimmed.to_string())
}

/// Validate `from_contains` and `subject_contains` pattern lists.
pub fn validate_patterns(from: &[String], subject: &[String]) -> Result<(Vec<String>, Vec<String>), WatchError> {
    let clean_from = clean_pattern_list(from, "from_contains")?;
    let clean_subject = clean_pattern_list(subject, "subject_contains")?;
    if clean_from.is_empty() && clean_subject.is_empty() {
        return Err(WatchError::InvalidPatterns("at least one from_contains or subject_contains pattern is required".into()));
    }
    Ok((clean_from, clean_subject))
}

fn clean_pattern_list(patterns: &[String], field: &str) -> Result<Vec<String>, WatchError> {
    if patterns.len() > MAX_PATTERNS_PER_RULE {
        return Err(WatchError::InvalidPatterns(format!("{field} exceeds {MAX_PATTERNS_PER_RULE} entries")));
    }
    let mut out = Vec::with_capacity(patterns.len());
    for raw in patterns {
        if raw.chars().any(char::is_control) {
            return Err(WatchError::InvalidPatterns(format!("{field} contains control characters")));
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(WatchError::InvalidPatterns(format!("{field} contains an empty pattern")));
        }
        if trimmed.chars().count() > MAX_PATTERN_LEN {
            return Err(WatchError::InvalidPatterns(format!("{field} pattern exceeds {MAX_PATTERN_LEN} characters")));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// Validate a relative `export_dir` subpath (`<= 128` chars, `1..=4` safe segments).
pub fn validate_export_dir(dir: &str) -> Result<String, WatchError> {
    if dir.is_empty() {
        return Err(WatchError::InvalidExportDir("export_dir must not be empty".into()));
    }
    if dir.chars().count() > MAX_EXPORT_DIR_LEN {
        return Err(WatchError::InvalidExportDir(format!("export_dir exceeds {MAX_EXPORT_DIR_LEN} characters")));
    }
    if dir.starts_with('/') || dir.ends_with('/') {
        return Err(WatchError::InvalidExportDir("export_dir must not start or end with '/'".into()));
    }
    if dir.contains('\\') {
        return Err(WatchError::InvalidExportDir("export_dir must not contain '\\'".into()));
    }
    if dir.chars().any(is_disallowed_export_char) {
        return Err(WatchError::InvalidExportDir("export_dir contains disallowed control, bidi, or path characters".into()));
    }

    let mut count = 0usize;
    for seg in dir.split('/') {
        count += 1;
        if count > MAX_EXPORT_DIR_SEGMENTS {
            return Err(WatchError::InvalidExportDir(format!("export_dir exceeds {MAX_EXPORT_DIR_SEGMENTS} segments")));
        }
        if seg.is_empty() {
            return Err(WatchError::InvalidExportDir("export_dir must not contain empty segments".into()));
        }
        if seg.len() > MAX_EXPORT_SEGMENT_BYTES {
            return Err(WatchError::InvalidExportDir(format!("export_dir segment exceeds {MAX_EXPORT_SEGMENT_BYTES} UTF-8 bytes")));
        }
        if seg == "." || seg == ".." || seg.starts_with('.') {
            return Err(WatchError::InvalidExportDir("export_dir must not contain '.', '..' or hidden segments".into()));
        }
        if seg.ends_with('.') || seg.starts_with(char::is_whitespace) || seg.ends_with(char::is_whitespace) {
            return Err(WatchError::InvalidExportDir("export_dir segment has disallowed leading/trailing whitespace or dot".into()));
        }
        let stem = seg.split('.').next().unwrap_or("").trim_end().to_lowercase();
        if RESERVED_WIN_NAMES.contains(&stem.as_str()) {
            return Err(WatchError::InvalidExportDir("export_dir segment is a reserved device name".into()));
        }
    }
    Ok(dir.to_string())
}

fn is_disallowed_export_char(c: char) -> bool {
    c == '\0'
        || c.is_control()
        || mailcraft_names::is_format(c)
        || mailcraft_names::is_ignorable(c)
        || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{2028}' | '\u{2029}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Normalize an RFC 5322 link identifier (Message-ID / In-Reply-To / References entry).
pub fn normalize_link_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('<').trim_end_matches('>').trim();
    if trimmed.is_empty() || trimmed.len() > MAX_LINK_ID || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// Compute the deterministic deduplication key for `m` in `mb`.
pub fn dedup_key(mb: &Mailbox, m: &Message) -> String {
    if m.uid != 0
        && let Some(folder) = mb.folder(m.folder)
        && folder.uid_validity != 0
    {
        let remote = sanitize_single_line(&folder.remote, MAX_SEEN_KEY_CHARS);
        if !remote.is_empty() {
            return sanitize_single_line(&format!("imap:{}:{}:{}:{}", m.account, remote, folder.uid_validity, m.uid), MAX_SEEN_KEY_CHARS);
        }
    }
    if let Some(srv) = &m.server {
        let srv_id = sanitize_single_line(&srv.id, MAX_SEEN_KEY_CHARS);
        if !srv_id.is_empty() {
            return sanitize_single_line(&format!("srv:{}:{}", m.account, srv_id), MAX_SEEN_KEY_CHARS);
        }
    }
    if let Some(mid) = normalize_link_id(&m.message_id) {
        return sanitize_single_line(&format!("mid:{}:{}", m.account, mid), MAX_SEEN_KEY_CHARS);
    }
    format!("local:{}", m.id)
}

pub(crate) fn take_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn sanitize_single_line(s: &str, max_chars: usize) -> String {
    let cleaned: String = s.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    take_chars(trimmed, max_chars).trim_end().to_string()
}

fn repair_pattern_list(list: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(list.len().min(MAX_PATTERNS_PER_RULE));
    for item in list {
        if out.len() >= MAX_PATTERNS_PER_RULE {
            break;
        }
        let cleaned = sanitize_single_line(&item, MAX_PATTERN_LEN);
        if !cleaned.is_empty() {
            out.push(cleaned);
        }
    }
    out
}

fn repair_rule_tracking(rule: &mut WatchRule) {
    let mut seen_dedup = HashSet::new();
    let mut repaired_seen = VecDeque::with_capacity(rule.seen_ids.len().min(MAX_SEEN_IDS_PER_RULE));
    for raw in std::mem::take(&mut rule.seen_ids) {
        let cleaned = sanitize_single_line(&raw, MAX_SEEN_KEY_CHARS);
        if !cleaned.is_empty() && seen_dedup.insert(cleaned.clone()) {
            while repaired_seen.len() >= MAX_SEEN_IDS_PER_RULE {
                repaired_seen.pop_front();
            }
            repaired_seen.push_back(cleaned);
        }
    }
    rule.seen_ids = repaired_seen;

    let mut seen_links = HashSet::new();
    let mut repaired_links = VecDeque::with_capacity(rule.tracked_msg_ids.len().min(MAX_THREAD_IDS_PER_RULE));
    for raw in std::mem::take(&mut rule.tracked_msg_ids) {
        if let Some(norm) = normalize_link_id(&raw)
            && seen_links.insert(norm.clone())
        {
            while repaired_links.len() >= MAX_THREAD_IDS_PER_RULE {
                repaired_links.pop_front();
            }
            repaired_links.push_back(norm);
        }
    }
    rule.tracked_msg_ids = repaired_links;

    let mut seen_threads = HashSet::new();
    let mut repaired_threads = VecDeque::with_capacity(rule.tracked_threads.len().min(MAX_THREAD_IDS_PER_RULE));
    for (acct, raw_thread) in std::mem::take(&mut rule.tracked_threads) {
        let norm = crate::sync::thread_id(&raw_thread);
        if !norm.is_empty() && seen_threads.insert((acct, norm.clone())) {
            while repaired_threads.len() >= MAX_THREAD_IDS_PER_RULE {
                repaired_threads.pop_front();
            }
            repaired_threads.push_back((acct, norm));
        }
    }
    rule.tracked_threads = repaired_threads;
}

fn repair_event(event: &mut WatchEvent) {
    event.rule_id = sanitize_single_line(&event.rule_id, MAX_RULE_ID_LEN);
    event.rfc_message_id = take_chars(&event.rfc_message_id, MAX_LINK_ID);
    event.from = take_chars(&event.from, MAX_LINK_ID);
    event.to = take_chars(&event.to, MAX_LINK_ID);
    event.subject = take_chars(&event.subject, MAX_LINK_ID);
    event.date = sanitize_single_line(&event.date, 64);
    event.received = sanitize_single_line(&event.received, 64);
    event.snippet = take_chars(&event.snippet, MAX_SNIPPET_CHARS);
    event.attachments.truncate(MAX_EVENT_ATTACHMENTS);
    for att in &mut event.attachments {
        *att = take_chars(att, MAX_LABEL_LEN);
    }
    for slot in [&mut event.export_md, &mut event.export_eml] {
        if let Some(path) = slot {
            let cleaned = sanitize_single_line(path, MAX_EXPORT_PATH_CHARS);
            if cleaned.is_empty() {
                *slot = None;
            } else {
                *path = cleaned;
            }
        }
    }
}
