// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hardened Markdown + `.eml` exporter for watch-rule matches (Part 3 / D4 A).
//!
//! - [`format_markdown`] is pure and WASM-safe: it emits a deterministic structured header block,
//!   frames every sender-controlled field and body with [`mailcraft_model::untrusted`], strips
//!   control/CR/LF/bidi/ignorable characters from single-line headers, excludes `hidden_text` and
//!   raw HTML, and caps listed attachments at [`MAX_EVENT_ATTACHMENTS`].
//! - [`build_eml_bytes`] reuses `cmd::file::message_eml_bytes` (`Part::Original` when intact, else
//!   synthesized via `mailcraft_mime_model::write`) and enforces [`MAX_EXPORT_BYTES`].
//! - [`export_match`] (native-only) validates `subdir`, verifies `root` and every relative segment
//!   step-by-step against symlinks and non-directories, creates missing subdirectories with `0o700`
//!   on Unix, checks [`MAX_EXPORT_BYTES`] before touching disk, builds a bounded safe filename stem,
//!   and writes both `.md` and `.eml` collision-free exclusively via [`crate::mark::write_new_from_mail`].

use std::fmt::Write as _;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use mailcraft_model::watch::MAX_EVENT_ATTACHMENTS;
#[cfg(not(target_arch = "wasm32"))]
use mailcraft_model::watch::validate_export_dir;
use mailcraft_model::{Id, Message, format_list_capped, untrusted};

use crate::Session;

/// Hard size cap on each exported `.md` or `.eml` artifact (64 MiB).
pub const MAX_EXPORT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum collision-numbered attempts (`<stem>` for 1, `<stem>-N` for `2..=1000`).
pub const MAX_COLLISION_TRIES: u32 = 1000;
/// Maximum UTF-8 byte length of the filename stem before `-1000.eml` (keeps total `< 200 < 255`).
#[cfg(not(target_arch = "wasm32"))]
const MAX_FILENAME_STEM_BYTES: usize = 180;
/// Maximum Unicode scalar values in the filename stem so `WatchState::repair` never truncates paths.
#[cfg(not(target_arch = "wasm32"))]
const MAX_FILENAME_STEM_CHARS: usize = 100;
/// Maximum scalar values kept in one sanitized Markdown header field.
const MAX_HEADER_FIELD_CHARS: usize = 1024;
/// Maximum `To` or `Cc` recipients formatted into a Markdown header line.
const MAX_EXPORT_RECIPIENTS: usize = 32;

/// Normalized forward-slash relative paths inside the owner's export root for an exported match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedPaths {
    pub md_rel: String,
    pub eml_rel: String,
}

/// Errors returned while formatting or exporting a matched watch message.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum WatchExportError {
    #[error("invalid export subdirectory: {0}")]
    InvalidSubdir(String),
    #[error("unsafe export path: {0}")]
    UnsafePath(String),
    #[error("message {0} is not fully fetched yet")]
    Unfetched(Id),
    #[error("exported {kind} exceeds {limit} bytes ({bytes} bytes)")]
    TooLarge { kind: &'static str, bytes: usize, limit: usize },
    #[error("export collision limit reached in {0}")]
    CollisionsExhausted(String),
    #[error("could not build .eml bytes: {0}")]
    BuildEml(String),
    #[error("export I/O error: {0}")]
    Io(String),
}

/// Sanitize a single-line header or attachment name against control characters, CR/LF, Unicode
/// format/bidi/ignorable code points, variation selectors, and `U+2028`/`U+2029`.
pub(crate) fn sanitize_header_line(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut pending_space = false;
    for ch in raw.chars() {
        if mailcraft_names::is_format(ch) || mailcraft_names::is_ignorable(ch) || matches!(ch, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}') {
            continue;
        }
        if ch.is_control() || ch.is_whitespace() || matches!(ch, '\u{2028}' | '\u{2029}') {
            if count > 0 {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if count.saturating_add(1) >= max_chars {
                break;
            }
            out.push(' ');
            count = count.saturating_add(1);
            pending_space = false;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        count = count.saturating_add(1);
    }
    out
}

fn wrap_header(raw: &str) -> String {
    let clean = sanitize_header_line(raw, MAX_HEADER_FIELD_CHARS);
    if clean.is_empty() { String::new() } else { untrusted::wrap_text(&clean) }
}

/// Sanitize Markdown body text before `untrusted::wrap_text` (SEC-P3-2): normalize line endings,
/// strip Unicode format/bidi/ignorable code points, variation selectors, and non-`\n`/`\t`
/// control characters (including NUL and ESC/CSI) so invisible chars cannot split or forge frame
/// markers.
fn sanitize_body_text(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        if mailcraft_names::is_format(ch)
            || mailcraft_names::is_ignorable(ch)
            || matches!(ch, '\u{180B}'..='\u{180D}' | '\u{180F}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
        {
            continue;
        }
        if matches!(ch, '\u{2028}' | '\u{2029}') {
            out.push('\n');
            continue;
        }
        if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        }
        out.push(ch);
    }
    out
}

