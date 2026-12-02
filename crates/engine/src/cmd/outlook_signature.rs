// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `signature.importOutlook`: atomic batch importer for Outlook on the web roaming signatures.
//!
//! Pure engine command (no I/O, WASM-compatible): validates account eligibility, batch caps,
//! name clash policies (`keepBoth`, `replace`, `skip`), dirty open-signature editor protection,
//! HTML conversion via [`mailcraft_mime_model::outlook_signature::import`] (or plain-text fallback
//! when `html` is absent/empty), and opt-in new/reply default assignment before mutating the
//! mailbox in one atomic undoable step.

use mailcraft_html::ImageSourceError;
use mailcraft_mime_model::outlook_signature::OutlookImportError;
use mailcraft_model::signature::{MAX_TEXT, Signature};
use mailcraft_model::{Account, AccountKind, MAX_NAME, OAuth, OAuthProvider, clean_name};
use serde_json::{Value, json};

use crate::cmd::fail;
use crate::{CmdError, CmdResult, Session, p};

/// Maximum number of roaming signatures accepted in one batch (matches Part 2 `MAX_SIGNATURES`).
pub const MAX_IMPORT_ITEMS: usize = 64;

/// Maximum UTF-8 byte length accepted for a signature name before cleaning.
pub const MAX_NAME_BYTES: usize = 256;

/// Maximum UTF-8 byte length accepted for an account email address (matches Part 2 `MAX_ADDRESS`).
const MAX_ACCOUNT_EMAIL_BYTES: usize = 254;

/// Maximum raw UTF-8 bytes accepted for a plain-text fallback before char counting (4 bytes/char + headroom).
const MAX_RAW_TEXT_BYTES: usize = MAX_TEXT.saturating_mul(4).saturating_add(1024);

/// Bounded suffix allocation attempts for `KeepBoth` clashes (well above `MAX_SIGNATURES + MAX_IMPORT_ITEMS`).
const MAX_SUFFIX_ATTEMPTS: usize = 512;

/// Allowed top-level keys of `signature.importOutlook`.
const PARAMS: [&str; 4] = ["account", "items", "applyNewDefault", "applyReplyDefault"];

/// Allowed keys of each entry in `items`.
const ITEM_PARAMS: [&str; 4] = ["name", "html", "text", "conflict"];

/// Structured marker prefix embedded in `CmdError` so Part 5 UI can recover the exact
/// [`ImportBatchError`] without matching on raw English `Display` strings.
const ERROR_PREFIX: &str = "`signature.importOutlook` [code=";

/// Conflict resolution policy when an imported Outlook signature matches an existing local name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ConflictPolicy {
    /// Keep both by allocating `<name> (Outlook)`, `<name> (Outlook 2)`, etc. (OQ-1 default).
    #[default]
    KeepBoth,
    /// Overwrite the existing local signature (refused atomically if open and dirty in editor).
    Replace,
    /// Skip the clashing item without modifying the existing local signature.
    Skip,
}

impl ConflictPolicy {
    /// Parse a wire conflict policy string (`"keepBoth"`, `"replace"`, `"skip"`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "keepBoth" => Some(Self::KeepBoth),
            "replace" => Some(Self::Replace),
            "skip" => Some(Self::Skip),
            _ => None,
        }
    }

    /// Wire representation of this conflict policy.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KeepBoth => "keepBoth",
            Self::Replace => "replace",
            Self::Skip => "skip",
        }
    }
}

/// What happened to one item in an Outlook signature import batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImportAction {
    /// Imported under its original cleaned name (no local clash).
    Added,
    /// Imported under a unique ` (Outlook)` / ` (Outlook N)` suffix due to a `keepBoth` clash.
    Renamed,
    /// Overwrote an existing non-dirty local signature due to a `replace` clash.
    Replaced,
    /// Skipped a clashing item due to `skip`.
    Skipped,
}

impl ImportAction {
    /// Wire representation of this action.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Renamed => "renamed",
            Self::Replaced => "replaced",
            Self::Skipped => "skipped",
        }
    }
}

