// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Outlook on the web roaming HTML signature pre-importer.
//!
//! Decodes inline `data:` PNG/JPEG/GIF images under the signature model's byte and count caps,
//! rewrites only their `src` attribute values to synthetic relative asset names, and delegates to
//! [`crate::signature_import::import`] without loosening the file importer. Nothing here does I/O.

use std::ops::Range;

use mailcraft_html::{ImageSourceError, image_sources};
use mailcraft_model::signature::{MAX_HTML, MAX_PICTURE_BYTES, MAX_PICTURES, MAX_PICTURES_BYTES, picture_mime};
use mailcraft_model::{Signature, clean_name};

use crate::signature_import::{self, Asset, ImportError, PictureSource, picture_source};

/// Most raw HTML bytes accepted before inline `data:` images are extracted (1 MiB).
pub const MAX_RAW_HTML: usize = 1024 * 1024;

/// Why an Outlook HTML signature could not be imported. Says nothing of the document's words,
/// addresses, or picture bytes.
///
/// Its [`std::fmt::Display`] text is diagnostic only; the window maps variants to translated
/// messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlookImportError {
    /// The signature's name is empty once cleaned.
    BadName,
    /// The raw HTML (before extracting inline images) exceeds [`MAX_RAW_HTML`].
    RawHtmlTooLarge,
    /// The HTML exceeds `MAX_HTML` (64 KB) after extracting inline images or rewriting picture
    /// addresses.
    HtmlTooLarge,
    /// The picture scanner refused the HTML for a reason of its own.
    Source(ImageSourceError),
    /// A picture's address is a local path, unsupported scheme, unsafe web URL, or foreign `cid:`.
    BadReference,
    /// A `data:` picture address is malformed (for example missing the comma separator).
    BadDataUri,
    /// A `data:` picture address is not base64-encoded (`;base64` parameter required).
    NonBase64DataUri,
    /// A `data:` picture's base64 payload is invalid RFC 4648 base64.
    InvalidBase64,
    /// A signature holds at most `MAX_PICTURES` (10) distinct pictures.
    TooManyPictures,
    /// One picture exceeds `MAX_PICTURE_BYTES` (256 KB).
    PictureTooLarge,
    /// Distinct pictures together exceed `MAX_PICTURES_BYTES` (512 KB).
    PicturesTooLarge,
    /// A picture's declared MIME type or magic bytes are not PNG, JPEG, or GIF.
    UnsupportedPicture,
    /// The stand-in text exceeds `MAX_TEXT` (10,000 characters).
    TextTooLarge,
    /// The stand-in would hide or drop an imported picture.
    UnsupportedRepresentation,
    /// The signature model or importer refused an internal invariant (defensive guard; not
    /// reachable through [`import`] while internal invariants hold).
    ModelRejected,
}

impl std::fmt::Display for OutlookImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            OutlookImportError::BadName => "a signature needs a non-empty name",
            OutlookImportError::RawHtmlTooLarge => "the document is larger than the 1 MB raw HTML safety limit",
            OutlookImportError::HtmlTooLarge => "the document is longer than a signature's HTML may be",
            OutlookImportError::Source(e) => return write!(f, "the document's pictures could not be read: {e}"),
            OutlookImportError::BadReference => "a picture's address is not an inline image or safe web URL",
            OutlookImportError::BadDataUri => "an inline data: picture address is malformed",
            OutlookImportError::NonBase64DataUri => "an inline data: picture must be base64-encoded",
            OutlookImportError::InvalidBase64 => "an inline data: picture has invalid base64 data",
            OutlookImportError::TooManyPictures => "a signature holds at most ten pictures",
            OutlookImportError::PictureTooLarge => "a picture in a signature is too large",
            OutlookImportError::PicturesTooLarge => "a signature's pictures are too large together",
            OutlookImportError::UnsupportedPicture => "a picture must be a PNG, JPEG or GIF",
            OutlookImportError::TextTooLarge => "the document's text is longer than a signature's text may be",
            OutlookImportError::UnsupportedRepresentation => "the document hides or drops a picture this version cannot keep",
            OutlookImportError::ModelRejected => "the signature model refused the document",
        };
        f.write_str(text)
    }
}

impl std::error::Error for OutlookImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OutlookImportError::Source(e) => Some(e),
            _ => None,
        }
    }
}