/// Pure WASM-safe Markdown formatter for a matched message.
///
/// Never renders or includes raw HTML, never includes `m.hidden_text`, sanitizes single-line header
/// metadata against control/CR/LF/bidi/ignorable chars, and frames all sender-controlled metadata
/// and body text with [`mailcraft_model::untrusted`].
pub fn format_markdown(s: &Session, m: &Message, rule_id: &str, rule_label: &str) -> String {
    let clean_rule_id = sanitize_header_line(rule_id, 64);
    let clean_rule_label = sanitize_header_line(rule_label, 200);
    let (to_formatted, _) = format_list_capped(&m.to, MAX_EXPORT_RECIPIENTS);
    let (cc_formatted, _) = format_list_capped(&m.cc, MAX_EXPORT_RECIPIENTS);

    let mut out = String::new();
    let _ = writeln!(out, "> {}", untrusted::UNTRUSTED_NOTE);
    let _ = writeln!(out);
    let _ = writeln!(out, "- **Rule:** {clean_rule_label} ({clean_rule_id})");
    let _ = writeln!(out, "- **Date:** {}", mailcraft_time::format_iso_utc(m.date));
    let _ = writeln!(out, "- **Received:** {}", mailcraft_time::format_iso_utc(m.received));
    let _ = writeln!(out, "- **From:** {}", wrap_header(&m.from.full()));
    let _ = writeln!(out, "- **To:** {}", wrap_header(&to_formatted));
    if !m.cc.is_empty() {
        let _ = writeln!(out, "- **Cc:** {}", wrap_header(&cc_formatted));
    }
    let _ = writeln!(out, "- **Subject:** {}", wrap_header(&m.subject));
    let _ = writeln!(out, "- **Message-ID:** {}", wrap_header(&m.message_id));
    if !m.in_reply_to.trim().is_empty() {
        let _ = writeln!(out, "- **In-Reply-To:** {}", wrap_header(&m.in_reply_to));
    }

    let total_attachments = m.listed_attachments().count();
    if total_attachments > 0 {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Attachments");
        let _ = writeln!(out);
        for (_, att) in m.listed_attachments().take(MAX_EVENT_ATTACHMENTS) {
            let safe_name = sanitize_header_line(&crate::opening::file_name(&att.name), MAX_HEADER_FIELD_CHARS);
            let _ = writeln!(out, "- {} ({} bytes)", untrusted::wrap_text(&safe_name), att.size());
        }
        let omitted = total_attachments.saturating_sub(MAX_EVENT_ATTACHMENTS);
        if omitted > 0 {
            let _ = writeln!(out, "- ... (+{omitted} more attachments omitted)");
        }
    }

    let raw_body = if m.body.text.is_empty() && m.body_is_kept() && m.id != 0 {
        s.loaded_message_where(m.id, |_| false).map(|loaded| loaded.body.text.clone()).unwrap_or_default()
    } else {
        m.body.text.clone()
    };
    let sanitized_body = sanitize_body_text(&raw_body);

    let _ = writeln!(out);
    let _ = writeln!(out, "## Body");
    let _ = writeln!(out);
    let _ = writeln!(out, "{}", untrusted::wrap_text(&sanitized_body));
    out
}

/// Build `.eml` bytes for `m`, reusing `cmd::file::message_eml_bytes` (`Part::Original` when
/// intact, else synthesized via `mailcraft_mime_model::write`) and enforcing [`MAX_EXPORT_BYTES`].
pub fn build_eml_bytes(s: &Session, m: &Message) -> Result<Vec<u8>, WatchExportError> {
    if crate::sync_driver::as_received::partial(m).is_some() {
        return Err(WatchExportError::Unfetched(m.id));
    }
    if m.has_original()
        && !m.parts_removed
        && let Some(orig) = m.original.as_ref()
    {
        let orig_len = usize::try_from(orig.size()).unwrap_or(usize::MAX);
        if orig_len > MAX_EXPORT_BYTES {
            return Err(WatchExportError::TooLarge { kind: "eml", bytes: orig_len, limit: MAX_EXPORT_BYTES });
        }
    }

    let bytes = if s.mailbox.message(m.id).is_some() {
        crate::cmd::file::message_eml_bytes(s, m.id).map(|(b, _)| b).map_err(|e| WatchExportError::BuildEml(e.to_string()))?
    } else if m.has_original() && !m.parts_removed {
        let Some(orig) = m.original.as_ref().filter(|o| o.is_loaded()) else {
            return Err(WatchExportError::BuildEml("kept original unavailable outside session".into()));
        };
        orig.data.as_ref().clone()
    } else {
        if crate::cmd::compose::not_downloaded(m) {
            return Err(WatchExportError::Unfetched(m.id));
        }
        let opts = mailcraft_mime_model::WriteOptions { include_bcc: m.draft, offset_minutes: s.offset_at(m.date) };
        mailcraft_mime_model::write(m, &opts)
    };

    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(WatchExportError::TooLarge { kind: "eml", bytes: bytes.len(), limit: MAX_EXPORT_BYTES });
    }
    Ok(bytes)
}

