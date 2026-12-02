// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round thirteen: the owner's decisions 12, 13 and 16 and the round-twelve reviews
//! (CORE12-RENEW-SEC, CORE12-RENEW-CORR), each rule a class.
//!
//! - Decision 12: the look-alike list is narrowed to look-alikes of everyday Latin letters (a letter
//!   of another script, or a styled letter, whose UTS #39 skeleton is ASCII with a letter or digit,
//!   marks allowed after them). A new word made only of such letters is refused when the owner's
//!   line holds a Latin letter: `рау`, `сор` refused; `мир`, `Москва`, `Ελλάδα`, `Київ` asked.
//! - SEC F1: every new word other than the owner's own word at its place is judged so, whatever
//!   scripts the replaced words hold (`please привет now` -> `рау` is refused).
//! - SEC F2: a letter UTS #39 reads as a long dash between two Latin letters is refused (`coーop`,
//!   `www.my一bank.com`); beside one only it is asked (`iPhone一年`, `OKㅡㅡ`).
//! - Decision 12's pairs the other way round: where the owner's line holds Cyrillic and no Latin, a
//!   Latin word made only of what Cyrillic look-alikes read as is refused (`123 привет` -> `cop`).
//! - SEC F3: beside cleaned letters, no character that UTS #39 reads as ASCII or `ー` stands unless
//!   it is a letter of the owner's own non-Latin script there (`payǀ`, `payꟷday` refused).
//! - SEC F4: a change whose every difference reads the same by UTS #39 is refused (`2026` ->
//!   `2〇26`, `007` -> `〇〇7`), and `〇` beside an ASCII digit too.
//! - CORR F2: neutral letters that read as ASCII letters (Roman numerals) are refused in a line
//!   holding Latin, as round eleven did (`teh` -> `Ⅻ`, `XII` -> `Ⅻ`).
//! - SEC F5 / CORR F3: the surviving mutants of `pairs` and `reads_as_owners_letter`.
//! - Decisions 13 and 16: the direct routes run the question's own reading checks through one
//!   shared function; a harmless no-op there writes nothing and succeeds; the question's display
//!   limits are not applied there.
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

/// SEC-12's minimum content of a narrowed list: every Cyrillic and Greek letter whose UTS #39
/// skeleton is ASCII letters or digits (ICU 78.3; `probes/ICU12-SETS.json` of that review).
const SEC_CYRILLIC: &str = "ЅІЈАВЕЗКМНОРСТУХЫЬЮабгеорсухшѕіјѡѴѵҮүһҽӀӏӔӕӠԁԌԛԜԝꙄꙇꚘꚙ";
const SEC_GREEK: &str = "ͺͿΑΒΕΖΗΙΚΜΝΟΡΤΥΧαγινορσυϒϜϱϲϳϸϹϺᴦι";

#[test]
fn d12_every_letter_of_the_minimum_list_alone_is_refused_in_latin_text() {
    assert_eq!(SEC_CYRILLIC.chars().count(), 53);
    assert_eq!(SEC_GREEK.chars().count(), 34);
    let open: Vec<char> = SEC_CYRILLIC
        .chars()
        .chain(SEC_GREEK.chars())
        .chain("〇ℓℹℎ𝐩𝐚𝐲ｐａｙⅠ".chars())
        .filter(|c| !look_alike_residue("please ", "pay", " now", &c.to_string(), false))
        .collect();
    assert!(open.is_empty(), "asked: {open:?}");
}

#[test]
fn d12_the_owners_examples() {
    for word in ["рау", "сор", "РАУ", "Сор", "ОК", "уеѕ", "ραγ", "ϲορ", "ΡΑΥ", "ВАНК", "раураӏ", "ｐａｙ", "𝐩𝐚𝐲", "〇〇"]
    {
        assert!(look_alike_residue("we said ", "hello", " today", word, false), "{word} asked");
    }
    // Look-alikes of everyday Latin letters split by any neutral letter stay one look-alike word each.
    for split in ['\u{a71d}', '\u{2cd}', '\u{ff70}', '\u{2d0}', '\u{30ce}', '\u{3005}', '\u{2162}', '\u{30fc}', '\u{4e00}', '\u{3161}'] {
        let word = format!("ра{split}у");
        assert!(look_alike_residue("please ", "pay", " now", &word, false), "{word:?} asked");
    }
    for word in ["мир", "Москва", "Ελλάδα", "Київ", "привет", "да", "нет", "Вов", "спасибо"] {
        assert!(!look_alike_residue("we said ", "hello", " today", &nfc(word), false), "{word} refused");
    }
    rows('s', &[("we said hello today", "hello", "рау"), ("we said hello today", "hello", "сор")]);
    rows('a', &[("we said hello today", "hello", "мир"), ("we said hello today", "hello", "Москва"), ("we said hello today", "hello", "Київ")]);
    rows('A', &[("we said hello today", "hello", "Ελλα\u{301}δα")]);
    // With no Latin letter in the owner's line, nor in the words put in, no word of another script is
    // judged a look-alike of Latin ones: Cyrillic `хорошо` in Cyrillic text is asked.
    rows('a', &[("он сказал плохо", "плохо", "хорошо"), ("сказал а потом", "а", "о")]);
}