/// Typed, machine-readable error code for `signature.importOutlook` failures.
///
/// Maps every variant of [`OutlookImportError`] (and every [`ImageSourceError`] sub-variant)
/// plus engine-level batch validation/guard failures to a stable code so Part 5 UI can render
/// translated messages without relying on raw English `Display` strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutlookImportCode {
    BadName,
    RawHtmlTooLarge,
    HtmlTooLarge,
    SourceOverInput,
    SourceTooManySources,
    SourceAttributeOverflow,
    SourceUnclosedTag,
    SourceBadRange,
    SourceUnsupportedBase,
    BadReference,
    BadDataUri,
    NonBase64DataUri,
    InvalidBase64,
    TooManyPictures,
    PictureTooLarge,
    PicturesTooLarge,
    UnsupportedPicture,
    TextTooLarge,
    UnsupportedRepresentation,
    ModelRejected,
    AgentNotAllowed,
    InvalidParams,
    AccountNotFound,
    AccountNotEligible,
    TooManyItems,
    TooManySignatures,
    EmptyBody,
    TemplatePictureUnkeepable,
    UnsendablePicture,
    DirtyEditorConflict,
    DefaultNotFound,
}

impl OutlookImportCode {
    /// Every typed error code, each once.
    pub const ALL: &[Self] = &[
        Self::BadName,
        Self::RawHtmlTooLarge,
        Self::HtmlTooLarge,
        Self::SourceOverInput,
        Self::SourceTooManySources,
        Self::SourceAttributeOverflow,
        Self::SourceUnclosedTag,
        Self::SourceBadRange,
        Self::SourceUnsupportedBase,
        Self::BadReference,
        Self::BadDataUri,
        Self::NonBase64DataUri,
        Self::InvalidBase64,
        Self::TooManyPictures,
        Self::PictureTooLarge,
        Self::PicturesTooLarge,
        Self::UnsupportedPicture,
        Self::TextTooLarge,
        Self::UnsupportedRepresentation,
        Self::ModelRejected,
        Self::AgentNotAllowed,
        Self::InvalidParams,
        Self::AccountNotFound,
        Self::AccountNotEligible,
        Self::TooManyItems,
        Self::TooManySignatures,
        Self::EmptyBody,
        Self::TemplatePictureUnkeepable,
        Self::UnsendablePicture,
        Self::DirtyEditorConflict,
        Self::DefaultNotFound,
    ];

    /// Stable machine-readable snake_case code string.
    pub const fn code(self) -> &'static str {
        match self {
            Self::BadName => "bad_name",
            Self::RawHtmlTooLarge => "raw_html_too_large",
            Self::HtmlTooLarge => "html_too_large",
            Self::SourceOverInput => "source_over_input",
            Self::SourceTooManySources => "source_too_many_sources",
            Self::SourceAttributeOverflow => "source_attribute_overflow",
            Self::SourceUnclosedTag => "source_unclosed_tag",
            Self::SourceBadRange => "source_bad_range",
            Self::SourceUnsupportedBase => "source_unsupported_base",
            Self::BadReference => "bad_reference",
            Self::BadDataUri => "bad_data_uri",
            Self::NonBase64DataUri => "non_base64_data_uri",
            Self::InvalidBase64 => "invalid_base64",
            Self::TooManyPictures => "too_many_pictures",
            Self::PictureTooLarge => "picture_too_large",
            Self::PicturesTooLarge => "pictures_too_large",
            Self::UnsupportedPicture => "unsupported_picture",
            Self::TextTooLarge => "text_too_large",
            Self::UnsupportedRepresentation => "unsupported_representation",
            Self::ModelRejected => "model_rejected",
            Self::AgentNotAllowed => "agent_not_allowed",
            Self::InvalidParams => "invalid_params",
            Self::AccountNotFound => "account_not_found",
            Self::AccountNotEligible => "account_not_eligible",
            Self::TooManyItems => "too_many_items",
            Self::TooManySignatures => "too_many_signatures",
            Self::EmptyBody => "empty_body",
            Self::TemplatePictureUnkeepable => "template_picture_unkeepable",
            Self::UnsendablePicture => "unsendable_picture",
            Self::DirtyEditorConflict => "dirty_editor_conflict",
            Self::DefaultNotFound => "default_not_found",
        }
    }

    /// Parse a code string produced by [`Self::code`].
    pub fn parse_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|variant| variant.code() == code)
    }

    /// Map a Part 1 [`OutlookImportError`] exhaustively to its typed [`OutlookImportCode`].
    pub fn from_mime_error(err: OutlookImportError) -> Self {
        match err {
            OutlookImportError::BadName => Self::BadName,
            OutlookImportError::RawHtmlTooLarge => Self::RawHtmlTooLarge,
            OutlookImportError::HtmlTooLarge => Self::HtmlTooLarge,
            OutlookImportError::Source(src) => match src {
                ImageSourceError::OverInput => Self::SourceOverInput,
                ImageSourceError::TooManySources => Self::SourceTooManySources,
                ImageSourceError::AttributeOverflow => Self::SourceAttributeOverflow,
                ImageSourceError::UnclosedTag => Self::SourceUnclosedTag,
                ImageSourceError::BadRange => Self::SourceBadRange,
                ImageSourceError::UnsupportedBase => Self::SourceUnsupportedBase,
            },
            OutlookImportError::BadReference => Self::BadReference,
            OutlookImportError::BadDataUri => Self::BadDataUri,
            OutlookImportError::NonBase64DataUri => Self::NonBase64DataUri,
            OutlookImportError::InvalidBase64 => Self::InvalidBase64,
            OutlookImportError::TooManyPictures => Self::TooManyPictures,
            OutlookImportError::PictureTooLarge => Self::PictureTooLarge,
            OutlookImportError::PicturesTooLarge => Self::PicturesTooLarge,
            OutlookImportError::UnsupportedPicture => Self::UnsupportedPicture,
            OutlookImportError::TextTooLarge => Self::TextTooLarge,
            OutlookImportError::UnsupportedRepresentation => Self::UnsupportedRepresentation,
            OutlookImportError::ModelRejected => Self::ModelRejected,
        }
    }
}

