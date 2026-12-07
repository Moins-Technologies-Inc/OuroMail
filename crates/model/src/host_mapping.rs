// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A host name as a browser or a mail program maps it before it looks it up (UTS #46, which the
//! WHATWG URL standard's "domain to ASCII" follows): letters, digits, hyphens and dots of another
//! width or style become the plain ones, and characters that show nothing are left out. To them
//! `xn--…` written with two full-width hyphens (U+FF0D) in the place of its two hyphens is
//! `xn--…`. So whoever reads a host for the name it stands for reads it mapped first.
//!
//! This is the mapping alone: it doesn't say whether what comes out is a name, and it leaves the
//! case of letters and every `xn--` label as it is
//! ([`sender_domain`](crate::sender_warnings::sender_domain) reads those).

use unicode_normalization::UnicodeNormalization;

/// `host` as it is mapped before it is looked up: the characters a host name is looked up
/// without left out, the rest in their compatibility form (NFKC: full-width and mathematical
/// letters, full-width and small hyphens, the one dot leader, and the full-width, half-width and
/// small full stops become the plain ones), and the ideographic full stop a dot.
pub fn mapped_host(host: &str) -> String {
    // (Left out first: NFKC composes only what then stands side by side.)
    host.chars().filter(|c| !left_out(*c)).nfkc().map(|c| if c == '\u{3002}' { '.' } else { c }).collect()
}

/// Whether a host name is looked up without `c`: the code points UTS #46 ignores (the soft
/// hyphen, the joiners and marks that show nothing, the variation selectors).
fn left_out(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{180b}'..='\u{180d}'
            | '\u{180f}'
            | '\u{200b}'
            | '\u{2060}'
            | '\u{2064}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}