#[test]
fn sec_f1_a_homograph_for_a_non_latin_word_in_a_latin_line_is_refused() {
    let mut cases = Vec::new();
    for word in ["привет", "見る", "東京", "한국", "ノート", "Москва", "спасибо", "да"] {
        for homograph in ["рау", "сор", "ОК", "уеѕ"] {
            cases.push((format!("please {word} now"), word.to_string(), homograph));
        }
    }
    let cases: Vec<(&str, &str, &str)> = cases.iter().map(|(b, o, w)| (b.as_str(), o.as_str(), *w)).collect();
    rows('s', &cases);
    rows(
        's',
        &[
            ("please pay привет now", "привет", "рау"),
            ("please привет привет now", "привет привет", "привет рау"),
            ("please pay привет now", "pay привет", "pay рау"),
        ],
    );
    // A Latin word the agent puts in makes the owner read Latin there: in a Cyrillic line
    // `fine сор` reads `fine cop`, so `сор` is judged against Latin too (mutant r13m04).
    rows('s', &[("он сказал да", "да", "fine сор")]);
    // The owner's own word at its place stays his.
    rows('a', &[("please pay привет now", "pay привет", "pay привет!")]);
    assert!(!look_alike_residue("please ", "pay сор", " now", "paid сор", false));
}

#[test]
fn sec_f2_letters_read_as_a_long_dash_beside_latin_letters_are_refused() {
    rows(
        's',
        &[
            ("we co-op now", "-", "\u{30fc}"),
            ("we co-op now", "-", "\u{4e00}"),
            ("we co-op now", "-", "\u{3161}"),
            ("we co-op now", "-", "\u{1173}"),
            ("an x-ray now", "-", "\u{30fc}"),
            ("see www.my-bank.com now", "-", "\u{30fc}"),
            ("see www.my-bank.com now", "-", "\u{4e00}"),
            ("see www.my-bank.com now", "-", "\u{3161}"),
            ("write pay-desk@example.org", "-", "\u{30fc}"),
            ("an e-mail", "-", "\u{30fc}"),
            ("say OK now", "OK", "\u{3007}\u{30fc}K"),
            ("we co-op now", "-", "\u{a7f7}"),
            // With the notice too.
            ("see www.my-bank.com now", "my-bank", "m\u{443}\u{30fc}bank"),
            ("a pay-day now", "pay-day", "p\u{430}y\u{30fc}day"),
            ("a pay-day now", "pay-day", "p\u{430}y\u{a7f7}day"),
        ],
    );
    // A long-dash letter beside one Latin letter only stays asked (CORR-11's rows; the brief reads
    // SEC-12 F2 as "between Latin letters"): it hides no hyphen inside a word.
    rows('a', &[("say pay- now", "pay-", "pay\u{30fc}"), ("그래 OK 알았어", "OK", "OK\u{3161}\u{3161}")]);
    rows('a', &[("iPhone一年", "一年", "一年間"), ("the iPhone二年", "二", "一")]);
}

#[test]
fn d12_a_letter_read_as_an_ascii_letter_with_punctuation_is_a_look_alike() {
    // SEC-11's word gate: the whole word reads as plain ASCII (`O'izZ:`); round 12 refused it.
    rows(
        's',
        &[
            ("please word now", "word", "\u{13a4}\u{13a5}\u{ab93}\u{13c3}\u{2d0}"),
            ("please O'izZ: now", "O'izZ:", "\u{13a4}\u{13a5}\u{ab93}\u{13c3}\u{2d0}"),
        ],
    );
    // Every letter of another script whose skeleton is ASCII with a letter or digit, alone.
    for c in ['\u{491}', '\u{5f1}', '\u{13a4}', '\u{1467}', '\u{1486}', '\u{1487}', '\u{1488}'] {
        assert!(look_alike_residue("please ", "pay", " now", &c.to_string(), false), "{c:?} asked");
    }
    // A word with a letter outside the list stays asked (`ґанок`: `н`, `к`). A letter read as
    // punctuation only (`י` reads `'`) is drawn like punctuation: NEUTRAL since round twelve.
    assert!(!look_alike_residue("we said ", "hello", " today", "\u{491}\u{430}\u{43d}\u{43e}\u{43a}", false));
}

