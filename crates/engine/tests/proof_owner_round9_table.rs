// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round nine, the parts that are new API (so they can't be compiled against round eight): the
//! look-alike table read whole (`mailcraft_names::look_alike` over every scalar), the cleaner
//! itself (`mailcraft_names::look_alikes_cleaned`), and the line that says letters were replaced
//! as one text of the interface language.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Verdict, bind::Shown},
    sample,
};
use mailcraft_i18n::Lang;
use mailcraft_names::{bidi_class, draws, is_mark, look_alike, look_alikes_cleaned, script_name};
use serde_json::json;

const NOTICE: &str = "The agent's text was tidied: look-alike letters from another script were replaced to match the surrounding text";
const PAY: &str = "\u{440}\u{430}\u{443}";

/// The letters of other scripts the table holds, each with the ASCII letter it is drawn like:
/// every one is named here, and the table holds no other.
#[rustfmt::skip]
const LETTERS: &[(char, char, &str)] = &[
    ('\u{391}', 'A', "Greek"), ('\u{392}', 'B', "Greek"), ('\u{395}', 'E', "Greek"), ('\u{396}', 'Z', "Greek"), ('\u{397}', 'H', "Greek"),
    ('\u{399}', 'I', "Greek"), ('\u{39a}', 'K', "Greek"), ('\u{39c}', 'M', "Greek"), ('\u{39d}', 'N', "Greek"), ('\u{39f}', 'O', "Greek"),
    ('\u{3a1}', 'P', "Greek"), ('\u{3a4}', 'T', "Greek"), ('\u{3a5}', 'Y', "Greek"), ('\u{3a7}', 'X', "Greek"), ('\u{3bf}', 'o', "Greek"),
    ('\u{3f2}', 'c', "Greek"), ('\u{3f3}', 'j', "Greek"),
    ('\u{405}', 'S', "Cyrillic"), ('\u{406}', 'I', "Cyrillic"), ('\u{408}', 'J', "Cyrillic"), ('\u{410}', 'A', "Cyrillic"),
    ('\u{412}', 'B', "Cyrillic"), ('\u{415}', 'E', "Cyrillic"), ('\u{41a}', 'K', "Cyrillic"), ('\u{41c}', 'M', "Cyrillic"),
    ('\u{41d}', 'H', "Cyrillic"), ('\u{41e}', 'O', "Cyrillic"), ('\u{420}', 'P', "Cyrillic"), ('\u{421}', 'C', "Cyrillic"),
    ('\u{422}', 'T', "Cyrillic"), ('\u{423}', 'Y', "Cyrillic"), ('\u{425}', 'X', "Cyrillic"), ('\u{430}', 'a', "Cyrillic"),
    ('\u{435}', 'e', "Cyrillic"), ('\u{43e}', 'o', "Cyrillic"), ('\u{440}', 'p', "Cyrillic"), ('\u{441}', 'c', "Cyrillic"),
    ('\u{443}', 'y', "Cyrillic"), ('\u{445}', 'x', "Cyrillic"), ('\u{455}', 's', "Cyrillic"), ('\u{456}', 'i', "Cyrillic"),
    ('\u{458}', 'j', "Cyrillic"), ('\u{4cf}', 'l', "Cyrillic"),
    ('\u{555}', 'O', "Armenian"), ('\u{13aa}', 'A', "Cherokee"), ('\u{2c9e}', 'O', "Coptic"), ('\u{a4d0}', 'B', "Lisu"),
];

