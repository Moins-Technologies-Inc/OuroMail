// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, owner decision 2: a message one of the program's templates opens (Task Status
//! Report, Email Calendar, Contact Attendees, Reply by Email, Forward Contact, People's Email)
//! holds the program's own words (labels, dates, the interface language's phrases) around the
//! text it copies in from stored items: a task's title, notes lines and categories, an
//! appointment's title, place and notes lines, a calendar's or a contact's name, and on its
//! recipient lines the names and addresses of a contact, an organizer or attendees. Each template
//! declares those spans and recipient lines as it writes them ([`declare`]). When such a message
//! opens for an agent's command, only they are read: each recipient line as an agent's `mail.new`
//! reads its own (G1, [`super::line_field`]), each span on its own as `compose.set` reads a line
//! written into an empty message (look-alike, mixed-script and direction rules within the span),
//! and the link addresses of its text; the program's words are not read, so an agent's template
//! command opens in a right-to-left interface as in any other. Should the message hold anything
//! other than what the template wrote and declared by the time it is read (a command changed it
//! afterwards, or a recipient line holds what the template didn't declare), it is read whole, as
//! any other message an agent's command opens, its recipient lines included.

use serde_json::Value;

use super::check_setter_text;
use super::line_field::line_field_refusal;
use super::link_addresses::{link_address_refusal, paragraph_links};
use super::resulting_lines::words_of;
use crate::{Compose, Session};

/// What a template of the program's wrote in a message being written ([`Compose::template`]):
/// its Subject, words and recipient lines as written, and the spans of the text it copied in from
/// stored items. (Every recipient line a template writes is copied in from stored items.)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateText {
    subject: String,
    words: String,
    spans: Vec<String>,
    recipients: Vec<String>,
}

impl TemplateText {
    /// The recipient lines the template declared it wrote, in the order To, Cc, Bcc.
    #[cfg(test)]
    pub(super) fn recipients(&self) -> &[String] {
        &self.recipients
    }
}

/// The words of `c` as the check reads them, without its signature's paragraphs.
fn written(c: &Compose) -> String {
    words_of(c, c.body.text().paragraphs().iter().filter(|p| !p.signature))
}

/// The recipient lines of `c` that hold something, in the order To, Cc, Bcc.
pub(super) fn recipient_lines(c: &Compose) -> Vec<String> {
    [&c.to, &c.cc, &c.bcc].into_iter().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect()
}

/// Declares that the message `compose` (the number `mail.new` answered with) is as a template
/// wrote it just now; that `spans` are what it copied into the Subject and the text from stored
/// items, each as written; and that `recipients` are the recipient lines it wrote (To, then Cc,
/// then Bcc: names and addresses of stored items), each whole as written.
pub(crate) fn declare(s: &mut Session, compose: &Value, spans: impl IntoIterator<Item = String>, recipients: impl IntoIterator<Item = String>) {
    let Some(id) = compose.as_u64() else { return };
    let mut spans: Vec<String> = spans.into_iter().map(|span| span.trim().to_string()).filter(|span| !span.is_empty()).collect();
    spans.sort();
    spans.dedup();
    let recipients: Vec<String> = recipients.into_iter().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect();
    if let Some(c) = s.compose.iter_mut().chain(s.composing.iter_mut()).find(|c| c.id == id) {
        let text = TemplateText { subject: c.subject.clone(), words: written(c), spans, recipients };
        c.template = Some(Box::new(text));
    }
}

/// How the message `c`, opened for the agent's command `id`, reads as a template's: `None` when
/// no template wrote it, or it holds more than the template wrote and declared (read whole then);
/// else the first of its recipient lines, then of its spans, then of the link addresses of its
/// text, that would be refused on its own (`Some(None)` when none is).
pub(super) fn template_refusal(id: &str, c: &Compose) -> Option<Option<String>> {
    let t = c.template.as_deref()?;
    if t.subject != c.subject || t.words != written(c) || t.recipients != recipient_lines(c) {
        return None;
    }
    let links: Vec<&str> = c.body.text().paragraphs().iter().filter(|p| !p.signature).flat_map(paragraph_links).collect();
    Some(
        t.recipients
            .iter()
            .find_map(|line| line_field_refusal(id, "", line))
            .or_else(|| t.spans.iter().find_map(|span| check_setter_text(id, "", span)))
            .or_else(|| links.into_iter().find_map(|url| link_address_refusal(id, url))),
    )
}