#[test]
fn d12_a_look_alike_word_of_a_script_the_line_lacks_is_refused() {
    rows(
        's',
        &[
            (
                "\u{3ba}\u{3b1}\u{3b9} \u{395}\u{3bb}\u{3bb}\u{3ac}\u{3b4}\u{3b1}",
                "\u{395}\u{3bb}\u{3bb}\u{3ac}\u{3b4}\u{3b1}",
                "\u{441}\u{43e}\u{440}",
            ),
            ("\u{3b1}\u{3b3}\u{3bf}\u{3c1}\u{3b1} \u{3ba}\u{3b1}\u{3b9}", "\u{3ba}\u{3b1}\u{3b9}", "\u{441}\u{43e}\u{440}"),
            ("\u{43e}\u{43d} \u{43a}\u{430}\u{43a}", "\u{43a}\u{430}\u{43a}", "\u{3c1}\u{3b1}\u{3b3}"),
        ],
    );
    assert!(look_alike_residue("", "\u{3bf}\u{3b9}\u{3ba}\u{3bf}", "", "\u{440}\u{430} \u{443}", false));
    assert!(look_alike_residue("\u{6771}\u{4eac} ", "12:30", "", "\u{406}\u{a644}:\u{a789}\u{417}\u{41e}", false));
    assert!(look_alike_residue("( ", "\u{3a9}", "", "\u{430}", false));
    // A word of the line's own script stays asked, where the line holds no Latin letter.
    rows(
        'a',
        &[(
            "\u{441}\u{43a}\u{430}\u{436}\u{438} \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{442}\u{443}\u{442}",
            "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
            "\u{440}\u{430}\u{443}",
        )],
    );
    assert!(!look_alike_residue("\u{43e}\u{43d} \u{441}\u{43a}\u{430}\u{437}\u{430}\u{43b} ", "\u{43d}\u{435}\u{442}", "", "\u{430}", false));
    assert!(!look_alike_residue("\u{3c4}\u{3b9} ", "\u{3bb}\u{3b5}\u{3c2}", "", "\u{3bf}", false));
}

#[test]
fn d12_the_same_pairs_the_other_way_round() {
    rows('s', &[("123 привет", "123", "cop"), ("привет 123", "123", "cop"), ("он сказал да", "да", "OK"), ("τι λες", "λες", "op")]);
    // With Latin in the owner's line, or a Latin letter that no look-alike reads as, it is asked.
    rows('a', &[("в Exel и", "Exel", "Excel"), ("он сказал да", "да", "Telegram"), ("он сказал да", "да", "fine")]);
}

#[test]
fn sec_f3_beside_cleaned_letters_nothing_that_reads_as_ascii_stands() {
    for c in ['\u{1c0}', '\u{1a7}', '\u{1c1}', '\u{131}', '\u{1d20}', '\u{a7f7}', '\u{30fc}'] {
        assert!(look_alike_residue("please ", "pay", " now", &format!("pay{c}"), true), "{c:?}");
        assert!(
            !look_alike_residue("please ", "pay", " now", &format!("pay{c}"), false) || c == '\u{30fc}' || c == '\u{a7f7}',
            "{c:?} without cleaning"
        );
        let why = refusal("please pay now", "pay", &format!("\u{440}\u{430}\u{443}{c}"));
        assert_eq!(why.map(|w| w.contains("more than one script")), Some(true), "{c:?}");
    }
    // Cleaning toward the owner's own non-Latin script still writes his letters with the notice.
    rows('c', &[("скажи привт", "привт", "п\u{70}ивет"), ("скажи привт друг", "привт", "п\u{70}ивет")]);
    assert!(!look_alike_residue("скажи ", "привт", "", "привет", true));
}

#[test]
fn sec_f4_a_change_that_reads_the_same_by_its_letters_is_refused() {
    rows(
        's',
        &[
            ("截止 2026 年", "2026", "2\u{3007}26"),
            ("电影007", "007", "\u{3007}\u{3007}7"),
            ("二〇二六年 2026", "2026", "2\u{3007}26"),
            ("截止二O二六年", "二O二六", "二\u{3007}二六"),
        ],
    );
    assert!(look_alike_residue("", "2026", "", "2\u{3007}27", false), "〇 beside an ASCII digit");
    assert!(look_alike_residue("он сказал ", "ОК", "", "OK", false), "Latin letters for the owner's Cyrillic ones");
    // Ordinary text with the ideographic zero away from ASCII digits and Latin letters stays asked.
    rows('a', &[("截止二〇二五年", "二〇二五", "二〇二六")]);
}

#[test]
fn corr_f2_roman_numerals_that_read_as_latin_letters_are_refused_as_round_eleven_did() {
    let mut cases = Vec::new();
    for numeral in ["\u{216b}", "\u{2163}", "\u{217b}", "\u{2173}", "\u{2162}", "\u{2168}"] {
        cases.push(("we met in teh city", "teh", numeral));
        cases.push(("Chapter XII starts", "XII", numeral));
        cases.push(("глава пять", "пять", numeral));
    }
    rows('s', &cases);
}

