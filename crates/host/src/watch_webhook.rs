// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Non-blocking background watch webhook worker with origin-bound secret lookup.
//!
//! Enforces D3 A and D7 A:
//! - Single bounded FIFO queue (`MAX_WEBHOOK_QUEUE = 256`, drops oldest on overflow, never blocks
//!   mail sync or the UI thread).
//! - Opening-stamped items: `set_opening` drops stale-mailbox items immediately.
//! - `Work Offline` pause/resume via `set_offline`.
//! - `Remove data` wipe guard via `mark_data_removed` (cancels, clears queue, refuses future work).
//! - Fail-closed HMAC secret lookup per delivery from `SecretStore` under
//!   `watch-webhook-hmac:<origin>` (or explicit CLI override); never sends an unsigned request.

/// Maximum queued webhook deliveries per worker before oldest events are dropped (D7 A).
pub const MAX_WEBHOOK_QUEUE: usize = 256;

/// Non-sensitive delivery counters and last error class for [`WatchWebhookWorker`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebhookWorkerStats {
    pub sent: u64,
    pub failed: u64,
    pub dropped: u64,
    pub queued: usize,
    pub last_error_kind: Option<&'static str>,
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::collections::VecDeque;
    use std::fmt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use mailcraft_model::watch::WatchEvent;
    use mailcraft_net::webhook::{BackoffPolicy, DeliveryError, WebhookConfig, WebhookSecret, deliver_with_backoff_wait};

    use crate::SecretStore;
    use crate::secrets::webhook_secret_key;
    use crate::watch_webhook::{MAX_WEBHOOK_QUEUE, WebhookWorkerStats};

    /// Configuration for starting a [`WatchWebhookWorker`].
    ///
    /// [`fmt::Debug`] never prints secrets or raw endpoint URLs.
    pub struct WatchWebhookWorkerConfig {
        pub webhook: WebhookConfig,
        pub secret_override: Option<WebhookSecret>,
        pub opening: u64,
        pub offline: bool,
        pub backoff: BackoffPolicy,
    }

    impl fmt::Debug for WatchWebhookWorkerConfig {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("WatchWebhookWorkerConfig")
                .field("allow_remote_https", &self.webhook.allow_remote_https)
                .field("has_secret_override", &self.secret_override.is_some())
                .field("opening", &self.opening)
                .field("offline", &self.offline)
                .finish()
        }
    }

    struct QueuedWebhook {
        opening: u64,
        event: WatchEvent,
    }

    struct WorkerState {
        queue: VecDeque<QueuedWebhook>,
        current_opening: u64,
        in_flight_opening: Option<u64>,
        offline: bool,
        data_removed: bool,
        stopped: bool,
        sent: u64,
        failed: u64,
        dropped: u64,
        last_error_kind: Option<&'static str>,
    }

    struct Shared {
        state: Mutex<WorkerState>,
        condvar: Condvar,
        shutdown_cancel: AtomicBool,
        delivery_cancel: AtomicBool,
        #[cfg(test)]
        on_pop_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    }

    /// Background thread that delivers signed watch webhooks without blocking sync or UI.
    pub struct WatchWebhookWorker {
        shared: Arc<Shared>,
        handle: Option<JoinHandle<()>>,
    }

    impl fmt::Debug for WatchWebhookWorker {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let stats = self.stats();
            f.debug_struct("WatchWebhookWorker")
                .field("sent", &stats.sent)
                .field("failed", &stats.failed)
                .field("dropped", &stats.dropped)
                .field("queued", &stats.queued)
                .field("last_error_kind", &stats.last_error_kind)
                .field("running", &self.handle.is_some())
                .finish()
        }
    }

    impl WatchWebhookWorker {
        /// Spawn the `"ouromail-watch-webhook"` background delivery thread.
        pub fn start(config: WatchWebhookWorkerConfig, secrets: Option<Arc<dyn SecretStore>>) -> std::io::Result<Self> {
            Self::start_inner(
                config,
                secrets,
                #[cfg(test)]
                None,
            )
        }

        #[cfg(test)]
        pub(crate) fn start_with_pop_hook(
            config: WatchWebhookWorkerConfig,
            secrets: Option<Arc<dyn SecretStore>>,
            on_pop_hook: Arc<dyn Fn() + Send + Sync>,
        ) -> std::io::Result<Self> {
            Self::start_inner(config, secrets, Some(on_pop_hook))
        }

        fn start_inner(
            config: WatchWebhookWorkerConfig,
            secrets: Option<Arc<dyn SecretStore>>,
            #[cfg(test)] on_pop_hook: Option<Arc<dyn Fn() + Send + Sync>>,
        ) -> std::io::Result<Self> {
            let shared = Arc::new(Shared {
                state: Mutex::new(WorkerState {
                    queue: VecDeque::new(),
                    current_opening: config.opening,
                    in_flight_opening: None,
                    offline: config.offline,
                    data_removed: false,
                    stopped: false,
                    sent: 0,
                    failed: 0,
                    dropped: 0,
                    last_error_kind: None,
                }),
                condvar: Condvar::new(),
                shutdown_cancel: AtomicBool::new(false),
                delivery_cancel: AtomicBool::new(false),
                #[cfg(test)]
                on_pop_hook,
            });
            let shared_worker = Arc::clone(&shared);
            let handle = thread::Builder::new().name("ouromail-watch-webhook".into()).spawn(move || {
                worker_loop(&shared_worker, &config, secrets.as_deref());
            })?;
            Ok(Self { shared, handle: Some(handle) })
        }

        /// Enqueue a watch match stamped with `opening`. Never blocks.
        ///
        /// Returns `false` if the worker is stopped, `data_removed` is set, or `opening` does not
        /// match the active mailbox opening. Drops oldest queued items when at [`MAX_WEBHOOK_QUEUE`].
        pub fn enqueue(&self, opening: u64, event: WatchEvent) -> bool {
            let mut state = match self.shared.state.lock() {
                Ok(guard) => guard,
                Err(_) => return false,
            };
            if state.stopped || state.data_removed || opening != state.current_opening {
                return false;
            }
            while state.queue.len() >= MAX_WEBHOOK_QUEUE {
                let _ = state.queue.pop_front();
                state.dropped = state.dropped.saturating_add(1);
            }
            state.queue.push_back(QueuedWebhook { opening, event });
            self.shared.condvar.notify_one();
            true
        }

        /// Update the active mailbox opening and immediately drop any queued items from older openings.
        pub fn set_opening(&self, opening: u64) {
            if let Ok(mut state) = self.shared.state.lock() {
                state.current_opening = opening;
                state.queue.retain(|item| item.opening == opening);
                if state.in_flight_opening.is_some_and(|active| active != opening) {
                    self.shared.delivery_cancel.store(true, Ordering::SeqCst);
                }
                self.shared.condvar.notify_all();
            }
        }

        /// Pause (`true`) or resume (`false`) webhook HTTP delivery for `Work Offline` (D3 A).
        pub fn set_offline(&self, offline: bool) {
            if let Ok(mut state) = self.shared.state.lock() {
                state.offline = offline;
                self.shared.condvar.notify_all();
            }
        }

        /// Permanently cancel deliveries and clear the queue on `Remove data`.
        pub fn mark_data_removed(&self) {
            self.shared.shutdown_cancel.store(true, Ordering::SeqCst);
            self.shared.delivery_cancel.store(true, Ordering::SeqCst);
            if let Ok(mut state) = self.shared.state.lock() {
                state.data_removed = true;
                state.queue.clear();
                self.shared.shutdown_cancel.store(true, Ordering::SeqCst);
                self.shared.delivery_cancel.store(true, Ordering::SeqCst);
                self.shared.condvar.notify_all();
            }
        }

        /// Non-sensitive delivery counters snapshot.
        pub fn stats(&self) -> WebhookWorkerStats {
            match self.shared.state.lock() {
                Ok(state) => WebhookWorkerStats {
                    sent: state.sent,
                    failed: state.failed,
                    dropped: state.dropped,
                    queued: state.queue.len(),
                    last_error_kind: state.last_error_kind,
                },
                Err(_) => WebhookWorkerStats::default(),
            }
        }

        /// Stop the worker, cancel any in-flight backoff or I/O, and join the background thread.
        pub fn shutdown(&mut self) {
            self.shared.shutdown_cancel.store(true, Ordering::SeqCst);
            self.shared.delivery_cancel.store(true, Ordering::SeqCst);
            if let Ok(mut state) = self.shared.state.lock() {
                state.stopped = true;
                self.shared.shutdown_cancel.store(true, Ordering::SeqCst);
                self.shared.delivery_cancel.store(true, Ordering::SeqCst);
                self.shared.condvar.notify_all();
            }
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    impl Drop for WatchWebhookWorker {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    fn resolve_secret(config: &WatchWebhookWorkerConfig, secrets: Option<&dyn SecretStore>) -> Result<WebhookSecret, DeliveryError> {
        let origin = config.webhook.origin()?;
        if let Some(ref secret) = config.secret_override {
            return Ok(secret.clone());
        }
        let store = secrets.ok_or(DeliveryError::MissingSecret)?;
        let key = webhook_secret_key(&origin).ok_or(DeliveryError::InvalidUrl("origin cannot form secret key"))?;
        let raw = store.get(&key).ok_or(DeliveryError::MissingSecret)?;
        WebhookSecret::from_string(raw)
    }

    fn wait_backoff_or_offline(shared: &Shared, item_opening: u64, delay: Duration) -> bool {
        let mut state = match shared.state.lock() {
            Ok(guard) => guard,
            Err(_) => return false,
        };
        let deadline = Instant::now().checked_add(delay);
        loop {
            if state.stopped
                || state.data_removed
                || state.current_opening != item_opening
                || shared.shutdown_cancel.load(Ordering::SeqCst)
                || shared.delivery_cancel.load(Ordering::SeqCst)
            {
                return false;
            }
            if state.offline {
                state = match shared.condvar.wait(state) {
                    Ok(guard) => guard,
                    Err(_) => return false,
                };
                continue;
            }
            let Some(deadline) = deadline else {
                state = match shared.condvar.wait(state) {
                    Ok(guard) => guard,
                    Err(_) => return false,
                };
                continue;
            };
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            let (guard, _) = match shared.condvar.wait_timeout(state, left) {
                Ok(pair) => pair,
                Err(_) => return false,
            };
            state = guard;
        }
    }

    fn worker_loop(shared: &Shared, config: &WatchWebhookWorkerConfig, secrets: Option<&dyn SecretStore>) {
        loop {
            let item = {
                let mut state = match shared.state.lock() {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
                loop {
                    if state.stopped || state.data_removed || shared.shutdown_cancel.load(Ordering::SeqCst) {
                        state.in_flight_opening = None;
                        return;
                    }
                    if state.offline || state.queue.is_empty() {
                        state.in_flight_opening = None;
                        state = match shared.condvar.wait(state) {
                            Ok(guard) => guard,
                            Err(_) => return,
                        };
                        continue;
                    }
                    if let Some(next) = state.queue.pop_front() {
                        if next.opening != state.current_opening {
                            continue;
                        }
                        #[cfg(test)]
                        if let Some(ref hook) = shared.on_pop_hook {
                            hook();
                        }
                        if state.stopped || state.data_removed || shared.shutdown_cancel.load(Ordering::SeqCst) {
                            state.in_flight_opening = None;
                            return;
                        }
                        state.in_flight_opening = Some(next.opening);
                        shared.delivery_cancel.store(false, Ordering::SeqCst);
                        if shared.shutdown_cancel.load(Ordering::SeqCst) {
                            shared.delivery_cancel.store(true, Ordering::SeqCst);
                            state.in_flight_opening = None;
                            return;
                        }
                        break next;
                    }
                }
            };

            let outcome = if shared.shutdown_cancel.load(Ordering::SeqCst) || shared.delivery_cancel.load(Ordering::SeqCst) {
                Err(DeliveryError::Cancelled)
            } else {
                match resolve_secret(config, secrets) {
                    Ok(secret) => {
                        if shared.shutdown_cancel.load(Ordering::SeqCst) || shared.delivery_cancel.load(Ordering::SeqCst) {
                            Err(DeliveryError::Cancelled)
                        } else {
                            deliver_with_backoff_wait(&config.webhook, &secret, &item.event, &config.backoff, &shared.delivery_cancel, |delay| {
                                wait_backoff_or_offline(shared, item.opening, delay)
                            })
                        }
                    }
                    Err(err) => Err(err),
                }
            };

            if let Ok(mut state) = shared.state.lock() {
                state.in_flight_opening = None;
                match outcome {
                    Ok(()) => {
                        state.sent = state.sent.saturating_add(1);
                    }
                    Err(DeliveryError::Cancelled)
                        if state.stopped
                            || state.data_removed
                            || state.current_opening != item.opening
                            || shared.shutdown_cancel.load(Ordering::SeqCst) => {}
                    Err(err) => {
                        state.failed = state.failed.saturating_add(1);
                        state.last_error_kind = Some(err.kind());
                        log::warn!("watch webhook delivery failed: rule={} seq={} kind={}", item.event.rule_id, item.event.seq, err.kind());
                    }
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{WatchWebhookWorker, WatchWebhookWorkerConfig};

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Default)]
pub struct WatchWebhookWorker;

#[cfg(target_arch = "wasm32")]
impl WatchWebhookWorker {
    pub fn enqueue(&self, _opening: u64, _event: mailcraft_model::watch::WatchEvent) -> bool {
        false
    }

    pub fn set_opening(&self, _opening: u64) {}

    pub fn set_offline(&self, _offline: bool) {}

    pub fn mark_data_removed(&self) {}

    pub fn stats(&self) -> WebhookWorkerStats {
        WebhookWorkerStats::default()
    }

    pub fn shutdown(&mut self) {}
}
