// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! How a mailbox file's record of an agent's messages is read (OuroMail #5):
//! [`Message::agent_made`](crate::Message::agent_made), the mark on a message an agent's command
//! brought in, and [`Message::agent_sources`](crate::Message::agent_sources), the numbers of such
//! messages a message was made from. Both are read leniently, as the other fields added to a
//! message since the first files are (`sync::lenient`), so that a value that isn't what it should
//! be never makes the whole mailbox unreadable; and both err toward reading: anything but `false`
//! is the mark, and a number that can't be read is [`UNKNOWN_SOURCE`], which is no message, so
//! the message is read whole in its place.

use serde::Deserialize;
use serde_json::Value;

use crate::Id;

/// The number that stands for an agent's message that can't be told: never a message's own
/// (they start at 1), so nothing is found under it and what was made from it is read whole.
pub const UNKNOWN_SOURCE: Id = 0;

/// The most numbers [`Message::agent_sources`](crate::Message::agent_sources) keeps. A message
/// made from more is kept with [`UNKNOWN_SOURCE`] among them, and so is read whole.
pub const MAX_AGENT_SOURCES: usize = 64;

/// `ids` as a message keeps them: in order, each once, at most [`MAX_AGENT_SOURCES`] (with
/// [`UNKNOWN_SOURCE`] first when there were more).
///
/// ```
/// use mailcraft_model::agent_mark::{UNKNOWN_SOURCE, normalized};
/// assert_eq!(normalized([7, 3, 7]), vec![3, 7]);
/// assert_eq!(normalized(1..=100).first(), Some(&UNKNOWN_SOURCE));
/// ```
pub fn normalized(ids: impl IntoIterator<Item = Id>) -> Vec<Id> {
    let mut ids: Vec<Id> = ids.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > MAX_AGENT_SOURCES {
        ids.truncate(MAX_AGENT_SOURCES.saturating_sub(1));
        if ids.first() != Some(&UNKNOWN_SOURCE) {
            ids.insert(0, UNKNOWN_SOURCE);
        }
    }
    ids
}

/// The mark as a mailbox file holds it: only `false` says the message isn't an agent's. Anything
/// else in its place (`null`, a number, text) is the mark.
pub(crate) fn marked_unless_false<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(!matches!(Value::deserialize(deserializer)?, Value::Bool(false)))
}

/// The numbers as a mailbox file holds them: a list of numbers. An entry that isn't a number, and
/// anything that isn't a list, reads as [`UNKNOWN_SOURCE`].
pub(crate) fn sources_or_unknown<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Id>, D::Error> {
    let Value::Array(entries) = Value::deserialize(deserializer)? else { return Ok(vec![UNKNOWN_SOURCE]) };
    Ok(normalized(entries.iter().map(|entry| entry.as_u64().unwrap_or(UNKNOWN_SOURCE))))
}