/// Build a bounded, safe filename stem `<YYYY-MM-DD>-<msg_id>-<safe_subject_stem>`.
#[cfg(not(target_arch = "wasm32"))]
fn safe_filename_stem(m: &Message) -> String {
    let ts = if m.date != 0 { m.date } else { m.received };
    let date = mailcraft_time::DateTime::from_timestamp(ts, 0).date;
    let prefix = format!("{:04}-{:02}-{:02}-{}-", date.year.clamp(0, 9999), date.month, date.day, m.id);

    let stripped: String = m
        .subject
        .chars()
        .filter(|&c| {
            !mailcraft_names::is_format(c)
                && !mailcraft_names::is_ignorable(c)
                && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
        })
        .collect();
    let exported = crate::opening::export_name_or(&stripped, "", "message");

    let max_bytes = MAX_FILENAME_STEM_BYTES.saturating_sub(prefix.len());
    let max_chars = MAX_FILENAME_STEM_CHARS.saturating_sub(prefix.len());
    let mut subject_stem = String::new();
    let mut chars_used = 0usize;
    for ch in exported.chars() {
        let next_bytes = subject_stem.len().saturating_add(ch.len_utf8());
        if next_bytes > max_bytes || chars_used >= max_chars {
            break;
        }
        subject_stem.push(ch);
        chars_used = chars_used.saturating_add(1);
    }
    let subject_stem = subject_stem.trim_end_matches(['.', ' ', '-', '_']);
    let subject_stem = if subject_stem.is_empty() { "message" } else { subject_stem };
    format!("{prefix}{subject_stem}")
}

#[cfg(not(target_arch = "wasm32"))]
fn create_private_single_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(not(target_arch = "wasm32"))]
fn ensure_safe_subdir(canonical_root: &Path, valid_subdir: &str) -> Result<PathBuf, WatchExportError> {
    use std::io::ErrorKind;

    let mut cur = canonical_root.to_path_buf();
    for seg in valid_subdir.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.') || seg.contains('/') || seg.contains('\\') {
            return Err(WatchExportError::InvalidSubdir("disallowed export subdirectory segment".into()));
        }
        cur.push(seg);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(WatchExportError::UnsafePath("export subdirectory component is a symlink".into()));
                }
                if !meta.file_type().is_dir() {
                    return Err(WatchExportError::UnsafePath("export subdirectory component is not a directory".into()));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => match create_private_single_dir(&cur) {
                Ok(()) => {}
                Err(ce) if ce.kind() == ErrorKind::AlreadyExists => {
                    let meta = std::fs::symlink_metadata(&cur).map_err(|me| WatchExportError::UnsafePath(me.to_string()))?;
                    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                        return Err(WatchExportError::UnsafePath("export subdirectory component is not a real directory".into()));
                    }
                }
                Err(ce) => return Err(WatchExportError::Io(format!("create export subdir failed: {ce}"))),
            },
            Err(e) => return Err(WatchExportError::Io(format!("inspect export subdir failed: {e}"))),
        }
        let canon = std::fs::canonicalize(&cur).map_err(|e| WatchExportError::UnsafePath(format!("canonicalize subdir failed: {e}")))?;
        if !canon.starts_with(canonical_root) {
            return Err(WatchExportError::UnsafePath("export directory escapes export root".into()));
        }
    }

    let final_meta = std::fs::symlink_metadata(&cur).map_err(|e| WatchExportError::UnsafePath(format!("final subdir metadata failed: {e}")))?;
    if final_meta.file_type().is_symlink() || !final_meta.file_type().is_dir() {
        return Err(WatchExportError::UnsafePath("export target is not a real directory".into()));
    }
    let canonical_target = std::fs::canonicalize(&cur).map_err(|e| WatchExportError::UnsafePath(format!("canonicalize target failed: {e}")))?;
    if !canonical_target.starts_with(canonical_root) || canonical_target == canonical_root {
        return Err(WatchExportError::UnsafePath("export target escaped export root".into()));
    }
    Ok(canonical_target)
}