/// Structured failure returned by `signature.importOutlook`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportBatchError {
    /// Typed failure code for UI translation without `Display` matching.
    pub code: OutlookImportCode,
    /// Zero-based index of the failing item in `items`, when item-specific.
    pub item_index: Option<usize>,
    /// Relevant signature name (for example, the dirty open signature blocking `replace`).
    pub signature_name: Option<String>,
}

impl ImportBatchError {
    /// Create a batch-level error with no item index or signature name.
    pub fn new(code: OutlookImportCode) -> Self {
        Self { code, item_index: None, signature_name: None }
    }

    /// Create an item-level error naming the failing 0-based `index`.
    pub fn for_item(code: OutlookImportCode, index: usize) -> Self {
        Self { code, item_index: Some(index), signature_name: None }
    }

    /// Attach a relevant signature name.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.signature_name = Some(name.into());
        self
    }

    /// Encode into a [`CmdError`] carrying the structured machine code (never invoking
    /// `OutlookImportError::Display`).
    pub fn to_cmd_error(&self) -> CmdError {
        let mut msg = format!("{ERROR_PREFIX}{}]", self.code.code());
        if let Some(index) = self.item_index {
            msg.push_str(&format!(" [item={index}]"));
        }
        if let Some(name) = &self.signature_name
            && let Ok(encoded) = serde_json::to_string(name)
        {
            msg.push_str(&format!(" [name={encoded}]"));
        }
        fail(msg)
    }
}

/// Extract a structured [`ImportBatchError`] from a [`CmdError`] returned by `signature.importOutlook`.
pub fn parse_cmd_error(err: &CmdError) -> Option<ImportBatchError> {
    let CmdError::Failed(text) = err else {
        return None;
    };
    let rest = text.strip_prefix(ERROR_PREFIX)?;
    let (code_str, mut tail) = rest.split_once(']')?;
    let code = OutlookImportCode::parse_code(code_str)?;
    let mut item_index = None;
    let mut signature_name = None;

    if let Some(after_item) = tail.strip_prefix(" [item=") {
        let (idx_str, after_bracket) = after_item.split_once(']')?;
        item_index = Some(idx_str.parse::<usize>().ok()?);
        tail = after_bracket;
    }
    if let Some(after_name) = tail.strip_prefix(" [name=") {
        let json_str = after_name.strip_suffix(']')?;
        signature_name = Some(serde_json::from_str::<String>(json_str).ok()?);
    } else if !tail.is_empty() {
        return None;
    }

    Some(ImportBatchError { code, item_index, signature_name })
}

