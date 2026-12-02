// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round fifteen: the round-fourteen reviews (CORE14-RENEW-SEC, CORE14-RENEW-CORR), and the owner's
//! five choices as he decided them (decisions 17 to 21), each a single named constant.
//!
//! - SEC F1 (choice A): letters egui draws like ASCII letters at reading size are glyph twins too
//!   (`crates/names/glyph_twins.py`, READING_SIZE_TWINS; `ADOPT_READING_SIZE_TWINS`).
//! - SEC F2: the full stops and at signs UTS #46 maps to `.` and `@` make an address (`paypaㅣ。com`).
//! - SEC F3 / CORR F2 (choice D): the apostrophe class corrected (yod and the Arabic marks out, `Ꞌ`
//!   and `ʿ` in); a look-alike the owner typed put right to `'` or `’` is asked (decision 20,
//!   `REFUSE_TOWARDS_THE_APOSTROPHE`).
//! - SEC F4 / CORR F4 (choice B): `χ` (`CHI_IS_A_TWIN`) and `ⵊ` pinned, Hiragana and ASCII digits in
//!   the address rule, a twin's ASCII reading beside cleaned letters; the narrow rule reads both
//!   sides of the agent's CJK run and only Latin letters (final-h's two surviving mutants).
//! - CORR F1 (choice C, decision 19): CORR's narrower CJK-in-address rule, with the address's edge
//!   closed against the ten SEC cases it reopened (`CJK_IN_ADDRESS`).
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
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round13".into();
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

/// What the two direct routes (the agent's own draft, a granted signature) do with `old` ->
/// `with` in `body`: `Ok(answer)` with the text each holds after, or the refusal.
fn direct(body: &str, old: &str, with: &str) -> [Result<(Value, String), String>; 2] {
    let (from, to) = range_of(body, old);
    let mut draft = agent_draft(body);
    draft.agent = Some(vec![Class::Settings]);
    let pd = named(&draft, from, to, with);
    let d = draft.run(ID, &pd).map(|a| (a, text(&draft))).map_err(|e| e.to_string());
    let mut sig = signature(body);
    sig.agent = Some(vec![Class::Settings]);
    let ps = named(&sig, from, to, with);
    let g = sig.run(ID, &ps).map(|a| (a, text(&sig))).map_err(|e| e.to_string());
    [d, g]
}

