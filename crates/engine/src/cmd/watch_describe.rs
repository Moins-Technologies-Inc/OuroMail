// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Safe, bounded owner-approval descriptions for `watch.*` agent commands (SEC-1, SEC-2).

use mailcraft_model::watch::{MAX_EXPORT_DIR_LEN, MAX_RULE_ID_LEN, WatchAccount, WatchFolder, WatchMatchMode, WatchStatus};
use serde_json::Value;

use crate::{Session, p};

const MAX_DESC_LABEL: usize = 40;
const MAX_DESC_ACCOUNT: usize = 40;
const MAX_DESC_FOLDER: usize = 24;
const MAX_DESC_PATTERN: usize = 24;
const MAX_DESC_PATTERNS_SHOWN: usize = 3;

/// Strip Unicode format/bidi/ignorable characters, collapse control and line/paragraph separators
/// to single ASCII spaces, replace raw quotes/backticks so interpolated values cannot forge
/// sentence boundaries, and cap length to `max_chars` scalar values.
pub(super) fn clean_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for c in raw.chars() {
        if mailcraft_names::is_format(c) || mailcraft_names::is_ignorable(c) || matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}') {
            continue;
        }
        if c.is_control() || c.is_whitespace() || matches!(c, '\u{2028}' | '\u{2029}') {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        let safe = match c {
            '"' | '`' | '\u{201C}' | '\u{201D}' => '\'',
            other => other,
        };
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(safe);
    }
    if out.chars().count() > max_chars && max_chars > 1 {
        let clipped: String = out.chars().take(max_chars - 1).collect();
        format!("{}\u{2026}", clipped.trim_end())
    } else {
        out
    }
}

fn quoted(raw: &str, max_chars: usize) -> String {
    let cleaned = clean_text(raw, max_chars);
    format!("\u{201C}{cleaned}\u{201D}")
}

fn format_patterns(items: &[String]) -> String {
    let cleaned: Vec<String> = items.iter().map(|s| clean_text(s, MAX_DESC_PATTERN)).filter(|s| !s.is_empty()).collect();
    let shown: Vec<String> = cleaned.iter().take(MAX_DESC_PATTERNS_SHOWN).map(|s| format!("\u{201C}{s}\u{201D}")).collect();
    let more = cleaned.len().saturating_sub(MAX_DESC_PATTERNS_SHOWN);
    if more > 0 { format!("{}, +{more} more", shown.join(", ")) } else { shown.join(", ") }
}

fn format_account(s: &Session, acct: Option<&WatchAccount>) -> String {
    match acct {
        None => "all accounts".into(),
        Some(WatchAccount::Email(email)) => quoted(email, MAX_DESC_ACCOUNT),
        Some(WatchAccount::AccountId(aid)) => match s.mailbox.account(*aid) {
            Some(a) if !a.email.trim().is_empty() => format!("#{aid} ({})", clean_text(&a.email, 28)),
            _ => format!("#{aid}"),
        },
    }
}

fn format_folder(s: &Session, folder: Option<WatchFolder>) -> String {
    match folder {
        None => "inbox".into(),
        Some(WatchFolder::Kind(kind)) => kind.code().to_string(),
        Some(WatchFolder::Id(fid)) => match s.mailbox.folder(fid) {
            Some(f) if !f.name.trim().is_empty() => format!("#{fid} {}", quoted(&f.name, MAX_DESC_FOLDER)),
            _ => format!("#{fid}"),
        },
    }
}

fn mode_word(mode: WatchMatchMode) -> &'static str {
    match mode {
        WatchMatchMode::Any => "any",
        WatchMatchMode::All => "all",
    }
}

fn status_word(status: WatchStatus) -> &'static str {
    match status {
        WatchStatus::Active => "active",
        WatchStatus::Done => "done",
    }
}

/// Clean, bounded, full-scope human description of a `watch.*` mutation for owner approval dialogs.
pub(super) fn describe_for_agent(s: &Session, id: &str, params: &Value) -> String {
    match id {
        "watch.add" => describe_add(s, params),
        "watch.update" => describe_update(s, params),
        "watch.done" => describe_done(s, params),
        "watch.remove" => describe_remove(s, params),
        _ => format!("run `{id}`"),
    }
}

fn describe_add(s: &Session, params: &Value) -> String {
    let raw_label = p::str(params, "label").unwrap_or("");
    let label = clean_text(raw_label, MAX_DESC_LABEL);
    let label_disp = if label.is_empty() { "(unnamed)".to_string() } else { label };
    let rule_id = p::str(params, "id")
        .map(|raw| clean_text(raw, MAX_RULE_ID_LEN))
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| super::derive_slug(s, raw_label));

    let account = params.get("account").and_then(|v| super::parse_account(v).ok()).flatten();
    let folder = params.get("folder").and_then(|v| super::parse_folder(v).ok()).flatten();
    let mode = params.get("matchMode").filter(|v| !v.is_null()).and_then(|v| super::parse_match_mode(v).ok()).unwrap_or(WatchMatchMode::Any);
    let track_threads = p::bool(params, "trackThreads").unwrap_or(true);

    let mut parts = vec![
        format!("account {}", format_account(s, account.as_ref())),
        format!("folder {}", format_folder(s, folder)),
        format!("match {}", mode_word(mode)),
        format!("threads {}", if track_threads { "on" } else { "off" }),
    ];

    if let Some(val) = params.get("fromContains")
        && let Ok(items) = super::parse_string_list(val, "fromContains")
        && !items.is_empty()
    {
        parts.push(format!("from {}", format_patterns(&items)));
    }
    if let Some(val) = params.get("subjectContains")
        && let Ok(items) = super::parse_string_list(val, "subjectContains")
        && !items.is_empty()
    {
        parts.push(format!("subject {}", format_patterns(&items)));
    }
    match params.get("exportDir").and_then(|v| super::parse_export_dir(v).ok()).flatten() {
        Some(dir) => parts.push(format!("exportDir {}", quoted(&dir, MAX_EXPORT_DIR_LEN))),
        None => parts.push("no export".into()),
    }
    if p::bool(params, "notifyRetroactive") == Some(true) {
        parts.push("notify retroactive".into());
    }

    format!("add watch rule \u{201C}{label_disp}\u{201D} (id {rule_id}; {})", parts.join("; "))
}

