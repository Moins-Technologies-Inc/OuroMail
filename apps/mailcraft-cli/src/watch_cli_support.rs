// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Owner-only CLI watch export-root validation, webhook configuration, and post-sync delivery.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;

use mailcraft_engine::Session;
use mailcraft_net::webhook::{BackoffPolicy, WebhookConfig, WebhookSecret, deliver_with_backoff, validate_webhook_url};
use serde_json::{Value, json};

use crate::{Failure, arg_value};

pub(crate) const WATCH_WEBHOOK_SECRET_ENV: &str = "OUROMAIL_WATCH_WEBHOOK_SECRET";

pub(crate) struct CliWatchWebhook {
    pub(crate) config: WebhookConfig,
    pub(crate) secret: Option<WebhookSecret>,
}

/// Validate an owner-supplied `--watch-export-dir <DIR>` root: normalize trailing slashes and
/// `/.`, reject `..`, refuse symlinks and non-directories, and return its canonical path.
pub(crate) fn validate_watch_export_dir(cmd: &str, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{cmd}: --watch-export-dir must not be empty"));
    }
    let path = Path::new(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{cmd}: --watch-export-dir must not contain `..`"));
    }
    let norm: PathBuf = path.components().collect();
    if norm.as_os_str().is_empty() {
        return Err(format!("{cmd}: --watch-export-dir is invalid"));
    }
    let meta = std::fs::symlink_metadata(&norm).map_err(|e| format!("{cmd}: --watch-export-dir {raw}: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{cmd}: --watch-export-dir {raw}: must not be a symlink"));
    }
    if !meta.file_type().is_dir() {
        return Err(format!("{cmd}: --watch-export-dir {raw}: not a folder"));
    }
    std::fs::canonicalize(&norm).map_err(|e| format!("{cmd}: --watch-export-dir {raw}: {e}"))
}

pub(crate) fn configure_cli_watch_webhook(url: &str, allow_remote_https: bool) -> Result<CliWatchWebhook, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("sync: --watch-webhook-url must not be empty".to_string());
    }
    validate_webhook_url(trimmed, allow_remote_https).map_err(|e| format!("sync: --watch-webhook-url is invalid: {e}"))?;
    let secret = match std::env::var(WATCH_WEBHOOK_SECRET_ENV) {
        Ok(raw) => match WebhookSecret::from_string(raw.trim().to_string()) {
            Ok(secret) => Some(secret),
            Err(_) => {
                eprintln!("sync: warning: {WATCH_WEBHOOK_SECRET_ENV} is empty; refusing to send unsigned watch webhooks");
                None
            }
        },
        Err(_) => {
            eprintln!("sync: warning: {WATCH_WEBHOOK_SECRET_ENV} is not set; refusing to send unsigned watch webhooks");
            None
        }
    };
    Ok(CliWatchWebhook { config: WebhookConfig { url: trimmed.to_string(), allow_remote_https }, secret })
}

/// Resolve optional owner-supplied watch export root and webhook configuration for `sync`.
pub(crate) fn resolve_sync_watch_options(rest: &[String]) -> Result<(Option<PathBuf>, Option<CliWatchWebhook>), String> {
    let allow_remote_https = rest.iter().any(|a| a == "--watch-webhook-allow-remote-https");
    let watch_webhook = match arg_value(rest, "--watch-webhook-url") {
        Some(url) => Some(configure_cli_watch_webhook(&url, allow_remote_https)?),
        None => None,
    };
    let watch_export_root = match arg_value(rest, "--watch-export-dir") {
        Some(dir) => Some(validate_watch_export_dir("sync", &dir)?),
        None => None,
    };
    Ok((watch_export_root, watch_webhook))
}

/// Validate `--watch-export-dir` for `mcp` (strictly forbidden when bridged via `--connect`).
pub(crate) fn resolve_mcp_watch_export_root(rest: &[String], connected: bool) -> Result<Option<PathBuf>, String> {
    let Some(dir) = arg_value(rest, "--watch-export-dir") else {
        return Ok(None);
    };
    if connected {
        return Err("mcp: --watch-export-dir is for headless mode only (the desktop app owns its own export folder)".to_string());
    }
    validate_watch_export_dir("mcp", &dir).map(Some)
}

/// Persist `<mailbox>.watch.json` and the mailbox after a sync run, deliver any drained watch
/// events to the owner-configured webhook (failing closed when the HMAC secret is missing),
/// surface any non-fatal watch warning on stderr, and attach summary counts to JSON output.
pub(crate) fn finish_sync(s: &mut Session, path: &str, mut applied: Value, watch_webhook: Option<&CliWatchWebhook>) -> Result<Value, Failure> {
    let outbox = s.take_watch_outbox();
    let watch_matches = outbox.len();
    s.save_watch_if_dirty().map_err(|e| format!("sync: could not save watch rules sidecar: {e}"))?;
    s.run("file.save", &json!({"path": path}))?;
    if let Some(obj) = applied.as_object_mut() {
        obj.insert("watchMatches".into(), json!(watch_matches));
    }
    if let Some(wh) = watch_webhook {
        let mut sent: u64 = 0;
        let mut failed: u64 = 0;
        if !outbox.is_empty() {
            if s.prefs.offline {
                eprintln!("sync: warning: Work Offline is active; skipping {} watch webhook deliveries", outbox.len());
            } else if let Some(secret) = wh.secret.as_ref() {
                let policy = BackoffPolicy::default();
                let cancel = AtomicBool::new(false);
                for event in &outbox {
                    match deliver_with_backoff(&wh.config, secret, event, &policy, &cancel) {
                        Ok(()) => sent = sent.saturating_add(1),
                        Err(err) => {
                            failed = failed.saturating_add(1);
                            eprintln!("sync: warning: watch webhook delivery failed for rule {} seq {} ({})", event.rule_id, event.seq, err.kind());
                        }
                    }
                }
            } else {
                // Fail closed: never send unsigned webhooks.
                failed = u64::try_from(outbox.len()).unwrap_or(u64::MAX);
            }
        }
        if let Some(obj) = applied.as_object_mut() {
            obj.insert("webhookSent".into(), json!(sent));
            obj.insert("webhookFailed".into(), json!(failed));
        }
    }
    if let Some(warn) = s.watch_warning() {
        eprintln!("sync: warning: {warn}");
    }
    Ok(applied)
}
