// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for the Outlook roaming HTML signature `data:` pre-importer (`outlook_signature`).

use std::error::Error as _;

use mailcraft_html::{ImageSourceError, image_sources};
use mailcraft_model::Signature;
use mailcraft_model::signature::{Layout, MAX_HTML, MAX_PICTURE_BYTES, MAX_PICTURES, MAX_PICTURES_BYTES, MAX_TEXT, picture_mime};
use proptest::prelude::*;

use crate::outlook_signature::{MAX_RAW_HTML, OutlookImportError, import};
use crate::rich::internal_cid;
use crate::signature_import::{self, Asset, ImportError, PictureSource, picture_source};

/// Valid 1x1 PNG (67 bytes).
const ONE_PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Minimal JPEG header + EOI bytes (`picture_mime` checks `\xff\xd8\xff`).
const TINY_JPEG: &[u8] =
    &[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xd9];

/// Minimal GIF89a bytes.
const TINY_GIF89A: &[u8] = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;";

/// Minimal GIF87a bytes.
const TINY_GIF87A: &[u8] = b"GIF87a\x01\x00\x01\x00\x00\x00\x00;";

/// Minimal WebP RIFF header bytes (must be refused for signatures).
const TINY_WEBP: &[u8] = b"RIFF\x18\x00\x00\x00WEBPVP8 \x0c\x00\x00\x00\x00\x00\x00\x00";

/// Minimal valid 1x1 24-bit BMP (58 bytes; must be refused for signatures).
const TINY_BMP: &[u8] = &[
    b'B', b'M', 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0,
];

/// Minimal valid ICO header + directory entry (22 bytes; must be refused for signatures).
const TINY_ICO: &[u8] = &[0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 1, 1, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 22, 0, 0, 0];

/// Standard RFC 4648 base64 encoder with `=` padding.
fn b64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let n = group.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= group.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Header-valid PNG of exact byte length `len` tagged with `tag` so distinct images differ.
fn sized_png(len: usize, tag: u8) -> Vec<u8> {
    assert!(len > ONE_PIXEL_PNG.len());
    let mut data = Vec::with_capacity(len);
    data.extend_from_slice(ONE_PIXEL_PNG);
    data.push(tag);
    data.resize(len, tag.wrapping_add(1));
    data
}

fn data_uri(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", b64(bytes))
}

#[test]
fn extracts_png_jpeg_gif_data_uris_and_rewrites_to_internal_cid() {
    let png_b64 = b64(ONE_PIXEL_PNG);
    // Insert RFC 4648 line breaks and spaces inside base64 to verify whitespace skipping.
    let wrapped_png: String = png_b64.as_bytes().chunks(16).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\r\n ");
    let jpeg_uri = format!("  DATA:Image/Pjpeg;name=photo.jpg;BASE64,{}  ", b64(TINY_JPEG));
    let gif_uri = data_uri("image/gif", TINY_GIF89A);
    let gif87_uri = data_uri("image/gif", TINY_GIF87A);

    let prefix = "<!DOCTYPE html>\n<style>p { color: #222; }</style>\n<!-- <img src=\"data:image/png;base64,decoy\"> -->\n<table cellpadding=\"0\"><tr><td><img src=\"";
    let mid1 = "\" alt=\"Logo\" width=\"120\"></td><td><img src='";
    let mid2 = "' alt=\"Portrait\" width=\"64\"></td></tr><tr><td><img src=\"";
    let mid3 = "\" alt=\"Badge\" width=\"32\"></td><td><img src=\"";
    let suffix = "\" alt=\"Mark\" width=\"24\"></td></tr></table><p data-note='<img src=\"decoy.png\">'>Avery Quinn</p>";

    let raw_html = format!("{prefix}data:image/png;base64,{wrapped_png}{mid1}{jpeg_uri}{mid2}{gif_uri}{mid3}{gif87_uri}{suffix}");

    let sig = import("Work", &raw_html).expect("valid PNG, JPEG and GIF data URIs must import");
    assert_eq!(sig.name, "Work");
    assert_eq!(sig.layout, Layout::Inline);
    assert_eq!(sig.pictures().len(), 4);

    assert_eq!(sig.pictures()[0].mime, "image/png");
    assert_eq!(sig.pictures()[0].name, "outlook-image-1.png");
    assert_eq!(sig.pictures()[0].data.as_slice(), ONE_PIXEL_PNG);
    assert_eq!(sig.pictures()[0].width, Some(120));
    assert_eq!(sig.pictures()[0].alt, "Logo");

    assert_eq!(sig.pictures()[1].mime, "image/jpeg");
    assert_eq!(sig.pictures()[1].name, "outlook-image-2.jpg");
    assert_eq!(sig.pictures()[1].data.as_slice(), TINY_JPEG);
    assert_eq!(sig.pictures()[1].width, Some(64));
    assert_eq!(sig.pictures()[1].alt, "Portrait");

    assert_eq!(sig.pictures()[2].mime, "image/gif");
    assert_eq!(sig.pictures()[2].name, "outlook-image-3.gif");
    assert_eq!(sig.pictures()[2].data.as_slice(), TINY_GIF89A);

    assert_eq!(sig.pictures()[3].mime, "image/gif");
    assert_eq!(sig.pictures()[3].name, "outlook-image-4.gif");
    assert_eq!(sig.pictures()[3].data.as_slice(), TINY_GIF87A);

    // Every byte outside the four `src` values is preserved verbatim.
    let expected_html = format!(
        "{prefix}cid:{c1}{mid1}cid:{c2}{mid2}cid:{c3}{mid3}cid:{c4}{suffix}",
        c1 = internal_cid(&sig.pictures()[0]),
        c2 = internal_cid(&sig.pictures()[1]),
        c3 = internal_cid(&sig.pictures()[2]),
        c4 = internal_cid(&sig.pictures()[3]),
    );
    assert_eq!(sig.html(), Some(expected_html.as_str()));
    assert_eq!(sig.body().pictures(), vec![1, 2, 3, 4]);

    // `image/jpg` alias is also accepted.
    let jpg_alias = format!("<img src=\"{}\" width=\"32\">", data_uri("image/jpg", TINY_JPEG));
    let sig_jpg = import("JpgAlias", &jpg_alias).expect("image/jpg alias must import");
    assert_eq!(sig_jpg.pictures()[0].mime, "image/jpeg");
    assert_eq!(sig_jpg.pictures()[0].name, "outlook-image-1.jpg");

    // Plain HTML with no images imports unchanged.
    let no_img = "<p>Kind regards,<br>Avery Quinn</p>";
    let plain_sig = import("Minimal", no_img).expect("HTML without images must import");
    assert_eq!(plain_sig.html(), Some(no_img));
    assert!(plain_sig.pictures().is_empty());

    // JSON round-trip preserves everything.
    let json = serde_json::to_string(&sig).expect("serialize signature");
    let back: Signature = serde_json::from_str(&json).expect("deserialize signature");
    assert_eq!(back, sig);
}