/// Extract the typed [`OutlookImportCode`] from a [`CmdError`] returned by `signature.importOutlook`.
pub fn error_code(err: &CmdError) -> Option<OutlookImportCode> {
    parse_cmd_error(err).map(|e| e.code)
}

/// Validate an account email address against Part 2's mailbox-address rules (`local@domain`,
/// non-empty, bounded by [`MAX_ACCOUNT_EMAIL_BYTES`], ASCII graphic only, no leading/trailing
/// dot or empty labels) and return `(local, raw_domain)`.
fn validate_eligible_email(address: &str) -> Option<(&str, &str)> {
    if address.is_empty() || address.len() > MAX_ACCOUNT_EMAIL_BYTES || !address.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let (local, domain) = address.split_once('@')?;
    if local.is_empty() || domain.is_empty() || domain.contains('@') || domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return None;
    }
    Some((local, domain))
}

/// Whether `account` is an eligible Microsoft 365 work/school mailbox for Outlook roaming signature
/// import (not shared, valid non-consumer work/school address without trailing dots, and
/// authenticated with Microsoft OAuth via Graph or IMAP; consistent with
/// `mailcraft_net::outlook_signatures::check_eligible`).
pub fn is_eligible_account(account: &Account) -> bool {
    if account.is_shared() {
        return false;
    }
    let Some((local, raw_domain)) = validate_eligible_email(&account.email) else {
        return false;
    };
    let domain = raw_domain.trim_end_matches('.').to_ascii_lowercase();
    if domain.is_empty() || mailcraft_model::provider::by_domain(&domain).is_some() {
        return false;
    }
    let normalized_email = format!("{local}@{domain}");
    match account.kind {
        AccountKind::Microsoft => account.oauth.as_ref().map_or_else(
            || !OAuth::default().is_personal(&normalized_email),
            |oauth| oauth.provider == OAuthProvider::Microsoft && !oauth.is_personal(&normalized_email),
        ),
        AccountKind::Imap => {
            account.oauth.as_ref().is_some_and(|oauth| oauth.provider == OAuthProvider::Microsoft && !oauth.is_personal(&normalized_email))
        }
        _ => false,
    }
}

/// One validated input item parsed from the `items` JSON array.
struct ParsedItem<'a> {
    source_name: String,
    html: Option<&'a str>,
    text: Option<&'a str>,
    conflict: ConflictPolicy,
}

/// Planned outcome for one batch entry.
struct ImportedItem {
    source_name: String,
    saved_name: String,
    action: ImportAction,
}

/// Run the `signature.importOutlook` batch command atomically.
pub(crate) fn run(s: &mut Session, v: &Value) -> CmdResult {
    import_inner(s, v).map_err(|err| err.to_cmd_error())
}