/// Write a collision-free `.md` + `.eml` pair for a matched message under `root/subdir`.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_match(root: &Path, subdir: &str, s: &Session, m: &Message, rule_id: &str, rule_label: &str) -> Result<ExportedPaths, WatchExportError> {
    use std::io::ErrorKind;

    // 1. Defense-in-depth validation of relative subdir.
    let valid_subdir = validate_export_dir(subdir).map_err(|e| WatchExportError::InvalidSubdir(e.to_string()))?;

    // 2. Normalize `root` (strip trailing `/` and `/.`, reject `..`) BEFORE `symlink_metadata`,
    //    because POSIX `lstat` follows a symlink given a trailing `/` or `/.` (SEC-P3-1).
    if root.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err(WatchExportError::UnsafePath("export root must not contain `..`".into()));
    }
    let norm_root: PathBuf = root.components().collect();
    if norm_root.as_os_str().is_empty() {
        return Err(WatchExportError::UnsafePath("export root is empty".into()));
    }
    let root_meta = std::fs::symlink_metadata(&norm_root).map_err(|e| WatchExportError::UnsafePath(format!("export root unavailable: {e}")))?;
    if root_meta.file_type().is_symlink() {
        return Err(WatchExportError::UnsafePath("export root must not be a symlink".into()));
    }
    if !root_meta.file_type().is_dir() {
        return Err(WatchExportError::UnsafePath("export root is not a directory".into()));
    }
    let canonical_root =
        std::fs::canonicalize(&norm_root).map_err(|e| WatchExportError::UnsafePath(format!("cannot canonicalize export root: {e}")))?;

    // 3. Build both payloads and enforce 64 MiB cap BEFORE creating any directory or file on disk.
    if crate::sync_driver::as_received::partial(m).is_some() {
        return Err(WatchExportError::Unfetched(m.id));
    }
    let md_text = format_markdown(s, m, rule_id, rule_label);
    if md_text.len() > MAX_EXPORT_BYTES {
        return Err(WatchExportError::TooLarge { kind: "md", bytes: md_text.len(), limit: MAX_EXPORT_BYTES });
    }
    let eml_bytes = build_eml_bytes(s, m)?;

    // 4. Walk/create relative segments one at a time and re-verify canonical containment.
    let canonical_target = ensure_safe_subdir(&canonical_root, &valid_subdir)?;

    // 5. Collision-free pair creation exclusively through `mark::write_new_from_mail`.
    let stem = safe_filename_stem(m);
    for attempt in 1..=MAX_COLLISION_TRIES {
        let (md_name, eml_name) = if attempt == 1 {
            (format!("{stem}.md"), format!("{stem}.eml"))
        } else {
            (format!("{stem}-{attempt}.md"), format!("{stem}-{attempt}.eml"))
        };
        let md_path = canonical_target.join(&md_name);
        let eml_path = canonical_target.join(&eml_name);

        // Never follow dangling symlinks when checking availability.
        if std::fs::symlink_metadata(&md_path).is_ok() || std::fs::symlink_metadata(&eml_path).is_ok() {
            continue;
        }

        match crate::mark::write_new_from_mail(&md_path, md_text.as_bytes()) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(WatchExportError::Io(format!("write markdown failed: {e}"))),
        }

        match crate::mark::write_new_from_mail(&eml_path, &eml_bytes) {
            Ok(()) => {
                return Ok(ExportedPaths { md_rel: format!("{valid_subdir}/{md_name}"), eml_rel: format!("{valid_subdir}/{eml_name}") });
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                remove_orphan_md(&canonical_root, &canonical_target, &md_path);
                continue;
            }
            Err(e) => {
                remove_orphan_md(&canonical_root, &canonical_target, &md_path);
                return Err(WatchExportError::Io(format!("write eml failed: {e}")));
            }
        }
    }

    Err(WatchExportError::CollisionsExhausted(valid_subdir))
}

/// Remove a half-written orphan `.md` file only after verifying it is still a regular file (not a
/// symlink) whose parent resolves inside `canonical_root` (SEC-P3-3).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn remove_orphan_md(canonical_root: &Path, canonical_target: &Path, md_path: &Path) {
    let parent_ok = md_path
        .parent()
        .is_some_and(|p| p == canonical_target && std::fs::canonicalize(p).is_ok_and(|c| c == canonical_target && c.starts_with(canonical_root)));
    let file_ok = std::fs::symlink_metadata(md_path).is_ok_and(|m| m.file_type().is_file());
    if parent_ok && file_ok {
        let _ = std::fs::remove_file(md_path);
    }
}
