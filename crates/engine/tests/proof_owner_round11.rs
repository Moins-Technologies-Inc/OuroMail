// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round eleven: the round-ten-b reviews (CORE10-RENEW-SEC, CORE10-RENEW-CORR).
//!
//! - SEC F1: a letter drawn like punctuation (its UTS #39 skeleton holds no letter or digit: `ː`,
//!   `ˆ`, the Lisu tone letters, Coptic and Old Italic signs) makes no word genuine: `pay:` ->
//!   `рауː` is refused. Words part at every character that is not a letter of such a word, so a
//!   digit or a joiner can't glue a look-alike word to a genuine one either (`привет5сор`).
//! - SEC F3: `〇` beside Latin letters (`〇K`) is refused, with the other letters round eight lets
//!   mix with Latin that the full list gives as Latin look-alikes (generated, not listed by hand).
//! - CORR F1: a mixed owner's range is judged word for word by position: a word the same as the
//!   owner's at that place is never refused, and each new word is judged against the script of
//!   the owner's word it replaces (`vistied Москва` -> `visited Москва` is asked again).
//! - SEC F4 and CORR F4: the surviving mutants, each pinned here by an exact outcome.
//! - CORR F3: the agent's refusal text says what is refused, and when.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::proof::nfc;
use mailcraft_names::look_alike_residue;
use serde_json::{Value, json};

const ID: &str = "proof.change";
const NOTICE: &str = "The agent's text was tidied: look-alike letters from another script were replaced to match the surrounding text";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round11".into();
    s.prefs.proof.check_spelling = false;
    s
}