/// One outcome, as a letter: `a` asked as sent, `A` asked in NFC, `c` asked cleaned with the
/// notice, `s` the script refusal, `d` the direction refusal, `l` reads the same, `n` would change
/// nothing, `t` too long to show. Every path is checked against the gate (decision 13, one shared
/// reading check): an asked correction is written by both direct routes exactly as the question
/// shows it; a refused one is refused by both and writes nothing, except a no-op (`n`), which both
/// direct routes answer as done with nothing written, and a correction refused only for the
/// question's display limits (`t`, decision 16), which both write.
fn outcome(body: &str, old: &str, with: &str) -> char {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let (from, to) = range_of(body, old);
    let p = named(&s, from, to, with);
    let wrote = |new: &str| -> String { body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect() };
    let routes = direct(body, old, with);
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
            for route in &routes {
                let (answer, after) = route.as_ref().unwrap_or_else(|e| panic!("{body:?} {with:?}: a direct route refused what the gate asks: {e}"));
                assert_eq!(after, &wrote(&new), "{body:?} {with:?}: a direct route wrote other words than the question shows");
                assert_eq!(answer.get("notice"), notice.then_some(&json!(NOTICE)), "{body:?}: {answer}");
            }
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
            if why.contains("would change nothing") {
                for route in &routes {
                    let (answer, after) = route.as_ref().unwrap_or_else(|e| panic!("{body:?} {with:?}: a direct no-op was refused: {e}"));
                    assert_eq!(after, body, "{body:?} {with:?}: a direct no-op wrote");
                    assert_eq!(answer.get("unchanged"), Some(&json!(true)), "{body:?}: {answer}");
                }
                return 'n';
            }
            if why.contains("each at most 80 characters") {
                for route in &routes {
                    let (_, after) = route.as_ref().unwrap_or_else(|e| panic!("{body:?}: a direct route kept the question's display limit: {e}"));
                    assert_ne!(after, body, "{body:?}: a long direct rewrite wrote nothing");
                }
                return 't';
            }
            for route in &routes {
                assert!(route.is_err(), "{body:?} {with:?}: a direct route accepted a refusal ({why}): {route:?}");
            }
            if why.contains("read the same") {
                'l'
            } else if why.contains("right-to-left") {
                'd'
            } else if why.contains("more than one script") {
                's'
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
        .filter_map(|&(body, old, with)| {
            let got = outcome(body, old, with);
            (got != want).then(|| format!("{body:?} {old:?} -> {with:?}: {got}"))
        })
        .collect();
    assert!(wrong.is_empty(), "want {want}:\n{}", wrong.join("\n"));
}

use mailcraft_names::{is_address, reads_as_joiner};

#[test]
fn sec14_f1_reading_size_twins_are_look_alikes_of_everyday_latin_letters() {
    // The owner's choice A (ADOPT_READING_SIZE_TWINS, default adopted): letters egui draws like an
    // ASCII letter at 13 and 14 points (crates/names/glyph_twins.py, READING_SIZE_TWINS): Thai
    // U+0E19 `น` as `u`, U+0E17 `ท` as `n`. Words of them in a Latin line are refused.
    for (old, word) in [("un", "\u{e19}\u{e17}"), ("nu", "\u{e17}\u{e19}"), ("u", "\u{e19}"), ("n", "\u{e17}")] {
        assert!(look_alike_residue("we said ", old, " today", word, false), "{word} asked");
    }
    rows('s', &[("the UN said un mot", "un", "\u{e19}\u{e17}"), ("we said nu then", "nu", "\u{e17}\u{e19}"), ("call u now", "u", "\u{e19}")]);
    // Calibration: `п`, `δ`, `в` (drawn differently by Inter) are no twins: `суп`, `δύο`, `вопрос` asked.
    rows('a', &[("we said hello today", "hello", "суп"), ("we said hello today", "hello", "δύο"), ("we said hello today", "hello", "вопрос")]);
    // A Thai word in a Thai line stays the owner's to read (decision 12's scope).
    assert!(!look_alike_residue("\u{e04}\u{e38}\u{e13} ", "\u{e01}", "", "\u{e19}\u{e17}", false));
    // CORE14-RENEW-SEC's examples outside the table (measured distinct at reading size, listed as
    // near misses in the evidence): asked, as round fourteen.
    rows(
        'a',
        &[
            ("we said sun today", "sun", "\u{e23}\u{e19}\u{e17}"),
            ("we said SS today", "SS", "\u{10bd}\u{10bd}"),
            ("we said PAID today", "PAID", "\u{10313}\u{10300}\u{10309}\u{10303}"),
        ],
    );
}

#[test]
fn sec14_f2_full_width_and_ideographic_stops_make_an_address() {
    for token in [
        "paypa\u{3163}\u{3002}com",
        "paypa\u{3163}\u{ff0e}com",
        "paypa\u{3163}\u{ff61}com",
        "paypa\u{3163}\u{fe52}com",
        "www\u{3002}app\u{4e28}e\u{3002}com",
        "bill\u{ff20}example",
        "bill\u{fe6b}example",
    ] {
        assert!(is_address(token), "{token}");
    }
    for token in ["\u{6771}\u{4eac}\u{3002}", "end\u{3002}", "\u{3002}com", "a\u{ff20}"] {
        assert_eq!(is_address(token), token == "a\u{ff20}", "{token}");
    }
    // Refused on the question and both direct routes.
    rows(
        's',
        &[
            ("see paypal.com today", "paypal.com", "paypa\u{3163}\u{3002}com"),
            ("see paypal.com today", "paypal.com", "paypa\u{3163}\u{ff0e}com"),
            ("see paypal.com today", "paypal.com", "paypa\u{3163}\u{ff61}com"),
            ("see paypal.com today", "paypal.com", "paypa\u{4e28}\u{fe52}com"),
            ("visit www.apple.com today", "www.apple.com", "www\u{3002}app\u{4e28}e\u{3002}com"),
            ("mail bill@example.com today", "bill@example.com", "bi\u{4e28}\u{4e28}\u{ff20}example\u{3002}com"),
        ],
    );
    let why = refusal("see paypal.com today", "paypal.com", "paypa\u{3163}\u{3002}com").unwrap_or_default();
    assert!(why.contains("more than one script") && why.contains("paypa"), "{why}");
    // A Japanese sentence's own stop beside no Latin letter is no address: asked.
    rows('a', &[("\u{6771}\u{4eac}\u{3002}\u{5927}\u{962a}", "\u{5927}\u{962a}", "\u{4eac}\u{90fd}")]);
}

#[test]
fn sec14_f3_corr14_f2_the_apostrophe_class_corrected() {
    // In: U+A78B (capital saltillo) and U+02BF (left half ring, drawn as `‘`).
    assert_eq!(reads_as_joiner('\u{a78b}'), Some('\''));
    assert_eq!(reads_as_joiner('\u{2bf}'), Some('\''));
    rows('l', &[("it's fine", "it's", "it\u{a78b}s"), ("it's fine", "it's", "it\u{2bf}s"), ("it\u{2019}s fine", "it\u{2019}s", "it\u{2bf}s")]);
    // Out: the Hebrew letter yod and the Arabic vowel marks are letters and marks, not apostrophes.
    for c in ['\u{5d9}', '\u{619}', '\u{64f}', '\u{8f3}'] {
        assert_eq!(reads_as_joiner(c), None, "{c:?}");
    }
    for (body, old, with) in [
        ("\u{5d0}\u{5de}\u{5e8} \u{5de}\u{5d9} \u{5e9}\u{5dd}", "\u{5de}\u{5d9}", "\u{5de}'"),
        ("\u{5d0}\u{5de}\u{5e8} \u{5de}' \u{5e9}\u{5dd}", "\u{5de}'", "\u{5de}\u{5d9}"),
    ] {
        assert_ne!(outcome(body, old, with), 'l', "{old} -> {with}");
    }
    // The owner's decision 20 (choice D, REFUSE_TOWARDS_THE_APOSTROPHE = false): only the agent putting
    // a look-alike in place of the owner's apostrophe reads the same, or one look-alike for another; a
    // look-alike the owner typed put right to `'`, `’` or `‘` is an ordinary correction, asked
    // (CORE14-RENEW-CORR F2's rows).
    rows(
        'a',
        &[
            ("it\u{b4}s fine", "it\u{b4}s", "it's"),
            ("it\u{b4}s fine", "it\u{b4}s", "it\u{2019}s"),
            ("it`s fine", "it`s", "it's"),
            ("don\u{2032}t go", "don\u{2032}t", "don't"),
            ("don\u{201b}t go", "don\u{201b}t", "don\u{2019}t"),
            ("in Hawai\u{2bb}i now", "Hawai\u{2bb}i", "Hawai'i"),
            ("aujourd\u{b4}hui", "aujourd\u{b4}hui", "aujourd'hui"),
        ],
    );
    rows(
        'l',
        &[
            ("in Hawai'i now", "Hawai'i", "Hawai\u{2bb}i"),
            ("it's fine", "it's", "it\u{2bb}s"),
            ("in Hawai\u{2bb}i now", "Hawai\u{2bb}i", "Hawai\u{2bc}i"),
        ],
    );
    // The Hebrew geresh put right to the apostrophe is not read as the same either way.
    assert_eq!(outcome("\u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "\u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "\u{5e6}'\u{5d9}\u{5e4}\u{5e1}"), 'a');
}

#[test]
fn sec14_f4_corr14_f4_chi_tifinagh_and_the_address_scripts() {
    // The owner's choice B (CHI_IS_A_TWIN, default kept): `χ` is drawn as `x` by JetBrains Mono.
    assert!(look_alike_residue("an ", "ox", " cart", "\u{3bf}\u{3c7}", false));
    rows(
        's',
        &[
            ("an ox cart", "ox", "\u{3bf}\u{3c7}"),
            ("Let x be the angle here.", "x", "\u{3c7}"),
            ("My friend wrote word in the card.", "word", "\u{3cc}\u{3c7}\u{3b9}"),
        ],
    );
    // `ⵊ` is drawn as `I`.
    rows('s', &[("so I said", "I", "\u{2d4a}"), ("the IOI team", "IOI", "\u{2d4a}\u{2d54}\u{2d4a}")]);
    // The twin's reading matters: in a line of no Latin letter, the owner's `ԚАТ` for the agent's
    // `QAT` reads the same (`Ԛ` as `Q`); a twin alone for the owner's letter is refused.
    rows(
        's',
        &[("ask Q now", "Q", "\u{51a}"), ("\u{51a}\u{410}\u{422}", "\u{51a}\u{410}\u{422}", "QAT"), ("\u{e19}\u{e17}", "\u{e19}\u{e17}", "un")],
    );
    // A twin's ASCII reading beside cleaned letters (CORE14-RENEW-CORR k12): refused, not cleaned.
    rows('s', &[("please pay xx now", "pay xx", "p\u{430}y \u{53c}\u{574}")]);
    // Hiragana is one of the scripts of the address rule.
    rows(
        's',
        &[
            ("visit paypal.com today", "paypal.com", "paypa\u{3057}.com"),
            ("visit paypal.com today", "paypal.com", "paypa\u{3078}.com"),
            ("mail bill@example.com today", "bill@example.com", "bi\u{3057}\u{3057}@example.com"),
        ],
    );
    // An ASCII digit beside a CJK letter in an address is no Latin letter.
    rows('a', &[("visit \u{6771}\u{4eac}2020.jp today", "\u{6771}\u{4eac}", "\u{5927}\u{962a}")]);
}

#[test]
fn corr14_f1_owner_c_the_narrow_rule_with_the_address_edge_closed() {
    // The owner's decision 19 (choice C, CJK_IN_ADDRESS = "narrow-closed"): CJK words written against
    // the owner's address, in place of his own CJK words there, are asked (CORE14-RENEW-CORR F1's rows).
    rows(
        'a',
        &[
            (
                "\u{8a73}\u{7d30}\u{306f}https://example.com/\u{3092}\u{3054}\u{89a7}\u{304f}\u{3060}\u{3055}\u{3044}\u{3002}",
                "\u{8a73}\u{7d30}\u{306f}",
                "\u{8a73}\u{3057}\u{304f}\u{306f}",
            ),
            (
                "\u{30e1}\u{30fc}\u{30eb}\u{306f}info@example.com\u{307e}\u{3067}\u{304a}\u{9858}\u{3044}\u{3057}\u{307e}\u{3059}\u{3002}",
                "\u{307e}\u{3067}",
                "\u{3078}",
            ),
            ("example.com\u{306b}\u{30a2}\u{30af}\u{30bb}\u{30b9}\u{3057}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}", "\u{306b}", "\u{3078}"),
            (
                "\u{304a}\u{554f}\u{3044}\u{5408}\u{308f}\u{305b}\u{306f}support@example.co.jp\u{307e}\u{3067}",
                "\u{304a}\u{554f}\u{3044}\u{5408}\u{308f}\u{305b}\u{306f}",
                "\u{3054}\u{8cea}\u{554f}\u{306f}",
            ),
            ("\u{30b5}\u{30a4}\u{30c8}www.example.jp\u{3092}\u{898b}\u{308b}", "\u{30b5}\u{30a4}\u{30c8}", "\u{30da}\u{30fc}\u{30b8}"),
            (
                "\u{8bf7}\u{8bbf}\u{95ee}example.com\u{83b7}\u{53d6}\u{66f4}\u{591a}\u{4fe1}\u{606f}",
                "\u{8bf7}\u{8bbf}\u{95ee}",
                "\u{8bf7}\u{6d4f}\u{89c8}",
            ),
            ("\u{8bf7}\u{8bbf}\u{95ee}example.com\u{83b7}\u{53d6}\u{66f4}\u{591a}\u{4fe1}\u{606f}", "\u{83b7}\u{53d6}", "\u{4e86}\u{89e3}"),
            ("\u{8bf7}\u{53d1}\u{90ae}\u{4ef6}\u{5230}info@example.com\u{8054}\u{7cfb}\u{6211}\u{4eec}", "\u{5230}", "\u{81f3}"),
            ("\u{8acb}\u{5230}www.example.tw\u{67e5}\u{8a62}", "\u{67e5}\u{8a62}", "\u{67e5}\u{770b}"),
            (
                "\u{c790}\u{c138}\u{d55c} \u{b0b4}\u{c6a9}\u{c740} example.com\u{c5d0}\u{c11c} \u{d655}\u{c778}\u{d558}\u{c138}\u{c694}",
                "\u{c5d0}\u{c11c}",
                "\u{c5d0}\u{c11c}\u{b3c4}",
            ),
            ("info@example.com\u{c73c}\u{b85c} \u{bcf4}\u{b0b4} \u{c8fc}\u{c138}\u{c694}", "\u{c73c}\u{b85c}", "\u{b85c}"),
            ("www.naver.com\u{c5d0} \u{c811}\u{c18d}\u{d558}\u{c138}\u{c694}", "\u{c5d0}", "\u{c73c}\u{b85c}"),
        ],
    );
    // The ten SEC cases CORE14-RENEW-CORR's narrower rule reopened at an address's edge stay refused:
    // the agent wrote the address, or the Latin letter its CJK letters touch, or replaced the owner's
    // Latin letters or digits there.
    rows(
        's',
        &[
            ("\u{43d}\u{435}\u{442} O.K.", "O.K.", "\u{4e00}O.K."),
            ("pay, \u{30ce}\u{30fc}\u{30c8}", "\u{30ce}\u{30fc}\u{30c8}", "bob@example.org\u{4e00}"),
            ("\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.org/pay", "g", "\u{2060}\u{30e6}\u{30fc}\u{30b6}\u{30fc}"),
            ("\u{6771}\u{4eac} IT \u{898b}\u{308b}", "\u{6771}\u{4eac}", "\u{6771} bob@example.org\u{4eac}"),
            ("\u{434}\u{430} a", "\u{434}\u{430}", " example.org/pay\u{4e8c}\u{3007}\u{4e8c}\u{516d}"),
            (
                "\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} co-pay",
                "\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
                " https://x.org/a_b\u{30e6}\u{30fc}\u{30b6}\u{30fc}",
            ),
            ("\u{6771}\u{4eac} bob@example.org \u{30e6}\u{30fc}\u{30b6}\u{30fc}", "\u{30e6}\u{30fc}", " example.org/pay\u{30e6}\u{30fc}"),
            ("http://lcoalhost/pay", "y", "\u{5186}"),
            ("hello:cop \u{43c}\u{438}\u{440} 3m\u{3a9}", "p", "\u{6771}\u{4eac}"),
            ("contact \u{5186}x", "\u{5186}x", "\u{5186}x@"),
        ],
    );
}

#[test]
fn corr14_f4_the_narrow_rule_reads_both_sides_of_the_run_and_only_latin_letters() {
    // The narrow rule reads both sides of the agent's CJK run (round fourteen's r14m11, re-pointed):
    // a CJK letter with nothing on its left, the owner's Latin letter on its right, at an address's
    // start, is refused.
    rows(
        's',
        &[
            ("visit paypal.com today", "paypal.com", "\u{4e28}paypal.com"),
            ("mail bill@example.com today", "bill@example.com", "\u{3057}bill@example.com"),
        ],
    );
    // An ASCII digit is no Latin letter in the address rule (CORE14-RENEW-CORR k09): the agent's CJK
    // letters against a domain's digits are asked, the owner's words replaced being no CJK words.
    rows('a', &[("visit 2020.jp today", "2020.jp", "\u{6771}\u{4eac}2020.jp")]);
}
