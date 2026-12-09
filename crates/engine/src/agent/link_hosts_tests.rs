// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 7: the white space and comments of a `mailto:` address
//! ([`super::link_hosts`]). The reader of round 6 read the text again behind every comment that
//! never closes; the one here knows once where each comment ends, and must read exactly as that
//! one did. Beside it: an address with its white space and comments left out wherever they stand,
//! and where a domain ends.

use std::time::Instant;

use super::link_hosts::{behind_every_at, comment_ends, domain_at_the_start_of, past_white_space_and_comments, without_white_space_and_comments};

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