#[test]
fn f5_sec_m13_m18_corr_q11() {
    // m13 / q11: the owner's `〇` is Han and kana is one writing system with it.
    assert!(look_alike_residue("", "\u{3007}さん", "", "Oさま", false));
    assert!(look_alike_residue("", "ノ\u{3007}ト", "", "ノOト", false));
    // m18: the owner's Latin letter glued to the left of the agent's `〇`, nothing else refusing.
    assert!(look_alike_residue("N", "x", "", "\u{3007}字", false));
    assert!(!look_alike_residue("的", "x", "", "\u{3007}字", false));
    // CORR-12 k12 with a look-alike word: the owner's words part at every white space, so his `сор`
    // after two spaces or a tab is still his word at its place (mutant v-corr-k12).
    assert!(!look_alike_residue("say ", "teh  \u{441}\u{43e}\u{440}", " now", "the \u{441}\u{43e}\u{440}", false));
    assert!(!look_alike_residue("say ", "teh\t\u{441}\u{43e}\u{440}", " now", "the\t\u{441}\u{43e}\u{440}", false));
    // Beside cleaned letters the owner's script is that of his replaced words when they hold
    // letters, not that of the text glued to them: a Cyrillic `о` after his `pay`, glued to
    // `привет`, is refused (mutant r12m16).
    assert!(look_alike_residue("", "pay", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}", "pay\u{43e}", true));
}

#[test]
fn d13_the_direct_routes_run_the_questions_reading_checks() {
    // Reads the same: refused on both direct routes, nothing written.
    rows(
        'l',
        &[
            ("play rock'n'roll now", "rock'n'roll", "rock\u{2bc}n\u{2bc}roll"),
            ("it's fine", "it's", "it\u{2bc}s"),
            ("call O'Connor", "O'Connor", "O\u{2bc}Connor"),
        ],
    );
    // No-ops: done, nothing written, on both direct routes.
    rows(
        'n',
        &[
            ("dear Müller", "Müller", "Müller"),
            ("dear Mu\u{308}ller", "Mu\u{308}ller", "Müller"),
            ("10\u{b5}m wide", "10\u{b5}m", "10\u{3bc}m"),
            ("please pay now", "pay", "\u{440}\u{430}\u{443}"),
            ("play rock'n'roll now", "rock'n'roll", "rock'n'roll"),
        ],
    );
    // Hidden characters: what the owner's words hold that draws nothing is his to take out.
    for route in direct("pa\u{200b}y now", "pa\u{200b}y", "paid") {
        assert!(route.is_err(), "{route:?}");
    }
    // A range that splits a letter from its mark.
    for route in direct("cafe\u{301} now", "e", "e") {
        assert!(route.is_err(), "{route:?}");
    }
    // A no-op with look-alike letters replaced tells the agent so.
    for route in direct("please pay now", "pay", "\u{440}\u{430}\u{443}") {
        let (answer, after) = route.unwrap();
        assert_eq!(after, "please pay now");
        assert_eq!(answer.get("lookAlikesReplaced"), Some(&json!(true)), "{answer}");
    }
}

#[test]
fn d16_the_questions_display_limits_stay_off_the_direct_routes() {
    let long = "This is a long rewrite of the whole sentence by the agent, written in plain words, well over eighty characters.";
    rows('t', &[("hello wrld", "hello wrld", long)]);
    for route in direct("hello wrld", "hello wrld", long) {
        assert_eq!(route.unwrap().1, long);
    }
    // A long look-alike word is refused on every route alike.
    let spoof = "this is a long rewrite that the agent made in many plain words, and at its end it says \u{440}\u{430}\u{443}";
    for route in direct("please pay now", "pay", spoof) {
        assert!(route.is_err(), "{route:?}");
    }
}

#[test]
fn d12_the_refusal_says_what_round_thirteen_refuses() {
    let why = refusal("we said hello today", "hello", "рау").unwrap();
    for part in ["everyday Latin letters", "`рау`", "`мир`, `Москва`, `Ελλάδα`", "`Ⅻ`", "`coーop`", "`2〇26`", "the owner's word at the same place"]
    {
        assert!(why.contains(part), "{part}: {why}");
    }
    assert!(!why.contains("`мир`, `сор`, `Ελλάδα` among Latin words"), "{why}");
    // As the code refuses it: between two Latin letters, not beside one (`payー` is asked).
    assert!(why.contains("a letter read as a long dash may not stand between two Latin letters (`coーop`"), "{why}");
    assert!(!why.contains("may not stand beside a Latin letter (`coーop`"), "{why}");
}
