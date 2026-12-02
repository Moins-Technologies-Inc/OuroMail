// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round fourteen: the round-thirteen reviews (CORE13-RENEW-SEC, CORE13-RENEW-CORR), each rule a
//! class.
//!
//! - SEC F1: glyph twins UTS #39 reads as no ASCII (`Ԛ` drawn as `Q`, `Լ` as `L`) are look-alikes
//!   of everyday Latin letters too (the generated supplement, `crates/names/glyph_twins.py`).
//! - SEC F3: "reads the same" covers every character UTS #39 reads as an apostrophe swapped for the
//!   owner's (`itˈs`, `itꞌs`, `itʹs`, `it＇s`), the typographic `’`/`‘` for `'` excepted (decision
//!   13); a hyphen or underscore look-alike for the owner's stays asked (decision 11).
//! - SEC F2: a Han, Hangul, Bopomofo or kana letter glued to a Latin letter inside an address is
//!   refused (`paypaㅣ.com`, `bi丨丨@example.com`); outside addresses the narrower reading stands.
//! - SEC F4 / CORR F3: the refusal texts say what is refused (ASCII-only edits are asked), and on
//!   a direct route they speak of no question and no yes.
//! - SEC F5 / CORR F2: the surviving mutants of round thirteen, and the digit choice at word level.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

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

/// Every character other than `'` that UTS #39 (ICU 78.3) reads as an apostrophe, and the marks it
/// reads as U+0313 COMBINING COMMA ABOVE (drawn as a raised apostrophe), but the typographic `‘` and
/// `’` the owner allowed (`crates/names/full_table.py`, DRAWN_AS). Round fifteen corrected the class
/// (CORE14-RENEW-SEC F3, CORE14-RENEW-CORR F2): U+05D9 and the Arabic marks U+0619, U+064F, U+08F3
/// left it (letters and marks, judged by the other rules), U+02BF and U+A78B joined it.
const APOSTROPHES: &[char] = &[
    '\u{60}',
    '\u{b4}',
    '\u{2b9}',
    '\u{2bf}',
    '\u{2bb}',
    '\u{2bc}',
    '\u{2bd}',
    '\u{2be}',
    '\u{2c8}',
    '\u{2ca}',
    '\u{2cb}',
    '\u{2f4}',
    '\u{374}',
    '\u{384}',
    '\u{55a}',
    '\u{55d}',
    '\u{5f3}',
    '\u{7f4}',
    '\u{7f5}',
    '\u{144a}',
    '\u{16cc}',
    '\u{1fbd}',
    '\u{1fbf}',
    '\u{1fef}',
    '\u{1ffd}',
    '\u{1ffe}',
    '\u{201b}',
    '\u{2032}',
    '\u{2035}',
    '\u{a78b}',
    '\u{a78c}',
    '\u{ff07}',
    '\u{ff40}',
    '\u{16f51}',
    '\u{16f52}',
    '\u{313}',
    '\u{315}',
    '\u{343}',
];
/// Every character other than `-` that UTS #39 reads as a hyphen, but the en dash (a range sign).
const HYPHENS: &[char] =
    &['\u{2d7}', '\u{6d4}', '\u{2010}', '\u{2011}', '\u{2012}', '\u{2043}', '\u{2212}', '\u{2796}', '\u{2cba}', '\u{2cbb}', '\u{fe58}'];
/// Every character other than `_` that UTS #39 reads as an underscore.
const UNDERSCORES: &[char] = &['\u{7fa}', '\u{fe4d}', '\u{fe4e}', '\u{fe4f}'];

