// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure evaluation, thread continuation, retroactive scanning, and event cursor helpers.

use std::collections::VecDeque;

use mailcraft_time::Timestamp;

use crate::watch::{
    DEFAULT_RETROACTIVE_LIMIT, DEFAULT_RETROACTIVE_WINDOW_SECS, MAX_EVENT_ATTACHMENTS, MAX_LABEL_LEN, MAX_LINK_ID, MAX_REFERENCES,
    MAX_RETROACTIVE_LIMIT, MAX_SEEN_IDS_PER_RULE, MAX_SNIPPET_CHARS, MAX_THREAD_IDS_PER_RULE, MAX_WATCH_EVENTS, MatchReason, WatchAccount,
    WatchError, WatchEvent, WatchFolder, WatchMatchMode, WatchRule, WatchState, WatchStatus, dedup_key, normalize_link_id, take_chars,
};
use crate::{FolderKind, Id, Mailbox, Message, contains_ci, format_list_capped};

/// Maximum characters scanned from the text the reading pane shows when building a snippet.
const MAX_SNIPPET_SCAN_CHARS: usize = 16_384;
/// Maximum `To` recipients formatted onto a [`WatchEvent`].
const MAX_EVENT_RECIPIENTS: usize = 32;

/// Evaluate `ids` against all active rules in `state`.
pub fn evaluate_messages(state: &mut WatchState, mb: &Mailbox, ids: &[Id], now: Timestamp, reason: MatchReason) -> Vec<WatchEvent> {
    evaluate_messages_inner(state, mb, ids, now, reason, false)
}

/// Evaluate freshly fetched messages (`unfetched: true -> false`) against active rules (CORR-NB-1).
///
/// Only emits live [`MatchReason::Pattern`] events for messages whose timestamp is at or after
/// `rule.created_at`, so opening/fetching a pre-existing old stub after `watch.add` never fires a
/// spurious live pattern match, while [`MatchReason::Thread`] replies on already-tracked threads
/// continue to match unconditionally.
pub fn evaluate_fetched_messages(state: &mut WatchState, mb: &Mailbox, ids: &[Id], now: Timestamp) -> Vec<WatchEvent> {
    evaluate_messages_inner(state, mb, ids, now, MatchReason::Pattern, true)
}

fn evaluate_messages_inner(
    state: &mut WatchState,
    mb: &Mailbox,
    ids: &[Id],
    now: Timestamp,
    reason: MatchReason,
    fetch_completion: bool,
) -> Vec<WatchEvent> {
    let mut emitted = Vec::new();
    for &msg_id in ids {
        let Some(m) = mb.message(msg_id) else {
            continue;
        };
        if m.draft {
            continue;
        }
        let key = dedup_key(mb, m);
        for rule_idx in 0..state.rules.len() {
            let matched_reason = {
                let Some(rule) = state.rules.get_mut(rule_idx) else {
                    continue;
                };
                if rule.status != WatchStatus::Active
                    || !account_matches(rule, mb, m)
                    || !folder_matches(rule, mb, m)
                    || rule.seen_ids.iter().any(|seen| seen == &key)
                {
                    continue;
                }
                let pat_allowed = !fetch_completion || message_timestamp(m) >= rule.created_at;
                let pat = pat_allowed && pattern_matches(rule, m);
                let thr = rule.track_threads && thread_matches(rule, m);
                if !pat && !thr {
                    continue;
                }
                push_bounded_unique(&mut rule.seen_ids, key.clone(), MAX_SEEN_IDS_PER_RULE);
                if rule.track_threads {
                    let _ = record_thread_links(rule, m);
                }
                rule.match_count = rule.match_count.saturating_add(1);
                if reason == MatchReason::Retroactive {
                    MatchReason::Retroactive
                } else if pat {
                    reason
                } else {
                    MatchReason::Thread
                }
            };
            let seq = allocate_seq(state);
            let Some(rule) = state.rules.get(rule_idx) else {
                continue;
            };
            let event = build_event(rule, m, seq, now, matched_reason);
            push_event(state, event.clone());
            emitted.push(event);
        }
    }
    emitted
}

/// Record newly fetched RFC 5322 thread links for already-matched messages without emitting events.
pub fn record_fetched_thread_links(state: &mut WatchState, mb: &Mailbox, ids: &[Id]) -> usize {
    let mut added = 0usize;
    for &msg_id in ids {
        let Some(m) = mb.message(msg_id) else {
            continue;
        };
        let key = dedup_key(mb, m);
        for rule in &mut state.rules {
            if rule.status == WatchStatus::Active && rule.track_threads && rule.seen_ids.iter().any(|seen| seen == &key) {
                added = added.saturating_add(record_thread_links(rule, m));
            }
        }
    }
    added
}

