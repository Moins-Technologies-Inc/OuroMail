// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A one-line field an agent writes (a recipient line, a Subject), read as `compose.set` reads it:
//! its line breaks as the spaces they become, then Decision 21's resulting-line check
//! ([`super::check_setter_text`]) against what the field held. `compose.set`'s gate and an agent's
//! `mail.new` (G1) both read their fields here, so the two can't read a line differently.

use super::check_setter_text;

/// Why `compose.set` would refuse `raw` written by the agent's command `id` into a one-line field
/// that held `prior`: `raw`'s CR and LF each read as a space, as the field keeps them.
pub(super) fn line_field_refusal(id: &str, prior: &str, raw: &str) -> Option<String> {
    check_setter_text(id, prior, &raw.replace(['\r', '\n'], " "))
}