#[test]
fn the_table_is_strict_and_holds_exactly_these_pairs() {
    let rows: Vec<(char, char)> = (0..=0x10_ffffu32).filter_map(char::from_u32).filter_map(|c| look_alike(c).map(|to| (c, to))).collect();
    assert_eq!(rows.len(), 876, "the table's size");
    // The letters of other scripts: exactly the audited list.
    let letters: Vec<(char, char, &str)> =
        rows.iter().filter_map(|&(c, to)| script_name(c).filter(|s| *s != "Latin").map(|script| (c, to, script))).collect();
    assert_eq!(letters, LETTERS);
    assert_eq!(letters.len(), 47);
    for script in ["Cyrillic", "Greek"] {
        let mut to: Vec<char> = LETTERS.iter().filter(|l| l.2 == script).map(|l| l.1).collect();
        let all = to.len();
        to.sort_unstable();
        to.dedup();
        assert_eq!(to.len(), all, "{script}: an ASCII letter has at most one look-alike, so the table reads both ways");
    }
    // The rest are compatibility forms of ASCII letters and digits: Common or Latin, never ASCII.
    let forms = rows.iter().filter(|&&(c, _)| matches!(script_name(c), None | Some("Latin"))).count();
    assert_eq!(forms, 829);
    for &(c, to) in &rows {
        let at = format!("U+{:04X} -> {to}", u32::from(c));
        assert!(!c.is_ascii() && to.is_ascii_alphanumeric(), "{at}");
        assert!(draws(c) && !is_mark(c), "{at}: a base that draws");
        // The same kind and the same case (Lisu has no case: its letters are drawn as capitals).
        assert_eq!(to.is_ascii_digit(), c.is_numeric() && !c.is_alphabetic(), "{at}");
        if to.is_ascii_alphabetic() && script_name(c) != Some("Lisu") {
            assert_eq!((c.is_uppercase(), c.is_lowercase()), (to.is_ascii_uppercase(), to.is_ascii_lowercase()), "{at}: case");
        }
        // Replacing one with the other never changes which way the text runs.
        assert_eq!(bidi_class(c), bidi_class(to), "{at}: direction");
    }
    // Letters a reader tells apart, same-script pairs and ASCII itself are not look-alikes here.
    for c in "αβγνρσυμπΩгшЬмитдлкʍᴛß–’×‐′＿‿µ".chars().chain((0..128u8).map(char::from)) {
        assert_eq!(look_alike(c), None, "U+{:04X}", u32::from(c));
    }
    // Compatibility forms the plan names.
    for (c, to) in
        [('\u{ff21}', 'A'), ('\u{ff11}', '1'), ('\u{1d400}', 'A'), ('\u{217c}', 'l'), ('\u{1fbf1}', '1'), ('\u{1ccf0}', '0'), ('\u{1d7ce}', '0')]
    {
        assert_eq!(look_alike(c), Some(to), "U+{:04X}", u32::from(c));
    }
}

fn cleaned(head: &str, old: &str, tail: &str, new: &str) -> Option<String> {
    look_alikes_cleaned(head, old, tail, new)
}

#[test]
fn the_cleaner_is_anchored_on_the_owners_own_token() {
    // Toward Latin, toward Cyrillic and toward Greek: the script of the owner's token decides.
    assert_eq!(cleaned("see ", "exmple", ".org now", "ex\u{430}mple").as_deref(), Some("example"));
    assert_eq!(cleaned("это ", "слво", " тут", "слoво").as_deref(), Some("слово"));
    assert_eq!(cleaned("η ", "αγρα", " εδω", "αγoρα").as_deref(), Some("αγορα"));
    // A Greek look-alike in the owner's Cyrillic word becomes Cyrillic, never Latin.
    assert_eq!(cleaned("", "САД", "", "С\u{391}Д").as_deref(), Some("САД"));
    // A letter with no look-alike in the owner's script: Cyrillic `а` has none in Greek.
    assert_eq!(cleaned("η ", "αγρα", " εδω", "αγoρ\u{430}"), None);
    // The owner's token mixes scripts already: nothing is cleaned beside it.
    assert_eq!(cleaned("a w", "\u{3bf}", "rld b", "o"), None);
    assert_eq!(cleaned("a ", "w\u{3bf}rld", " b", "w\u{3bf}rld\u{430}"), None);
    // The owner's tokens are of two scripts: no token is cleaned toward either,
    assert_eq!(cleaned("", "мир exmple", "", "мир ex\u{430}mple"), None);
    assert_eq!(cleaned("see ", "10\u{3a9}", " ok", "10\u{3a9}\u{430}"), None);
    // but a whole word that is the owner's word in look-alikes is the owner's word, by its own script.
    assert_eq!(cleaned("", "мир pay", "", &format!("мир {PAY}")).as_deref(), Some("мир pay"));
    // No letter or digit of the owner's to anchor on.
    assert_eq!(cleaned("a ", "--", " b", "-\u{430}-"), None);
    // A number alone anchors Latin.
    assert_eq!(cleaned("val ", "10", " ok", "10\u{391}").as_deref(), Some("10A"));
}

