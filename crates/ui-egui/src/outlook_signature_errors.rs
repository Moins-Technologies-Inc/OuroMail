// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exhaustive translated error mapping for Outlook roaming signature fetch & import outcomes.
//!
//! Never displays raw `Display` strings, tokens, UPNs, or machine codes to the owner: every
//! [`OutlookSignaturesOutcome`], [`OutlookSignatureFailure`], and all 31 [`OutlookImportCode`]
//! variants map through `tl!(...)`.

use mailcraft_engine::CmdError;
use mailcraft_engine::cmd::outlook_signature::{ImportBatchError, OutlookImportCode, parse_cmd_error};
use mailcraft_host::outlook_signatures::{OutlookSignatureFailure, OutlookSignaturesOutcome};

/// Translated refusal shown when Work Offline is turned on.
pub(crate) fn offline_refusal() -> String {
    crate::send_receive::said()
}

/// Translated refusal shown when the account has no active Microsoft sign-in yet.
pub(crate) fn no_sign_in_refusal() -> String {
    tl!("Sign in to this Microsoft account first from Send / Receive, then try importing signatures again.").to_string()
}

/// Translated refusal shown when the current build cannot run Outlook signature fetch jobs.
pub(crate) fn unavailable_refusal() -> String {
    tl!("Importing signatures from Outlook is not available in this build.").to_string()
}

/// Translated notice shown when the account's sign-in was replaced while the fetch ran (MFU-S2).
pub(crate) fn sign_in_changed_notice() -> String {
    tl!("Your sign-in for this account changed while reading signatures from Outlook. Try again.").to_string()
}

/// Map a host fetch outcome (and `stopped_early`) exhaustively to a translated message.
///
/// Never exposes raw Microsoft error text, bearer/refresh tokens, or foreign UPNs.
pub(crate) fn translate_outcome(outcome: &OutlookSignaturesOutcome, stopped_early: bool) -> String {
    if stopped_early {
        return tl!("Reading signatures from Outlook stopped unexpectedly. Try again.").to_string();
    }
    match outcome {
        OutlookSignaturesOutcome::Fetched(_) => tl!("Signatures were read from Outlook.").to_string(),
        OutlookSignaturesOutcome::Cancelled => tl!("Importing signatures from Outlook was cancelled.").to_string(),
        OutlookSignaturesOutcome::ConsentNeeded => tl!(
            "Your Microsoft sign-in does not have permission to read Outlook roaming signatures. Sign in again or ask your administrator to grant access."
        )
        .to_string(),
        OutlookSignaturesOutcome::SignInRefused => {
            tl!("Microsoft refused your sign-in for this account. Sign in again from Send / Receive, then try importing signatures again.").to_string()
        }
        OutlookSignaturesOutcome::ForeignSignIn(_) => {
            tl!("Microsoft returned a sign-in for a different account. Nothing was imported. Sign in again with the selected account.").to_string()
        }
        OutlookSignaturesOutcome::Ineligible => {
            tl!("This account is not eligible for Outlook roaming signature import. Only Microsoft 365 work or school accounts are supported.").to_string()
        }
        OutlookSignaturesOutcome::Denied => {
            tl!("Outlook refused access to roaming signatures for this account. Your organisation may block roaming signature access.").to_string()
        }
        OutlookSignaturesOutcome::Failed(failure) => translate_failure(*failure),
    }
}

/// Map every [`OutlookSignatureFailure`] variant exhaustively to a translated message.
fn translate_failure(failure: OutlookSignatureFailure) -> String {
    match failure {
        OutlookSignatureFailure::Network => {
            tl!("Could not connect to Outlook to read signatures. Check your network connection and try again.").to_string()
        }
        OutlookSignatureFailure::Timeout => tl!("Connecting to Outlook timed out while reading signatures. Try again.").to_string(),
        OutlookSignatureFailure::RateLimited { retry_after_secs: Some(secs) } => {
            crate::i18n::fmt(tl!("Outlook is busy right now. Try again in {seconds} seconds."), &[("seconds", &secs.to_string())])
        }
        OutlookSignatureFailure::RateLimited { retry_after_secs: None } => tl!("Outlook is busy right now. Try again in a moment.").to_string(),
        OutlookSignatureFailure::EndpointUnavailable => tl!("Outlook roaming signatures are not available for this account right now.").to_string(),
        OutlookSignatureFailure::UnexpectedShape => tl!("Outlook returned an unexpected response while reading signatures.").to_string(),
        OutlookSignatureFailure::TooLarge => tl!("An Outlook signature was too large to import.").to_string(),
        OutlookSignatureFailure::ItemNotFound => tl!("One of the listed Outlook signatures could not be found. Try again.").to_string(),
    }
}