#[test]
fn deduplicates_identical_inline_data_images_into_one_picture() {
    let raw_b64 = b64(ONE_PIXEL_PNG);
    let wrapped_b64: String = raw_b64.as_bytes().chunks(12).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\n");
    let html = format!(
        "<p>Header</p><img src=\"data:image/png;base64,{raw_b64}\" width=\"48\" alt=\"Icon\"><p>Footer</p><img src=\"data:image/png;base64,{wrapped_b64}\" width=\"48\">"
    );
    let sig = import("Dedup", &html).expect("identical images must deduplicate");
    assert_eq!(sig.pictures().len(), 1);
    assert_eq!(sig.body().pictures(), vec![1, 1]);
    let cid = format!("cid:{}", internal_cid(&sig.pictures()[0]));
    assert_eq!(sig.html().unwrap().matches(&cid).count(), 2);

    // 11 references to the same PNG count once toward MAX_PICTURES.
    let eleven_same: String = (0..=MAX_PICTURES).map(|_| format!("<img src=\"data:image/png;base64,{raw_b64}\" width=\"20\">")).collect();
    let sig_11 = import("ElevenSame", &eleven_same).expect("11 identical images count as 1");
    assert_eq!(sig_11.pictures().len(), 1);
    assert_eq!(sig_11.body().pictures().len(), MAX_PICTURES + 1);

    // 3 references to the same 200 KB PNG count once toward MAX_PICTURES_BYTES (600 KB raw -> 200 KB deduped).
    let big = sized_png(200 * 1024, 9);
    let big_uri = data_uri("image/png", &big);
    let three_big = format!("<img src=\"{big_uri}\" width=\"50\"><img src=\"{big_uri}\" width=\"50\"><img src=\"{big_uri}\" width=\"50\">");
    let sig_big = import("ThreeBigSame", &three_big).expect("3 identical 200 KB images fit under 512 KB cap once deduped");
    assert_eq!(sig_big.pictures().len(), 1);
    assert_eq!(sig_big.picture_bytes(), 200 * 1024);

    // 10 distinct PNGs plus an 11th tag reusing PNG #1 succeeds without exceeding MAX_PICTURES.
    let mut ten_plus_dup = String::new();
    let first = sized_png(80, 0);
    for i in 0..MAX_PICTURES {
        let img = sized_png(80, i as u8);
        ten_plus_dup.push_str(&format!("<img src=\"{}\" width=\"24\">", data_uri("image/png", &img)));
    }
    ten_plus_dup.push_str(&format!("<img src=\"{}\" width=\"24\">", data_uri("image/png", &first)));
    let sig_10_dup = import("TenPlusDup", &ten_plus_dup).expect("duplicate after 10 distinct images must reuse slot");
    assert_eq!(sig_10_dup.pictures().len(), MAX_PICTURES);
    assert_eq!(sig_10_dup.body().pictures().len(), MAX_PICTURES + 1);
}

#[test]
fn rejects_svg_and_webp_and_non_base64_data_uris() {
    let svg_uri = data_uri("image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>");
    let svg_with_png_bytes = data_uri("image/svg+xml", ONE_PIXEL_PNG);
    let webp_uri = data_uri("image/webp", TINY_WEBP);
    let webp_with_png_bytes = data_uri("image/webp", ONE_PIXEL_PNG);
    let html_uri = data_uri("text/html", ONE_PIXEL_PNG);
    let empty_mime_uri = format!("data:;base64,{}", b64(ONE_PIXEL_PNG));

    for uri in [svg_uri, svg_with_png_bytes, webp_uri, webp_with_png_bytes, html_uri, empty_mime_uri] {
        let html = format!("<img src=\"{uri}\" width=\"32\">");
        assert_eq!(import("Work", &html), Err(OutlookImportError::UnsupportedPicture), "must reject {uri}");
    }

    for non_b64 in [
        "data:image/png,%89PNG%0D%0A%1A%0A",
        "data:image/png;charset=utf-8,%89PNG",
        &format!("data:image/png;base64;extra,{}", b64(ONE_PIXEL_PNG)),
        &format!("data:image/png;base64;,{}", b64(ONE_PIXEL_PNG)),
    ] {
        let html = format!("<img src=\"{non_b64}\" width=\"32\">");
        assert_eq!(import("Work", &html), Err(OutlookImportError::NonBase64DataUri), "must reject non-base64 {non_b64}");
    }

    for malformed in ["data:", "data:image/png;base64"] {
        let html = format!("<img src=\"{malformed}\" width=\"32\">");
        assert_eq!(import("Work", &html), Err(OutlookImportError::BadDataUri), "must reject malformed {malformed}");
    }

    for bad_b64 in [
        "data:image/png;base64,iVBOR*w0KGgo".to_string(),
        format!("data:image/png;base64,{}=AAAA", b64(ONE_PIXEL_PNG)),
        "data:image/png;base64,A".to_string(),
        "data:image/png;base64,AA===".to_string(),
        "data:image/png;base64,AAAA=".to_string(),
        "data:image/png;base64,iVBORw0KGgo-AA==".to_string(),
        "data:image/png;base64,iVBORw0KGgo_AA==".to_string(),
    ] {
        let html = format!("<img src=\"{bad_b64}\" width=\"32\">");
        assert_eq!(import("Work", &html), Err(OutlookImportError::InvalidBase64), "must reject bad base64 {bad_b64}");
    }
}

#[test]
fn rejects_mismatched_magic_bytes_even_with_image_png_header() {
    for bogus in [
        b"<html><body>not a png</body></html>".as_slice(),
        b"<svg xmlns='http://www.w3.org/2000/svg'></svg>".as_slice(),
        TINY_WEBP,
        b"\x89PNG\r\n\x1a".as_slice(),
        b"".as_slice(),
    ] {
        let html = format!("<img src=\"{}\" width=\"32\">", data_uri("image/png", bogus));
        assert_eq!(import("Work", &html), Err(OutlookImportError::UnsupportedPicture));
    }

    // Magic bytes decide the stored MIME type and synthetic extension, not the declared header.
    let jpeg_labelled_png = format!("<img src=\"{}\" width=\"32\">", data_uri("image/png", TINY_JPEG));
    let sig_jpeg = import("Work", &jpeg_labelled_png).expect("JPEG bytes with image/png header take magic-byte type");
    assert_eq!(sig_jpeg.pictures()[0].mime, "image/jpeg");
    assert_eq!(sig_jpeg.pictures()[0].name, "outlook-image-1.jpg");

    let png_labelled_jpeg = format!("<img src=\"{}\" width=\"32\">", data_uri("image/jpeg", ONE_PIXEL_PNG));
    let sig_png = import("Work", &png_labelled_jpeg).expect("PNG bytes with image/jpeg header take magic-byte type");
    assert_eq!(sig_png.pictures()[0].mime, "image/png");
    assert_eq!(sig_png.pictures()[0].name, "outlook-image-1.png");
}

