// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Owner-only desktop CLI flag validation (`--watch-export-dir`, `--watch-webhook-url`,
//! `--watch-webhook-allow-remote-https`) and `WatchWebhookSink` adapter backed by
//! `mailcraft_host::watch_webhook::WatchWebhookWorker` (D2 A, D3 A, D4 A).

use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use mailcraft_host::watch_webhook::{WatchWebhookWorker, WatchWebhookWorkerConfig};
use mailcraft_host::{SecretError, SecretStore, StoreTrouble, webhook_secret_key};
use mailcraft_model::watch::WatchEvent;
use mailcraft_net::webhook::{BackoffPolicy, WebhookConfig, validate_webhook_url};
use mailcraft_ui_egui::watch_wiring::WatchWebhookSink;
use zeroize::Zeroizing;

/// Environment variable holding an optional fallback HMAC-SHA256 secret for watch webhooks.
pub const WATCH_WEBHOOK_SECRET_ENV: &str = "OUROMAIL_WATCH_WEBHOOK_SECRET";

/// Validated owner-only desktop watch flags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchCliFlags {
    pub export_dir: Option<PathBuf>,
    pub webhook: Option<WebhookConfig>,
}

/// Strictly validate an owner-supplied `--watch-export-dir <DIR>` root: normalize trailing slashes
/// and `/.`, reject `..`, refuse symlinks and non-directories, and return its canonical path.
pub fn validate_watch_export_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--watch-export-dir must not be empty".to_string());
    }
    let path = Path::new(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("--watch-export-dir must not contain `..`".to_string());
    }
    let norm: PathBuf = path.components().collect();
    if norm.as_os_str().is_empty() {
        return Err("--watch-export-dir is invalid".to_string());
    }
    let meta = std::fs::symlink_metadata(&norm).map_err(|e| format!("--watch-export-dir {raw}: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err(format!("--watch-export-dir {raw}: must not be a symlink"));
    }
    if !meta.file_type().is_dir() {
        return Err(format!("--watch-export-dir {raw}: not a folder"));
    }
    std::fs::canonicalize(&norm).map_err(|e| format!("--watch-export-dir {raw}: {e}"))
}

/// Parse and validate owner-only desktop watch CLI flags.
pub fn parse_watch_cli_flags(export_dir: Option<&str>, webhook_url: Option<&str>, allow_remote_https: bool) -> Result<WatchCliFlags, String> {
    let export_dir = match export_dir {
        Some(raw) => Some(validate_watch_export_dir(raw)?),
        None => None,
    };
    let webhook = match webhook_url {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err("--watch-webhook-url must not be empty".to_string());
            }
            validate_webhook_url(trimmed, allow_remote_https).map_err(|e| format!("--watch-webhook-url is invalid: {e}"))?;
            Some(WebhookConfig { url: trimmed.to_string(), allow_remote_https })
        }
        None => None,
    };
    Ok(WatchCliFlags { export_dir, webhook })
}

struct FallbackSecret {
    expected_key: String,
    value: Mutex<Option<Zeroizing<String>>>,
}

impl FallbackSecret {
    fn new(expected_key: String, env_secret: Option<String>) -> Self {
        let cleaned = env_secret.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() { None } else { Some(Zeroizing::new(trimmed.to_string())) }
        });
        Self { expected_key, value: Mutex::new(cleaned) }
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.value.lock() {
            *guard = None;
        }
    }

    fn get_for(&self, key: &str) -> Option<String> {
        if key != self.expected_key {
            return None;
        }
        self.value.lock().ok().and_then(|g| g.as_ref().map(|s| s.as_str().to_string()))
    }
}

struct EnvFallbackStore {
    primary: Option<Arc<dyn SecretStore>>,
    fallback: Arc<FallbackSecret>,
}

impl SecretStore for EnvFallbackStore {
    fn get(&self, key: &str) -> Option<String> {
        if let Some(primary) = self.primary.as_ref()
            && let Some(val) = primary.get(key)
            && !val.trim().is_empty()
        {
            return Some(val);
        }
        self.fallback.get_for(key)
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        match self.primary.as_ref() {
            Some(primary) => primary.set(key, secret),
            None => Err(SecretError::Refused),
        }
    }