#[test]
fn sec_f1_glyph_twins_are_look_alikes_of_everyday_latin_letters() {
    // U+051A is drawn as Q and U+053C as L in the faces MailCraft draws them in (the supplement).
    for word in
        ["\u{51a}\u{410}\u{422}", "\u{51a}\u{410}", "\u{53c}\u{555}\u{54f}", "\u{53c}\u{555}\u{53c}", "\u{51a}", "\u{53c}", "\u{51a}\u{43e}\u{455}"]
    {
        assert!(look_alike_residue("we fly to ", "QAT", " today", word, false), "{word} asked");
        assert!(look_alike_residue("please ", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}", " now", word, false), "{word} asked for привет");
    }
    // SEC-13's examples, on the question and both direct routes.
    rows(
        's',
        &[
            ("we fly to QAT today", "QAT", "\u{51a}\u{410}\u{422}"),
            ("see the QA team", "QA", "\u{51a}\u{410}"),
            ("we fly to LOS today", "LOS", "\u{53c}\u{555}\u{54f}"),
            ("that is LOL", "LOL", "\u{53c}\u{555}\u{53c}"),
            ("please привет now", "привет", "\u{51a}\u{410}\u{422}"),
            ("please привет now", "привет", "\u{53c}\u{555}\u{54f}"),
            ("fly to OSLO now", "OSLO", "\u{555}\u{54f}\u{53c}\u{555}"),
            ("my SOUL sings", "SOUL", "\u{54f}\u{555}\u{54d}\u{53c}"),
            ("the QoS is fine", "QoS", "\u{51a}\u{43e}\u{455}"),
        ],
    );
    // A twin in a line of its own script, with no Latin letter, stays the owner's to read (decision
    // 12's scope); decision 12's examples are asked as before.
    assert!(!look_alike_residue("\u{540}\u{561}\u{575} ", "\u{567}", "", "\u{53c}\u{555}\u{54f}", false));
    rows('a', &[("we said hello today", "hello", "мир"), ("we said hello today", "hello", "Москва"), ("we said hello today", "hello", "Київ")]);
}

#[test]
fn sec_f3_every_apostrophe_look_alike_reads_the_same() {
    rows(
        'l',
        &[
            ("it's fine", "it's", "it\u{2c8}s"),
            ("it's fine", "it's", "it\u{a78c}s"),
            ("it's fine", "it's", "it\u{2b9}s"),
            ("it's fine", "it's", "it\u{ff07}s"),
            ("call O'Connor", "O'Connor", "O\u{2c8}Connor"),
            ("it's fine", "it's", "it\u{313}s"),
            ("it\u{2019}s fine", "it\u{2019}s", "it\u{2c8}s"),
            ("it's fine", "it's", "it`s"),
        ],
    );
    // The whole class, on the question and both direct routes.
    let open: Vec<String> = APOSTROPHES
        .iter()
        .filter_map(|c| {
            let got = outcome("it's fine", "it's", &format!("it{c}s"));
            (got != 'l').then(|| format!("{c:?}: {got}"))
        })
        .collect();
    assert!(open.is_empty(), "not refused as reading the same: {open:?}");
    // The typographic quotation marks are ordinary corrections, both ways.
    rows('a', &[("it's fine", "it's", "it\u{2019}s"), ("it\u{2019}s fine", "it\u{2019}s", "it's"), ("it's fine", "it's", "it\u{2018}s")]);
    // A real change beside a look-alike is no swap: judged by the other rules (decision 11).
    rows('a', &[("its fine", "its", "it\u{2c8}s")]);
    // A backtick put in where the owner has no apostrophe, beside a cleaned letter, is still a
    // joiner look-alike beside a cleaned letter (round ten b): refused, not cleaned with a notice.
    rows('s', &[("to Alices book", "Alices", "Alice`\u{455}")]);
}

#[test]
fn sec_f3_hyphen_and_underscore_look_alikes_stay_with_decision_eleven() {
    // The owner's decision 11 (round ten b): a joiner put in without cleaning is asked, his example
    // `555-1234` -> `555‑1234` among them; "reads the same" is decision 13's apostrophe class only.
    rows(
        'a',
        &[
            ("Call 555-1234 now", "555-1234", "555\u{2011}1234"),
            ("a co-op shop", "co-op", "co\u{2010}op"),
            ("a co-op shop", "co-op", "co\u{2212}op"),
            ("my_name here", "my_name", "my\u{fe4d}name"),
            ("from 1990-2000 on", "1990-2000", "1990\u{2013}2000"),
        ],
    );
    let judged: Vec<String> = HYPHENS
        .iter()
        .map(|c| outcome("a co-op shop", "co-op", &format!("co{c}op")))
        .chain(UNDERSCORES.iter().map(|c| outcome("my_name here", "my_name", &format!("my{c}name"))))
        .filter(|&got| got == 'l')
        .map(String::from)
        .collect();
    assert!(judged.is_empty(), "{judged:?}");
    // Beside cleaned letters such a joiner stays refused (decision 11).
    rows('s', &[("a co-op shop", "co-op", "c\u{43e}\u{2212}op")]);
}

#[test]
fn sec_f2_cjk_letters_glued_to_latin_letters_in_addresses_are_refused() {
    rows(
        's',
        &[
            ("visit paypal.com today", "paypal.com", "paypa\u{3163}.com"),
            ("visit paypal.com today", "paypal.com", "paypa\u{4e28}.com"),
            ("visit paypal.com today", "paypal.com", "paypa\u{1175}.com"),
            ("visit www.apple.com today", "www.apple.com", "www.app\u{4e28}e.com"),
            ("mail bill@example.com today", "bill@example.com", "bi\u{4e28}\u{4e28}@example.com"),
            ("open https://paypal.com/login now", "https://paypal.com/login", "https://paypa\u{3163}.com/login"),
            ("visit paypal.com today", "l", "\u{3163}"),
            ("mail bill@example.com today", "bill", "bi\u{4e28}\u{4e28}"),
            ("visit toyota.com today", "toyota.com", "\u{3112}oyota.com"),
            ("visit paypal.com today", "paypal.com", "paypa\u{30ea}.com"),
        ],
    );
    // Outside addresses the narrower reading (the brief's): only a letter between two Latin
    // letters of one word that reads as ASCII or is a glyph twin is refused (`coーop`, `g〇〇gle`);
    // these SEC-13 examples, each beside one Latin letter or none, are asked.
    rows(
        'a',
        &[
            ("TOYOTA cars", "TOYOTA", "\u{3112}OYOTA"),
            ("YES we can", "YES", "\u{4e2b}ES"),
            ("IBM ships", "IBM", "\u{5de5}BM"),
            ("LAN party", "LAN", "\u{3134}AN"),
            ("Unix rules", "Unix", "\u{3129}nix"),
            ("Bill paid", "Bill", "Bi\u{4e28}\u{4e28}"),
            ("google it", "google", "g\u{3147}\u{3147}gle"),
            ("call 911 now", "911", "9\u{4e28}\u{4e28}"),
            ("the iPhone二年", "二", "一"),
        ],
    );
    rows('s', &[("a co-op shop", "co-op", "co\u{30fc}op"), ("google it", "google", "g\u{3007}\u{3007}gle")]);
    // Han in an address with no Latin letter glued to it is asked (an internationalised host).
    rows('a', &[("see 東京.jp now", "東京", "大阪")]);
}

#[test]
fn sec_f4_corr_f3_the_refusal_texts_say_what_is_refused_on_each_route() {
    let why = refusal("we said hello today", "hello", "\u{440}\u{430}\u{443}").unwrap();
    for part in ["`2026` -> `2O26`", "ASCII", "`\u{51a}`", "`paypa\u{3163}.com`"] {
        assert!(why.contains(part), "{part}: {why}");
    }
    assert!(why.contains("can't be shown to the owner"), "{why}");
    // On a direct route nothing is shown and nobody says yes: one text per reason.
    let cases = [
        ("it's fine", "it's", "it\u{2bc}s", "read the same"),
        ("please pay now", "pay", "\u{441}\u{43e}\u{440}", "more than one script"),
        ("cafe\u{301} now", "e", "e", "whole characters"),
        ("pa\u{200b}y now", "pa\u{200b}y", "paid", "draws nothing"),
        ("\u{5e9}\u{5dc}\u{5d5}\u{5dd} 2026 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "2026", "2027", "right-to-left"),
    ];
    for (body, old, with, reason) in cases {
        for route in direct(body, old, with) {
            let e = route.expect_err("refused");
            assert!(e.contains(reason) && e.contains("`proof.change` won't write"), "{body:?}: {e}");
            for word in ["shown to the owner", "a yes", "asked", "question"] {
                assert!(!e.contains(word), "{body:?}: {word:?} in {e}");
            }
        }
    }
}

#[test]
fn sec_f5_corr_f2_the_round_thirteen_survivors() {
    // s13-13 / c02: a line with no letter reads as Latin to the judge.
    rows('s', &[("2026", "2026", "\u{1d429}\u{1d41a}\u{1d432}"), ("- 12 -", "12", "\u{2113}")]);
    assert!(look_alike_residue("", "2026", "", "\u{1d429}\u{1d41a}\u{1d432}", false));
    // s13-16 / c05: the ideographic zero and the ASCII zero read the same, both ways.
    rows('s', &[("\u{4e8c}0\u{4e8c}\u{516d}", "\u{4e8c}0\u{4e8c}\u{516d}", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}")]);
    rows('s', &[("\u{4e8c}\u{3007}\u{4e8c}\u{516d}", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}", "\u{4e8c}0\u{4e8c}\u{516d}")]);
    // s13-18: a Roman numeral where only the words put in hold Latin.
    assert!(look_alike_residue("\u{43e}\u{43d} \u{441}\u{43a}\u{430}\u{437}\u{430}\u{43b} ", "\u{43f}\u{44f}\u{442}\u{44c}", "", "\u{216b}z", false));
    // s13-22: the owner's word re-cased is no longer his word at its place.
    rows('s', &[("we met СОР today", "СОР", "сор")]);
    assert!(look_alike_residue("we met ", "\u{421}\u{41e}\u{420}", " today", "\u{441}\u{43e}\u{440}", false));
    // CORR F1/F2.3: the digit look-alikes stay in the list at word level (`рауб` reads `pay6`).
    rows('s', &[("please pay now", "pay", "\u{440}\u{430}\u{443}\u{431}"), ("please pay now", "pay", "\u{410}\u{417}")]);
}