#[test]
fn enforces_per_picture_256kb_total_512kb_and_ten_picture_caps_before_decoding() {
    // 1. Exact per-picture limit (256 KB) succeeds; 256 KB + 1 fails.
    let exact_one = sized_png(MAX_PICTURE_BYTES, 1);
    let html_exact_one = format!("<img src=\"{}\" width=\"40\">", data_uri("image/png", &exact_one));
    let sig_one = import("ExactOne", &html_exact_one).expect("exact 256 KB picture fits");
    assert_eq!(sig_one.picture_bytes(), MAX_PICTURE_BYTES);

    let over_one = sized_png(MAX_PICTURE_BYTES + 1, 2);
    let html_over_one = format!("<img src=\"{}\" width=\"40\">", data_uri("image/png", &over_one));
    assert_eq!(import("OverOne", &html_over_one), Err(OutlookImportError::PictureTooLarge));

    // Pre-decode check for per-picture cap: payload contains invalid base64 `'!'`, so decoding would
    // fail with `InvalidBase64` if the budget were not checked before decoding.
    let digits_over_one = (MAX_PICTURE_BYTES + 1).div_ceil(3) * 4;
    let hostile_over_one = format!("<img src=\"data:image/png;base64,{}!\" width=\"40\">", "A".repeat(digits_over_one));
    assert_eq!(import("PreDecodeOne", &hostile_over_one), Err(OutlookImportError::PictureTooLarge));

    // 2. Exact total limit (2 x 256 KB = 512 KB) succeeds; +1 tiny distinct picture fails.
    let second_256k = sized_png(MAX_PICTURE_BYTES, 3);
    let html_exact_total = format!(
        "<img src=\"{}\" width=\"40\"><img src=\"{}\" width=\"40\">",
        data_uri("image/png", &exact_one),
        data_uri("image/png", &second_256k),
    );
    let sig_total = import("ExactTotal", &html_exact_total).expect("exact 512 KB total fits");
    assert_eq!(sig_total.picture_bytes(), MAX_PICTURES_BYTES);

    let html_over_total = format!("{html_exact_total}<img src=\"{}\" width=\"40\">", data_uri("image/png", ONE_PIXEL_PNG));
    assert_eq!(import("OverTotal", &html_over_total), Err(OutlookImportError::PicturesTooLarge));

    // Pre-decode check for total cap: 2 valid 200 KB PNGs + 3rd payload of ~120 KB estimated bytes
    // containing `'!'` must fail with `PicturesTooLarge`, not `InvalidBase64`.
    let a200 = sized_png(200 * 1024, 10);
    let b200 = sized_png(200 * 1024, 11);
    let digits_120k = (120 * 1024_usize).div_ceil(3) * 4;
    let hostile_over_total = format!(
        "<img src=\"{}\" width=\"40\"><img src=\"{}\" width=\"40\"><img src=\"data:image/png;base64,{}!\" width=\"40\">",
        data_uri("image/png", &a200),
        data_uri("image/png", &b200),
        "A".repeat(digits_120k),
    );
    assert_eq!(import("PreDecodeTotal", &hostile_over_total), Err(OutlookImportError::PicturesTooLarge));

    // 3. Exact count limit (10 distinct pictures) succeeds; 11th distinct picture fails.
    let mut ten_html = String::new();
    for i in 0..MAX_PICTURES {
        let img = sized_png(80, i as u8);
        ten_html.push_str(&format!("<img src=\"{}\" width=\"24\">", data_uri("image/png", &img)));
    }
    let sig_ten = import("Ten", &ten_html).expect("10 distinct pictures fit");
    assert_eq!(sig_ten.pictures().len(), MAX_PICTURES);

    let eleventh = sized_png(80, 99);
    let eleven_html = format!("{ten_html}<img src=\"{}\" width=\"24\">", data_uri("image/png", &eleventh));
    assert_eq!(import("Eleven", &eleven_html), Err(OutlookImportError::TooManyPictures));

    // Pre-decode check for count cap: 11th payload with different size and invalid base64 `'!'`
    // must fail with `TooManyPictures`, not `InvalidBase64`.
    let hostile_eleven = format!("{ten_html}<img src=\"data:image/png;base64,{}!\" width=\"24\">", "A".repeat(120));
    assert_eq!(import("PreDecodeEleven", &hostile_eleven), Err(OutlookImportError::TooManyPictures));
}

#[test]
fn enforces_64kb_rewritten_html_cap_and_1mb_raw_html_cap() {
    // 1. Raw HTML at exact MAX_RAW_HTML (1 MiB) using 3 identical 250 KB PNGs + comment fits.
    let big = sized_png(250_000, 42);
    let big_uri = data_uri("image/png", &big);
    let imgs = format!("<p>Hi</p><img src=\"{big_uri}\" width=\"40\"><img src=\"{big_uri}\" width=\"40\"><img src=\"{big_uri}\" width=\"40\">");
    let comment_open = "<!--";
    let comment_close = "-->";
    assert!(imgs.len() + comment_open.len() + comment_close.len() < MAX_RAW_HTML);
    let pad = MAX_RAW_HTML - imgs.len() - comment_open.len() - comment_close.len();
    let exact_raw = format!("{imgs}{comment_open}{}{comment_close}", "a".repeat(pad));
    assert_eq!(exact_raw.len(), MAX_RAW_HTML);
    let sig_raw = import("ExactRaw", &exact_raw).expect("exact 1 MiB raw HTML with small rewritten HTML must fit");
    assert_eq!(sig_raw.pictures().len(), 1);
    assert!(sig_raw.html().unwrap().len() <= MAX_HTML);

    // Raw HTML 1 byte over MAX_RAW_HTML is refused before scanning.
    let over_raw = format!("{imgs}{comment_open}{}{comment_close}", "a".repeat(pad + 1));
    assert_eq!(over_raw.len(), MAX_RAW_HTML + 1);
    assert_eq!(import("OverRaw", &over_raw), Err(OutlookImportError::RawHtmlTooLarge));

    // 2. Rewritten HTML cap (MAX_HTML = 64 KB) checked both before and after cid: substitution.
    let png_uri = data_uri("image/png", ONE_PIXEL_PNG);
    let head = "<p>Hi</p><img src=\"";
    let tail_open = "\" width=\"40\"><!--";
    let tail_close = "-->";
    let cid_len = "cid:sig-1@signature.invalid".len();
    let fixed_after_cid = head.len() + cid_len + tail_open.len() + tail_close.len();

    let exact_rewritten = format!("{head}{png_uri}{tail_open}{}{tail_close}", "b".repeat(MAX_HTML - fixed_after_cid));
    let sig_64k = import("Exact64K", &exact_rewritten).expect("exact 64 KB final HTML must fit");
    assert_eq!(sig_64k.html().unwrap().len(), MAX_HTML);

    let over_by_one = format!("{head}{png_uri}{tail_open}{}{tail_close}", "b".repeat(MAX_HTML - fixed_after_cid + 1));
    assert_eq!(import("Over64KByOne", &over_by_one), Err(OutlookImportError::HtmlTooLarge));

    // Clearly over 64 KB even before cid: substitution (still well under 1 MiB raw cap).
    let over_70k = format!("<p>Hi</p><!--{}-->", "c".repeat(70 * 1024));
    assert_eq!(import("Over70K", &over_70k), Err(OutlookImportError::HtmlTooLarge));
}