#[test]
fn the_cleaner_replaces_all_of_a_token_or_none_and_never_across_a_separator() {
    assert_eq!(cleaned("say ", "hellosor", " now", "hello\u{441}\u{43e}\u{440}").as_deref(), Some("hellocop"));
    // One letter without a look-alike: none of the token is replaced.
    assert_eq!(cleaned("see ", "exmple", ".org now", "ex\u{430}m\u{3c0}le"), None);
    // Set apart by a bracket, a slash, a comma or a colon: a word of its own, left as it is.
    for apart in ["hello(\u{441}\u{43e}\u{440})", "hello[\u{441}\u{43e}\u{440}]", "hello/\u{441}\u{43e}\u{440}", "hello,\u{441}\u{43e}\u{440}"] {
        assert_eq!(cleaned("say ", "hello", " now", apart), None, "{apart}");
    }
    assert_eq!(cleaned("at ", "12", " now", "12:\u{441}\u{43e}\u{440}"), None);
    // Round ten (D-addr): a colon, a dot, an at sign or `://` of the agent's never makes the token an
    // address to clean whole; only the owner's token as it stands can (`hello:сор` is left as sent).
    for sent in ["hello:\u{441}\u{43e}\u{440}", "hello.\u{441}\u{43e}\u{440}", "hello@\u{441}\u{43e}\u{440}", "x://\u{441}\u{43e}\u{440}"] {
        assert_eq!(cleaned("say ", "hello", " now", sent), None, "{sent}");
    }
    // Joined by a hyphen, an apostrophe or a low line it is one word with the owner's letters.
    assert_eq!(cleaned("say ", "hello", " now", "hello-\u{441}\u{43e}\u{440}").as_deref(), Some("hello-cop"));
    // In an address the whole address is one stretch.
    assert_eq!(cleaned("visit ", "http://localhost/poy", " ok", &format!("http://localhost/{PAY}")).as_deref(), Some("http://localhost/pay"));
    assert_eq!(cleaned("visit http://localhost/", "poy", " ok", PAY).as_deref(), Some("pay"));
    // Only the agent's words are changed: a token is cleaned as far as the agent wrote it.
    assert_eq!(cleaned("see ex", "mple", ".org now", "\u{430}mple").as_deref(), Some("ample"));
    // Two tokens, each judged on its own.
    assert_eq!(cleaned("", "teh exmple", "", "the ex\u{430}mple").as_deref(), Some("the example"));
}

#[test]
fn a_look_alike_joiner_is_made_plain_only_with_replaced_letters_at_the_same_place() {
    assert_eq!(cleaned("send ", "e-", "mail now", "\u{435}\u{2010}").as_deref(), Some("e-"));
    assert_eq!(cleaned("bonjour ", "c'", "est bon", "\u{441}\u{2032}").as_deref(), Some("c'"));
    assert_eq!(cleaned("edit user", "_a", " now", "\u{ff3f}\u{430}").as_deref(), Some("_a"));
    // No letter replaced: the joiner is the agent's visible change, as in round eight.
    assert_eq!(cleaned("send ", "e-", "mail now", "e\u{2010}"), None);
    assert_eq!(cleaned("Tel 03", "-", "555 ok", "\u{2013}"), None);
    // Not at the same place as a plain one of the owner's: it stays.
    assert_eq!(cleaned("send ", "e-", "mail now", "\u{435}\u{435}\u{2010}").as_deref(), Some("ee\u{2010}"));
    assert_eq!(cleaned("see Alice", "\u{2019}s", " book", "\u{201b}\u{455}").as_deref(), Some("\u{201b}s"));
    // The undertie is no look-alike of the low line.
    assert_eq!(cleaned("edit user", "_a", " now", "\u{203f}\u{430}").as_deref(), Some("\u{203f}a"));
}