fn import_inner(s: &mut Session, v: &Value) -> Result<Value, ImportBatchError> {
    // Defense-in-depth behind `agent::NEVER`: never run for a marked agent or agents-only connection.
    if s.agent.is_some() {
        return Err(ImportBatchError::new(OutlookImportCode::AgentNotAllowed));
    }

    check_allowed_keys(v, &PARAMS, None)?;

    let account_id = p::id(v, "account").ok_or_else(|| ImportBatchError::new(OutlookImportCode::InvalidParams))?;
    let account = s.mailbox.account(account_id).ok_or_else(|| ImportBatchError::new(OutlookImportCode::AccountNotFound))?;
    if !is_eligible_account(account) {
        return Err(ImportBatchError::new(OutlookImportCode::AccountNotEligible));
    }

    let raw_items = v.get("items").and_then(Value::as_array).ok_or_else(|| ImportBatchError::new(OutlookImportCode::InvalidParams))?;
    if raw_items.len() > MAX_IMPORT_ITEMS {
        return Err(ImportBatchError::new(OutlookImportCode::TooManyItems));
    }

    let apply_new_default = parse_optional_default(v, "applyNewDefault")?;
    let apply_reply_default = parse_optional_default(v, "applyReplyDefault")?;

    // Stage every mutation on a clone first so any error leaves `s.mailbox` and `s.signature_edit` untouched.
    let mut staged: Vec<Signature> = s.mailbox.signatures.clone();
    let mut imported_results: Vec<ImportedItem> = Vec::with_capacity(raw_items.len());
    let mut imported_names: Vec<(String, String)> = Vec::new();
    let mut replaced_open_name: Option<String> = None;

    for (idx, raw_item) in raw_items.iter().enumerate() {
        let item = parse_item(raw_item, idx)?;
        let clash_idx = staged.iter().position(|existing| existing.name.eq_ignore_ascii_case(&item.source_name));
        let open_match = s.signature_edit.as_ref().filter(|e| e.signature.name.trim().eq_ignore_ascii_case(&item.source_name));

        match (clash_idx, open_match, item.conflict) {
            (Some(existing_idx), _, ConflictPolicy::Skip) => {
                let existing_name = staged
                    .get(existing_idx)
                    .map(|sig| sig.name.clone())
                    .ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::ModelRejected, idx))?;
                imported_results.push(ImportedItem { source_name: item.source_name, saved_name: existing_name, action: ImportAction::Skipped });
            }
            (None, Some(open), ConflictPolicy::Skip) => {
                imported_results.push(ImportedItem {
                    source_name: item.source_name,
                    saved_name: open.signature.name.clone(),
                    action: ImportAction::Skipped,
                });
            }
            (Some(existing_idx), _, ConflictPolicy::Replace) => {
                let existing_name = staged
                    .get(existing_idx)
                    .map(|sig| sig.name.clone())
                    .ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::ModelRejected, idx))?;
                if let Some(open) = s.signature_edit.as_ref()
                    && open.signature.name.trim().eq_ignore_ascii_case(&existing_name)
                {
                    if open.dirty {
                        return Err(ImportBatchError::for_item(OutlookImportCode::DirtyEditorConflict, idx).with_name(open.signature.name.clone()));
                    }
                    replaced_open_name = Some(existing_name.clone());
                }
                let built = build_signature(&existing_name, item.html, item.text, idx)?;
                if let Some(slot) = staged.get_mut(existing_idx) {
                    *slot = built;
                }
                imported_names.push((item.source_name.clone(), existing_name.clone()));
                imported_results.push(ImportedItem { source_name: item.source_name, saved_name: existing_name, action: ImportAction::Replaced });
            }
            (None, Some(open), ConflictPolicy::Replace) => {
                if open.dirty {
                    return Err(ImportBatchError::for_item(OutlookImportCode::DirtyEditorConflict, idx).with_name(open.signature.name.clone()));
                }
                if staged.len() >= super::signature::MAX_SIGNATURES {
                    return Err(ImportBatchError::for_item(OutlookImportCode::TooManySignatures, idx));
                }
                let target_name = open.signature.name.trim().to_string();
                let built = build_signature(&target_name, item.html, item.text, idx)?;
                staged.push(built);
                replaced_open_name = Some(target_name.clone());
                imported_names.push((item.source_name.clone(), target_name.clone()));
                imported_results.push(ImportedItem { source_name: item.source_name, saved_name: target_name, action: ImportAction::Replaced });
            }
            (Some(_), _, ConflictPolicy::KeepBoth) | (None, Some(_), ConflictPolicy::KeepBoth) => {
                if staged.len() >= super::signature::MAX_SIGNATURES {
                    return Err(ImportBatchError::for_item(OutlookImportCode::TooManySignatures, idx));
                }
                let saved_name = allocate_keep_both_name(&item.source_name, |candidate| {
                    staged.iter().any(|existing| existing.name.eq_ignore_ascii_case(candidate))
                        || s.signature_edit.as_ref().is_some_and(|e| e.signature.name.trim().eq_ignore_ascii_case(candidate))
                })
                .ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::TooManySignatures, idx))?;
                let built = build_signature(&saved_name, item.html, item.text, idx)?;
                staged.push(built);
                imported_names.push((item.source_name.clone(), saved_name.clone()));
                imported_results.push(ImportedItem { source_name: item.source_name, saved_name, action: ImportAction::Renamed });
            }
            (None, None, _) => {
                if staged.len() >= super::signature::MAX_SIGNATURES {
                    return Err(ImportBatchError::for_item(OutlookImportCode::TooManySignatures, idx));
                }
                let built = build_signature(&item.source_name, item.html, item.text, idx)?;
                staged.push(built);
                imported_names.push((item.source_name.clone(), item.source_name.clone()));
                imported_results.push(ImportedItem {
                    source_name: item.source_name.clone(),
                    saved_name: item.source_name,
                    action: ImportAction::Added,
                });
            }
        }
    }

    // Resolve opt-in defaults against the staged post-batch signatures before mutating anything.
    let resolved_new = resolve_default(apply_new_default.as_deref(), &imported_names, &staged)?;
    let resolved_reply = resolve_default(apply_reply_default.as_deref(), &imported_names, &staged)?;

    // Commit atomically: every check and conversion has succeeded.
    s.mailbox.signatures = staged;
    if resolved_new.is_some() || resolved_reply.is_some() {
        let acct = s.mailbox.account_mut(account_id).map_err(|_| ImportBatchError::new(OutlookImportCode::AccountNotFound))?;
        if let Some(ref new_sig) = resolved_new {
            if resolved_reply.is_none() {
                // Pin reply default before changing new default so legacy `reply_signature: None` does not drift.
                acct.reply_signature = Some(acct.reply_signature().to_string());
            }
            acct.signature = new_sig.clone();
        }
        if let Some(ref reply_sig) = resolved_reply {
            acct.reply_signature = Some(reply_sig.clone());
        }
    }
    if let Some(ref name) = replaced_open_name {
        super::signature::reopen(s, name);
    }

    let imported_json: Vec<Value> = imported_results
        .into_iter()
        .map(|entry| {
            json!({
                "sourceName": entry.source_name,
                "savedName": entry.saved_name,
                "id": entry.saved_name,
                "action": entry.action.as_str(),
            })
        })
        .collect();

    Ok(json!({
        "imported": imported_json,
        "newDefault": resolved_new,
        "replyDefault": resolved_reply,
    }))
}

