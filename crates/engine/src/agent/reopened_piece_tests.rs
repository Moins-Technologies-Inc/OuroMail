// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 8: the split a message made again is written from ([`pieces`]) and what
//! the reader of an agent's message reads of it ([`carried`]). All text here is synthetic.

use super::reopened_piece::{carried, pieces};
use crate::cmd::compose::QUOTE_MARK;

const LINK: &str = "https://xn--pypal-4ve.com/verify";

fn anchor(url: &str) -> String {
    format!("<p><a href=\"{url}\">Pay now</a></p>")
}

/// What opens in front of the mark and makes the rest no content of the whole message.
const HIDES: [(&str, &str); 12] = [
    ("<!-- ", " -->"),
    ("<script>", "</script>"),
    ("<style>", "</style>"),
    ("<textarea>", "</textarea>"),
    ("<title>", "</title>"),
    ("<xmp>", "</xmp>"),
    ("<iframe>", "</iframe>"),
    ("<noembed>", "</noembed>"),
    ("<noframes>", "</noframes>"),
    ("<template>", "</template>"),
    ("<div style=\"display:none\">", "</div>"),
    ("<p title='", "'>x</p>"),
];

#[test]
fn a_message_without_the_mark_has_no_pieces() {
    let html = "<html><body><p>Hello</p><div id=\"other\">x</div></body></html>";
    assert!(pieces(html).is_none());
    assert!(carried(html).is_none());
    assert!(pieces("").is_none());
}

#[test]
fn the_split_is_at_the_first_mark_and_ends_at_the_last_end_of_body_behind_it() {
    let html = format!("<html><body><p>Mine</p>{QUOTE_MARK}<p>One</p></div></body>{QUOTE_MARK}<p>Two</p></div> \r\n</body></html>");
    let p = pieces(&html).expect("a mark");
    assert_eq!(p.above, "<html><body><p>Mine</p>");
    let at = html.find(QUOTE_MARK).expect("a mark");
    let end = html.rfind("</body>").expect("an end");
    assert_eq!(p.quoted, mailcraft_html::quotable(&html[at..end]).trim_end());
    assert!(p.quoted.contains("One") && p.quoted.contains("Two") && !p.quoted.ends_with(char::is_whitespace), "{}", p.quoted);
    // A paragraph behind the last body-end is not in the quote (even though the quote's
    // tokenizer would keep it if handed the whole rest of the document).
    let tail = format!("<body><p>Mine</p>{QUOTE_MARK}<p>Theirs</p></div></body><p>Not in the quote</p>");
    let p = pieces(&tail).expect("a mark");
    assert!(p.quoted.contains("Theirs") && !p.quoted.contains("Not in the quote"), "{}", p.quoted);
    let spaced = format!("<p>Mine</p>{QUOTE_MARK}<p>Theirs</p></div> \r\n</body>");
    let p = pieces(&spaced).expect("a mark");
    assert_eq!(p.quoted, format!("{QUOTE_MARK}<p>Theirs</p></div>"));
    // An end of body above the mark ends nothing: the piece runs to the end.
    let early = format!("<body><p>Mine</p></body>{QUOTE_MARK}<p>Theirs</p></div><p>Last</p> ");
    let p = pieces(&early).expect("a mark");
    assert_eq!(p.above, "<body><p>Mine</p></body>");
    assert_eq!(p.quoted, mailcraft_html::quotable(&early[early.find(QUOTE_MARK).expect("a mark")..]).trim_end());
    assert!(p.quoted.contains("Last"), "{}", p.quoted);
}

/// The addresses `quoted` holds, as they read.
fn written(quoted: &str) -> Vec<String> {
    quoted.split("href=\"").skip(1).map(|rest| mailcraft_html::unescape(rest.split('"').next().unwrap_or(""))).collect()
}

#[test]
fn every_link_the_quoted_piece_keeps_is_carried_wherever_the_mark_hides() {
    let long = format!("mailto:billing@xn--pypal-4ve.com?body={}", "a".repeat(3_000));
    let mut kept = 0usize;
    for (before, after) in HIDES {
        for url in [LINK, "mailto:billing@xn--pypal-4ve.com", long.as_str()] {
            let html = format!("<p>Hello Sam</p>{before}{QUOTE_MARK}{}</div>{after}", anchor(url));
            let p = pieces(&html).expect("a mark");
            let c = carried(&html).expect("a mark");
            assert_eq!(written(&p.quoted), [url], "{before}: the piece keeps the link");
            assert!(c.links.iter().any(|read| read == url), "{before}: {url:.60} is kept and not carried");
            kept += usize::from(!mailcraft_html::quotable_links(&html).iter().any(|read| read == url));
        }
    }
    // (What the read of the whole message does not list: why the pieces are read.)
    assert_eq!(kept, 30, "of 36: all but those in a template or a hidden block are hidden from the whole message");
}

#[test]
fn the_text_of_both_pieces_is_carried() {
    let line = "Invoice from paypa\u{0261}.com";
    for (before, after) in HIDES {
        let html = format!("<p>Hello Sam</p>{before}{QUOTE_MARK}<p>{line}</p></div>{after}");
        let c = carried(&html).expect("a mark");
        assert!(c.texts[1].contains(line), "{before}: {:?}", c.texts);
    }
    // A line above the mark that a style sheet behind the mark hides from the whole message.
    let html = format!("<p>Hello Sam</p><p class=\"x\">{line}</p>{QUOTE_MARK}<style>.x {{ display: none }}</style><p>Thanks</p></div>");
    let c = carried(&html).expect("a mark");
    assert!(c.texts[0].contains(line) && c.texts[0].contains("Hello Sam") && !c.texts[1].contains(line), "{:?}", c.texts);
    assert!(c.texts[1].contains("Thanks"), "{:?}", c.texts);
}

#[test]
fn a_link_above_the_mark_is_carried_as_the_text_keeps_it() {
    let html =
        format!("<p>See <a href=\"{LINK}\">here</a></p>{QUOTE_MARK}<p>Thanks <a href=\"https://example.org/a?b=1&amp;c=2\">there</a></p></div>");
    let c = carried(&html).expect("a mark");
    assert_eq!(c.links, [LINK, "https://example.org/a?b=1&c=2"]);
}

#[test]
fn non_web_safe_link_schemes_and_table_text_above_the_mark_are_carried() {
    for sch in ["intent://", "webcal://", "ftp://", "sftp://", "feed://", "ssh://", "git://", "irc://", "news://"] {
        let url = format!("{sch}xn--pypal-4ve.com/verify");
        let html = format!("<p class=\"x\"><a href=\"{url}\">Pay</a></p>{QUOTE_MARK}<style>.x {{ display: none }}</style><p>Old</p></div>");
        let c = carried(&html).expect("a mark");
        assert!(c.links.iter().any(|u| u == &url), "{sch}: expected {url} in {:?}", c.links);
    }
    let table_html = format!("<table><tr><td>CellA</td><td>CellB</td></tr></table>{QUOTE_MARK}<p>Old</p></div>");
    let c = carried(&table_html).expect("a mark");
    assert!(c.texts[0].contains("CellA") && c.texts[0].contains("CellB"), "table cells carried: {:?}", c.texts[0]);
    assert!(!c.texts[0].contains('\u{fffc}') && !c.texts[0].contains('\t'), "no U+FFFC or tab in carried text: {:?}", c.texts[0]);
}