#[test]
fn preserves_web_img_urls_and_refuses_local_paths_and_foreign_cids() {
    let png_uri = data_uri("image/png", ONE_PIXEL_PNG);
    let web_a = "https://example.org/banner.png";
    let web_b = "  HTTPS://example.org/social.png  ";
    let web_c = "http://example.org/badge.png";
    let html = format!(
        "<div><img src=\"{web_a}\" width=\"200\" alt=\"Banner\"><img src=\"{png_uri}\" width=\"40\" alt=\"Mark\"><img src=\"{web_b}\" width=\"24\"><img src=\"{web_c}\" width=\"24\"></div>"
    );
    let sig = import("WebAndData", &html).expect("safe web URLs stay untouched alongside data: images");
    assert_eq!(sig.pictures().len(), 1);
    let out = sig.html().unwrap();
    assert!(out.contains(web_a));
    assert!(out.contains(web_b));
    assert!(out.contains(web_c));
    assert!(!out.contains("data:image/"));

    for refused in [
        "logo.png",
        "./pics/logo.png",
        "../logo.png",
        "/etc/passwd",
        "file:///tmp/logo.png",
        "//example.org/logo.png",
        "http://",
        "ftp://example.org/logo.png",
        "javascript:alert(1)",
        "cid:part-1@example.org",
        "CID:sig-1@signature.invalid",
    ] {
        let bad = format!("<p>Hi</p><img src=\"{refused}\" width=\"40\">");
        assert_eq!(import("Refused", &bad), Err(OutlookImportError::BadReference), "must refuse {refused}");
    }
}

#[test]
fn file_importer_still_refuses_data_uris() {
    let png_uri = data_uri("image/png", ONE_PIXEL_PNG);
    let html = format!("<p>Alex Mercer</p><img src=\"{png_uri}\" width=\"48\" alt=\"Logo\">");

    // Control: Outlook pre-importer accepts it.
    let sig = import("OutlookOk", &html).expect("outlook_signature::import accepts valid data: PNG");
    assert_eq!(sig.pictures().len(), 1);

    // Regression: file importer and required_assets still refuse `data:` URIs.
    assert_eq!(signature_import::import("FileRefuses", &html, &[]), Err(ImportError::BadReference));
    assert_eq!(
        signature_import::import("FileRefusesWithAsset", &html, &[Asset { name: "outlook-image-1.png".into(), data: ONE_PIXEL_PNG.to_vec() }]),
        Err(ImportError::BadReference)
    );
    assert_eq!(signature_import::required_assets(&html), Err(ImportError::BadReference));
}

/// Strategy generating arbitrary hostile HTML and `data:` fragments.
fn hostile_piece() -> impl Strategy<Value = String> {
    let valid_png = data_uri("image/png", ONE_PIXEL_PNG);
    let valid_jpeg = data_uri("image/jpeg", TINY_JPEG);
    let valid_gif = data_uri("image/gif", TINY_GIF89A);
    prop_oneof![
        3 => prop::sample::select(vec![
            format!("<img src=\"{valid_png}\" width=\"32\">"),
            format!("<img src=\"{valid_jpeg}\" width=\"32\">"),
            format!("<img src=\"{valid_gif}\" width=\"32\">"),
            "<img src=\"data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=\">".to_string(),
            "<img src=\"data:image/webp;base64,UklGRhgAAABXRUJQVlA4\">".to_string(),
            "<img src=\"data:image/png,%89PNG\">".to_string(),
            "<img src=\"data:image/png;base64,not!valid==\">".to_string(),
            "<img src=\"data:image/png;base64,\">".to_string(),
            "<img src=\"data:\">".to_string(),
            "<img src=\"https://example.org/logo.png\">".to_string(),
            "<img src=\"http://\">".to_string(),
            "<img src=\"cid:x@example.org\">".to_string(),
            "<img src=\"local.png\">".to_string(),
            "<img src=\"\">".to_string(),
            "<img>".to_string(),
            "<img src=\"data:image/png;base64,AA\" style=\"display:none\">".to_string(),
            "<img src=\"data:image/png;base64,AA\" width=\"1\" height=\"1\">".to_string(),
        ]),
        2 => prop::sample::select(vec![
            "<p>", "</p>", "<table><tr><td>", "</td></tr></table>", "<template>", "</template>",
            "<style>p{color:red}</style>", "<base href=\"https://example.org/\">", "<!--", "-->",
            "<", "\"", "'", "Alex Mercer",
        ])
        .prop_map(str::to_string),
        1 => any::<char>().prop_map(String::from),
    ]
}

/// Strategy generating well-formed `<img>` tags with valid inline `data:` images (varied types,
/// quoting, whitespace wrapping, mixed-case headers, entity encoding, and distinct payloads) so a
/// substantial share of property-test cases reach `Ok` with extracted pictures.
fn valid_picture_piece() -> impl Strategy<Value = String> {
    let png_b64 = b64(ONE_PIXEL_PNG);
    let wrapped_png: String = png_b64.as_bytes().chunks(16).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\r\n ");
    let entity_png = png_b64.replace('=', "&#61;");
    let jpeg_b64 = b64(TINY_JPEG);
    let gif89_b64 = b64(TINY_GIF89A);
    let gif87_b64 = b64(TINY_GIF87A);
    let png2_b64 = b64(&sized_png(72, 3));
    prop::sample::select(vec![
        format!("<img src=\"data:image/png;base64,{png_b64}\" width=\"32\" alt=\"Logo\">"),
        format!("<img src='data:image/png;base64,{wrapped_png}' width='32'>"),
        format!("<img src=data:image/png;base64,{png_b64} width=32>"),
        format!("<img src=\"data&#58;image/png;base64,{entity_png}\" width=\"32\">"),
        format!("<img src=\"DATA:Image/Pjpeg;name=a&amp;b.jpg;BASE64,{jpeg_b64}\" width=\"32\">"),
        format!("<img src=\"data:image/gif;base64,{gif89_b64}\" width=\"32\">"),
        format!("<img src=\"data:image/gif;base64,{gif87_b64}\" width=\"32\">"),
        format!("<img src=\"data:image/png;base64,{png2_b64}\" width=\"32\">"),
    ])
}

fn valid_wrapper_piece() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "<p>Avery Quinn</p>".to_string(),
        "<p>日本語 · café 🚀</p>".to_string(),
        "<style>p { color: #222; }</style>".to_string(),
        "<table><tr><td>Northwind</td></tr></table>".to_string(),
        "<img src=\"https://example.org/banner.png\" width=\"120\">".to_string(),
        "<template><img src=\"data:image/png;base64,ignored\"></template>".to_string(),
        "<!-- comment -->".to_string(),
    ])
}

