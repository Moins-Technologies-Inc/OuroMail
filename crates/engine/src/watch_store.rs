// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Per-mailbox `<mailbox>.watch.json` sidecar persistence (D1 A).
//!
//! Watch rules and event cursors live beside `<mailbox>` (same convention as `<mailbox>.words`)
//! rather than inside `Mailbox`, keeping Format-4 `REST` records clean and isolating `seen_ids`
//! and `events` from `edit.undo`. On WASM targets, watch state remains in-memory only.

use std::path::{Path, PathBuf};

use mailcraft_model::watch::WatchState;

/// Maximum sidecar size read or written (16 MiB).
pub const MAX_WATCH_FILE_BYTES: u64 = 16 << 20;

/// Sidecar file path beside `mailbox_path`: `<mailbox>.watch.json`.
pub fn watch_file(mailbox_path: &Path) -> PathBuf {
    #[cfg(not(target_arch = "wasm32"))]
    let base = crate::store::resolve(mailbox_path);
    #[cfg(target_arch = "wasm32")]
    let base = mailbox_path.to_path_buf();

    let mut name = base.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".watch.json");
    base.with_file_name(name)
}

/// Load and repair the watch sidecar beside `mailbox_path`.
///
/// Missing file returns `(WatchState::default(), None)`. Corrupt or oversized regular-file
/// sidecars are best-effort renamed aside to `<file>.damaged-<unix_ts>` and reset to empty state
/// with a non-fatal warning. Symlinks, directories, FIFOs, and non-regular files are ignored and
/// reset to empty without renaming.
pub fn load_watch_sidecar(mailbox_path: &Path) -> (WatchState, Option<String>) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = mailbox_path;
        (WatchState::default(), None)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        load_native(mailbox_path)
    }
}

/// Atomically persist `state` to `<mailbox>.watch.json` via [`crate::store::write_atomic`].
pub fn save_watch_sidecar(mailbox_path: &Path, state: &WatchState) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (mailbox_path, state);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        save_native(mailbox_path, state)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn load_native(mailbox_path: &Path) -> (WatchState, Option<String>) {
    use std::io::ErrorKind;

    use crate::io::{ReadError, read_regular_file_capped};

    let path = watch_file(mailbox_path);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return (WatchState::default(), None),
        Err(e) => {
            log::warn!("watch sidecar metadata error ({}); starting empty", e.kind());
            return (WatchState::default(), Some(format!("watch sidecar unreadable ({e}); reset to empty")));
        }
    };

    let ft = meta.file_type();
    if ft.is_symlink() {
        log::warn!("watch sidecar is a symlink; ignored and reset to empty");
        return (WatchState::default(), Some("watch sidecar is a symlink; ignored and reset to empty".into()));
    }
    if ft.is_dir() {
        log::warn!("watch sidecar path is a directory; starting empty");
        return (WatchState::default(), Some("watch sidecar path is a directory; reset to empty".into()));
    }
    if !ft.is_file() {
        log::warn!("watch sidecar is not a regular file; ignored and reset to empty");
        return (WatchState::default(), Some("watch sidecar is not a regular file; ignored and reset to empty".into()));
    }

    let bytes = match read_regular_file_capped(&path, MAX_WATCH_FILE_BYTES, true) {
        Ok(b) => b,
        Err(ReadError::Io(e)) if e.kind() == ErrorKind::NotFound => return (WatchState::default(), None),
        Err(ReadError::TooLarge) => {
            rename_aside(&path);
            log::warn!("watch sidecar exceeded {} bytes; moved aside and reset", MAX_WATCH_FILE_BYTES);
            return (WatchState::default(), Some(format!("watch sidecar exceeded {} MiB; moved aside and reset", MAX_WATCH_FILE_BYTES >> 20)));
        }
        Err(ReadError::NotAFile) => {
            log::warn!("watch sidecar is not a regular file; ignored and reset to empty");
            return (WatchState::default(), Some("watch sidecar is not a regular file; ignored and reset to empty".into()));
        }
        Err(ReadError::Io(e)) => {
            log::warn!("watch sidecar read failed ({}); ignored and reset to empty", e.kind());
            return (WatchState::default(), Some(format!("watch sidecar unreadable ({e}); reset to empty")));
        }
    };

    match serde_json::from_slice::<WatchState>(&bytes) {
        Ok(mut state) => {
            state.repair();
            (state, None)
        }
        Err(e) => {
            rename_aside(&path);
            log::warn!("watch sidecar JSON corrupt; moved aside and reset");
            (WatchState::default(), Some(format!("watch sidecar was corrupt ({e}); moved aside and reset")))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn save_native(mailbox_path: &Path, state: &WatchState) -> Result<(), String> {
    let path = watch_file(mailbox_path);
    let bytes = serde_json::to_vec_pretty(state).map_err(|e| format!("watch sidecar encode failed: {e}"))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_WATCH_FILE_BYTES {
        return Err(format!("watch sidecar exceeds {} MiB limit", MAX_WATCH_FILE_BYTES >> 20));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = crate::store::create_private_dir_all(parent);
    }
    crate::store::write_atomic(&path, &bytes).map_err(|e| format!("watch sidecar save failed: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn rename_aside(path: &Path) {
    let ts = mailcraft_time::now().max(0);
    let base_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    for attempt in 0u32..16 {
        let mut candidate_name = base_name.clone();
        if attempt == 0 {
            candidate_name.push(format!(".damaged-{ts}"));
        } else {
            candidate_name.push(format!(".damaged-{ts}-{attempt}"));
        }
        let dest = path.with_file_name(candidate_name);
        if std::fs::symlink_metadata(&dest).is_err() {
            let _ = std::fs::rename(path, &dest);
            return;
        }
    }
    let mut fallback = base_name;
    fallback.push(format!(".damaged-{ts}-last"));
    let fallback_dest = path.with_file_name(fallback);
    if std::fs::symlink_metadata(&fallback_dest).is_err() {
        let _ = std::fs::rename(path, fallback_dest);
    }
}
