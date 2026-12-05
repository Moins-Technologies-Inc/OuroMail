// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! O1 (owner choice a): the lines of a change that Decision 21's resulting-line check
//! ([`super::check_setter_text`]) reads. Lines a change keeps as they were, in their place counted
//! from the start or from the end, are the owner's (or a quoted sender's) unchanged paragraphs:
//! the look-alike, apostrophe and direction rules work line by line, so leaving them out hides no
//! text the change wrote. Without this, a line added or removed above them shifted every later
//! line, and each was judged as if the change had written it.

/// `prior` and `next` without the lines the change keeps at its start and at its end: first the
/// longest run of equal lines both start with, then, in what is left of both, the longest run of
/// equal lines both end with, so the two runs never share a line. What remains is compared line
/// by line as before: a changed line against the line it replaced, a line added against an empty
/// one. A line is left out only for being kept in its place, never for being equal to some line
/// elsewhere in `prior` (a look-alike line copied from the owner's text or a quote is new text).
pub(super) fn changed_middle<'a, 'l>(prior: &'l [&'a str], next: &'l [&'a str]) -> (&'l [&'a str], &'l [&'a str]) {
    let lead = prior.iter().zip(next).take_while(|(a, b)| a == b).count();
    let room = prior.len().saturating_sub(lead).min(next.len().saturating_sub(lead));
    let tail = prior.iter().rev().zip(next.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let prior_middle = prior.get(lead..prior.len().saturating_sub(tail)).unwrap_or(&[]);
    let next_middle = next.get(lead..next.len().saturating_sub(tail)).unwrap_or(&[]);
    (prior_middle, next_middle)
}
