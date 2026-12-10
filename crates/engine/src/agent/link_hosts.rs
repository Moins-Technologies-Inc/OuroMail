// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! S7 (OuroMail #5): where a link goes is its host, and some ways of writing an address make it go
//! elsewhere than it reads, in ASCII alone, which a reading of its characters can't see:
//! - a host label written in Punycode (`xn--…`, RFC 3492) stands for letters of another script; it
//!   is read as those letters (`mailcraft_model::sender_warnings::sender_domain`, the reader the
//!   sender warnings use), the address written with them read as `compose.set` reads a line, so a
//!   look-alike written that way is refused as the same look-alike in letters is, and an ordinary
//!   international name passes as it does in letters; a label that stands for no name is refused;
//! - a name and an `@` before the host (`https://paypal.com@evil.example/`, RFC 3986 userinfo,
//!   also with the `@` percent-encoded or after backslashes a browser reads as slashes): the address
//!   goes to the host after the `@`, so it is refused;
//! - a `mailto:` link writes to every address it names, before its `?` and in the `to=`, `cc=`
//!   and `bcc=` after it, each percent-decoded (RFC 6068: `%78n--…` is `xn--…`, `paypa%C9%A1.com`
//!   holds the letter it encodes). Each is read as it decodes, as `mailcraft_mime::parse_mailto`
//!   reads the link (the reader an agent's `mail.new` uses, G1), and a link that holds more than
//!   that reader takes is refused, for what it leaves out can't be read. One address of a link
//!   can hold more behind a separator written encoded (`%2C`, `%3B`): a click on the link writes
//!   to each, so it is split as a recipient line is (`Address::parse_list`) and each is read. So
//!   is whatever stands behind every `@` of it, for the program that opens the link may find an
//!   address where that reader finds none (`a@host <>` is a name to it) or another one (two `@`,
//!   two addresses with a space between them), from where the white space and comments behind
//!   the `@` end (RFC 5322 lets them stand there: `a@ host` and `a@(x)host` write to `host`).
//!   They may stand beside every dot of a domain too (`a@mail . host`, `a@mail.(x)host`), and a
//!   comment may hold the comma a line of addresses is parted at (`a@(,)host`): so each line of
//!   the link (To, Cc, Bcc) is read whole with its white space and comments left out wherever
//!   they stand — once quote-blind, and once recognizing RFC 5322 quoted strings (`"..."`, with
//!   `\"`/`\\` quoted-pairs) so brackets inside quotes cannot open or close comments around a
//!   split `xn--` label — checking both what stands behind every `@` and every `xn--` label,
//!   plus every `xn--` label standing anywhere in the raw decoded, host-mapped line regardless
//!   of quotes, comments, brackets or backslashes around it.
//!   What stands behind a `#` is no part of the message
//!   for this program, but one that keeps it writes to it: a fragment that holds an `@` is
//!   refused. (A web address with escapes in its host is no link here: the program keeps none,
//!   whoever adds it.)
//! - a host is mapped before it is looked up (UTS #46): `xn--…` written with full-width hyphens
//!   (U+FF0D) is `xn--…` to a browser, a full stop of another width or style is a dot, and a soft
//!   hyphen or a variation selector isn't there. A web link's host and a `mailto:` address's domain are
//!   mapped the same way (`mailcraft_model::host_mapping::mapped_host`) before their `xn--` labels
//!   are read.
//!
//! Read for every link address an agent's command adds to a message, one a message an agent's
//! command opens holds, and one `signature.set` adds (`link_addresses::link_address_refusal`).

use std::collections::HashMap;

use mailcraft_model::Address;
use mailcraft_model::host_mapping::mapped_host;
use mailcraft_model::sender_warnings::sender_domain;

use super::check_setter_text;

