// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 7: the white space and comments of a `mailto:` address
//! ([`super::link_hosts`]). The reader of round 6 read the text again behind every comment that
//! never closes; the one here knows once where each comment ends, and must read exactly as that
//! one did. Beside it: an address with its white space and comments left out wherever they stand,
//! and where a domain ends.

use std::time::Instant;

use super::link_hosts::{
    behind_every_at, comment_ends, domain_at_the_start_of, every_xn_label, host_refusal, past_white_space_and_comments,
    without_white_space_and_comments, without_white_space_and_comments_quote_aware,
};

/// Round 6's reader, as it was written.
fn as_before(text: &str) -> &str {
    let (mut depth, mut escaped, mut opened) = (0usize, false, 0usize);
    for (at, c) in text.char_indices() {
        match c {
            _ if depth > 0 && escaped => escaped = false,
            '\\' if depth > 0 => escaped = true,
            '(' => {
                opened = if depth == 0 { at } else { opened };
                depth += 1;
            }
            ')' if depth > 0 => depth -= 1,
            _ if depth > 0 || c.is_whitespace() => {}
            _ => return &text[at..],
        }
    }
    if depth > 0 { as_before(&text[opened + 1..]) } else { "" }
}

/// Every text of up to `longest` of `letters`.
fn texts(letters: &[char], longest: usize) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut last = vec![String::new()];
    for _ in 0..longest {
        last = last.iter().flat_map(|text| letters.iter().map(move |c| format!("{text}{c}"))).collect();
        all.extend(last.iter().cloned());
    }
    all
}

/// `text` read from its start and from behind each `@` of it, the comments' ends found once for
/// all of it, against round 6's reader given what stands there.
fn reads_as_before(text: &str) {
    let ends = comment_ends(text);
    for from in std::iter::once(0).chain(text.match_indices('@').map(|(at, _)| at + 1)) {
        assert_eq!(past_white_space_and_comments(text, &ends, from), as_before(&text[from..]), "{text:?} from {from}");
    }
}

#[test]
fn every_short_text_is_read_as_round_6_read_it() {
    let all = texts(&['(', ')', '\\', ' ', '\t', 'x', '@'], 6);
    assert_eq!(all.len(), 137_257);
    all.iter().for_each(|text| reads_as_before(text));
    // Characters of more than one byte: a space of another width, a letter.
    let wide = texts(&['(', ')', '\\', '\u{3000}', '\u{e9}', '@'], 5);
    assert_eq!(wide.len(), 9_331);
    wide.iter().for_each(|text| reads_as_before(text));
}

#[test]
fn white_space_and_comments_are_passed_and_nothing_else() {
    let read = |text: &'static str| past_white_space_and_comments(text, &comment_ends(text), 0);
    for (text, rest) in [
        ("example.org", "example.org"),
        (" example.org", "example.org"),
        ("\texample.org", "example.org"),
        ("\r\n example.org", "example.org"),
        ("\u{a0}example.org", "example.org"),
        ("(x)example.org", "example.org"),
        ("((x))example.org", "example.org"),
        ("(x)(y) (z)\texample.org", "example.org"),
        ("(x\\)y)example.org", "example.org"),
        ("(x\\\\)example.org", "example.org"),
        ("(example.org", "example.org"),
        ("((x)example.org", "example.org"),
        ("(x(example.org", "x(example.org"),
        (")example.org", ")example.org"),
        ("\\(x)example.org", "\\(x)example.org"),
        ("( ( (", ""),
        ("", ""),
    ] {
        assert_eq!(read(text), rest, "{text:?}");
    }
}

