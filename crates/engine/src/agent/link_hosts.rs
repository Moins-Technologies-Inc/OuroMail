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
//!   two addresses with a space between them). What stands behind a `#` is no part of the message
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
/// of it, where the list reader finds no address or another one. A link with an `@` behind its
/// `#` is refused: this program leaves a fragment out, another writes to it.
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
        let mapped = mapped_host(address);
        for (at, _) in mapped.match_indices('@') {
            let after = mapped.get(at.saturating_add(1)..).unwrap_or("");
            let domain = after.split(|c: char| c.is_whitespace() || DOMAIN_ENDS.contains(c)).next().unwrap_or("");
            if let Some(why) = domain_refusal(id, "x", domain) {
                return Some(why);
            }
        }
        if let Some(why) = check_setter_text(id, "", &format!("mailto:{address}")) {
            return Some(why);
        }
    }
    None
}

/// What ends a domain in an address line, besides white space: the next address's separator, an
/// angle bracket, a quote, a comment, another `@`.
const DOMAIN_ENDS: &str = ",;<>\"()@";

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