fn signature(body: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": "Studio"})).unwrap();
    s.run("compose.set", &json!({"body": body})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn agent_draft(body: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": "Plan"})).unwrap();
    s.run("compose.set", &json!({"body": body})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s.agent = Some(vec![]);
    s
}

fn text(s: &Session) -> String {
    s.doc().unwrap().0.plain()
}

fn named(s: &Session, from: usize, to: usize, with: &str) -> Value {
    let mut p = json!({"expectedText": text(s), "mailboxOpening": s.openings(), "from": from, "to": to, "text": with});
    if let Some(id) = s.signature_id() {
        p["signature"] = json!(true);
        p["signatureId"] = json!(id);
        p["expectedSettings"] = json!(s.prefs.proof);
    } else {
        p["composeId"] = json!(s.compose_id());
        p["expectedSettings"] = json!(s.proof_settings_for(s.compose_id().unwrap()));
    }
    p
}

fn range_of(body: &str, word: &str) -> (usize, usize) {
    let byte = body.find(word).unwrap_or_else(|| panic!("{body:?} has no {word:?}"));
    let from = body[..byte].chars().count();
    (from, from + word.chars().count())
}

/// The refusal an agent gets for `old` -> `with` in `body` at the gate (`None` when asked).
fn refusal(body: &str, old: &str, with: &str) -> Option<String> {
    let s = signature(body);
    let (from, to) = range_of(body, old);
    match agent::check(&s, ID, &named(&s, from, to, with), &[]) {
        Verdict::Refuse(why) => Some(why),
        Verdict::Ask(..) => None,
        Verdict::Run => panic!("ran"),
    }
}

/// One outcome, as a letter: `a` asked as sent, `A` asked in NFC, `c` asked cleaned with the
/// notice, `s` the script refusal, `d` the direction refusal, `n` would change nothing, `l` reads
/// the same. Every path is checked: the gate, its question run as approved (shown is written, the
/// agent told exactly the notice), and the direct signature and draft paths (an asked one writes
/// the asked words, a refused one writes nothing).
fn outcome(body: &str, old: &str, with: &str) -> char {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let (from, to) = range_of(body, old);
    let p = named(&s, from, to, with);
    let wrote = |new: &str| -> String { body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect() };
    let mut draft = agent_draft(body);
    draft.agent = Some(vec![Class::Settings]);
    let pd = named(&draft, from, to, with);
    let direct_draft = draft.run(ID, &pd);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let shown = Shown::new(&s, ID, &p, &what).unwrap();
            assert!(shown.check(&s, ID, &p).is_ok(), "{body:?}: the question as made is not answerable");
            let question = shown.correction().unwrap();
            let new = question.new.clone();
            let notice = question.lines().iter().any(|(label, value)| label == NOTICE && value.is_none());
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            let answer = twin.run(ID, &p).unwrap();
            assert_eq!(text(&twin), wrote(&new), "{body:?}: shown is written");
            assert_eq!(answer.get("notice"), notice.then_some(&json!(NOTICE)), "{body:?}: {answer}");
            assert!(direct_draft.is_ok(), "{body:?} {with:?}: the draft path refused what the gate asks: {direct_draft:?}");
            assert_eq!(text(&draft), wrote(&new), "{body:?}: the draft path wrote other words");
            if notice {
                'c'
            } else if new == with {
                'a'
            } else {
                assert_eq!(new, nfc(with), "{body:?} {with:?}: asked words other than the agent's");
                'A'
            }
        }
        Verdict::Refuse(why) => {
            if why.contains("read the same") {
                return 'l';
            }
            // Round thirteen (the owner's decision 13): a no-op is done on a direct route with nothing
            // written; anything else the question refuses, a direct route refuses.
            let nothing = why.contains("would change nothing");
            let draft_unchanged = direct_draft.as_ref().is_ok_and(|a| a["unchanged"] == json!(true));
            assert_eq!(draft_unchanged, nothing, "{body:?} {with:?}: the draft path: {direct_draft:?}");
            assert_eq!(text(&draft), body);
            let mut direct = signature(body);
            direct.agent = Some(vec![Class::Settings]);
            let r = direct.run(ID, &p);
            assert_eq!(r.as_ref().is_ok_and(|a| a["unchanged"] == json!(true)), nothing, "{body:?} {with:?}: the signature path: {r:?}");
            assert_eq!(text(&direct), body);
            if why.contains("right-to-left") {
                'd'
            } else if why.contains("more than one script") {
                's'
            } else if why.contains("would change nothing") {
                'n'
            } else {
                panic!("{body:?} {with:?}: an unexpected refusal: {why}")
            }
        }
        Verdict::Run => panic!("ran"),
    }
}

/// Every row's outcome, all reported together.
fn rows(want: char, cases: &[(&str, &str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|&&(body, old, with)| outcome(body, old, with) != want)
        .map(|&(body, old, with)| format!("{body:?} {old:?} -> {with:?}"))
        .collect();
    assert!(wrong.is_empty(), "want {want}:\n{}", wrong.join("\n"));
}

#[test]
fn s_f1_a_letter_drawn_like_punctuation_makes_no_look_alike_word_genuine() {
    // SEC F1's three reproductions and its other examples, each refused on every agent path.
    rows(
        's',
        &[
            ("please pay: now", "pay:", "\u{440}\u{430}\u{443}\u{2d0}"),
            ("please PAY. now", "PAY.", "\u{a4d1}\u{a4ee}\u{a4ec}\u{a4f8}"),
            ("say YES: now", "YES:", "\u{a4ec}\u{a4f0}\u{a4e2}\u{a4fd}"),
            ("please pay^ now", "pay^", "\u{440}\u{430}\u{443}\u{2c6}"),
            ("please :pay now", ":pay", "\u{2d0}\u{440}\u{430}\u{443}"),
            ("see iB: now", "iB:", "\u{456}\u{412}\u{2d0}"),
            ("see oKT: now", "oKT:", "\u{2c9f}\u{2c94}\u{2ca6}\u{2d0}"),
            ("see ErT: now", "ErT:", "\u{395}\u{1d26}\u{3a4}\u{2d0}"),
            ("see /Tr now", "/Tr", "\u{2cc7}\u{2ca6}\u{2c85}"),
            ("see pay now", "pay", "\u{440}\u{2d0}\u{430}\u{443}"),
            ("please word now", "word", "\u{440}\u{430}\u{443}\u{2d0}"),
        ],
    );
    // The backstop itself, with the owner's words of SEC F1.
    assert!(look_alike_residue("please ", "pay:", " now", "\u{440}\u{430}\u{443}\u{2d0}", false));
    assert!(look_alike_residue("please ", "PAY.", " now", "\u{a4d1}\u{a4ee}\u{a4ec}\u{a4f8}", false));
    assert!(look_alike_residue("say ", "YES:", " now", "\u{a4ec}\u{a4f0}\u{a4e2}\u{a4fd}", false));
}

#[test]
fn s_f1_genuine_words_and_the_owners_own_typing_marks_stay_asked() {
    // A letter drawn like punctuation of no script of its own beside the owner's Latin letters is
    // judged as rounds eight and nine judged it (the owner's answer on joiners, read the same way).
    rows(
        'a',
        &[
            ("please pay now", "pay", "pay\u{2d0}"),
            ("say ok now", "ok", "o\u{2c6}k"),
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}\u{2d0}"),
        ],
    );
    // A genuine foreign word keeps being asked; Hebrew and Icelandic letters drawn like an
    // apostrophe or a symbol (yod, eth) are letters of their own script's words.
    rows(
        'a',
        &[
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}"),
            ("a word b", "word", "me\u{f0}"),
            ("a word b", "word", "\u{434}\u{430}"),
        ],
    );
}