fn valid_picture_document() -> impl Strategy<Value = String> {
    (prop::collection::vec(valid_picture_piece(), 1..=5), prop::collection::vec(valid_wrapper_piece(), 0..=4)).prop_map(|(imgs, wrappers)| {
        let mut out = String::new();
        for (i, img) in imgs.iter().enumerate() {
            if let Some(w) = wrappers.get(i) {
                out.push_str(w);
            }
            out.push_str(img);
        }
        for w in wrappers.iter().skip(imgs.len()) {
            out.push_str(w);
        }
        out
    })
}

fn hostile_document() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => any::<String>(),
        4 => prop::collection::vec(hostile_piece(), 0..24).prop_map(|pieces| pieces.concat()),
        4 => valid_picture_document(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn property_test_hostile_html_and_data_uris_never_panic(name in "\\PC{0,32}", html in hostile_document()) {
        if let Ok(sig) = import(&name, &html) {
            let own = sig.html().expect("imported signature always keeps HTML");
            prop_assert!(own.len() <= MAX_HTML);
            prop_assert!(sig.pictures().len() <= MAX_PICTURES);
            prop_assert!(sig.picture_bytes() <= MAX_PICTURES_BYTES);
            prop_assert_eq!(sig.layout, Layout::Inline);
            for picture in sig.pictures() {
                prop_assert!(picture.data.len() <= MAX_PICTURE_BYTES);
                prop_assert_eq!(picture_mime(&picture.data), Some(picture.mime.as_str()));
                let cid = format!("cid:{}", internal_cid(picture));
                prop_assert!(own.contains(&cid));
            }
            if let Ok(sources) = image_sources(own) {
                for src in sources.iter().filter(|s| !s.in_template) {
                    prop_assert!(!matches!(picture_source(&src.src), PictureSource::Data), "leaked data: URI in {own:?}");
                }
            }
        }
    }
}

#[test]
fn imports_spike_shaped_outlook_signature_with_tables_style_and_inline_pngs() {
    // Matches Spike A measurements: HTML fragment with 1 <style> block, 3 tables, 3 inline
    // data:image/png;base64 pictures (1.5 KB, 8 KB, 18 KB), ~45 KB raw HTML and ~6 KB after
    // extracting the data: images.
    let img_icon = sized_png(1_536, 1);
    let img_logo = sized_png(8_192, 2);
    let img_banner = sized_png(18_432, 3);

    let style_block = concat!(
        "<style type=\"text/css\">\n",
        ".sig-root { font-family: Arial, Helvetica, sans-serif; font-size: 12px; color: #222222; }\n",
        ".sig-name { font-size: 14px; font-weight: bold; color: #1b365d; }\n",
        ".sig-muted { font-size: 11px; color: #5a6573; }\n",
        "table.sig-grid { border-collapse: collapse; mso-table-lspace: 0pt; mso-table-rspace: 0pt; }\n",
        "td.sig-cell { vertical-align: top; padding: 4px 8px; }\n",
        "</style>\n",
    );

    // Realistic ~5 KB HTML body across 3 tables (outer card, contact grid, footer bar).
    let disclaimer = "This synthetic notice is for example.org testing only. ".repeat(65);
    let raw_html = format!(
        "{style_block}<div class=\"sig-root\"><table class=\"sig-grid\" width=\"560\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr><td class=\"sig-cell\" width=\"120\"><img src=\"{logo}\" alt=\"Northwind Logo\" width=\"110\" height=\"40\" style=\"border:0\"></td><td class=\"sig-cell\"><table class=\"sig-grid\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr><td class=\"sig-name\">Alex Mercer</td></tr><tr><td class=\"sig-muted\">Principal Engineer · Northwind Systems</td></tr><tr><td class=\"sig-muted\"><a href=\"mailto:alex@example.org\">alex@example.org</a> · <a href=\"https://example.org\">example.org</a></td></tr><tr><td class=\"sig-muted\"><img src=\"{icon}\" alt=\"Phone\" width=\"16\" height=\"16\"> +1 555 010 0199</td></tr></table></td></tr></table><table class=\"sig-grid\" width=\"560\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr><td class=\"sig-cell\"><img src=\"{banner}\" alt=\"Annual Summit Banner\" width=\"540\" height=\"64\" style=\"border:0\"></td></tr><tr><td class=\"sig-muted\">{disclaimer}</td></tr></table></div>",
        logo = data_uri("image/png", &img_logo),
        icon = data_uri("image/png", &img_icon),
        banner = data_uri("image/png", &img_banner),
    );

    assert!((40_000..=50_000).contains(&raw_html.len()), "expected ~45 KB spike-shaped fixture, got {} bytes", raw_html.len());

    let sig = import("Outlook Work", &raw_html).expect("spike-shaped Outlook signature must import");
    assert_eq!(sig.name, "Outlook Work");
    assert_eq!(sig.layout, Layout::Inline);
    assert_eq!(sig.pictures().len(), 3);
    assert_eq!(sig.pictures()[0].data.as_slice(), img_logo.as_slice());
    assert_eq!(sig.pictures()[1].data.as_slice(), img_icon.as_slice());
    assert_eq!(sig.pictures()[2].data.as_slice(), img_banner.as_slice());
    assert!(sig.pictures().iter().all(|p| p.mime == "image/png"));

    let out = sig.html().expect("signature keeps HTML");
    assert!(out.len() < 10_000, "stripped HTML should be ~5-6 KB, got {}", out.len());
    assert!(out.contains("<style type=\"text/css\">"));
    assert_eq!(out.matches("<table").count(), 3);
    assert!(!out.contains("data:image/"));
    for picture in sig.pictures() {
        assert!(out.contains(&format!("cid:{}", internal_cid(picture))));
    }

    let json = serde_json::to_string(&sig).expect("serialize");
    let back: Signature = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, sig);
}