/// Import an Outlook on the web roaming HTML signature, extracting inline `data:` PNG/JPEG/GIF
/// pictures and delegating sanitisation and `cid:` binding to [`crate::signature_import::import`].
pub fn import(name: &str, raw_html: &str) -> Result<Signature, OutlookImportError> {
    if clean_name(name).is_none() {
        return Err(OutlookImportError::BadName);
    }
    if raw_html.len() > MAX_RAW_HTML {
        return Err(OutlookImportError::RawHtmlTooLarge);
    }

    let sources = image_sources(raw_html).map_err(OutlookImportError::Source)?;
    let mut assets: Vec<Asset> = Vec::new();
    let mut total_bytes = 0usize;
    let mut rewrites: Vec<(Range<usize>, usize)> = Vec::new();

    for source in sources.iter().filter(|source| !source.in_template) {
        match picture_source(&source.src) {
            PictureSource::Web => continue,
            PictureSource::Cid(_) | PictureSource::Local => return Err(OutlookImportError::BadReference),
            PictureSource::Data => {
                let payload = parse_data_header(&source.src)?;
                let estimated = estimate_base64_len(payload);
                if estimated > MAX_PICTURE_BYTES {
                    return Err(OutlookImportError::PictureTooLarge);
                }

                let would_exceed_count = assets.len() >= MAX_PICTURES;
                let would_exceed_total = total_bytes.saturating_add(estimated) > MAX_PICTURES_BYTES;
                if would_exceed_count || would_exceed_total {
                    if let Some(existing_idx) = find_matching_asset_streaming(payload, estimated, &assets) {
                        rewrites.push((source.value_range.clone(), existing_idx));
                        continue;
                    }
                    return Err(if would_exceed_count { OutlookImportError::TooManyPictures } else { OutlookImportError::PicturesTooLarge });
                }

                let bytes = decode_base64(payload, estimated)?;
                if bytes.len() > MAX_PICTURE_BYTES {
                    return Err(OutlookImportError::PictureTooLarge);
                }
                let mime = picture_mime(&bytes).ok_or(OutlookImportError::UnsupportedPicture)?;
                let ext = mime_extension(mime).ok_or(OutlookImportError::UnsupportedPicture)?;

                if let Some(existing_idx) = assets.iter().position(|asset| asset.data == bytes) {
                    rewrites.push((source.value_range.clone(), existing_idx));
                    continue;
                }

                if assets.len() >= MAX_PICTURES {
                    return Err(OutlookImportError::TooManyPictures);
                }
                let next_total = total_bytes.saturating_add(bytes.len());
                if next_total > MAX_PICTURES_BYTES {
                    return Err(OutlookImportError::PicturesTooLarge);
                }

                let idx = assets.len();
                let asset_name = format!("outlook-image-{}.{ext}", idx.saturating_add(1));
                total_bytes = next_total;
                assets.push(Asset { name: asset_name, data: bytes });
                rewrites.push((source.value_range.clone(), idx));
            }
        }
    }

    let rewritten = rewrite_sources(raw_html, &rewrites, &assets)?;
    signature_import::import(name, &rewritten, &assets).map_err(map_import_error)
}

/// Whether `mime` is an allowed declared image MIME type in an RFC 2397 header.
fn is_allowed_declared_mime(mime: &str) -> bool {
    mime.eq_ignore_ascii_case("image/png")
        || mime.eq_ignore_ascii_case("image/jpeg")
        || mime.eq_ignore_ascii_case("image/jpg")
        || mime.eq_ignore_ascii_case("image/pjpeg")
        || mime.eq_ignore_ascii_case("image/gif")
}

/// Parse the RFC 2397 header before `,`, verifying an allowed declared image MIME type and a final
/// `;base64` parameter, and returning the raw base64 payload slice.
fn parse_data_header(src: &str) -> Result<&str, OutlookImportError> {
    let trimmed = src.trim_matches(|c: char| c.is_ascii_whitespace());
    let (head, payload) = trimmed.split_once(',').ok_or(OutlookImportError::BadDataUri)?;
    let clean_head: String = head.chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let rest = clean_head.trim().get(5..).ok_or(OutlookImportError::BadDataUri)?;
    let mut parts = rest.split(';').map(str::trim);
    if !is_allowed_declared_mime(parts.next().unwrap_or("")) {
        return Err(OutlookImportError::UnsupportedPicture);
    }
    let has_base64 = parts.next_back().is_some_and(|p| p.eq_ignore_ascii_case("base64"));
    if !has_base64 {
        return Err(OutlookImportError::NonBase64DataUri);
    }
    Ok(payload)
}

/// Estimated decoded byte count of a base64 payload before allocating or decoding.
fn estimate_base64_len(payload: &str) -> usize {
    let digits = payload.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').count();
    (digits / 4).saturating_mul(3).saturating_add((digits % 4).saturating_sub(1))
}

/// Stream-decode strict RFC 4648 standard base64 (skipping ASCII whitespace; rejecting bad chars,
/// `digits % 4 == 1`, bytes after `=`, or invalid padding). Returns `Ok(false)` when `on_byte`
/// stops early.
fn decode_base64_stream(payload: &str, mut on_byte: impl FnMut(u8) -> bool) -> Result<bool, OutlookImportError> {
    let mut bits: u32 = 0;
    let mut held: u32 = 0;
    let mut digits: usize = 0;
    let mut pads: usize = 0;
    for b in payload.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            pads = pads.saturating_add(1);
            if pads > 2 {
                return Err(OutlookImportError::InvalidBase64);
            }
            continue;
        }
        if pads > 0 {
            return Err(OutlookImportError::InvalidBase64);
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(OutlookImportError::InvalidBase64),
        };
        digits = digits.saturating_add(1);
        bits = (bits << 6) | u32::from(val);
        held += 6;
        if held >= 8 {
            held -= 8;
            let byte = ((bits >> held) & 0xff) as u8;
            bits &= (1u32 << held).saturating_sub(1);
            if !on_byte(byte) {
                return Ok(false);
            }
        }
    }
    if digits % 4 == 1 {
        return Err(OutlookImportError::InvalidBase64);
    }
    if pads > 0 && !digits.saturating_add(pads).is_multiple_of(4) {
        return Err(OutlookImportError::InvalidBase64);
    }
    Ok(true)
}

