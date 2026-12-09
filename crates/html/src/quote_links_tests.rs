// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! [`quotable_links`]: every link address a quote of a message can carry, for a reader that must
//! have read them all (OuroMail #5, round 7).

use super::{quotable, quotable_links, unescape};

/// The addresses `quoted` (what [`quotable`] wrote) holds, as they read.
fn written(quoted: &str) -> Vec<String> {
    quoted.split("href=\"").skip(1).map(|rest| unescape(rest.split('"').next().unwrap_or(""))).collect()
}

#[test]
fn every_address_a_quote_keeps_is_listed() {
    let long = format!("https://example.org/{}", "a".repeat(20_000));
    let samples = [
        "<p><a href=\"https://example.org/a?b=1&amp;c=2\">one</a> and <A HREF='mailto:sam@example.org?subject=Hi'>two</A></p>".to_string(),
        format!("<table><tr><td><a href=\"{long}\">long</a></td></tr></table>"),
        "<ul><li><a href=tel:+15550100>call</a><li><a href=\"https://example.org/\"></a></ul>".to_string(),
        "<div><a href=\"https://a.example/\" href=\"https://b.example/\">first counts</a></div>".to_string(),
        "<p><a href=\" https://example.org/spaces \">spaces</a></p>".to_string(),
        "<blockquote><p><a href=\"https://xn--mnchen-3ya.de/\"><img src=\"cid:p1\" alt=\"x\"></a></p></blockquote>".to_string(),
    ];
    let mut seen = 0usize;
    for html in &samples {
        let listed = quotable_links(html);
        let kept = written(&quotable(html));
        assert!(!kept.is_empty(), "{html:.60}: the quote keeps a link");
        for url in &kept {
            assert!(listed.contains(url), "{html:.60}: {url:.80} is kept and not listed");
        }
        seen += kept.len();
    }
    assert_eq!(seen, 8);
    assert_eq!(quotable_links(&samples[0]), ["https://example.org/a?b=1&c=2", "mailto:sam@example.org?subject=Hi"]);
    assert_eq!(quotable_links(&samples[3]), ["https://a.example/"]);
}

#[test]
fn an_address_is_listed_up_to_the_longest_a_quote_keeps() {
    let longest = mailcraft_link::MAX_LINK;
    for start in ["https://example.org/", "mailto:sam@example.org?body="] {
        for (total, listed) in [(2_048, true), (2_049, true), (longest, true), (longest + 1, false)] {
            let url = format!("{start}{}", "a".repeat(total - start.len()));
            let html = format!("<p><a href=\"{url}\">here</a></p>");
            assert_eq!(quotable_links(&html), if listed { vec![url.clone()] } else { Vec::new() }, "{start} {total}");
            assert_eq!(written(&quotable(&html)), if listed { vec![url] } else { Vec::new() }, "{start} {total}: the quote");
        }
    }
}

#[test]
fn what_a_quote_keeps_as_no_link_is_not_listed() {
    for html in [
        "<a href=\"javascript:alert(1)\">x</a>",
        "<a href=\"data:text/html,x\">x</a>",
        "<a href=\"/relative\">x</a>",
        "<a href=\"https://exa mple.org/\">x</a>",
        "<a href=\"https://example.org/\u{202e}x\">x</a>",
        "<a>no address</a>",
        "<area href=\"https://example.org/\">",
        "<link href=\"https://example.org/x.css\">",
        "<img src=\"https://example.org/p.png\">",
        "<p>https://example.org/ written as text</p>",
        "<!-- <a href=\"https://example.org/\">x</a> -->",
    ] {
        assert_eq!(quotable_links(html), Vec::<String>::new(), "{html}");
        assert_eq!(written(&quotable(html)), Vec::<String>::new(), "{html}: the quote");
    }
}

/// More than a quote carries is listed, never less: a link the sender hid is left out of the
/// quote and listed all the same.
#[test]
fn a_link_a_pane_hides_is_listed_all_the_same() {
    let html = "<p>Hello</p><div style=\"display:none\"><a href=\"https://hidden.example/\">x</a></div><p hidden><a href=\"https://also.example/\">y</a></p>";
    assert_eq!(written(&quotable(html)), Vec::<String>::new());
    assert_eq!(quotable_links(html), ["https://hidden.example/", "https://also.example/"]);
}

/// A link behind a picture written into the message, past where a pane stops reading text, is
/// listed: the list reads as far as a quote with its pictures does.
#[test]
fn a_link_behind_a_picture_written_into_the_message_is_listed() {
    let picture = format!("<p><img src=\"data:image/png;base64,{}\" alt=\"p\"></p>", "A".repeat(super::MAX_INPUT + 1_000));
    let html = format!("{picture}<p><a href=\"https://example.org/behind\">here</a></p>");
    assert!(html.len() < super::MAX_INPUT_WITH_PICTURES);
    let listed = quotable_links(&html);
    assert_eq!(listed, ["https://example.org/behind"]);
    for url in written(&quotable(&html)) {
        assert!(listed.contains(&url), "{url} is kept and not listed");
    }
}

/// OuroMail #5, round 8: a piece of a message quoted on its own (what Open Draft and Resend take
/// from the program's quote mark on) keeps addresses the list of the whole message does not
/// have, when the mark stands where the whole message holds no content. The list of what was
/// quoted has every one of them: that is what the reader of such a message reads.
#[test]
fn every_address_a_piece_quoted_on_its_own_keeps_is_listed_from_what_was_quoted() {
    let mark = "<div id=\"mailcraft-quote\">";
    let hides = [
        ("", ""),
        ("<!-- ", " -->"),
        ("<script>", "</script>"),
        ("<style>", "</style>"),
        ("<textarea>", "</textarea>"),
        ("<title>", "</title>"),
        ("<xmp>", "</xmp>"),
        ("<p title='", "'>x</p>"),
        ("<div hidden>", "</div>"),
        ("<template>", "</template>"),
    ];
    let long = format!("https://example.org/{}", "a".repeat(3_000));
    let urls = ["https://example.org/a?b=1&c=2", "mailto:sam@example.org?subject=Hi", long.as_str()];
    let (mut kept_in_all, mut not_listed_whole) = (0usize, 0usize);
    for (before, after) in hides {
        for url in urls {
            let html = format!("<p>Hello</p>{before}{mark}<p><a href=\"{}\">here</a></p></div>{after}", crate::escape(url));
            let quoted = quotable(html.get(html.find(mark).unwrap_or(0)..).unwrap_or(""));
            let kept = written(&quoted);
            assert_eq!(kept, [url], "{before}: the piece keeps the link");
            let listed = quotable_links(&quoted);
            assert!(kept.iter().all(|url| listed.contains(url)), "{before}: {url:.60} is kept and not listed");
            kept_in_all += kept.len();
            not_listed_whole += kept.iter().filter(|url| !quotable_links(&html).contains(url)).count();
        }
    }
    assert_eq!(kept_in_all, 30);
    assert_eq!(not_listed_whole, 21, "comment, script, style, textarea, title, xmp and an attribute value hide it from the whole");
}
