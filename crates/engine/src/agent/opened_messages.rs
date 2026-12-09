// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! G2 (OuroMail #5, owner option a): a message an agent's command opens (a new message, a reply
//! or forward, Task Status Report, Forward Contact, Email Calendar, Reply by Email, People's
//! Email, Resend, or any command added later) holds text nobody has read yet: an agent may have
//! stored it in a task, a contact or an event, which reaches the message unread through a
//! `mail.new` run inside the command. Its Subject, its text and its link addresses are read as
//! `compose.set` reads the same text written into an empty message (Decision 21's resulting-line
//! check, [`super::check_setter_text`], against nothing), and [`Session::run`](crate::Session::run)
//! undoes the command on a refusal, so nothing is opened.
//!
//! First, a message made from one an agent's command brought in (decision 1) has that message read
//! whole, with none of the exclusions below ([`super::agent_made`]). A message one of the
//! program's templates wrote is then read by the spans of stored items it copied in and the
//! recipient lines it wrote, each on its own, not by the program's words around them (decision 2,
//! [`super::template_spans`]). Any other new message (made from no other message) has its
//! recipient lines read too, as an agent's `mail.new` reads its own (G1): whatever command put
//! names there, they open read.
//!
//! Left out otherwise, by the marks the message itself carries, never by what its text looks like:
//! - the quoted original, which is the sender's: an HTML original is not in the text at all (it is
//!   [`Compose::quote`]); a plain-text one is in the text of a reply or forward (a `source`, no
//!   `quote`), from the blank line before the opening line MailCraft writes above it, found as the
//!   program finds it for spelling (`cmd::compose::plain_quote_start`, as `cmd::format`'s
//!   `spelling_stop` does); and the Subject of a reply or forward when it is the one the command
//!   makes of the original's (`cmd::compose::prefixed`, `RE:`/`FW:`). Nowhere else does the opening
//!   line count: in any other message it is text like any other;
//! - the signature: its paragraphs are marked ([`Paragraph::signature`](mailcraft_model::rich::Paragraph));
//! - the owner's draft opened again as the mailbox holds it (`ComposeMode::Draft`: Edit Draft,
//!   Undo Send), which is that draft's text, compared with nothing it didn't already hold (a draft
//!   an agent's command brought in is read whole as opened, its restored signature included).

use std::sync::Arc;

use mailcraft_model::{Id, Mailbox, Message};

use super::agent_made::agent_made_refusal;
use super::check_setter_text;
use super::line_field::line_field_refusal;
use super::link_addresses::{link_address_refusal, paragraph_links};
use super::resulting_lines::{Open, words_of};
use super::template_spans::{recipient_lines, template_refusal};
use crate::cmd::compose::{plain_quote_start, prefixed};
use crate::{Compose, ComposeMode};

/// Why what is in a message the agent's command `id` opened is refused: the first message open
/// after it (the current one, then those put aside) that wasn't open before it, whose Subject,
/// then text, then link addresses `compose.set` would refuse in an empty message. `load` reads in
/// a message whole, for one an agent's command brought in.
pub(crate) fn opened_message_refusal(
    id: &str,
    mailbox: &Mailbox,
    load: &dyn Fn(Id) -> Option<Arc<Message>>,
    before: Open<'_>,
    after: Open<'_>,
) -> Option<String> {
    let (was_current, was_aside) = before;
    let (now_current, now_aside) = after;
    now_current
        .into_iter()
        .chain(now_aside)
        .filter(|now| !was_current.into_iter().chain(was_aside).any(|c| c.id == now.id))
        .find_map(|now| refusal(id, mailbox, load, now))
}

fn refusal(id: &str, mailbox: &Mailbox, load: &dyn Fn(Id) -> Option<Arc<Message>>, c: &Compose) -> Option<String> {
    if let Some(why) = agent_made_refusal(id, load, c) {
        return Some(why);
    }
    if c.mode == ComposeMode::Draft {
        return agent_made_draft_refusal(id, load, c);
    }
    if let Some(read) = template_refusal(id, c) {
        return read;
    }
    // A new message's recipient lines (a reply's are the original's, the sender's; those of a
    // message made again are that message's).
    let made_anew = c.mode == ComposeMode::New && c.source.is_none() && c.draft.is_none() && c.reopened_from.is_none() && c.also.is_empty();
    if made_anew && let Some(why) = recipient_lines(c).iter().find_map(|line| line_field_refusal(id, "", line)) {
        return Some(why);
    }
    if !subject_is_the_originals(mailbox, c)
        && let Some(why) = check_setter_text(id, "", &c.subject)
    {
        return Some(why);
    }
    // The paragraphs before a plain-text quoted original, less the signature's.
    let quote_at = plain_quote_at(c);
    let mut start = 0usize;
    let written: Vec<_> = c
        .body
        .text()
        .paragraphs()
        .iter()
        .filter(|p| {
            let at = start;
            start = start.saturating_add(p.chars()).saturating_add(1);
            !p.signature && quote_at.is_none_or(|quote| at <= quote)
        })
        .collect();
    check_setter_text(id, "", &words_of(c, written.iter().copied()))
        .or_else(|| written.iter().flat_map(|p| paragraph_links(p)).find_map(|url| link_address_refusal(id, url)))
}

/// Whether `c` answers or forwards a message and its Subject is the one the command made of
/// that message's (`RE: …`, `FW: …`): the sender's words.
fn subject_is_the_originals(mailbox: &Mailbox, c: &Compose) -> bool {
    let prefix = match c.mode {
        ComposeMode::Reply | ComposeMode::ReplyAll => "RE",
        ComposeMode::Forward => "FW",
        ComposeMode::New | ComposeMode::Draft => return false,
    };
    c.source.and_then(|id| mailbox.message(id)).is_some_and(|m| c.subject == prefixed(prefix, &m.subject))
}

/// Where a plain-text quoted original starts in `c`'s text, in characters: only in a reply or
/// forward MailCraft wrote, whose original is quoted in the text (no HTML [`Compose::quote`]).
fn plain_quote_at(c: &Compose) -> Option<usize> {
    let answers = matches!(c.mode, ComposeMode::Reply | ComposeMode::ReplyAll | ComposeMode::Forward);
    if !answers || c.source.is_none() || c.quote.is_some() {
        return None;
    }
    plain_quote_start(&c.body.plain())
}

/// What an agent's command opened from an agent-made draft (`ComposeMode::Draft` whose own message
/// is `agent_made`; never the owner's own draft): every paragraph of the opened text (including a
/// restored signature and anything revealed by splitting around its rendered fragment) and every
/// link address it kept (all `safe_link` schemes).
fn agent_made_draft_refusal(id: &str, load: &dyn Fn(Id) -> Option<Arc<Message>>, c: &Compose) -> Option<String> {
    if !c.draft.or(c.reopened_from).and_then(load).is_some_and(|m| m.agent_made) {
        return None;
    }
    let all = c.body.text().paragraphs();
    check_setter_text(id, "", &words_of(c, all.iter())).or_else(|| all.iter().flat_map(paragraph_links).find_map(|url| link_address_refusal(id, url)))
}