/// Zero-allocation check for whether `payload` decodes strictly to the exact bytes of an already
/// extracted asset of length `estimated`. Used when accepting a new asset would exceed the count
/// or total-byte cap, so duplicates still deduplicate without allocating.
fn find_matching_asset_streaming(payload: &str, estimated: usize, assets: &[Asset]) -> Option<usize> {
    let mut candidates: u16 = 0;
    for (i, asset) in assets.iter().enumerate() {
        if i < 16 && asset.data.len() == estimated {
            candidates |= 1u16 << i;
        }
    }
    if candidates == 0 {
        return None;
    }
    let mut pos = 0usize;
    let finished = decode_base64_stream(payload, |byte| {
        let mut mask = candidates;
        while mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            mask &= mask.wrapping_sub(1);
            if assets.get(idx).and_then(|a| a.data.get(pos)) != Some(&byte) {
                candidates &= !(1u16 << idx);
            }
        }
        pos = pos.saturating_add(1);
        candidates != 0
    })
    .ok()?;
    if !finished || pos != estimated || candidates == 0 {
        return None;
    }
    let idx = candidates.trailing_zeros() as usize;
    (idx < assets.len()).then_some(idx)
}

/// Decode strict RFC 4648 base64 into a freshly allocated buffer sized to `estimated`.
fn decode_base64(payload: &str, estimated: usize) -> Result<Vec<u8>, OutlookImportError> {
    let mut out = Vec::with_capacity(estimated);
    decode_base64_stream(payload, |byte| {
        out.push(byte);
        true
    })?;
    Ok(out)
}

/// Synthetic file extension chosen from magic-byte MIME type.
fn mime_extension(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

/// Rewrite only the recorded `src` value byte ranges, enforcing [`MAX_HTML`] before every append.
fn rewrite_sources(raw_html: &str, rewrites: &[(Range<usize>, usize)], assets: &[Asset]) -> Result<String, OutlookImportError> {
    let mut rewritten = String::with_capacity(raw_html.len().min(MAX_HTML));
    let mut at = 0usize;
    for (range, idx) in rewrites {
        if range.start < at || range.end > raw_html.len() || range.start >= range.end {
            return Err(OutlookImportError::ModelRejected);
        }
        let replacement = assets.get(*idx).ok_or(OutlookImportError::ModelRejected)?.name.as_str();
        let before = raw_html.get(at..range.start).ok_or(OutlookImportError::ModelRejected)?;
        if rewritten.len().saturating_add(before.len()).saturating_add(replacement.len()) > MAX_HTML {
            return Err(OutlookImportError::HtmlTooLarge);
        }
        rewritten.push_str(before);
        rewritten.push_str(replacement);
        at = range.end;
    }
    let tail = raw_html.get(at..).ok_or(OutlookImportError::ModelRejected)?;
    if rewritten.len().saturating_add(tail.len()) > MAX_HTML {
        return Err(OutlookImportError::HtmlTooLarge);
    }
    rewritten.push_str(tail);
    Ok(rewritten)
}

/// Map errors returned by the delegated file importer into [`OutlookImportError`].
fn map_import_error(err: ImportError) -> OutlookImportError {
    match err {
        ImportError::BadName => OutlookImportError::BadName,
        ImportError::HtmlTooLarge | ImportError::RewrittenHtmlTooLarge => OutlookImportError::HtmlTooLarge,
        ImportError::Source(e) => OutlookImportError::Source(e),
        ImportError::BadReference => OutlookImportError::BadReference,
        ImportError::TooManyPictures => OutlookImportError::TooManyPictures,
        ImportError::PictureTooLarge => OutlookImportError::PictureTooLarge,
        ImportError::PicturesTooLarge => OutlookImportError::PicturesTooLarge,
        ImportError::UnsupportedPicture => OutlookImportError::UnsupportedPicture,
        ImportError::TextTooLarge => OutlookImportError::TextTooLarge,
        ImportError::UnsupportedRepresentation => OutlookImportError::UnsupportedRepresentation,
        ImportError::BadAssetName
        | ImportError::DuplicateAsset
        | ImportError::MissingAsset
        | ImportError::UnusedAsset
        | ImportError::ModelRejected => OutlookImportError::ModelRejected,
    }
}

#[cfg(test)]
#[path = "outlook_signature_tests.rs"]
mod tests;
