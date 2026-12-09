// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 8 (security review R7-N1, correctness review R7-C1): the two pieces a
//! message made again from another (a draft opened again, a message sent opened to send again)
//! takes of that message's HTML, and what it takes of each.
//!
//! The program's quote mark is found as plain text. What stands above the first one becomes the
//! text being written; what stands from it to the end of the body is made fit to quote again on
//! its own. Whatever opens in front of the mark and makes the rest no content of the whole
//! message (a comment, `<script>`, `<style>`, `<title>`, `<textarea>`, an attribute value, a
//! hidden block) is not there for either piece: a link or a line the whole message holds as
//! nothing at all is a real one in the message made again. So the split is made in one place
//! ([`pieces`]: `cmd::compose::reopened` writes from it), and the reader of a message an agent's
//! command brought in reads what the message made again takes of both ([`carried`], in
//! [`super::agent_made`]), besides the whole message.

use super::link_addresses::paragraph_links;
use super::resulting_lines::paragraphs_words;
use crate::cmd::compose::QUOTE_MARK;

/// The two pieces of a message's HTML that holds the quote mark.
pub(crate) struct Pieces<'a> {
    /// What stands above the first mark: the text being written, as it was.
    pub(crate) above: &'a str,
    /// What stands from the first mark to the last `</body>` behind it (to the end without
    /// one), made fit to quote again on its own (`mailcraft_html::quotable`).
    pub(crate) quoted: String,
}

/// What a message made again takes of a message's HTML around the quote mark.
pub(super) struct Carried {
    /// The link addresses of both pieces: those the draft reader (`from_html_with_pictures`, any
    /// `safe_link` scheme) keeps above the mark, then every one the quoted piece can carry
    /// (`mailcraft_html::quotable_links`).
    pub(super) links: Vec<String>,
    /// The text above the mark as the draft reader keeps it (tables flattened, no picture runs),
    /// then the quoted piece as its text part says it (`mailcraft_html::quote_to_text`). A saved
    /// draft signature snapshot is read separately in [`super::agent_made`].
    pub(super) texts: [String; 2],
}

/// `html` in the two pieces a message made again takes it in; `None` when it holds no quote
/// mark (it is then taken whole, as the text being written).
pub(crate) fn pieces(html: &str) -> Option<Pieces<'_>> {
    let at = html.find(QUOTE_MARK)?;
    let end = html.rfind("</body>").filter(|end| *end >= at).unwrap_or(html.len());
    let quoted = mailcraft_html::quotable(html.get(at..end).unwrap_or("")).trim_end().to_string();
    Some(Pieces { above: html.get(..at).unwrap_or(""), quoted })
}

/// What a message made again takes of `html`'s two pieces ([`pieces`]), for a reader that must
/// have read it before the message opens; `None` when `html` holds no quote mark (the whole
/// message is all there is to read).
pub(super) fn carried(html: &str) -> Option<Carried> {
    let Pieces { above, quoted } = pieces(html)?;
    let above = mailcraft_mime_model::rich::from_html_with_pictures(above, &mut |_| None);
    let mut links: Vec<String> = above.paragraphs().iter().flat_map(paragraph_links).map(str::to_string).collect();
    links.extend(mailcraft_html::quotable_links(&quoted));
    let above_text = paragraphs_words(above.paragraphs().iter(), &|_| None);
    Some(Carried { links, texts: [above_text, mailcraft_html::quote_to_text(&quoted)] })
}