#[test]
fn propagates_template_skip_hidden_picture_text_cap_and_error_display() {
    let png_uri = data_uri("image/png", ONE_PIXEL_PNG);

    // Empty/whitespace name -> BadName.
    assert_eq!(import("   ", "<p>Hi</p>",), Err(OutlookImportError::BadName));

    // Picture inside `<template>` is skipped by the pre-importer (left untouched for engine save gate).
    let with_template = format!("<p>Hi</p><template><img src=\"data:image/png;base64,ignored\"></template><img src=\"{png_uri}\" width=\"40\">");
    let sig_tpl = import("WithTemplate", &with_template).expect("template image is skipped by pre-importer");
    assert_eq!(sig_tpl.pictures().len(), 1);
    assert!(sig_tpl.html().unwrap().contains("<template><img src=\"data:image/png;base64,ignored\"></template>"));

    // Hidden visible picture -> UnsupportedRepresentation from signature_import::import.
    let hidden = format!("<div style=\"display:none\"><img src=\"{png_uri}\" width=\"40\"></div>");
    assert_eq!(import("Hidden", &hidden), Err(OutlookImportError::UnsupportedRepresentation));

    // Stand-in text over MAX_TEXT -> TextTooLarge.
    let long_text = format!("<p>{}</p>", "x".repeat(MAX_TEXT + 50));
    assert_eq!(import("LongText", &long_text), Err(OutlookImportError::TextTooLarge));

    // Scanner refusal propagates as Source(ImageSourceError).
    let with_base = format!("<base href=\"https://example.org/\"><img src=\"{png_uri}\" width=\"40\">");
    let err = import("WithBase", &with_base).unwrap_err();
    assert_eq!(err, OutlookImportError::Source(ImageSourceError::UnsupportedBase));
    assert!(err.source().is_some());
    assert!(!err.to_string().is_empty());

    // Every error variant formats cleanly with no leak of input data.
    for variant in [
        OutlookImportError::BadName,
        OutlookImportError::RawHtmlTooLarge,
        OutlookImportError::HtmlTooLarge,
        OutlookImportError::Source(ImageSourceError::UnclosedTag),
        OutlookImportError::BadReference,
        OutlookImportError::BadDataUri,
        OutlookImportError::NonBase64DataUri,
        OutlookImportError::InvalidBase64,
        OutlookImportError::TooManyPictures,
        OutlookImportError::PictureTooLarge,
        OutlookImportError::PicturesTooLarge,
        OutlookImportError::UnsupportedPicture,
        OutlookImportError::TextTooLarge,
        OutlookImportError::UnsupportedRepresentation,
        OutlookImportError::ModelRejected,
    ] {
        assert!(!variant.to_string().is_empty());
    }
}

/// Exact count of non-whitespace, non-`=` characters that yields `estimate_base64_len == bytes`.
fn b64_digits_for_exact_bytes(bytes: usize) -> usize {
    match bytes % 3 {
        0 => (bytes / 3) * 4,
        1 => (bytes / 3) * 4 + 2,
        _ => (bytes / 3) * 4 + 3,
    }
}

#[test]
fn rejects_mid_payload_base64_pad_with_valid_pad_count() {
    // 68-byte PNG encodes to 91 base64 digits + 1 trailing `=` (`pads == 1 <= 2`, 92 % 4 == 0).
    // Moving that single `=` inside the payload leaves total length and pad count valid, so only
    // the mid-payload pad guard rejects it.
    let png68 = sized_png(68, 7);
    let mut one_pad_mid = b64(&png68);
    assert!(one_pad_mid.ends_with('=') && !one_pad_mid.ends_with("=="));
    one_pad_mid.pop();
    one_pad_mid.insert(8, '=');
    let html_one_pad = format!("<img src=\"data:image/png;base64,{one_pad_mid}\" width=\"32\">");
    assert_eq!(import("MidPadOne", &html_one_pad), Err(OutlookImportError::InvalidBase64));

    // 67-byte PNG encodes to 90 base64 digits + 2 trailing `=` (`pads == 2 <= 2`, 92 % 4 == 0).
    // Moving one `=` inside the payload keeps `pads == 2` and length % 4 == 0.
    let mut two_pad_mid = b64(ONE_PIXEL_PNG);
    assert!(two_pad_mid.ends_with("=="));
    two_pad_mid.pop();
    two_pad_mid.insert(8, '=');
    let html_two_pad = format!("<img src=\"data:image/png;base64,{two_pad_mid}\" width=\"32\">");
    assert_eq!(import("MidPadTwo", &html_two_pad), Err(OutlookImportError::InvalidBase64));
}

#[test]
fn checks_magic_bytes_for_every_image_in_multi_image_signature() {
    // Image 1 matches its declared header, while images 2 and 3 disagree: magic bytes must decide
    // stored MIME type and synthetic extension for every image, not only the first.
    let html = format!(
        "<p>Team</p><img src=\"{}\" width=\"32\"><img src=\"{}\" width=\"32\"><img src=\"{}\" width=\"32\">",
        data_uri("image/png", ONE_PIXEL_PNG),
        data_uri("image/png", TINY_JPEG),
        data_uri("image/jpeg", TINY_GIF89A),
    );
    let sig = import("MultiMagic", &html).expect("later images must take magic-byte MIME and extension");
    assert_eq!(sig.pictures().len(), 3);
    assert_eq!(sig.pictures()[0].mime, "image/png");
    assert_eq!(sig.pictures()[0].name, "outlook-image-1.png");
    assert_eq!(sig.pictures()[0].data.as_slice(), ONE_PIXEL_PNG);
    assert_eq!(sig.pictures()[1].mime, "image/jpeg");
    assert_eq!(sig.pictures()[1].name, "outlook-image-2.jpg");
    assert_eq!(sig.pictures()[1].data.as_slice(), TINY_JPEG);
    assert_eq!(sig.pictures()[2].mime, "image/gif");
    assert_eq!(sig.pictures()[2].name, "outlook-image-3.gif");
    assert_eq!(sig.pictures()[2].data.as_slice(), TINY_GIF89A);

    // A valid first image must not suppress magic-byte refusal on a later disguised/unsupported image.
    for bad_second in [b"<html><body>not a png</body></html>".as_slice(), TINY_WEBP, TINY_BMP, TINY_ICO] {
        let html_bad = format!(
            "<img src=\"{}\" width=\"32\"><img src=\"{}\" width=\"32\">",
            data_uri("image/png", ONE_PIXEL_PNG),
            data_uri("image/png", bad_second),
        );
        assert_eq!(import("MultiMagicBad", &html_bad), Err(OutlookImportError::UnsupportedPicture));
    }
}