/// Retroactively evaluate recent messages for one rule, bounded by `limit` and `window_secs`.
pub fn evaluate_retroactive(
    state: &mut WatchState,
    mb: &Mailbox,
    rule_id: &str,
    now: Timestamp,
    limit: Option<usize>,
    window_secs: Option<i64>,
) -> Result<Vec<WatchEvent>, WatchError> {
    let Some(rule_idx) = state.rules.iter().position(|r| r.id == rule_id) else {
        return Err(WatchError::RuleNotFound(rule_id.to_string()));
    };
    let window = window_secs.unwrap_or(DEFAULT_RETROACTIVE_WINDOW_SECS);
    if window < 0 {
        return Err(WatchError::InvalidRetroactiveWindow("window_secs must be non-negative".into()));
    }
    let max_scan = limit.unwrap_or(DEFAULT_RETROACTIVE_LIMIT).min(MAX_RETROACTIVE_LIMIT);
    if max_scan == 0 {
        return Ok(Vec::new());
    }
    let Some(rule_ref) = state.rules.get(rule_idx) else {
        return Err(WatchError::RuleNotFound(rule_id.to_string()));
    };
    if rule_ref.status != WatchStatus::Active {
        return Ok(Vec::new());
    }

    let cutoff = now.saturating_sub(window);
    let mut candidates: Vec<(Timestamp, Id)> = mb
        .messages
        .values()
        .filter(|m| {
            let ts = message_timestamp(m);
            !m.draft && ts >= cutoff && account_matches(rule_ref, mb, m) && folder_matches(rule_ref, mb, m)
        })
        .map(|m| (message_timestamp(m), m.id))
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    candidates.truncate(max_scan);

    // Evaluate oldest-first within the selected newest-first slice so replies propagate from roots,
    // then emit events newest-first.
    let mut matched_positions = Vec::new();
    for pos in (0..candidates.len()).rev() {
        let Some(&(_, msg_id)) = candidates.get(pos) else {
            continue;
        };
        let Some(m) = mb.message(msg_id) else {
            continue;
        };
        let key = dedup_key(mb, m);
        let Some(rule) = state.rules.get_mut(rule_idx) else {
            break;
        };
        if rule.seen_ids.iter().any(|seen| seen == &key) {
            continue;
        }
        let pat = pattern_matches(rule, m);
        let thr = rule.track_threads && thread_matches(rule, m);
        if !pat && !thr {
            continue;
        }
        push_bounded_unique(&mut rule.seen_ids, key, MAX_SEEN_IDS_PER_RULE);
        if rule.track_threads {
            let _ = record_thread_links(rule, m);
        }
        rule.match_count = rule.match_count.saturating_add(1);
        matched_positions.push(pos);
    }

    matched_positions.reverse();
    let mut emitted = Vec::with_capacity(matched_positions.len());
    for pos in matched_positions {
        let Some(&(_, msg_id)) = candidates.get(pos) else {
            continue;
        };
        let Some(m) = mb.message(msg_id) else {
            continue;
        };
        let seq = allocate_seq(state);
        let Some(rule) = state.rules.get(rule_idx) else {
            break;
        };
        let event = build_event(rule, m, seq, now, MatchReason::Retroactive);
        push_event(state, event.clone());
        emitted.push(event);
    }
    Ok(emitted)
}

/// Query queued events with `seq > since`, optional `rule_id` filter, and optional `limit`.
pub fn query_events<'a>(state: &'a WatchState, since: Option<u64>, rule_id: Option<&str>, limit: Option<usize>) -> Vec<&'a WatchEvent> {
    let iter = state.events.iter().filter(|e| since.is_none_or(|cursor| e.seq > cursor) && rule_id.is_none_or(|id| e.rule_id == id));
    match limit {
        Some(n) => iter.take(n).collect(),
        None => iter.collect(),
    }
}

/// Acknowledge and remove all events with `seq <= up_to_seq`, returning the number removed.
pub fn ack_events(state: &mut WatchState, up_to_seq: u64) -> usize {
    let before = state.events.len();
    state.events.retain(|e| e.seq > up_to_seq);
    before.saturating_sub(state.events.len())
}

fn message_timestamp(m: &Message) -> Timestamp {
    if m.received != 0 { m.received } else { m.date }
}

fn account_matches(rule: &WatchRule, mb: &Mailbox, m: &Message) -> bool {
    match &rule.account {
        None => true,
        Some(WatchAccount::AccountId(aid)) => m.account == *aid,
        Some(WatchAccount::Email(want)) => {
            let want = want.trim();
            !want.is_empty() && mb.account(m.account).is_some_and(|a| a.email.eq_ignore_ascii_case(want))
        }
    }
}

fn folder_matches(rule: &WatchRule, mb: &Mailbox, m: &Message) -> bool {
    let Some(folder) = mb.folder(m.folder) else {
        return false;
    };
    match rule.folder {
        None => folder.kind == FolderKind::Inbox,
        Some(WatchFolder::Kind(want)) => folder.kind == want,
        Some(WatchFolder::Id(want_id)) => m.folder == want_id,
    }
}