/// Why the link address `url`, written by the agent's command `id`, is refused for how its host
/// is written; `None` when its host reads as it goes (or it has none: `tel:`, a bare word).
pub(super) fn host_refusal(id: &str, url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once(':')?;
    if scheme.eq_ignore_ascii_case("mailto") {
        return mailto_refusal(id, url);
    }
    // (A browser reads a backslash as a slash in a web address.)
    let rest = rest.replace('\\', "/");
    let rest = rest.strip_prefix("//")?;
    let authority = rest.get(..rest.find(['/', '?', '#']).unwrap_or(rest.len()))?;
    if authority.contains('@') || authority.to_ascii_lowercase().contains("%40") {
        return Some(format!(
            "`{id}` won't write this: the link address has a name and an @ before its host (as in `https://name@host/`), so it goes to the host after the @, not where the name before it reads. Write the address without that part"
        ));
    }
    let host = if authority.starts_with('[') { authority } else { authority.split(':').next().unwrap_or(authority) };
    let shown = match read_host(id, &mapped_host(host))? {
        Err(why) => return Some(why),
        Ok(read) => format!("{scheme}://{read}{}", rest.get(host.len()..).unwrap_or("")),
    };
    check_setter_text(id, "", &shown)
}

/// Every address of the `mailto:` link `url` (before its `?`, and its `to=`, `cc=` and `bcc=`),
/// as it reads decoded, each one it holds apart (a `,` or `;` that was written encoded separates
/// two for the program that opens the link): its domain written as `xn--…` read as letters, then
/// the address read as `compose.set` reads a line. The same for whatever stands behind every `@`
/// of it, where the list reader finds no address or another one ([`behind_every_at`]), and once
/// more for each line of the link whole with its white space and comments left out, both
/// quote-blind ([`without_white_space_and_comments`]) and quote-aware
/// ([`without_white_space_and_comments_quote_aware`]), plus every `xn--` label standing anywhere
/// in the mapped line and in the quote-aware stripped line ([`every_xn_label`]). A link with an
/// `@` behind its `#` is refused: this
/// program leaves a fragment out, another writes to it.
fn mailto_refusal(id: &str, url: &str) -> Option<String> {
    if fragment_holds_an_at(url) {
        return Some(format!(
            "`{id}` won't write this: the mailto: link has an @ after its #, and mail programs differ in whether they write to what stands there, so who it writes to can't be told. Write the link without that part"
        ));
    }
    let link = mailcraft_mime::parse_mailto(url)?;
    if link.cut {
        return Some(format!(
            "`{id}` won't write this: the mailto: link names more addresses, or longer ones, than can be read, so who it writes to can't be told. Write a shorter link"
        ));
    }
    for address in link.to.iter().chain(&link.cc).chain(&link.bcc) {
        for one in Address::parse_list(address) {
            if let Some((local, after)) = one.email.rsplit_once('@')
                && let Some(why) = domain_refusal(id, local, after.trim_end().trim_end_matches('>').trim_end())
            {
                return Some(why);
            }
        }
        // Mapped first, so that an `@` of another width is one too.
        if let Some(why) = behind_every_at(id, &mapped_host(address)) {
            return Some(why);
        }
        if let Some(why) = check_setter_text(id, "", &format!("mailto:{address}")) {
            return Some(why);
        }
    }
    // Each line whole, as a mail program is handed it (the addresses of a line joined by commas,
    // RFC 6068): there a comma inside a comment parts no address, and white space or a comment
    // beside a dot of a domain is no part of it (RFC 5322), so both are left out before the read.
    // Every `xn--` label standing anywhere in the mapped line is read as well, regardless of
    // quotes, comments, brackets or backslashes around it (OuroMail #5, R7-C2 Option A), and one
    // quote-aware whole-line reading beside the quote-blind one strips comments and white space
    // outside closed RFC 5322 quoted strings so quoted brackets cannot hide a split `xn--` label
    // (OuroMail #5, R10-N1).
    [&link.to, &link.cc, &link.bcc].into_iter().find_map(|line| {
        let mapped = mapped_host(&line.join(","));
        behind_every_at(id, &without_white_space_and_comments(&mapped)).or_else(|| every_xn_label(id, &mapped)).or_else(|| {
            let quote_aware = without_white_space_and_comments_quote_aware(&mapped);
            behind_every_at(id, &quote_aware).or_else(|| every_xn_label(id, &quote_aware))
        })
    })
}