/// Map a structured [`ImportBatchError`] (all 31 [`OutlookImportCode`] variants) exhaustively to
/// a translated message without ever exposing raw machine codes or raw `Display`.
pub(crate) fn translate_import_error(err: &ImportBatchError) -> String {
    let shown_name = err.signature_name.as_deref().map(|n| crate::forms::kit::shown(n, 80));
    match err.code {
        OutlookImportCode::BadName => tl!("One of the Outlook signatures has an invalid name and could not be imported.").to_string(),
        OutlookImportCode::RawHtmlTooLarge => tl!("One of the Outlook signatures is too large to import.").to_string(),
        OutlookImportCode::HtmlTooLarge => tl!("One of the Outlook signatures exceeds the 64 KB HTML limit.").to_string(),
        OutlookImportCode::SourceOverInput => tl!("One of the Outlook signatures has HTML that is too large to inspect.").to_string(),
        OutlookImportCode::SourceTooManySources => tl!("One of the Outlook signatures references too many embedded pictures.").to_string(),
        OutlookImportCode::SourceAttributeOverflow => tl!("One of the Outlook signatures has an HTML element with too many attributes.").to_string(),
        OutlookImportCode::SourceUnclosedTag => {
            tl!("One of the Outlook signatures contains an unclosed HTML tag and could not be imported.").to_string()
        }
        OutlookImportCode::SourceBadRange => tl!("One of the Outlook signatures contains malformed HTML image markup.").to_string(),
        OutlookImportCode::SourceUnsupportedBase => {
            tl!("One of the Outlook signatures uses an unsupported HTML base address and could not be imported.").to_string()
        }
        OutlookImportCode::BadReference => tl!("One of the Outlook signatures references a picture address that cannot be imported.").to_string(),
        OutlookImportCode::BadDataUri => tl!("One of the Outlook signatures contains a malformed inline image.").to_string(),
        OutlookImportCode::NonBase64DataUri => {
            tl!("One of the Outlook signatures contains a non-base64 inline image that is not supported.").to_string()
        }
        OutlookImportCode::InvalidBase64 => tl!("One of the Outlook signatures contains invalid base64 image data.").to_string(),
        OutlookImportCode::TooManyPictures => tl!("One of the Outlook signatures contains too many inline pictures.").to_string(),
        OutlookImportCode::PictureTooLarge => tl!("A picture in one of the Outlook signatures exceeds the 256 KB per-picture limit.").to_string(),
        OutlookImportCode::PicturesTooLarge => {
            tl!("The pictures in one of the Outlook signatures exceed the 512 KB total picture limit.").to_string()
        }
        OutlookImportCode::UnsupportedPicture => {
            tl!("One of the Outlook signatures contains an unsupported picture format (only PNG, JPEG, GIF, and WebP are supported).").to_string()
        }
        OutlookImportCode::TextTooLarge => tl!("One of the Outlook signatures exceeds the plain-text size limit.").to_string(),
        OutlookImportCode::UnsupportedRepresentation => tl!("One of the Outlook signatures uses an unsupported signature format.").to_string(),
        OutlookImportCode::ModelRejected => tl!("One of the Outlook signatures could not be stored in this mailbox.").to_string(),
        OutlookImportCode::AgentNotAllowed => tl!("Importing Outlook signatures can only be started directly by you.").to_string(),
        OutlookImportCode::InvalidParams => tl!("The Outlook signature import request was invalid.").to_string(),
        OutlookImportCode::AccountNotFound => tl!("The selected Microsoft account is no longer in this mailbox.").to_string(),
        OutlookImportCode::AccountNotEligible => tl!("The selected account is not eligible for Outlook roaming signature import.").to_string(),
        OutlookImportCode::TooManyItems => tl!("Too many Outlook signatures were selected in one import batch.").to_string(),
        OutlookImportCode::TooManySignatures => tl!("This mailbox has reached the maximum number of saved signatures.").to_string(),
        OutlookImportCode::EmptyBody => tl!("One of the selected Outlook signatures has no HTML or plain-text content.").to_string(),
        OutlookImportCode::TemplatePictureUnkeepable => {
            tl!("One of the Outlook signatures contains a template picture that cannot be kept safely.").to_string()
        }
        OutlookImportCode::UnsendablePicture => tl!("One of the Outlook signatures references a picture that cannot be sent in email.").to_string(),
        OutlookImportCode::DirtyEditorConflict => match shown_name {
            Some(name) if !name.is_empty() => crate::i18n::fmt(
                tl!(
                    "The signature {name} has unsaved changes in the editor. Save or discard your edits, or choose Keep both or Skip, then try again."
                ),
                &[("name", &name)],
            ),
            _ => tl!("A signature has unsaved changes in the editor. Save or discard your edits, or choose Keep both or Skip, then try again.")
                .to_string(),
        },
        OutlookImportCode::DefaultNotFound => match shown_name {
            Some(name) if !name.is_empty() => {
                crate::i18n::fmt(tl!("Could not set {name} as a default signature because it was not imported."), &[("name", &name)])
            }
            _ => tl!("The chosen default signature was not found in the imported signatures.").to_string(),
        },
    }
}

/// Translate a `CmdError` returned by `signature.importOutlook` without ever falling back to raw
/// English `Display`.
pub(crate) fn translate_cmd_error(err: Option<&CmdError>) -> String {
    if let Some(cmd_err) = err
        && let Some(batch_err) = parse_cmd_error(cmd_err)
    {
        return translate_import_error(&batch_err);
    }
    tl!("Could not import the selected Outlook signatures.").to_string()
}
