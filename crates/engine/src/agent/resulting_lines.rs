// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! N1 (owner option A′): what an agent's command leaves in the Subject and the body of a message
//! being written is read as `compose.set` reads the same text (Decision 21's resulting-line check,
//! [`check_setter_text`]), whatever the command: `compose.type`, `edit.replace`, `edit.paste`,
//! `insert.symbol`, an undo or redo of the message's own, a picture's description (F2), the link
//! addresses it adds (F3, [`super::link_addresses`]), and any writer added later. Lines kept as
//! they were at the start and the end of the text are left out by the check itself (O1), as for
//! `compose.set`.
//! [`Session::run`](crate::Session::run) calls it after every agent command, with the messages
//! being written as they were before it and as they are after it, and undoes the command on a
//! refusal. The commands that can tell beforehand (`compose.set`, `compose.replaceSubject`,
//! `compose.replaceText`) still refuse at the gate ([`super::setter_reading_refusal`]), so that
//! an agent hears why before anything runs. A message the command opens is read by
//! [`super::opened_messages`] (G2).

use mailcraft_model::rich::Paragraph;

use super::check_setter_text;
use super::link_addresses::{added_link_refusal, paragraph_link_pairs};
use crate::Compose;

/// The messages being written at one moment: the current one and those put aside.
pub(crate) type Open<'a> = (Option<&'a Compose>, &'a [Compose]);

/// Commands that read what they write themselves, by the rules this check comes from:
/// `proof.change` runs [`super::reading_checks`] on its words (and asks the owner when its words
/// need a yes), and what it writes on that yes is the owner's choice, not read again here.
const READ_BY_THEMSELVES: &[&str] = &["proof.change"];

/// Why what the agent's command `id` left in a message being written is refused: the first
/// message (the current one, then those put aside) whose Subject, then body, then added link
/// addresses `compose.set` would refuse as the change from what it held before. Messages the
/// command opened are not read here: there is no text of theirs to compare with
/// ([`super::opened_messages`] reads them against nothing).
pub(crate) fn resulting_line_refusal(id: &str, before: Open<'_>, after: Open<'_>) -> Option<String> {
    if READ_BY_THEMSELVES.contains(&id) {
        return None;
    }
    let (was_current, was_aside) = before;
    let (now_current, now_aside) = after;
    now_current.into_iter().chain(now_aside).find_map(|now| {
        let was = was_current.into_iter().chain(was_aside).find(|c| c.id == now.id)?;
        // (Most commands leave every message as it was: nothing of it is read then.)
        if was == now {
            return None;
        }
        if was.subject != now.subject
            && let Some(why) = check_setter_text(id, &was.subject, &now.subject)
        {
            return Some(why);
        }
        let (prior, next) = (words(was), words(now));
        if prior != next
            && let Some(why) = check_setter_text(id, &prior, &next)
        {
            return Some(why);
        }
        added_link_refusal(id, links(was), links(now))
    })
}

/// Every link in a message's text, with the text it is on (S5).
fn links(c: &Compose) -> Vec<(&str, String)> {
    c.body.text().paragraphs().iter().flat_map(paragraph_link_pairs).collect()
}

/// The words of a message's body as the check reads them: a paragraph to a line, a pasted
/// table's cells as their words in its place, and a picture as the plain-text part that is sent
/// says it (F2, `RichText::to_plain_with` in `cmd::compose::body_of`): its description in
/// brackets, `[like this]`, or nothing when it has none. The editor stands a picture or a table
/// in the text as one U+FFFC, which the check would refuse as a character that draws nothing;
/// typed text never holds one, and a picture's place is no word an agent could change.
fn words(c: &Compose) -> String {
    words_of(c, c.body.text().paragraphs().iter())
}

/// [`words`] of only `paragraphs` of `c` (some of its own), each a line.
pub(super) fn words_of<'p>(c: &Compose, paragraphs: impl Iterator<Item = &'p Paragraph>) -> String {
    paragraphs_words(paragraphs, &|id| described(c, id))
}

/// The words of `paragraphs`, each a line, with pasted tables flattened without tabs and pictures
/// rendered as `[description]` when `describe` names one (never raw U+FFFC).
pub(super) fn paragraphs_words<'p>(paragraphs: impl Iterator<Item = &'p Paragraph>, describe: &dyn Fn(u32) -> Option<String>) -> String {
    let mut out = String::new();
    for (i, paragraph) in paragraphs.enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for run in &paragraph.runs {
            if let Some(table) = &run.table {
                out.push_str(&table.plain().replace(['\t', '\n'], " "));
            } else if let Some(id) = run.picture {
                if let Some(said) = describe(id) {
                    out.push('[');
                    out.push_str(&said);
                    out.push(']');
                }
            } else {
                out.push_str(&run.text);
            }
        }
    }
    out
}

/// A picture description cleaned as the plain-text part says it (no control character but the tab,
/// no U+FFFC) and trimmed; `None` when that leaves nothing.
pub(super) fn clean_alt(alt: &str) -> Option<String> {
    let clean: String = alt.chars().filter(|ch| (*ch == '\t' || !ch.is_control()) && *ch != '\u{fffc}').collect();
    let said = clean.trim();
    (!said.is_empty()).then(|| said.to_string())
}

/// The description of picture `id` of `c` as the plain-text part says it.
fn described(c: &Compose, id: u32) -> Option<String> {
    clean_alt(&c.pictures.iter().find(|p| p.id == id)?.alt)
}