fn pattern_matches(rule: &WatchRule, m: &Message) -> bool {
    let has_from = rule.from_contains.iter().any(|p| !p.is_empty());
    let has_subject = rule.subject_contains.iter().any(|p| !p.is_empty());
    if !has_from && !has_subject {
        return false;
    }
    let from_hit = || rule.from_contains.iter().filter(|p| !p.is_empty()).any(|p| contains_ci(&m.from.email, p) || contains_ci(&m.from.name, p));
    let subject_hit = || rule.subject_contains.iter().filter(|p| !p.is_empty()).any(|p| contains_ci(&m.subject, p));
    match rule.match_mode {
        WatchMatchMode::Any => (has_from && from_hit()) || (has_subject && subject_hit()),
        WatchMatchMode::All => (!has_from || from_hit()) && (!has_subject || subject_hit()),
    }
}

fn thread_matches(rule: &WatchRule, m: &Message) -> bool {
    if let Some(irt) = normalize_link_id(&m.in_reply_to)
        && rule.tracked_msg_ids.iter().any(|id| id == &irt)
    {
        return true;
    }
    let start = m.references.len().saturating_sub(MAX_REFERENCES);
    if let Some(refs) = m.references.get(start..)
        && refs.iter().filter_map(|r| normalize_link_id(r)).any(|norm| rule.tracked_msg_ids.iter().any(|id| id == &norm))
    {
        return true;
    }
    if let Some(srv) = &m.server {
        let tid = crate::sync::thread_id(&srv.thread);
        if !tid.is_empty() && rule.tracked_threads.iter().any(|(acct, t)| *acct == m.account && t == &tid) {
            return true;
        }
    }
    false
}

fn record_thread_links(rule: &mut WatchRule, m: &Message) -> usize {
    let mut added = 0usize;
    if let Some(mid) = normalize_link_id(&m.message_id)
        && push_bounded_unique(&mut rule.tracked_msg_ids, mid, MAX_THREAD_IDS_PER_RULE)
    {
        added = added.saturating_add(1);
    }
    if let Some(irt) = normalize_link_id(&m.in_reply_to)
        && push_bounded_unique(&mut rule.tracked_msg_ids, irt, MAX_THREAD_IDS_PER_RULE)
    {
        added = added.saturating_add(1);
    }
    let start = m.references.len().saturating_sub(MAX_REFERENCES);
    if let Some(refs) = m.references.get(start..) {
        for raw in refs {
            if let Some(norm) = normalize_link_id(raw)
                && push_bounded_unique(&mut rule.tracked_msg_ids, norm, MAX_THREAD_IDS_PER_RULE)
            {
                added = added.saturating_add(1);
            }
        }
    }
    if let Some(srv) = &m.server {
        let tid = crate::sync::thread_id(&srv.thread);
        if !tid.is_empty() && push_bounded_unique(&mut rule.tracked_threads, (m.account, tid), MAX_THREAD_IDS_PER_RULE) {
            added = added.saturating_add(1);
        }
    }
    added
}

fn push_bounded_unique<T: PartialEq>(deque: &mut VecDeque<T>, item: T, cap: usize) -> bool {
    if cap == 0 || deque.iter().any(|existing| *existing == item) {
        return false;
    }
    while deque.len() >= cap {
        deque.pop_front();
    }
    deque.push_back(item);
    true
}

fn allocate_seq(state: &mut WatchState) -> u64 {
    if state.next_seq == 0 {
        state.next_seq = 1;
    }
    let seq = state.next_seq;
    state.next_seq = state.next_seq.saturating_add(1);
    seq
}

fn push_event(state: &mut WatchState, event: WatchEvent) {
    while state.events.len() >= MAX_WATCH_EVENTS {
        state.events.pop_front();
        state.dropped_events = state.dropped_events.saturating_add(1);
    }
    state.events.push_back(event);
}

fn build_event(rule: &WatchRule, m: &Message, seq: u64, now: Timestamp, match_reason: MatchReason) -> WatchEvent {
    let (to_formatted, _) = format_list_capped(&m.to, MAX_EVENT_RECIPIENTS);
    let attachments: Vec<String> = m.listed_attachments().take(MAX_EVENT_ATTACHMENTS).map(|(_, att)| take_chars(&att.name, MAX_LABEL_LEN)).collect();
    WatchEvent {
        seq,
        rule_id: rule.id.clone(),
        matched_at: now,
        match_reason,
        message_id: m.id,
        account: m.account,
        folder: m.folder,
        rfc_message_id: take_chars(&m.message_id, MAX_LINK_ID),
        from: take_chars(&m.from.full(), MAX_LINK_ID),
        to: take_chars(&to_formatted, MAX_LINK_ID),
        subject: take_chars(&m.subject, MAX_LINK_ID),
        date: mailcraft_time::format_iso_utc(m.date),
        received: mailcraft_time::format_iso_utc(m.received),
        snippet: build_snippet(&m.shown_text()),
        attachments,
        export_md: None,
        export_eml: None,
        export_pending: rule.export_dir.is_some() && m.unfetched,
    }
}

fn build_snippet(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut pending_space = false;
    for ch in text.chars().take(MAX_SNIPPET_SCAN_CHARS) {
        if ch.is_whitespace() || ch.is_control() {
            if count > 0 {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if count + 1 >= MAX_SNIPPET_CHARS {
                break;
            }
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        if count >= MAX_SNIPPET_CHARS {
            break;
        }
        out.push(ch);
        count += 1;
    }
    out
}