/// The work is one pass however many comments never close: round 6's reader read the rest again
/// for each of them (a quarter of a million brackets were some ten thousand million steps).
#[test]
fn brackets_that_never_close_are_read_in_one_pass() {
    let started = Instant::now();
    let deep = format!("{}example.org", "(".repeat(250_000));
    assert_eq!(past_white_space_and_comments(&deep, &comment_ends(&deep), 0), "example.org");
    // An `@` behind each bracket, each read from: all of them together are one pass too.
    let packed = format!("{}example.org", "(@".repeat(125_000));
    let ends = comment_ends(&packed);
    let read = packed.match_indices('@').filter(|(at, _)| past_white_space_and_comments(&packed, &ends, at + 1).len() < packed.len()).count();
    assert_eq!(read, 125_000);
    // And nested comments that do close, read from behind an `@` in each.
    let nested = format!("{}x{}example.org", "(@".repeat(125_000), ")".repeat(125_000));
    let ends = comment_ends(&nested);
    assert_eq!(ends.len(), 125_000);
    assert_eq!(past_white_space_and_comments(&nested, &ends, 0), "example.org");
    assert_eq!(nested.match_indices('@').filter(|(at, _)| past_white_space_and_comments(&nested, &ends, at + 1).starts_with('x')).count(), 1);
    assert_eq!(without_white_space_and_comments(&deep), "example.org");
    assert_eq!(without_white_space_and_comments(&nested), "example.org");
    assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
}

#[test]
fn white_space_and_comments_are_left_out_wherever_they_stand() {
    for (text, left) in [
        ("billing@example.org", "billing@example.org"),
        ("billing@(,)xn--a.com", "billing@xn--a.com"),
        ("billing@(a, b)xn--a.com", "billing@xn--a.com"),
        ("billing@((,))xn--a.com", "billing@xn--a.com"),
        ("billing@x . xn--a.com", "billing@x.xn--a.com"),
        ("billing@mail.(x)xn--a.com", "billing@mail.xn--a.com"),
        ("billing@mail.\txn--a.com", "billing@mail.xn--a.com"),
        ("billing@mail.\r\n xn--a.com", "billing@mail.xn--a.com"),
        ("billing@mail.\u{a0}xn--a.com", "billing@mail.xn--a.com"),
        ("billing@mail.\u{3000}xn--a.com", "billing@mail.xn--a.com"),
        ("billing@(x)mail.(y)xn--a.com(z)", "billing@mail.xn--a.com"),
        ("billing@(x\\)y)xn--a.com", "billing@xn--a.com"),
        ("billing@(x\\\\)xn--a.com", "billing@xn--a.com"),
        // A bracket that opens no comment that closes, or closes none, is left out alone.
        ("billing@mail.(xn--a.com", "billing@mail.xn--a.com"),
        ("billing@((x)xn--a.com", "billing@xn--a.com"),
        ("billing@)xn--a.com", "billing@xn--a.com"),
        ("billing@mail.(x))xn--a.com", "billing@mail.xn--a.com"),
        // Outside a comment a backslash hides no bracket.
        ("billing@mail.\\(x)xn--a.com", "billing@mail.\\xn--a.com"),
        ("Bill (Sales, EMEA) <bill@example.org>, kim@example.org", "Bill<bill@example.org>,kim@example.org"),
        ("( ( (", ""),
        ("", ""),
    ] {
        assert_eq!(without_white_space_and_comments(text), left, "{text:?}");
    }
}

/// Whatever the text, what is left holds no white space and no round bracket, and is what the
/// text holds outside them, in its order.
#[test]
fn nothing_is_left_but_what_stands_outside_white_space_and_brackets() {
    for text in texts(&['(', ')', '\\', ' ', '\t', 'x', '@', ','], 5) {
        let left = without_white_space_and_comments(&text);
        assert!(!left.contains(|c: char| c.is_whitespace() || c == '(' || c == ')'), "{text:?}: {left:?}");
        let mut rest = text.chars();
        assert!(left.chars().all(|c| rest.any(|held| held == c)), "{text:?}: {left:?}");
        if !text.contains(['(', ')']) {
            assert_eq!(left, text.replace([' ', '\t'], ""), "{text:?}");
        }
    }
}