    fn delete(&self, key: &str) {
        if let Some(primary) = self.primary.as_ref() {
            primary.delete(key);
        }
        if key == self.fallback.expected_key {
            self.fallback.clear();
        }
    }

    fn take_trouble(&self) -> Option<StoreTrouble> {
        self.primary.as_ref().and_then(|p| p.take_trouble())
    }
}

/// Desktop adapter bridging [`WatchWebhookSink`] to [`WatchWebhookWorker`].
pub struct DesktopWatchWebhook {
    worker: Mutex<Option<WatchWebhookWorker>>,
    secret_key: Option<String>,
    fallback: Arc<FallbackSecret>,
}

impl fmt::Debug for DesktopWatchWebhook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DesktopWatchWebhook")
            .field("running", &self.worker.lock().ok().is_some_and(|g| g.is_some()))
            .field("has_secret_key", &self.secret_key.is_some())
            .finish()
    }
}

impl DesktopWatchWebhook {
    /// Start the background watch webhook worker using `secrets` (`OsStore`) with optional
    /// owner env fallback (`OUROMAIL_WATCH_WEBHOOK_SECRET`).
    pub fn start(config: WebhookConfig, secrets: Option<Arc<dyn SecretStore>>, opening: u64, offline: bool) -> Result<Arc<Self>, String> {
        let env_secret = std::env::var(WATCH_WEBHOOK_SECRET_ENV).ok();
        Self::start_inner(config, secrets, env_secret, opening, offline, BackoffPolicy::default())
    }

    #[cfg(test)]
    pub(crate) fn start_with_env_and_backoff(
        config: WebhookConfig,
        secrets: Option<Arc<dyn SecretStore>>,
        env_secret: Option<String>,
        opening: u64,
        offline: bool,
        backoff: BackoffPolicy,
    ) -> Result<Arc<Self>, String> {
        Self::start_inner(config, secrets, env_secret, opening, offline, backoff)
    }

    fn start_inner(
        config: WebhookConfig,
        secrets: Option<Arc<dyn SecretStore>>,
        env_secret: Option<String>,
        opening: u64,
        offline: bool,
        backoff: BackoffPolicy,
    ) -> Result<Arc<Self>, String> {
        let validated = config.validate().map_err(|e| format!("watch webhook URL is invalid: {e}"))?;
        let origin = validated.origin();
        let secret_key = webhook_secret_key(&origin).ok_or_else(|| "watch webhook origin cannot form a keyring key".to_string())?;
        let fallback = Arc::new(FallbackSecret::new(secret_key.clone(), env_secret));
        let wrapped_store: Arc<dyn SecretStore> = Arc::new(EnvFallbackStore { primary: secrets, fallback: Arc::clone(&fallback) });
        let worker = WatchWebhookWorker::start(
            WatchWebhookWorkerConfig { webhook: config, secret_override: None, opening, offline, backoff },
            Some(wrapped_store),
        )
        .map_err(|e| format!("could not start watch webhook worker: {e}"))?;
        Ok(Arc::new(Self { worker: Mutex::new(Some(worker)), secret_key: Some(secret_key), fallback }))
    }
}

impl WatchWebhookSink for DesktopWatchWebhook {
    fn enqueue(&self, opening: u64, event: WatchEvent) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            let _ = worker.enqueue(opening, event);
        }
    }

    fn set_opening(&self, opening: u64) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.set_opening(opening);
        }
    }

    fn set_offline(&self, offline: bool) {
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.set_offline(offline);
        }
    }

    fn mark_data_removed(&self) {
        self.fallback.clear();
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.mark_data_removed();
        }
    }

    fn secret_key(&self) -> Option<String> {
        self.secret_key.clone()
    }

    fn shutdown(&self) {
        self.fallback.clear();
        let taken = self.worker.lock().ok().and_then(|mut g| g.take());
        if let Some(mut worker) = taken {
            worker.shutdown();
        }
    }
}

impl Drop for DesktopWatchWebhook {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
#[path = "watch_webhook_tests.rs"]
mod tests;
