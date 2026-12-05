// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! F1: the text an agent's own `mail.new` starts a message with is the agent's: its `subject` and
//! `body`, or those of the `mailto:` link it gives (what it names itself first, as the command
//! takes them). They are read as `compose.set` reads the same text written into an empty message
//! (Decision 21's resulting-line check, [`super::check_setter_text`]): at the gate
//! ([`super::setter_reading_refusal`]) and when the command runs with an agent set without the
//! gate ([`Session::run`](crate::Session::run)), before any message is opened.

use serde_json::Value;

use super::check_setter_text;
use crate::p;

/// Why `compose.set` would refuse the Subject (its line breaks read as the spaces they become, as
/// `compose.set` reads a Subject), then the body, that `mail.new` with `params` starts a message
/// with, named for `id`. `None` when they pass, or when `mailto` is no link: the command refuses
/// that itself.
pub(crate) fn new_message_refusal(id: &str, params: &Value) -> Option<String> {
    let link = match p::str(params, "mailto") {
        Some(link) => mailcraft_mime::parse_mailto(link)?,
        None => mailcraft_mime::Mailto::default(),
    };
    let subject = p::str(params, "subject").map_or(link.subject, str::to_string);
    let body = p::str(params, "body").map_or(link.body, str::to_string);
    check_setter_text(id, "", &subject.replace(['\r', '\n'], " ")).or_else(|| check_setter_text(id, "", &body))
}