/// A domain ends at white space, at the next address's separator, an angle bracket, a quote, a
/// comment's bracket (either one) or another `@`.
#[test]
fn a_domain_ends_where_an_address_line_ends_it() {
    for end in [' ', '\t', '\r', '\n', '\u{a0}', ',', ';', '<', '>', '"', '(', ')', '@'] {
        assert_eq!(domain_at_the_start_of(&format!("example.org{end}Office")), "example.org", "{end:?}");
        assert_eq!(domain_at_the_start_of(&format!("{end}example.org")), "", "{end:?}");
    }
    for part in ['.', '-', '\\', '/', '[', ']', ':', 'x', '\u{e9}'] {
        let text = format!("example{part}org");
        assert_eq!(domain_at_the_start_of(&text), text, "{part:?}");
    }
    assert_eq!(domain_at_the_start_of(""), "");
}

/// The read behind every `@` by itself (the read of a whole line with its white space and comments
/// left out finds most of these too): a domain is read from where the white space and comments
/// behind the `@` end. The look-alike is `paypal.com` with a Cyrillic first `a`.
#[test]
fn a_domain_is_read_from_behind_the_white_space_and_comments_after_an_at() {
    for text in [
        "billing@xn--pypal-4ve.com",
        "billing@ xn--pypal-4ve.com",
        "billing@\txn--pypal-4ve.com",
        "billing@\r\n xn--pypal-4ve.com",
        "billing@(x)xn--pypal-4ve.com",
        "billing@ (x) ((y)) xn--pypal-4ve.com",
        "billing@(xn--pypal-4ve.com",
        "ok@example.org billing@ xn--pypal-4ve.com",
        "billing@ xn--pypal-4ve.com (Office)",
    ] {
        assert!(behind_every_at("compose.link", text).is_some(), "{text:?}");
    }
    for text in [
        "billing@ example.org",
        "info@ xn--mnchen-3ya.de",
        "info@(Office)xn--mnchen-3ya.de (Munich)",
        "billing@ (xn--pypal-4ve.com) example.org",
        "no at here xn--pypal-4ve.com",
        "",
    ] {
        assert_eq!(behind_every_at("compose.link", text), None, "{text:?}");
    }
}

/// Round 10 (R7-C2 Option A): every `xn--` label anywhere in a decoded, host-mapped `mailto:`
/// recipient line (`To`, `Cc`, `Bcc`) is checked regardless of quotes, comments, brackets or
/// backslashes around it, while ordinary international, CJK and non-label forms pass.
#[test]
fn mailto_host_refusal_checks_every_xn_label_regardless_of_wrappers() {
    for url in [
        "mailto:%22(%22%20%3Cbilling@mail.(x)xn--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:sam@example.org?cc=%22(%22%20%3Cbilling@mail%20.%20xn--pypal-4ve.com%3E%2C%20%22)%22%20%3Csam@example.org%3E",
        "mailto:sam@example.org?bcc=billing@%5C(x)xn--pypal-4ve.com",
        "mailto:billing@(%5C(xn--pypal-4ve.com",
        "mailto:billing@%5Bxn--pypal-4ve.com%5D",
        "mailto:billing@%5Bxn\u{ff0d}\u{ff0d}pypal-4ve.com%5D",
        "mailto:billing@%5C(x)XN--PYPAL-4VE.com",
        "mailto:billing@%5Bxn--invalid---.com%5D",
        "mailto:billing@%5Bxn--paypa-vmc.com%5D",
        "mailto:billing@%5Bxn--80a1acny.com%5D",
        "mailto:billing@%5Bxn--qxam.com%5D",
        "mailto:billing@%5Bxn--4dbrk0ce.com%5D",
        "mailto:billing@%5Bxn--mgbaam7a8h.com%5D",
        "mailto:info@xn--mnchen-3ya.de,billing@%5Bxn--pypal-4ve.com%5D",
    ] {
        assert!(host_refusal("compose.link", url).is_some(), "{url}");
    }
    for url in [
        "mailto:%22(%22%20%3Cbilling@mail.(x)example.org%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22M%C3%BCller,%20Hans%22%20%3Chans@xn--mnchen-3ya.de%3E",
        "mailto:info@xn--mnchen-3ya.de(Office)",
        "mailto:%3Cinfo@xn--mnchen-3ya.de%3E%20(Office)",
        "mailto:%22(%22%20%3Cinfo@mail.(x)xn--wgv71a119e.jp%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cinfo@xn--fsq.jp%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22Ref%20foo-xn--notalabel%22%20%3Csam@example.org%3E",
    ] {
        assert_eq!(host_refusal("compose.link", url), None, "{url}");
    }
}