fn check_allowed_keys(v: &Value, allowed: &[&str], item_index: Option<usize>) -> Result<(), ImportBatchError> {
    let make_err = || match item_index {
        Some(idx) => ImportBatchError::for_item(OutlookImportCode::InvalidParams, idx),
        None => ImportBatchError::new(OutlookImportCode::InvalidParams),
    };
    let Some(map) = v.as_object() else {
        return Err(make_err());
    };
    if map.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(make_err());
    }
    Ok(())
}

/// Clean an untrusted Outlook roaming signature name: bound the raw input by
/// [`MAX_NAME_BYTES`], strip Unicode control (`Cc`), format (`Cf` — bidi overrides/isolates,
/// zero-width spaces/joiners, BOM, soft hyphen), and default-ignorable code points, then apply
/// model [`clean_name`] (trim + [`MAX_NAME`] cap + non-empty check).
fn clean_untrusted_name(raw: &str) -> Option<String> {
    if raw.len() > MAX_NAME_BYTES {
        return None;
    }
    let stripped: String = raw.chars().filter(|c| !c.is_control() && !mailcraft_names::is_format(*c) && !mailcraft_names::is_ignorable(*c)).collect();
    clean_name(&stripped)
}

fn parse_optional_default(v: &Value, key: &str) -> Result<Option<String>, ImportBatchError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let cleaned = clean_untrusted_name(raw).ok_or_else(|| ImportBatchError::new(OutlookImportCode::DefaultNotFound))?;
            Ok(Some(cleaned))
        }
        Some(_) => Err(ImportBatchError::new(OutlookImportCode::InvalidParams)),
    }
}

fn parse_item<'a>(raw: &'a Value, idx: usize) -> Result<ParsedItem<'a>, ImportBatchError> {
    check_allowed_keys(raw, &ITEM_PARAMS, Some(idx))?;

    let raw_name = raw.get("name").and_then(Value::as_str).ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::InvalidParams, idx))?;
    let source_name = clean_untrusted_name(raw_name).ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::BadName, idx))?;

    let html = match raw.get("html") {
        None | Some(Value::Null) => None,
        Some(Value::String(h)) => Some(h.as_str()),
        Some(_) => return Err(ImportBatchError::for_item(OutlookImportCode::InvalidParams, idx)),
    };
    let text = match raw.get("text") {
        None | Some(Value::Null) => None,
        Some(Value::String(t)) => Some(t.as_str()),
        Some(_) => return Err(ImportBatchError::for_item(OutlookImportCode::InvalidParams, idx)),
    };
    let conflict = match raw.get("conflict") {
        None | Some(Value::Null) => ConflictPolicy::KeepBoth,
        Some(Value::String(c)) => ConflictPolicy::parse(c).ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::InvalidParams, idx))?,
        Some(_) => return Err(ImportBatchError::for_item(OutlookImportCode::InvalidParams, idx)),
    };

    let effective_html = html.filter(|h| !h.trim().is_empty());
    let effective_text = text.filter(|t| !t.trim().is_empty());
    if effective_html.is_none() && effective_text.is_none() {
        return Err(ImportBatchError::for_item(OutlookImportCode::EmptyBody, idx));
    }

    Ok(ParsedItem { source_name, html: effective_html, text: effective_text, conflict })
}

