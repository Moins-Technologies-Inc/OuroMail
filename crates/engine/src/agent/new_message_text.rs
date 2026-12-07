// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! F1 and G1: the text an agent's own `mail.new` starts a message with is the agent's: its
//! recipients (`to`, `cc`, `bcc`), `subject` and `body`, or those of the `mailto:` link it gives
//! (what it names itself first, as the command takes them). They are read as `compose.set` reads
//! the same text written into an empty message (Decision 21's resulting-line check,
//! [`super::check_setter_text`]; the one-line fields through the same function as
//! `compose.set`'s gate, [`super::line_field::line_field_refusal`]): at the gate
//! ([`super::setter_reading_refusal`]) and when the command runs with an agent set without the
//! gate ([`Session::run`](crate::Session::run)), before any message is opened.

use serde_json::Value;

use super::check_setter_text;
use super::line_field::line_field_refusal;
use crate::p;

/// Why `compose.set` would refuse the recipient lines, then the Subject (line breaks read as the
/// spaces `mail.new` and `compose.set` keep them as), then the body, that `mail.new` with `params`
/// starts a message with, named for `id`; in `compose.set`'s order. `None` when they pass, or
/// when `mailto` is no link: the command refuses that itself.
pub(crate) fn new_message_refusal(id: &str, params: &Value) -> Option<String> {
    let link = match p::str(params, "mailto") {
        Some(link) => mailcraft_mime::parse_mailto(link)?,
        None => mailcraft_mime::Mailto::default(),
    };
    // (As `cmd::compose::new` takes them: the caller's own first, else the link's.)
    let text = |key: &str, linked: String| p::str(params, key).map_or(linked, str::to_string);
    let lines = [text("to", link.to.join("; ")), text("cc", link.cc.join("; ")), text("bcc", link.bcc.join("; ")), text("subject", link.subject)];
    let body = text("body", link.body);
    lines.iter().find_map(|line| line_field_refusal(id, "", line)).or_else(|| check_setter_text(id, "", &body))
}