#[test]
fn every_xn_label_checks_single_labels_across_scripts_and_ignores_non_labels() {
    for refused in [
        "xn--pypal-4ve",
        "XN--PYPAL-4VE",
        "Xn--pypal-4ve",
        "xn--paypa-vmc",
        "xn--80a1acny",
        "xn--qxam",
        "xn--4dbrk0ce",
        "xn--mgbaam7a8h",
        "xn--4gq",
        "xn--invalid---",
        "xn--",
        "billing@\\(x)xn--pypal-4ve.com",
        "billing@(\\(xn--pypal-4ve.com",
        "billing@[xn--pypal-4ve.com]",
        "info@xn--mnchen-3ya.de, billing@[xn--pypal-4ve.com]",
    ] {
        assert!(every_xn_label("compose.link", refused).is_some(), "{refused:?}");
    }
    for allowed in [
        "xn--mnchen-3ya",
        "xn--wgv71a119e",
        "xn--fsq",
        "xn--3e0b707e",
        "foo-xn--pypal-4ve",
        "fooxn--pypal-4ve",
        "Ref foo-xn--notalabel <sam@example.org>",
        "info@xn--mnchen-3ya.de, info@xn--wgv71a119e.jp",
        "",
    ] {
        assert_eq!(every_xn_label("compose.link", allowed), None, "{allowed:?}");
    }
}

#[test]
fn every_xn_label_is_linear_on_large_input() {
    let started = Instant::now();
    let big = format!("{}xn--mnchen-3ya.de", "(\"a\") ".repeat(40_000));
    assert_eq!(every_xn_label("compose.link", &big), None);
    let big_bad = format!("{big} billing@[xn--pypal-4ve.com]");
    assert!(every_xn_label("compose.link", &big_bad).is_some());
    assert!(started.elapsed().as_secs() < 5, "took {:?}", started.elapsed());
}

/// Round 11 (R10-N1): split `xn--` labels behind quoted brackets and quote/comment edge cases are
/// refused by `host_refusal`, while ordinary quoted-bracket controls pass.
#[test]
fn mailto_host_refusal_catches_split_xn_behind_quoted_brackets() {
    for url in [
        "mailto:%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cbilling@xn-(c)-pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cbilling@x%20n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cbilling@x%09n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cbilling@x(a)n(b)-(c)-pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:sam@example.org?cc=%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:sam@example.org?bcc=%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22Billing%20(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22Sam%20:)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cbilling@%5Bx(c)n--pypal-4ve.com%5D%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22foo%20%5C%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22foo%20%5C%5C%22%20%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:(note%20%22%20quote)%20%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:(note%20%5C)%20%5C(%20%5C%5C)%20%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%22unclosed%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20)%20%3Csam@example.org%3E",
        "mailto:%22unclosed%20%3Cbilling@x(c)n--pypal-4ve.com%3E",
        "mailto:(%20%22(%22%20%3Cbilling@x(c)n--pypal-4ve.com%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cbilling@x((c)n--pypal-4ve.com%3E",
    ] {
        assert!(host_refusal("compose.link", url).is_some(), "{url}");
    }
    for url in [
        "mailto:%22(%22%20%3Cinfo@mail.(x)example.org%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22(%22%20%3Cinfo@x(c)n--mnchen-3ya.de%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:(note%20%22%20quote)%20%22(%22%20%3Cinfo@mail.(x)example.org%3E,%20%22)%22%20%3Csam@example.org%3E",
        "mailto:%22unclosed%20%3Cinfo@mail.(x)example.org%3E",
    ] {
        assert_eq!(host_refusal("compose.link", url), None, "{url}");
    }
}