#[test]
fn enforces_exact_cap_boundaries_before_and_after_decoding() {
    // 1. Per-picture cap (MAX_PICTURE_BYTES = 262,144): exact cap vs exact cap + 1 byte.
    let exact_one = sized_png(MAX_PICTURE_BYTES, 21);
    let html_exact_one = format!("<img src=\"{}\" width=\"40\">", data_uri("image/png", &exact_one));
    let sig_one = import("ExactCapOne", &html_exact_one).expect("exact MAX_PICTURE_BYTES fits");
    assert_eq!(sig_one.picture_bytes(), MAX_PICTURE_BYTES);

    // Hostile payload at exact MAX_PICTURE_BYTES (`estimated == 262,144`) passes the pre-decode
    // cap and fails during base64 decoding (`InvalidBase64`).
    let digits_at_one = b64_digits_for_exact_bytes(MAX_PICTURE_BYTES);
    let hostile_at_one = format!("<img src=\"data:image/png;base64,{}!\" width=\"40\">", "A".repeat(digits_at_one - 1));
    assert_eq!(import("PreDecodeAtOne", &hostile_at_one), Err(OutlookImportError::InvalidBase64));

    // Valid and hostile payloads at exact MAX_PICTURE_BYTES + 1 (`262,145` bytes).
    let over_one = sized_png(MAX_PICTURE_BYTES + 1, 22);
    let html_over_one = format!("<img src=\"{}\" width=\"40\">", data_uri("image/png", &over_one));
    assert_eq!(import("ExactOverOne", &html_over_one), Err(OutlookImportError::PictureTooLarge));

    let digits_over_one = b64_digits_for_exact_bytes(MAX_PICTURE_BYTES + 1);
    let hostile_over_one = format!("<img src=\"data:image/png;base64,{}!\" width=\"40\">", "A".repeat(digits_over_one - 1));
    assert_eq!(import("PreDecodeExactOverOne", &hostile_over_one), Err(OutlookImportError::PictureTooLarge));

    // 2. Total pictures cap (MAX_PICTURES_BYTES = 524,288): exact cap vs exact cap + 1 byte.
    let a200 = sized_png(200 * 1024, 31);
    let b200 = sized_png(200 * 1024, 32);
    let rem = MAX_PICTURES_BYTES - 2 * (200 * 1024);
    assert_eq!(rem, 112 * 1024);
    let exact_rem = sized_png(rem, 33);
    let two_200 = format!("<img src=\"{}\" width=\"40\"><img src=\"{}\" width=\"40\">", data_uri("image/png", &a200), data_uri("image/png", &b200));

    let html_exact_total = format!("{two_200}<img src=\"{}\" width=\"40\">", data_uri("image/png", &exact_rem));
    assert!(html_exact_total.len() <= MAX_RAW_HTML);
    let sig_total = import("ExactCapTotal", &html_exact_total).expect("exact MAX_PICTURES_BYTES total fits");
    assert_eq!(sig_total.picture_bytes(), MAX_PICTURES_BYTES);

    // Hostile 3rd image at exact remaining total budget (`total + estimated == 524,288`) passes
    // pre-decode budget and fails in decode with `InvalidBase64`.
    let digits_at_rem = b64_digits_for_exact_bytes(rem);
    let hostile_at_total = format!("{two_200}<img src=\"data:image/png;base64,{}!\" width=\"40\">", "A".repeat(digits_at_rem - 1));
    assert_eq!(import("PreDecodeAtTotal", &hostile_at_total), Err(OutlookImportError::InvalidBase64));

    // Valid and hostile 3rd image at exact MAX_PICTURES_BYTES + 1 (`524,289` bytes total).
    let over_rem = sized_png(rem + 1, 34);
    let html_over_total = format!("{two_200}<img src=\"{}\" width=\"40\">", data_uri("image/png", &over_rem));
    assert!(html_over_total.len() <= MAX_RAW_HTML);
    assert_eq!(import("ExactOverTotal", &html_over_total), Err(OutlookImportError::PicturesTooLarge));

    let digits_over_rem = b64_digits_for_exact_bytes(rem + 1);
    let hostile_over_total = format!("{two_200}<img src=\"data:image/png;base64,{}!\" width=\"40\">", "A".repeat(digits_over_rem - 1));
    assert!(hostile_over_total.len() <= MAX_RAW_HTML);
    assert_eq!(import("PreDecodeExactOverTotal", &hostile_over_total), Err(OutlookImportError::PicturesTooLarge));

    // 3. Picture count cap (MAX_PICTURES = 10): exact 10 vs 11, before and after decoding.
    let mut nine_html = String::new();
    for i in 0..(MAX_PICTURES - 1) {
        let img = sized_png(80, i as u8);
        nine_html.push_str(&format!("<img src=\"{}\" width=\"24\">", data_uri("image/png", &img)));
    }
    let hostile_tenth = format!("{nine_html}<img src=\"data:image/png;base64,{}!\" width=\"24\">", "A".repeat(107));
    assert_eq!(import("PreDecodeTenth", &hostile_tenth), Err(OutlookImportError::InvalidBase64));

    let tenth = sized_png(80, 9);
    let ten_html = format!("{nine_html}<img src=\"{}\" width=\"24\">", data_uri("image/png", &tenth));
    let sig_ten = import("ExactTen", &ten_html).expect("exact 10 distinct pictures fit");
    assert_eq!(sig_ten.pictures().len(), MAX_PICTURES);

    let eleventh = sized_png(80, 10);
    let eleven_html = format!("{ten_html}<img src=\"{}\" width=\"24\">", data_uri("image/png", &eleventh));
    assert_eq!(import("ExactEleven", &eleven_html), Err(OutlookImportError::TooManyPictures));

    // 11th hostile payload with same estimated size (80 bytes) as existing assets (exercises
    // streaming dedupe rejection before allocating) and with a distinct size (90 bytes).
    let digits_80 = b64_digits_for_exact_bytes(80);
    let hostile_eleven_same_size = format!("{ten_html}<img src=\"data:image/png;base64,{}!\" width=\"24\">", "A".repeat(digits_80 - 1));
    assert_eq!(import("PreDecodeElevenSameSize", &hostile_eleven_same_size), Err(OutlookImportError::TooManyPictures));

    let digits_90 = b64_digits_for_exact_bytes(90);
    let hostile_eleven_diff_size = format!("{ten_html}<img src=\"data:image/png;base64,{}!\" width=\"24\">", "A".repeat(digits_90 - 1));
    assert_eq!(import("PreDecodeElevenDiffSize", &hostile_eleven_diff_size), Err(OutlookImportError::TooManyPictures));
}

#[test]
fn imports_unquoted_and_entity_encoded_src_attributes_verbatim() {
    let png_b64 = b64(ONE_PIXEL_PNG);

    // Unquoted `src=data:...` value range is rewritten while surrounding bytes stay intact.
    let unquoted = format!("<p>Hi</p><img src=data:image/png;base64,{png_b64} width=32>");
    let sig_unquoted = import("Unquoted", &unquoted).expect("unquoted data: src must import");
    assert_eq!(sig_unquoted.pictures().len(), 1);
    assert_eq!(sig_unquoted.pictures()[0].data.as_slice(), ONE_PIXEL_PNG);
    let expected_unquoted = format!("<p>Hi</p><img src=cid:{} width=32>", internal_cid(&sig_unquoted.pictures()[0]));
    assert_eq!(sig_unquoted.html(), Some(expected_unquoted.as_str()));

    // Entity-encoded scheme (`data&#58;`) and padding (`&#61;`) decoded by the HTML tokenizer.
    let entity_pad = png_b64.replace('=', "&#61;");
    let entity_scheme = format!("<p>Entity</p><img src=\"data&#58;image/png;base64,{entity_pad}\" width=\"32\">");
    let sig_entity = import("EntityScheme", &entity_scheme).expect("entity-encoded data: src must import");
    assert_eq!(sig_entity.pictures().len(), 1);
    assert_eq!(sig_entity.pictures()[0].data.as_slice(), ONE_PIXEL_PNG);
    let expected_entity = format!("<p>Entity</p><img src=\"cid:{}\" width=\"32\">", internal_cid(&sig_entity.pictures()[0]));
    assert_eq!(sig_entity.html(), Some(expected_entity.as_str()));

    // `&amp;` inside an RFC 2397 header parameter before `;base64` is unescaped cleanly and imports.
    let entity_param = format!("<p>Param</p><img src=\"data:image/png;name=a&amp;b.png;base64,{png_b64}\" width=\"32\">");
    let sig_param = import("EntityParam", &entity_param).expect("&amp; in data: header parameter must import");
    assert_eq!(sig_param.pictures().len(), 1);
    assert_eq!(sig_param.pictures()[0].data.as_slice(), ONE_PIXEL_PNG);

    // `&amp;` inside the base64 payload decodes to literal `&`, which is rejected as invalid base64.
    let entity_payload = "<img src=\"data:image/png;base64,iVBOR&amp;AAAA\" width=\"32\">";
    assert_eq!(import("EntityPayload", entity_payload), Err(OutlookImportError::InvalidBase64));

    // `&amp;` inside a preserved web image URL stays verbatim.
    let web_amp = "<p>Web</p><img src=\"https://example.org/badge.png?x=1&amp;y=2\" width=\"32\">";
    let sig_web = import("WebAmp", web_amp).expect("web URL with &amp; stays untouched");
    assert!(sig_web.pictures().is_empty());
    assert_eq!(sig_web.html(), Some(web_amp));
}

