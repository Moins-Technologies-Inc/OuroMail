// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 6 (owner decision): the lines the program itself writes above the original
//! quoted under a reply or forward (its opening line, then `From:`, `Sent:`, `To:`, `Cc:` and
//! `Subject:` in the interface language) are the program's words, as a template's are
//! ([`super::template_spans`]). The command that writes them declares them as it writes them
//! ([`declare`], from the very lines both forms of the quote are written from), the message
//! being written keeps the declaration ([`Compose::quote_header`](crate::Compose)), and what is
//! saved or sent of a message made from an agent's keeps it too
//! ([`Message::quote_header`]).
//!
//! It is used in one place: where a message written here is read whole in the place of an
//! agent's message it was made from that is gone ([`super::agent_made`]). The declared lines are
//! left out there, only where they stand one after the other as declared, and once ([`without`]);
//! what each copied in from the original (a name and address, a Subject) is the sender's and is
//! read on its own ([`copied_refusal`]). Nothing is told by what a line looks like: a line of the
//! quote or of the writer's text that starts with the program's word is read like any other, and
//! so is a second copy of a declared line. A message an agent's command brought in declares
//! nothing, whatever its mailbox file says ([`declared`]), and a message made again from it (Open
//! Draft, Resend) takes no declaration from it (`cmd::compose::reopened`).

use mailcraft_model::Message;
use mailcraft_model::agent_mark::QuoteHeaderLine;

use super::check_setter_text;

/// One header line above a quoted original, as the reply or forward writes it.
pub(crate) struct HeaderLine {
    /// The program's word for it with its colon, in the interface language.
    pub(crate) name: &'static str,
    /// What follows the word.
    pub(crate) value: String,
    /// Whether `value` is copied in from the original (a name and address, a Subject), not the
    /// program's own (the date as the program says it).
    pub(crate) copied: bool,
}

impl HeaderLine {
    /// The line as plain text holds it.
    pub(crate) fn text(&self) -> String {
        format!("{} {}", self.name, self.value)
    }
}

/// The declaration of the opening line `opening` and the header `lines` written under it just
/// now. None at all when one of them would not be one line (a value that holds a line break):
/// the message is then read whole.
pub(crate) fn declare(opening: &str, lines: &[HeaderLine]) -> Vec<QuoteHeaderLine> {
    let mut out = vec![QuoteHeaderLine { line: opening.to_string(), copied: String::new() }];
    out.extend(lines.iter().map(|line| QuoteHeaderLine { line: line.text(), copied: if line.copied { line.value.clone() } else { String::new() } }));
    if out.iter().any(|line| line.line.contains(['\n', '\r'])) { Vec::new() } else { out }
}

/// The lines the message `m` declares, when they are such as [`declare`] makes: each one line
/// that holds something and ends in what it says it copied in. None for a message an agent's
/// command brought in: it is the agent's whole, and its file may say anything.
pub(super) fn declared(m: &Message) -> &[QuoteHeaderLine] {
    let sound =
        |line: &QuoteHeaderLine| !line.line.contains(['\n', '\r']) && !line.line.trim().is_empty() && line.line.ends_with(line.copied.as_str());
    if m.agent_made || !m.quote_header.iter().all(sound) { &[] } else { &m.quote_header }
}

/// `text` without the lines of `header`, where it holds them one after the other as declared (the
/// first place it does); `None` when it holds them nowhere so, and all of it is read. What a
/// message's HTML reads as has no opening line: the lines after the first are looked for then.
pub(super) fn without(header: &[QuoteHeaderLine], text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    [header, header.get(1..).unwrap_or(&[])].into_iter().filter(|block| !block.is_empty()).find_map(|block| {
        let at = lines.windows(block.len()).position(|held| held.iter().zip(block).all(|(have, said)| have.trim_end() == said.line.trim_end()))?;
        let rest: Vec<&str> =
            lines.iter().enumerate().filter(|(i, _)| *i < at || *i >= at.saturating_add(block.len())).map(|(_, line)| *line).collect();
        Some(rest.join("\n"))
    })
}

/// Why what the lines of `header` copied in from the original is refused for the agent's command
/// `id`: the first that `compose.set` would refuse on a line of its own.
pub(super) fn copied_refusal(id: &str, header: &[QuoteHeaderLine]) -> Option<String> {
    header.iter().filter(|line| !line.copied.is_empty()).find_map(|line| check_setter_text(id, "", &line.copied))
}