#[test]
fn s_f1_a_letter_drawn_like_punctuation_of_another_script_beside_letters_is_refused() {
    // Katakana ノ (`/`), Han 丿 (`/`) and 丶, Hiragana く (`❬`) beside Latin letters: round eight
    // lets Latin mix with Han and kana, but a letter drawn like punctuation is no part of a word.
    rows(
        's',
        &[
            ("please pay now", "pay", "pay\u{30ce}"),
            ("please pay now", "pay", "pay\u{4e3f}"),
            ("please pay now", "pay", "pa\u{4e36}y"),
            ("please pay now", "pay", "pay\u{304f}"),
            ("please pay now", "y", "y\u{30ce}"),
            // The agent's letter alone, glued to the owner's word.
            ("please pay now", " ", "\u{30ce} "),
        ],
    );
    // Within one writing system they are letters like any other: Japanese and Chinese words asked.
    rows(
        'a',
        &[
            ("a word b", "word", "\u{3088}\u{308d}\u{3057}\u{304f}"),
            ("a word b", "word", "\u{30ce}\u{30fc}\u{30c8}"),
            ("a word b", "word", "\u{3088}\u{308d}\u{3057}\u{304f}\u{304a}\u{9858}\u{3044}"),
        ],
    );
}

#[test]
fn s_f1_a_letter_drawn_like_punctuation_of_its_own_script_alone_is_judged_against_the_owners_text() {
    // Standing as its own token, Canadian `ᐧ`, Tifinagh `ⵈ`, Bamum `ꛫ` and Katakana `ノ` are judged
    // against the owner's words at that place (round ten b refused them; nothing is loosened).
    rows(
        's',
        &[
            ("x 99 see", "see", "see \u{1427}"),
            ("example.org/pay O'Connor the", "O'Connor", "O'Connor \u{2d48}"),
            ("cap 555-1234\u{3a9} word", "cap", "cap \u{a6eb}"),
            ("please pay now", "pay", "\u{30ce}"),
            ("on 2026 now", "2026", "\u{30ce}"),
        ],
    );
    // In the owner's own writing system it is a letter like any other.
    // Judged against the owner's word it replaces, else the words round it, else the line.
    rows(
        'a',
        &[
            ("\u{898b}\u{308b} b", "\u{898b}\u{308b}", "\u{30ce}"),
            // Round twelve (SEC F2): `pay ノ` for `pay 見る` is judged against every script of the
            // span, Latin too, and refused (proof_owner_round12.rs).
            ("\u{898b}\u{308b} 2026", "2026", "\u{30ce}"),
            // The owner's letters glued to it count first: `ノ見る` is one Japanese token.
            ("pay\u{898b}\u{308b} b", "pay", "\u{30ce}"),
        ],
    );
    // With no letter of the owner's anywhere, always refused.
    rows('s', &[("9 99 9", "99", "\u{30ce}")]);
}