#[test]
fn refuses_percent_encoded_base64_payload_characters() {
    // Tokenizer decodes HTML entities only (never percent-decoding), and strict RFC 4648 base64
    // rejects `%`: `%3D` replacing `=` padding and `%0A` inside the payload both return InvalidBase64.
    let pct_pad = b64(ONE_PIXEL_PNG).replace('=', "%3D");
    let html_pct_pad = format!("<img src=\"data:image/png;base64,{pct_pad}\" width=\"32\">");
    assert_eq!(import("PercentPad", &html_pct_pad), Err(OutlookImportError::InvalidBase64));

    let raw_b64 = b64(ONE_PIXEL_PNG);
    let (head, tail) = raw_b64.split_at(16);
    let html_pct_nl = format!("<img src=\"data:image/png;base64,{head}%0A{tail}\" width=\"32\">");
    assert_eq!(import("PercentNewline", &html_pct_nl), Err(OutlookImportError::InvalidBase64));
}

#[test]
fn refuses_bmp_and_ico_bytes_even_under_image_png_header() {
    for (label, bytes) in [("image/png", TINY_BMP), ("image/bmp", TINY_BMP), ("image/png", TINY_ICO), ("image/x-icon", TINY_ICO)] {
        let html = format!("<img src=\"{}\" width=\"32\">", data_uri(label, bytes));
        assert_eq!(import("BmpIco", &html), Err(OutlookImportError::UnsupportedPicture), "must refuse {label}");
    }
}

#[test]
fn preserves_adjacent_multibyte_utf8_verbatim_around_rewritten_ranges() {
    let png_uri = data_uri("image/png", ONE_PIXEL_PNG);
    let jpeg_uri = data_uri("image/jpeg", TINY_JPEG);

    let prefix = "<p>日本語é🚀</p><img title=\"café — naïve\" src=\"";
    let mid = "\" alt=\"✨日本語\"><span>Übung</span><img src=";
    let suffix = " alt=\"終わり\"><p>Привет мир 🌍</p>";

    let raw = format!("{prefix}{png_uri}{mid}{jpeg_uri}{suffix}");
    let sig = import("Utf8Adjacent", &raw).expect("multi-byte UTF-8 adjacent to rewritten ranges must import");
    assert_eq!(sig.pictures().len(), 2);
    assert_eq!(sig.pictures()[0].data.as_slice(), ONE_PIXEL_PNG);
    assert_eq!(sig.pictures()[1].data.as_slice(), TINY_JPEG);

    let expected = format!("{prefix}cid:{c1}{mid}cid:{c2}{suffix}", c1 = internal_cid(&sig.pictures()[0]), c2 = internal_cid(&sig.pictures()[1]),);
    assert_eq!(sig.html(), Some(expected.as_str()));
}

#[test]
fn prevents_synthetic_outlook_image_name_collision_with_attacker_markup() {
    let png_uri = data_uri("image/png", ONE_PIXEL_PNG);

    // Attacker `outlook-image-1.png` before or after a `data:` image is classified `Local` in pass 1
    // and refused with `BadReference` — never bound to the decoded `data:` picture.
    let before = format!("<img src=\"outlook-image-1.png\" width=\"32\"><img src=\"{png_uri}\" width=\"32\">");
    assert_eq!(import("CollideBefore", &before), Err(OutlookImportError::BadReference));

    let after = format!("<img src=\"{png_uri}\" width=\"32\"><img src=\"outlook-image-1.png\" width=\"32\">");
    assert_eq!(import("CollideAfter", &after), Err(OutlookImportError::BadReference));

    let dot_rel = format!("<img src=\"{png_uri}\" width=\"32\"><img src=\"./outlook-image-1.png\" width=\"32\">");
    assert_eq!(import("CollideDotRel", &dot_rel), Err(OutlookImportError::BadReference));

    // Inside `<template>`, attacker `outlook-image-1.png` is skipped by both passes: never rewritten
    // to `cid:` and never bound to picture 1.
    let in_template = format!("<template><img src=\"outlook-image-1.png\" width=\"32\"></template><img src=\"{png_uri}\" width=\"32\">");
    let sig_tpl = import("CollideTemplate", &in_template).expect("template attacker img is skipped, not bound");
    assert_eq!(sig_tpl.pictures().len(), 1);
    assert_eq!(sig_tpl.body().pictures(), vec![1]);
    let out_tpl = sig_tpl.html().expect("signature keeps HTML");
    assert!(out_tpl.contains("<template><img src=\"outlook-image-1.png\" width=\"32\"></template>"));
    assert_eq!(out_tpl.matches(&format!("cid:{}", internal_cid(&sig_tpl.pictures()[0]))).count(), 1);

    // Duplicate `src` attribute carrying both a `data:` URI and `outlook-image-1.png` fails closed.
    let dup_attr = format!("<img src=\"{png_uri}\" src=\"outlook-image-1.png\" width=\"32\">");
    assert_eq!(import("CollideDupAttr", &dup_attr), Err(OutlookImportError::UnsupportedRepresentation));
}

#[test]
fn property_generator_reaches_ok_with_pictures_often() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    let mut runner = TestRunner::new_with_rng(Config::default(), TestRng::deterministic_rng(RngAlgorithm::ChaCha));
    let strategy = ("\\PC{0,32}", hostile_document());
    let cases = 256usize;
    let mut ok_total = 0usize;
    let mut ok_with_pictures = 0usize;
    for _ in 0..cases {
        let tree = strategy.new_tree(&mut runner).expect("generate test case");
        let (name, html) = tree.current();
        if let Ok(sig) = import(&name, &html) {
            ok_total += 1;
            if !sig.pictures().is_empty() {
                ok_with_pictures += 1;
            }
        }
    }
    eprintln!("proptest generator sample ({cases} cases): ok_total={ok_total}, ok_with_pictures={ok_with_pictures}");
    assert!(
        ok_with_pictures * 4 >= cases,
        "expected at least 25% of generated cases to reach Ok with pictures, got {ok_with_pictures}/{cases} (ok_total={ok_total})"
    );
}