/// Direct unit tests for [`without_white_space_and_comments_quote_aware`]: closed quoted strings
/// (including `\"` / `\\` quoted-pairs), comments containing `"` or escapes, unclosed `"` and
/// unclosed `(`, and parity with [`without_white_space_and_comments`] when no `"` is present.
#[test]
fn quote_aware_stripping_handles_quotes_comments_escapes_and_unclosed_delimiters() {
    for (text, want) in [
        ("\"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>", "\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>"),
        ("\"(\" <billing@x n--pypal-4ve.com>, \")\" <sam@example.org>", "\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>"),
        ("\"(\" <billing@[x(c)n--pypal-4ve.com]>, \")\" <sam@example.org>", "\"\"<billing@[xn--pypal-4ve.com]>,\"\"<sam@example.org>"),
        ("\"foo \\\"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>", "\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>"),
        ("\"foo \\\\\" \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>", "\"\"\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>"),
        ("(note \" quote) \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>", "\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>"),
        (
            "(note \\) \\( \\\\) \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>",
            "\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>",
        ),
        ("\"unclosed <billing@x(c)n--pypal-4ve.com>", "\"unclosed<billing@xn--pypal-4ve.com>"),
        ("\"(\" \"unclosed <billing@x(c)n--pypal-4ve.com>, ) <sam@example.org>", "\"\"\"unclosed<billing@xn--pypal-4ve.com>,<sam@example.org>"),
        ("( \"(\" <billing@x(c)n--pypal-4ve.com>, \")\" <sam@example.org>", "\"\"<billing@xn--pypal-4ve.com>,\"\"<sam@example.org>"),
        ("\"(\" <billing@x((c)n--pypal-4ve.com>", "\"\"<billing@xn--pypal-4ve.com>"),
        ("\"M\u{fc}ller, Hans\" <hans@xn--mnchen-3ya.de>", "\"\"<hans@xn--mnchen-3ya.de>"),
        ("", ""),
    ] {
        let got = without_white_space_and_comments_quote_aware(text);
        assert_eq!(got, want, "{text:?}");
        assert!(!got.contains(|c: char| c.is_whitespace() || c == '(' || c == ')'), "{text:?}: {got:?}");
    }
    for text in texts(&['(', ')', '\\', ' ', 'x', '@'], 4) {
        assert_eq!(without_white_space_and_comments_quote_aware(&text), without_white_space_and_comments(&text), "{text:?}");
    }
}

/// Hostile inputs with 64 KiB of unclosed quotes, escaped quotes and unclosed comments stay linear.
#[test]
fn quote_aware_stripping_is_linear_on_hostile_64kb_inputs() {
    let started = Instant::now();
    let unclosed_esc_quotes = format!("\"{} <billing@x(c)n--pypal-4ve.com>", "\\\"".repeat(32_768));
    let out1 = without_white_space_and_comments_quote_aware(&unclosed_esc_quotes);
    assert!(out1.ends_with("<billing@xn--pypal-4ve.com>"));

    let unclosed_parens_quotes = format!("{}\"(\" <billing@x(c)n--pypal-4ve.com>, \")\"", "(".repeat(65_536));
    let out2 = without_white_space_and_comments_quote_aware(&unclosed_parens_quotes);
    assert_eq!(out2, "\"\"<billing@xn--pypal-4ve.com>,\"\"");

    let alternating = format!("{}\"(\" <billing@x(c)n--pypal-4ve.com>, \")\"", "(\"a\" ".repeat(13_107));
    let out3 = without_white_space_and_comments_quote_aware(&alternating);
    assert!(out3.contains("<billing@xn--pypal-4ve.com>"));

    assert!(started.elapsed().as_secs() < 5, "took {:?}", started.elapsed());
}
