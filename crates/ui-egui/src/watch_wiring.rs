// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Watch-rule webhook sink, export-root wiring, and lifecycle hooks (`opening`, `Work Offline`,
//! `ui.removeAllData`, and deferred fetch prioritization). WASM-safe by design.

use mailcraft_engine::sync_driver::FETCH_BATCH;
use mailcraft_host::WEBHOOK_SECRET_PREFIX;
use mailcraft_model::Id;
use mailcraft_model::watch::{MAX_WATCH_EVENTS, WatchEvent};

use crate::MailApp;

/// Host sink for delivering matched watch events to a background webhook worker
/// (`crate::Services::watch_webhook`).
///
/// Native hosts (e.g. `apps/mailcraft`) implement this over
/// `mailcraft_host::watch_webhook::WatchWebhookWorker` while `mailcraft-ui-egui` stays WASM-safe.
/// Endpoint URLs and HMAC secrets are strictly owner-only (D2 A, D3 A) and must never appear in
/// `ui.inspect` or be writable by agents.
pub trait WatchWebhookSink: Send + Sync {
    /// Enqueue one matched watch event stamped with the active mailbox `opening`.
    fn enqueue(&self, opening: u64, event: WatchEvent);
    /// Notify the sink that the active mailbox opening changed (drops stale queued/in-flight jobs).
    fn set_opening(&self, opening: u64);
    /// Pause (`true`) or resume (`false`) webhook HTTP delivery for `Work Offline` (D3 A).
    fn set_offline(&self, offline: bool);
    /// Permanently cancel deliveries, clear the queue, and refuse future work on `Remove data`.
    fn mark_data_removed(&self);
    /// Optional origin-bound keyring key (`watch-webhook-hmac:<origin>`) configured for this sink,
    /// used only internally so `ui.removeAllData` forgets it from `Services::secrets`.
    fn secret_key(&self) -> Option<String> {
        None
    }
    /// Cleanly shut down any background delivery thread on app exit.
    fn shutdown(&self) {}
}

impl MailApp {
    /// Drain `session.take_watch_outbox()` into `services.watch_webhook` and enqueue
    /// `session.take_watch_fetch_wanted()` into priority MIME fetching (D4 A).
    ///
    /// After `Remove data` (`self.data_removed`), all pending outbox events and fetch requests
    /// are drained and discarded without enqueuing or starting any fetch.
    pub(crate) fn drain_watch_outbox(&mut self) {
        if self.data_removed {
            let _ = self.session.take_watch_outbox();
            let _ = self.session.take_watch_fetch_wanted();
            self.watch_fetch_queue.clear();
            return;
        }
        let events = self.session.take_watch_outbox();
        if !events.is_empty()
            && let Some(sink) = self.services.watch_webhook.as_ref()
        {
            let opening = self.session.openings();
            for event in events {
                sink.enqueue(opening, event);
            }
        }
        let wanted = self.session.take_watch_fetch_wanted();
        if !wanted.is_empty() {
            for id in wanted {
                if !self.watch_fetch_queue.contains(&id) {
                    while self.watch_fetch_queue.len() >= MAX_WATCH_EVENTS {
                        let _ = self.watch_fetch_queue.pop_front();
                    }
                    self.watch_fetch_queue.push_back(id);
                }
            }
            self.session.driver.fetch.wake();
            self.drive_watch_fetch();
        }
    }

    /// Drive prioritized MIME fetches for unfetched watch-matched messages without interrupting
    /// an active owner fetch.
    pub(crate) fn drive_watch_fetch(&mut self) {
        if self.data_removed {
            self.watch_fetch_queue.clear();
            return;
        }
        if self.offline() {
            return;
        }
        self.watch_fetch_queue.retain(|id| self.session.mailbox.message(*id).is_some_and(|m| m.unfetched && m.server.is_some()));
        if self.watch_fetch_queue.is_empty() || self.fetching.is_now_busy() {
            return;
        }
        let target_account: Option<Id> = self.watch_fetch_queue.iter().find_map(|id| {
            let account = self.session.mailbox.message(*id)?.account;
            self.can_fetch_watch_account(account).then_some(account)
        });
        let Some(account) = target_account else {
            return;
        };
        let batch: Vec<Id> = self
            .watch_fetch_queue
            .iter()
            .copied()
            .filter(|id| self.session.mailbox.message(*id).is_some_and(|m| m.account == account))
            .take(FETCH_BATCH)
            .collect();
        if batch.is_empty() {
            return;
        }
        if self.fetch_now(account, &batch) {
            self.watch_fetching = true;
            self.watch_fetch_queue.retain(|id| !batch.contains(id));
        }
    }