#[test]
fn a_whole_word_is_the_owners_only_letter_for_letter_and_never_by_a_compatibility_form() {
    assert_eq!(cleaned("please ", "pay", " me", PAY).as_deref(), Some("pay"));
    assert_eq!(cleaned("тут ", "сор", " там", "cop").as_deref(), Some("сор"));
    assert_eq!(cleaned("", "teh pay", " me", &format!("the {PAY}")).as_deref(), Some("the pay"));
    // Another word, a word more, a letter more: not the owner's word.
    assert_eq!(cleaned("a ", "word", " b", "\u{441}\u{43e}\u{440}"), None);
    assert_eq!(cleaned("", "teh pay", " me", &format!("the very {PAY}")), None);
    assert_eq!(cleaned("please ", "pay", " me", &format!("{PAY}\u{443}")), None);
    assert_eq!(cleaned("please ", "pay", " me", "\u{440}\u{430}\u{443}\u{436}"), None);
    // A full-width or mathematical form of the owner's word is a change he can see.
    assert_eq!(cleaned("sum ", "10", " ok", "\u{ff11}\u{ff10}"), None);
    assert_eq!(cleaned("please ", "pay", " me", "\u{1d429}\u{1d41a}\u{1d432}"), None);
    // In a token that would mix, a compatibility form is replaced like any look-alike.
    assert_eq!(cleaned("val 1", "0A", " ok", "\u{ff10}\u{391}").as_deref(), Some("0A"));
    // (Not when nothing of the token is in the owner's script: there is nothing to anchor on.)
    assert_eq!(cleaned("val ", "10A", " ok", "\u{ff11}\u{ff10}\u{391}"), None);
    assert_eq!(cleaned("say ", "hello", " now", "h\u{1d400}llo").as_deref(), Some("hAllo"));
    // Cleaning what is clean changes nothing.
    for (head, old, tail, new) in [
        ("see ", "exmple", ".org now", "ex\u{430}mple"),
        ("", "teh pay", " me", "the \u{440}\u{430}\u{443}"),
        ("say ", "hellosor", " now", "hello\u{441}\u{43e}\u{440}"),
    ] {
        let once = cleaned(head, old, tail, new).unwrap();
        assert_eq!(cleaned(head, old, tail, &once), None, "{once}");
    }
}

#[test]
fn the_notice_is_one_text_said_in_the_interface_language() {
    assert_eq!(agent::look_alikes_notice().in_lang(Lang::English), NOTICE);
    assert_eq!(agent::look_alikes_notice().to_string(), NOTICE);
    let pseudo = agent::look_alikes_notice().in_lang(Lang::Pseudo);
    assert_ne!(pseudo, NOTICE, "it goes through the catalogue's lookup");
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round9".into();
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({"subject": "Studio"})).unwrap();
    s.run("compose.set", &json!({"body": "see exmple.org now"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    let cid = s.compose_id().unwrap();
    let ask = |with: &str| {
        let p = json!({
            "expectedText": "see exmple.org now", "mailboxOpening": s.openings(), "composeId": cid,
            "expectedSettings": s.proof_settings_for(cid), "from": 4, "to": 10, "text": with,
        });
        let Verdict::Ask(_, what) = agent::check(&s, "proof.change", &p, &[]) else { panic!("not asked") };
        Shown::new(&s, "proof.change", &p, &what).unwrap().correction().unwrap().clone()
    };
    let question = ask("ex\u{430}mple");
    assert!(question.look_alikes && question.cleaned && !question.removed);
    let (english, window) = (question.lines(), question.lines_in(Lang::Pseudo));
    assert_eq!(english, question.lines_in(Lang::English));
    assert_eq!(english.len(), window.len());
    assert!(window.contains(&(pseudo.clone(), None)), "the notice is said in the window's language");
    assert!(english.iter().zip(&window).all(|((el, ev), (wl, wv))| el != wl && ev == wv), "every label is translated while values stay exact");
    // Without look-alikes there is no such line, in any language.
    let plain = ask("example");
    assert!(!plain.look_alikes);
    assert!(plain.lines_in(Lang::Pseudo).iter().chain(&plain.lines()).all(|(label, _)| !label.contains("look-alike")));
    // What draws nothing, taken out, has its own line; both lines when both happened.
    let both = ask("ex\u{200b}\u{430}mple");
    assert!(both.look_alikes && both.removed);
    let labels: Vec<String> = both.lines().into_iter().map(|(label, _)| label).collect();
    assert!(
        labels.iter().any(|l| l.starts_with("The agent's text was tidied: what draws nothing")) && labels.iter().any(|l| l == NOTICE),
        "{labels:?}"
    );
}