/// Why any `xn--` label token standing anywhere in `text` (already mapped with [`mapped_host`]) is
/// refused ([`domain_refusal`]): each maximal ASCII label run (`[A-Za-z0-9-]`) that starts with
/// `xn--` (ASCII case-insensitive), regardless of quotes, comments, brackets or backslashes around
/// it. One linear pass over `text`.
pub(super) fn every_xn_label(id: &str, text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|token| token.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("xn--")))
        .find_map(|label| domain_refusal(id, "x", label))
}

/// Why what stands behind an `@` of `text` is refused as a domain ([`domain_refusal`]): behind
/// each `@`, from where the white space and comments behind it end, up to where a domain ends.
pub(super) fn behind_every_at(id: &str, text: &str) -> Option<String> {
    let ends = comment_ends(text);
    text.match_indices('@').find_map(|(at, _)| {
        let after = past_white_space_and_comments(text, &ends, at.saturating_add(1));
        domain_refusal(id, "x", domain_at_the_start_of(after))
    })
}

/// Where each comment of `text` ends: for every `(` behind which the brackets close again, the
/// place of the `)` that closes it (RFC 5322: a comment may hold another, and a backslash before
/// a character of a comment makes it no bracket). A bracket behind a backslash is given its end
/// as well, for a reader that meets it outside every comment, where a backslash hides nothing.
/// One pass, whatever the text: nothing is read again for a comment that never closes.
pub(super) fn comment_ends(text: &str) -> HashMap<usize, usize> {
    let mut ends = HashMap::new();
    // (The brackets still open, each with how deep the text stands behind it: one closes where
    // the depth first falls below that.)
    let (mut open, mut depth, mut escaped): (Vec<(usize, isize)>, isize, bool) = (Vec::new(), 0, false);
    for (at, c) in text.char_indices() {
        let counts = !escaped;
        escaped = c == '\\' && !escaped;
        match c {
            '(' => {
                depth = if counts { depth.saturating_add(1) } else { depth };
                open.push((at, depth));
            }
            ')' if counts => {
                depth = depth.saturating_sub(1);
                while let Some((from, _)) = open.pop_if(|(_, deep)| *deep > depth) {
                    ends.insert(from, at);
                }
            }
            _ => {}
        }
    }
    ends
}

/// `text` from `from` on, from where the white space and comments it starts with there end (RFC
/// 5322 CFWS: a space, a tab, a folded line break, a comment in round brackets, another inside
/// it, a backslash before a character of it, which is then no bracket). A comment that never
/// closes is none: the text behind its opening bracket is read the same way. `ends`: where the
/// comments of `text` end ([`comment_ends`]).
pub(super) fn past_white_space_and_comments<'t>(text: &'t str, ends: &HashMap<usize, usize>, from: usize) -> &'t str {
    let mut at = from;
    loop {
        let rest = text.get(at..).unwrap_or("");
        at = match rest.chars().next() {
            Some('(') => ends.get(&at).copied().unwrap_or(at).saturating_add(1),
            Some(c) if c.is_whitespace() => at.saturating_add(c.len_utf8()),
            _ => return rest,
        };
    }
}

/// `text` with its white space and comments left out wherever they stand: around an `@`, beside
/// a dot of a domain, between two addresses (and a comma inside a comment with it). A bracket
/// that opens no comment that closes, or closes none, is left out alone and what stands behind it
/// is kept: it errs toward reading.
pub(super) fn without_white_space_and_comments(text: &str) -> String {
    let ends = comment_ends(text);
    let mut left = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) {
        at = match (c, ends.get(&at)) {
            ('(', Some(end)) => end.saturating_add(1),
            _ => {
                if !(c.is_whitespace() || matches!(c, '(' | ')')) {
                    left.push(c);
                }
                at.saturating_add(c.len_utf8())
            }
        };
    }
    left
}

/// Where the RFC 5322 quoted string opening at `open` (`text[open..]`, starting with `"`) closes:
/// the byte offset of its closing unescaped `"`, respecting quoted-pairs (`\"`, `\\`, `\c`), or
/// `None` if it never closes.
fn quoted_string_end(text: &str, open: usize) -> Option<usize> {
    let mut escaped = false;
    for (offset, c) in text.get(open.saturating_add(1)..)?.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some(open.saturating_add(1).saturating_add(offset));
        }
    }
    None
}