#[test]
fn s_f1_with_cleaned_letters_a_letter_drawn_like_punctuation_is_refused() {
    // `pаyː`: the Cyrillic `а` is cleaned, and the notice must never vouch for `ː` beside it.
    rows('s', &[("please pay now", "pay", "p\u{430}y\u{2d0}"), ("please pay: now", "pay:", "p\u{430}y\u{2d0}")]);
    assert!(look_alike_residue("please ", "pay", " now", "pay\u{2d0}", true));
    assert!(!look_alike_residue("please ", "pay", " now", "pay\u{2d0}", false));
}

#[test]
fn s_f1_c07_words_part_at_every_character_that_is_no_letter_of_a_word() {
    // SEC c07 / CORR c02: punctuation parts words (round ten), and now a digit, a joiner that is
    // a letter, and a letter drawn like punctuation part them too.
    rows(
        's',
        &[
            // Round thirteen (decision 12): `сор` for round eleven's `мир`, which is asked now.
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}-\u{441}\u{43e}\u{440}"),
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}.\u{441}\u{43e}\u{440}"),
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}5\u{441}\u{43e}\u{440}"),
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}\u{2bc}\u{441}\u{43e}\u{440}"),
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}\u{2d0}\u{441}\u{43e}\u{440}"),
        ],
    );
    for with in
        ["\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}5\u{441}\u{43e}\u{440}", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}\u{2bc}\u{441}\u{43e}\u{440}"]
    {
        assert!(look_alike_residue("a ", "word", " b", with, false), "{with}");
    }
}