/// Build an ordinary local [`Signature`] from either Outlook HTML (via Part 1 pre-importer) or
/// plain-text fallback when HTML is absent/empty.
fn build_signature(saved_name: &str, html: Option<&str>, text: Option<&str>, idx: usize) -> Result<Signature, ImportBatchError> {
    if let Some(raw_html) = html {
        let sig = mailcraft_mime_model::outlook_signature::import(saved_name, raw_html)
            .map_err(|err| ImportBatchError::for_item(OutlookImportCode::from_mime_error(err), idx))?;
        if let Some(kept) = sig.html() {
            super::signature::held_pictures_keepable(&sig, kept)
                .map_err(|_| ImportBatchError::for_item(OutlookImportCode::TemplatePictureUnkeepable, idx))?;
            super::signature::sendable_pictures(&sig, kept).map_err(|_| ImportBatchError::for_item(OutlookImportCode::UnsendablePicture, idx))?;
        }
        return Ok(sig);
    }

    let raw_text = text.ok_or_else(|| ImportBatchError::for_item(OutlookImportCode::EmptyBody, idx))?;
    if raw_text.len() > MAX_RAW_TEXT_BYTES {
        return Err(ImportBatchError::for_item(OutlookImportCode::TextTooLarge, idx));
    }
    let normalized = normalize_plain_text(raw_text);
    if normalized.chars().count() > MAX_TEXT {
        return Err(ImportBatchError::for_item(OutlookImportCode::TextTooLarge, idx));
    }
    Ok(Signature::plain_text(saved_name, &normalized))
}

/// Normalize CRLF and lone CR line breaks to LF for plain-text fallback signatures.
fn normalize_plain_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Allocate `<base> (Outlook)`, `<base> (Outlook 2)`, `<base> (Outlook 3)`, ... until unique
/// while staying within [`MAX_NAME`] so `clean_name` never truncates the suffix back into collision.
fn allocate_keep_both_name(base: &str, is_taken: impl Fn(&str) -> bool) -> Option<String> {
    for attempt in 1..=MAX_SUFFIX_ATTEMPTS {
        let suffix = if attempt == 1 { " (Outlook)".to_string() } else { format!(" (Outlook {attempt})") };
        let suffix_chars = suffix.chars().count();
        let keep_chars = MAX_NAME.saturating_sub(suffix_chars);
        let prefix: String = base.chars().take(keep_chars).collect::<String>().trim_end().to_string();
        let candidate = if prefix.is_empty() { suffix.trim().to_string() } else { format!("{prefix}{suffix}") };
        if clean_name(&candidate).as_deref() == Some(candidate.as_str()) && !is_taken(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Resolve an opt-in default name, following renamed `KeepBoth` names from this batch first and
/// falling back to any existing local signature in `staged`.
fn resolve_default(target: Option<&str>, imported_names: &[(String, String)], staged: &[Signature]) -> Result<Option<String>, ImportBatchError> {
    let Some(target) = target else {
        return Ok(None);
    };
    if let Some((_, saved)) = imported_names.iter().find(|(src, _)| src.eq_ignore_ascii_case(target)) {
        return Ok(Some(saved.clone()));
    }
    staged
        .iter()
        .find(|sig| sig.name.eq_ignore_ascii_case(target))
        .map(|sig| Some(sig.name.clone()))
        .ok_or_else(|| ImportBatchError::new(OutlookImportCode::DefaultNotFound).with_name(target))
}