    /// Synchronize the webhook sink's `Work Offline` state with `self.offline()`.
    pub(crate) fn sync_watch_webhook_offline(&self) {
        if let Some(sink) = self.services.watch_webhook.as_ref() {
            sink.set_offline(self.offline());
        }
    }

    /// Notify the webhook sink and clear queued watch fetches when the active mailbox changes.
    pub(crate) fn on_watch_opening_changed(&mut self, opening: u64) {
        self.watch_fetching = false;
        self.watch_fetch_queue.clear();
        if let Some(sink) = self.services.watch_webhook.as_ref() {
            sink.set_opening(opening);
        }
    }

    /// Register any configured `watch-webhook-hmac:<origin>` keyring key in
    /// `watch_webhook_secret_keys` so future `ui.removeAllData` runs remove it even when started
    /// without the webhook flag, while keeping it isolated from `ui.rememberSignIn`.
    pub(crate) fn register_watch_webhook_secret_key(&mut self) {
        if let Some(key) = self.active_watch_webhook_secret_key()
            && self.ui.watch_webhook_secret_keys.len() < 1000
            && !self.ui.watch_webhook_secret_keys.contains(&key)
        {
            self.ui.watch_webhook_secret_keys.push(key);
        }
    }

    /// Move any legacy `watch-webhook-hmac:*` entries out of `remembered_keys` into
    /// `watch_webhook_secret_keys` and sanitize the dedicated list.
    pub(crate) fn migrate_watch_webhook_secret_keys(&mut self) {
        let mut kept_remembered = Vec::with_capacity(self.ui.remembered_keys.len());
        for key in std::mem::take(&mut self.ui.remembered_keys) {
            if key.starts_with(WEBHOOK_SECRET_PREFIX) {
                if self.ui.watch_webhook_secret_keys.len() < 1000 && !self.ui.watch_webhook_secret_keys.contains(&key) {
                    self.ui.watch_webhook_secret_keys.push(key);
                }
            } else {
                kept_remembered.push(key);
            }
        }
        self.ui.remembered_keys = kept_remembered;
        self.ui.watch_webhook_secret_keys.retain(|k| k.starts_with(WEBHOOK_SECRET_PREFIX));
        self.ui.watch_webhook_secret_keys.truncate(1000);
    }

    /// Delete every `watch-webhook-hmac:*` entry registered for this app (previously configured
    /// origins and the active webhook sink origin) from `Services::secrets`.
    ///
    /// Invoked exclusively from `ui.removeAllData` (`Access::Never`), never from
    /// `ui.rememberSignIn` (`Class::Accounts`), matching `security::forget_imported`.
    pub(crate) fn forget_watch_webhook_secrets(&mut self) -> Vec<String> {
        self.migrate_watch_webhook_secret_keys();
        let mut keys: Vec<String> = std::mem::take(&mut self.ui.watch_webhook_secret_keys);
        if let Some(watch_key) = self.active_watch_webhook_secret_key() {
            keys.push(watch_key);
        }
        keys.retain(|k| k.starts_with(WEBHOOK_SECRET_PREFIX));
        keys.sort();
        keys.dedup();
        let Some(store) = &self.services.secrets else { return Vec::new() };
        let mut left = Vec::new();
        for key in keys {
            store.delete(&key);
            if store.get(&key).is_some() {
                left.push(key);
            }
        }
        self.ui.watch_webhook_secret_keys = left.clone();
        left
    }

    /// Active origin-bound keyring key for the configured webhook sink, validated against
    /// [`WEBHOOK_SECRET_PREFIX`].
    pub(crate) fn active_watch_webhook_secret_key(&self) -> Option<String> {
        self.services.watch_webhook.as_ref().and_then(|s| s.secret_key()).filter(|k| k.starts_with(WEBHOOK_SECRET_PREFIX))
    }

    /// Stop webhook delivery, discard pending queues, and clear in-memory watch state on
    /// `ui.removeAllData`.
    pub(crate) fn remove_watch_for_data_removal(&mut self) {
        self.watch_fetching = false;
        self.fetching.forget();
        if let Some(sink) = self.services.watch_webhook.as_ref() {
            sink.mark_data_removed();
        }
        self.watch_fetch_queue.clear();
        let _ = self.session.take_watch_outbox();
        let _ = self.session.take_watch_fetch_wanted();
        self.session.clear_watch_for_removal();
        self.services.watch_export_root = None;
    }

    /// Cleanly shut down the background watch webhook worker on desktop exit.
    pub fn shutdown_watch_webhook(&self) {
        if let Some(sink) = self.services.watch_webhook.as_ref() {
            sink.shutdown();
        }
    }
}

#[cfg(test)]
#[path = "watch_wiring_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "watch_wiring_r2_tests.rs"]
mod r2_tests;