#[test]
fn s_f3_ideographic_zero_and_the_other_latin_look_alikes_round_eight_lets_mix_with_latin() {
    // SEC F3: `〇` (U+3007, Han, skeleton `O`) beside Latin letters reads as `O`.
    rows(
        's',
        &[
            ("please OK now", "OK", "\u{3007}K"),
            ("please NO now", "NO", "N\u{3007}"),
            ("see gOOgle now", "gOOgle", "g\u{3007}0gle"),
            ("see gOOgle now", "gOOgle", "g0\u{3007}gle"),
        ],
    );
    // The same cause, every letter it missed (generated by crates/names/full_table.py). Round
    // twelve (CORR F1): only those whose skeleton reads as ASCII (`〇`) are refused beside a Latin
    // letter. Round thirteen (SEC-12 F2): those UTS #39 reads as a long dash (`ᅳ ᆖ ー ㅡ 一`) are
    // refused between two Latin letters again; `ˁ` is judged like other letters.
    for c in ['\u{2c1}', '\u{1173}', '\u{1196}', '\u{3007}', '\u{30fc}', '\u{3161}', '\u{4e00}'] {
        assert_eq!(look_alike_residue("a ", "word", " b", &format!("wo{c}rd"), false), c != '\u{2c1}', "U+{:04X}", u32::from(c));
    }
    // Without a Latin letter beside it, Japanese and Chinese text with them is asked.
    rows('a', &[("on 2026 now", "2026", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}"), ("a word b", "word", "\u{30e6}\u{30fc}\u{30b6}\u{30fc}")]);
}

#[test]
fn c_f1_a_mixed_owners_range_is_judged_word_for_word() {
    // CORR F1's three examples (round eight asked them; round ten b refused them) and its corpus' shapes.
    rows(
        'a',
        &[
            (
                "We vistied \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} last year.",
                "vistied \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
                "visited \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
            ),
            ("Say teh \u{43c}\u{438}\u{440} now", "teh \u{43c}\u{438}\u{440}", "the \u{43c}\u{438}\u{440}"),
            (
                "an ofice in \u{391}\u{3b8}\u{3ae}\u{3bd}\u{3b1} now",
                "ofice in \u{391}\u{3b8}\u{3ae}\u{3bd}\u{3b1}",
                "office in \u{391}\u{3b8}\u{3ae}\u{3bd}\u{3b1}",
            ),
            ("The word \u{43c}\u{438}\u{440} is nice adn short.", "\u{43c}\u{438}\u{440} is nice adn", "\u{43c}\u{438}\u{440} is nice and"),
            // Round twelve (SEC F2): `the сор` for `teh мир` is judged against every script of the
            // span and refused (proof_owner_round12.rs); the owner's own word at its place stays his.
            // The owner's own word at its place is his, whatever it holds.
            ("say teh pay\u{30ce} now", "teh pay\u{30ce}", "the pay\u{30ce}"),
            ("say teh \u{3007}K now", "teh \u{3007}K", "the \u{3007}K"),
        ],
    );
    // A new word made of look-alikes of the owner's word's script stays refused, aligned or not
    // (an unaligned range is judged against every script in it). `рау мир` for `pay мир` is the
    // owner's words once cleaned (nothing to approve); without the cleaner the backstop refuses it.
    assert_eq!(outcome("say pay \u{43c}\u{438}\u{440} now", "pay \u{43c}\u{438}\u{440}", "\u{440}\u{430}\u{443} \u{43c}\u{438}\u{440}"), 'n');
    assert!(look_alike_residue("say ", "pay \u{43c}\u{438}\u{440}", " now", "\u{440}\u{430}\u{443} \u{43c}\u{438}\u{440}", false));
    rows(
        's',
        &[
            ("say pay \u{43c}\u{438}\u{440} now", "pay \u{43c}\u{438}\u{440}", "\u{440}\u{430}\u{443}\u{51d} \u{43c}\u{438}\u{440}"),
            ("say teh \u{43c}\u{438}\u{440} now", "teh \u{43c}\u{438}\u{440}", "the very \u{441}\u{43e}\u{440}"),
            ("say teh \u{43c}\u{438}\u{440} now", "teh \u{43c}\u{438}\u{440}", "\u{43c}\u{438}\u{440} \u{441}\u{43e}\u{440}"),
        ],
    );
    assert!(!look_alike_residue(
        "We ",
        "vistied \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
        " last",
        "visited \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
        false
    ));
    assert!(look_alike_residue("say ", "teh \u{43c}\u{438}\u{440}", " now", "the very \u{441}\u{43e}\u{440}", false));
}

#[test]
fn f4_sec_c10_the_second_and_third_generated_tables_are_read() {
    // Polytonic Greek (the second generated table) and mathematical letters (the third).
    for with in ["\u{1f08}\u{1f00}", "\u{1d48b}\u{1d490}\u{1d483}", "\u{1d4bf}\u{1d4c8}"] {
        assert!(look_alike_residue("a ", "word", " b", with, false), "{with}");
    }
    rows('s', &[("please job now", "job", "\u{1d48b}\u{1d490}\u{1d483}"), ("please Aa now", "Aa", "\u{1f08}\u{1f00}")]);
    // The last letter of the generated table of letters drawn like punctuation (U+21FE8).
    assert!(look_alike_residue("a ", "word", " b", "\u{51d}\u{4bb}\u{21fe8}", false));
}

#[test]
fn f4_sec_c16_c15_c14_the_address_licence_by_position_count_and_host() {
    // c16: the licence is the owner's token at the same place, not any of his tokens.
    assert_eq!(outcome("mail bob@example.org today now", "bob@example.org today", "bob@example.org hello:\u{441}\u{43e}\u{440}"), 's');
    assert_eq!(outcome("mail today bob@example.org now", "today bob@example.org", "today bob@ex\u{430}mple.net"), 'c');
    // c15 (CORR c09): only with as many tokens as the owner's.
    assert_eq!(outcome("mail a@b now", "a@b", "a@b\u{441}d x"), 's');
    // c14 (CORR c08): `1.5` is no dotted host.
    assert_eq!(outcome("ver 1.5 ok", "1.5", "1.5(\u{441}\u{43e}\u{440})"), 's');
}

#[test]
fn f4_sec_c06_c20_the_line_counts_on_both_sides_of_the_range() {
    assert_eq!(outcome("123 \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}", "123", "cop"), 's');
    assert_eq!(outcome("\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} 123", "123", "cop"), 's');
    assert!(look_alike_residue("", "123", " \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}", "cop", false));
    assert!(look_alike_residue("\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} ", "123", "", "cop", false));
}

#[test]
fn f4_sec_c02_c19_a_joiner_last_beside_cleaned_letters_and_two_points_in_a_bare_number() {
    assert_eq!(outcome("please pay now", "pay", "p\u{430}y\u{2032}"), 's');
    assert!(look_alike_residue("please ", "pay", " now", "pay\u{2032}", true));
    assert_eq!(outcome("The value is N ok.", "N", "1.2.3\u{2013}20\u{3a9}"), 's');
}

#[test]
fn f4_corr_c01_c06_c10_c11_targets_nfd_and_unit_shapes() {
    // c01: the owner's touched token gives the script when his range holds no letter.
    assert_eq!(outcome("\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} abc5 ok", "5", "ca"), 'a');
    // c06: the I/l/1 position rule reads the owner's NFD.
    assert_eq!(outcome("voici e\u{301}l ok", "e\u{301}l", "\u{e9}\u{406}"), 's');
    // c10: ASCII `u` is no SI prefix; c11: `«` opens a unit token.
    assert_eq!(outcome("The value is N ok.", "N", "10u\u{3a9}"), 's');
    assert_eq!(outcome("The value is N ok.", "N", "\u{ab}10\u{3a9}\u{bb}"), 'a');
}

#[test]
fn f4_corr_c15_a_direct_nfc_no_op_writes_nothing() {
    // CORR F2 / SEC F2 were the owner's (round eleven left the direct paths as they were). Round
    // thirteen (his decision 13): the gate finds nothing to approve, and a granted direct path runs
    // the same reading check and writes nothing (it no longer writes the same letters in NFC).
    let body = "Herr Mu\u{308}ller kommt";
    let s = signature(body);
    let (from, to) = range_of(body, "Mu\u{308}ller");
    let p = named(&s, from, to, "M\u{fc}ller");
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Refuse(why) => assert!(why.contains("would change nothing"), "{why}"),
        other => panic!("{other:?}"),
    }
    let mut direct = signature(body);
    direct.agent = Some(vec![Class::Settings]);
    assert_eq!(direct.run(ID, &p).map(|a| a["unchanged"].clone()).ok(), Some(json!(true)));
    assert_eq!(text(&direct), body);
}

#[test]
fn c_f3_the_refusal_says_what_is_refused_and_when() {
    // Round thirteen (decision 12): `сор` for `мир`, which is asked now.
    let word = refusal("a word b", "word", "\u{441}\u{43e}\u{440}").expect("refused");
    let mixed = refusal("a word b", "word", "w\u{43e}rd\u{3b1}").expect("refused");
    for why in [&word, &mixed] {
        assert!(why.contains("Either a whitespace-separated token"), "{why}");
        assert!(why.contains("Or a word it puts in is in one script"), "{why}");
        assert!(why.contains("When look-alike letters were replaced"), "{why}");
        assert!(!why.contains("or a leftover look-alike joiner, is refused too"), "{why}");
    }
    assert!(
        word.starts_with(
            "`proof.change` can't be shown to the owner as a change he can see: letters in it can be drawn like letters of another script."
        ),
        "{word}"
    );
}
