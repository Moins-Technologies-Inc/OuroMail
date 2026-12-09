// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The link addresses a quote of a message can carry.

use crate::tokenizer::{Token, Tokenizer};
use crate::{MAX_INPUT_WITH_PICTURES, is_safe_url, truncate};

/// The address of every link a quote of `html` can carry ([`quotable`](crate::quotable), read in
/// any pane, with or without the pictures written into the message): the `href` of each `<a>` as
/// a quote writes it (its character references decoded; the first `href` of a tag counts), when
/// it is a link a quote keeps ([`is_safe_url`]: of at most [`mailcraft_link::MAX_LINK`] bytes),
/// in the order they stand.
///
/// For a reader that must have read every address before the quote goes out. More than any one
/// quote carries is listed, never less: a link the sender hid, or one behind where a pane stops
/// reading, is listed all the same. Takes any string, never panics, reads as far as a quote does
/// ([`MAX_INPUT`](crate::MAX_INPUT) bytes besides the pictures written into the message) and is
/// linear in it.
///
/// It lists what a quote of all of `html` carries. A quote of a piece of it, cut where the whole
/// holds no content (inside a comment, a `<style>`, a `<title>`, an attribute value), can keep
/// addresses this list does not have: list what was quoted then.
///
/// ```
/// let html = r#"<p><a href="https://example.org/a?b=1&amp;c=2">here</a> <a href="javascript:x()">not this</a></p>"#;
/// assert_eq!(mailcraft_html::quotable_links(html), ["https://example.org/a?b=1&c=2"]);
/// ```
pub fn quotable_links(html: &str) -> Vec<String> {
    Tokenizer::new(truncate(html, MAX_INPUT_WITH_PICTURES))
        .filter_map(|token| match token {
            Token::Open(tag) if tag.name == "a" => tag.attr("href").filter(|url| is_safe_url(url)),
            _ => None,
        })
        .collect()
}