fn describe_update(s: &Session, params: &Value) -> String {
    let rule_id = p::str(params, "id").map(|raw| clean_text(raw, MAX_RULE_ID_LEN)).unwrap_or_default();
    let existing = s.watch.rule(&rule_id);
    let label = existing.map(|r| clean_text(&r.label, MAX_DESC_LABEL)).filter(|x| !x.is_empty()).unwrap_or_else(|| "(unknown rule)".into());

    let mut changes = Vec::new();
    if let Some(raw) = p::str(params, "label") {
        let new_label = clean_text(raw, MAX_DESC_LABEL);
        if !new_label.is_empty() {
            changes.push(format!("label \u{201C}{new_label}\u{201D}"));
        }
    }
    if let Some(val) = params.get("status")
        && let Ok(st) = super::parse_status(val)
    {
        changes.push(format!("status {}", status_word(st)));
    }
    if let Some(val) = params.get("account")
        && let Ok(acct) = super::parse_account(val)
    {
        changes.push(format!("account {}", format_account(s, acct.as_ref())));
    }
    if let Some(val) = params.get("folder")
        && let Ok(folder) = super::parse_folder(val)
    {
        changes.push(format!("folder {}", format_folder(s, folder)));
    }
    if let Some(val) = params.get("matchMode")
        && let Ok(mode) = super::parse_match_mode(val)
    {
        changes.push(format!("match {}", mode_word(mode)));
    }
    if let Some(b) = p::bool(params, "trackThreads") {
        changes.push(format!("threads {}", if b { "on" } else { "off" }));
    }
    if let Some(val) = params.get("fromContains")
        && let Ok(items) = super::parse_string_list(val, "fromContains")
    {
        if items.is_empty() {
            changes.push("clear from".into());
        } else {
            changes.push(format!("from {}", format_patterns(&items)));
        }
    }
    if let Some(val) = params.get("subjectContains")
        && let Ok(items) = super::parse_string_list(val, "subjectContains")
    {
        if items.is_empty() {
            changes.push("clear subject".into());
        } else {
            changes.push(format!("subject {}", format_patterns(&items)));
        }
    }

    let mut export_handled = false;
    if let Some(val) = params.get("exportDir") {
        if val.is_null() {
            changes.push("clear exportDir".into());
            export_handled = true;
        } else if let Ok(Some(dir)) = super::parse_export_dir(val) {
            changes.push(format!("exportDir {}", quoted(&dir, MAX_EXPORT_DIR_LEN)));
            export_handled = true;
        }
    }
    // Always disclose an active exportDir on the resulting rule even when exportDir wasn't edited.
    if !export_handled && let Some(active_dir) = existing.and_then(|r| r.export_dir.as_deref()) {
        changes.push(format!("exporting to {}", quoted(active_dir, MAX_EXPORT_DIR_LEN)));
    }

    if changes.is_empty() {
        format!("update watch rule \u{201C}{label}\u{201D} (id {rule_id})")
    } else {
        format!("update watch rule \u{201C}{label}\u{201D} (id {rule_id}): {}", changes.join("; "))
    }
}

fn describe_done(s: &Session, params: &Value) -> String {
    let rule_id = p::str(params, "id").map(|raw| clean_text(raw, MAX_RULE_ID_LEN)).unwrap_or_default();
    match s.watch.rule(&rule_id) {
        Some(r) => {
            let label = clean_text(&r.label, MAX_DESC_LABEL);
            match r.export_dir.as_deref() {
                Some(dir) => {
                    format!("mark watch rule \u{201C}{label}\u{201D} (id {rule_id}) as done (exportDir {})", quoted(dir, MAX_EXPORT_DIR_LEN))
                }
                None => format!("mark watch rule \u{201C}{label}\u{201D} (id {rule_id}) as done"),
            }
        }
        None => format!("mark watch rule (id {rule_id}) as done"),
    }
}

fn describe_remove(s: &Session, params: &Value) -> String {
    let rule_id = p::str(params, "id").map(|raw| clean_text(raw, MAX_RULE_ID_LEN)).unwrap_or_default();
    let prune = if p::bool(params, "pruneEvents") == Some(true) { " and prune its recorded events" } else { "" };
    match s.watch.rule(&rule_id) {
        Some(r) => {
            let label = clean_text(&r.label, MAX_DESC_LABEL);
            match r.export_dir.as_deref() {
                Some(dir) => {
                    format!("remove watch rule \u{201C}{label}\u{201D} (id {rule_id}){prune} (exportDir {})", quoted(dir, MAX_EXPORT_DIR_LEN))
                }
                None => format!("remove watch rule \u{201C}{label}\u{201D} (id {rule_id}){prune}"),
            }
        }
        None => format!("remove watch rule (id {rule_id}){prune}"),
    }
}