/// `text` with its white space and comments left out wherever they stand, while recognizing RFC
/// 5322 quoted strings (`"..."`, with `\"` / `\\` quoted-pairs) outside comments as units so
/// round brackets inside a closed quoted string do not open or close comments. Each closed quoted
/// string is kept as `""` (preserving the delimiter boundary without leaving its brackets for
/// later readers). An unclosed `"` is kept as a literal `"` so it never swallows the rest of the
/// line; inside a comment `(...)`, `"` starts no quoted string; an unclosed `(` is dropped alone
/// so what follows is still read. Linear in `text.len()`.
pub(super) fn without_white_space_and_comments_quote_aware(text: &str) -> String {
    let ends = comment_ends(text);
    let mut left = String::with_capacity(text.len());
    let mut at = 0;
    let mut no_more_closed_quotes = false;
    while let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) {
        at = match c {
            '"' if !no_more_closed_quotes => {
                if let Some(close) = quoted_string_end(text, at) {
                    left.push_str("\"\"");
                    close.saturating_add(1)
                } else {
                    no_more_closed_quotes = true;
                    left.push('"');
                    at.saturating_add(1)
                }
            }
            '(' => match ends.get(&at) {
                Some(end) => end.saturating_add(1),
                None => at.saturating_add(1),
            },
            _ => {
                if !(c.is_whitespace() || c == ')') {
                    left.push(c);
                }
                at.saturating_add(c.len_utf8())
            }
        };
    }
    left
}

/// What ends a domain in an address line, besides white space: the next address's separator, an
/// angle bracket, a quote, a comment, another `@`.
const DOMAIN_ENDS: &str = ",;<>\"()@";

/// The domain `after` starts with (`after`: what stands behind an `@`): up to white space, or to
/// what else ends a domain in an address line ([`DOMAIN_ENDS`]).
pub(super) fn domain_at_the_start_of(after: &str) -> &str {
    after.split(|c: char| c.is_whitespace() || DOMAIN_ENDS.contains(c)).next().unwrap_or("")
}

/// Why an address at `domain` is refused: the domain mapped as a mail program maps it (so that
/// labels joined by a full stop of another width are labels, and `xn--` in another form is
/// `xn--`), its `xn--` labels read as letters, then `local@` it read as `compose.set` reads a
/// line. `None` when it holds no such label: the address is read as it is written.
fn domain_refusal(id: &str, local: &str, domain: &str) -> Option<String> {
    match read_host(id, &mapped_host(domain))? {
        Err(why) => Some(why),
        Ok(read) => check_setter_text(id, "", &format!("mailto:{local}@{read}")),
    }
}

/// Whether what stands behind the first `#` of `url` holds an `@`: as it is, percent-encoded, or
/// in a form of another width (U+FF20, U+FE6B), as it is or percent-encoded.
fn fragment_holds_an_at(url: &str) -> bool {
    url.split_once('#').is_some_and(|(_, fragment)| {
        let fragment = fragment.to_ascii_lowercase();
        fragment.contains(['@', '\u{ff20}', '\u{fe6b}']) || ["%40", "%ef%bc%a0", "%ef%b9%ab"].iter().any(|at| fragment.contains(*at))
    })
}

/// `host` with each `xn--` label read as the letters it stands for: `None` when it has none,
/// `Some(Err(why))` when one stands for no name, else `Some(Ok(the host read))`.
fn read_host(id: &str, host: &str) -> Option<Result<String, String>> {
    let punycode = |label: &str| label.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("xn--"));
    if !host.split('.').any(punycode) {
        return None;
    }
    let refused = || {
        format!(
            "`{id}` won't write this: a part of the link address's host is written as `xn--…` but stands for no name that can be read back, so where it goes can't be told. Write the host as it is"
        )
    };
    Some(match sender_domain(&format!("x@{host}")) {
        Some(read) if !read.split('.').any(punycode) => Ok(read),
        _ => Err(refused()),
    })
}
