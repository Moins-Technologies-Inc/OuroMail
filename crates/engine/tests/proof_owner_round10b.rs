// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round ten b: the owner's answers to round ten's two questions (2026-11-26).
//!
//! Q1 (kept as built): "Keep the full Unicode list: refuse 'мир', 'нет', 'сор', 'Ελλάδα' from an
//! agent (you can still type them; 'привет', 'да' still asked)".
//!
//! Q2 (reverses round ten's narrowed reading 3): "Allow it when no letters were cleaned: ask, as
//! round 8 did (still refused next to cleaned letters)". A look-alike joiner the agent puts in a
//! correction where no letter was cleaned is judged exactly as round nine judged it; beside a
//! cleaned letter, or beside a whole word of another script's look-alikes, it stays refused, and
//! the look-alike notice never sits on a question that holds one.
//!
//! The expected outcomes without cleaning are round nine's, recorded by running the same
//! contexts through round nine's production bytes (CORE-FIX10B `r10b/probe-r9.jsonl`).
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

/// The 47 look-alike joiners of the full list (UTS #39 skeleton `-`, `'` or `_`, plus SEC9's
/// connector look-alikes), written out here so that the test does not read the crate's data.
const JOINERS: [char; 47] = [
    '\u{60}', '\u{b4}', '\u{2b9}', '\u{2bb}', '\u{2bc}', '\u{2bd}', '\u{2be}', '\u{2c8}', '\u{2ca}', '\u{2cb}', '\u{2d7}', '\u{2f4}', '\u{374}',
    '\u{384}', '\u{55a}', '\u{55d}', '\u{5f3}', '\u{6d4}', '\u{1fbd}', '\u{1fbf}', '\u{1fef}', '\u{1ffd}', '\u{1ffe}', '\u{2010}', '\u{2011}',
    '\u{2012}', '\u{2013}', '\u{2018}', '\u{2019}', '\u{201b}', '\u{2032}', '\u{2035}', '\u{203f}', '\u{2040}', '\u{2043}', '\u{2054}', '\u{2212}',
    '\u{2796}', '\u{fe33}', '\u{fe34}', '\u{fe4d}', '\u{fe4e}', '\u{fe4f}', '\u{fe58}', '\u{ff07}', '\u{ff3f}', '\u{ff40}',
];

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round10b".into();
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

/// One outcome, as a letter: `a` asked as sent, `A` asked in NFC (a canonical twin of a joiner),
/// `c` asked cleaned with the notice, `s` the script refusal, `d` the direction refusal, `n` would
/// change nothing, `l` reads the same (the question can't be shown). Every path is checked: the
/// gate, its question run as approved (shown is written, the agent told exactly the notice), and
/// the direct signature and draft paths (an asked one writes the asked words, a refused one
/// writes nothing). The notice never sits on a question that holds a look-alike joiner.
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
            assert!(!(notice && new.chars().any(|c| JOINERS.contains(&c))), "{body:?} {with:?}: the notice beside a joiner: {new:?}");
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
                // The question can't be shown; the direct paths are not this round's matter.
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

/// Each of the 47 joiners in the template's `J`s, against the expected letters in [`JOINERS`] order.
fn table(rows: &[(&str, &str, &str, &str)]) {
    let mut wrong = Vec::new();
    for &(body, old, template, want) in rows {
        assert_eq!(want.chars().count(), JOINERS.len(), "{template}");
        let got: String = JOINERS.iter().map(|j| outcome(body, old, &template.replace('J', &j.to_string()))).collect();
        if got != want {
            wrong.push(format!("{body:?} {old:?} -> {template:?}\n  want {want}\n  got  {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn q1_the_owners_full_list_examples_exactly_as_he_wrote_them() {
    // Round thirteen: the owner's decision 12 replaces this list (his item 10): `сор` stays refused,
    // `мир`, `нет` and `Ελλάδα` are asked.
    assert_eq!(outcome("a word b", "word", "сор"), 's');
    for with in ["привет", "да", "мир", "нет", "Ελλάδα"] {
        assert_eq!(outcome("a word b", "word", with), 'a', "{with}");
    }
}

#[test]
fn q2_a_phone_number_with_a_non_breaking_hyphen_typed_by_the_agent_is_asked() {
    assert_eq!(outcome("Call 5551234 now", "5551234", "555\u{2011}1234"), 'a');
    assert_eq!(outcome("Call 555-1234 now", "555-1234", "555\u{2011}1234"), 'a');
    // The backstop leaves it to round nine's rules when no letter was cleaned, and refuses it beside one.
    assert!(!look_alike_residue("Call ", "5551234", " now", "555\u{2011}1234", false));
    assert!(look_alike_residue("Call ", "5551234", " now", "555\u{2011}1234", true));
}

#[test]
fn q2_a_hebrew_geresh_in_a_latin_word_is_refused_by_round_nines_direction_rule_not_the_joiner_check() {
    // U+05F3 is Bidi_Class R: round nine's direction rule refuses it in a left-to-right line. Round
    // fourteen (SEC-13 F3): put for the owner's own apostrophes it reads the same, refused before that.
    assert_eq!(outcome("play rock'n'roll now", "rock'n'roll", "rock\u{5f3}n\u{5f3}roll"), 'l');
    for (body, old) in [("play rock'n'roll now", "rock'n'roll"), ("play rocknroll now", "rocknroll")] {
        if body.contains('\'') {
            let (head, tail) = body.split_once(old).unwrap();
            assert!(!look_alike_residue(head, old, tail, "rock\u{5f3}n\u{5f3}roll", false), "{body}");
            continue;
        }
        assert_eq!(outcome(body, old, "rock\u{5f3}n\u{5f3}roll"), 'd', "{body}");
        let (head, tail) = body.split_once(old).unwrap();
        assert!(!look_alike_residue(head, old, tail, "rock\u{5f3}n\u{5f3}roll", false), "{body}");
    }
}

#[test]
fn q2_every_joiner_without_cleaning_is_judged_as_round_nine() {
    // Round nine's outcomes for every joiner (round ten refused all but `– ‘ ’` and the two
    // direction refusals). `s` here is round nine's own script rule (a Greek, Armenian or other
    // script's sign glued into a Latin or Cyrillic token); `d` its direction rule (U+05F3, U+06D4).
    let word = "aaaaaaaaaaaaAsssddssAAsaaaaaaaaaaaaaaaaaaaaaaaa";
    let digits = "aaaaaaaaaaaaAaaaddaaAAaaaaaaaaaaaaaaaaaaaaaaaaa";
    // Round fourteen (SEC-13 F3, the owner's decision 13): every apostrophe look-alike swapped for the
    // owner's apostrophe reads the same (`l`); `’` and `‘` stay asked, and so does every look-alike
    // of a hyphen or an underscore (decision 11).
    let apostrophe = "llllllllllalllllldlllllaaaaaalllaaaaaaaaaaaalal";
    table(&[
        ("my co-pay now", "co-pay", "coJpay", word),
        ("my co-pay now", "co-pay", "coJpays", word),
        ("Call 555-1234 now", "555-1234", "555J1234", digits),
        ("Call 5551234 now", "5551234", "555J1234", digits),
        ("play rock'n'roll now", "rock'n'roll", "rockJnJroll", apostrophe),
        ("play rocknroll now", "rocknroll", "rockJnJroll", word),
        ("edit user_a now", "user_a", "userJa", word),
        ("это по-русски", "по-русски", "поJрусски", word),
        ("see O'Connor now", "O'Connor", "OJConnor", apostrophe),
    ]);
    for j in JOINERS {
        let with = format!("co{j}pay");
        assert!(!look_alike_residue("my ", "co-pay", " now", &with, false), "{with}");
        assert!(look_alike_residue("my ", "co-pay", " now", &with, true), "{with}");
    }
}

#[test]
fn q2_a_joiner_beside_a_cleaned_letter_stays_refused() {
    // `n`: the cleaner made both the letter and U+2010/U+2011 (or the owner's own `’`) plain, so
    // the words are the owner's; `l`: `ʼ` for the owner's `’` reads the same. None is asked.
    table(&[
        ("my co-pay now", "co-pay", "c\u{43e}Jpay", "ssssssssssssssssddsssssnnssssssssssssssssssssss"),
        ("my copay now", "copay", "coJ\u{440}\u{430}\u{443}", "ssssssssssssssssddsssssssssssssssssssssssssssss"),
        // Round fourteen (SEC-13 F3): `l` for every apostrophe look-alike swapped for the owner's `’`.
        ("to Alice\u{2019}s book", "Alice\u{2019}s", "\u{410}liceJs", "llllllllllsllsssddssllssssssnlllsssssssssssslsl"),
    ]);
    // The owner's own joiner beside a cleaned letter is refused too, and never sits under the notice.
    assert_eq!(outcome("to Alice\u{2019}s book", "Alice\u{2019}s", "\u{410}lice\u{2019}d"), 's');
}

#[test]
fn q2_a_joiner_beside_a_whole_look_alike_word_stays_refused() {
    // `ԝ` and `һ` are not in the cleaning table: nothing is cleaned, and the word made only of
    // Latin look-alikes is refused whatever joiner stands beside it.
    let refused = "ssssssssssssssssddsssssssssssssssssssssssssssss";
    table(&[("my co-pay now", "co-pay", "\u{51d}\u{4bb}J\u{51d}\u{4bb}", refused), ("my co-pay now", "co-pay", "coJpay \u{51d}\u{4bb}", refused)]);
}

#[test]
fn q2_round_eights_reasons_still_come_before_the_residue_check() {
    // In a right-to-left line the direction rule refuses first, also where the residue check would
    // refuse (a word of uncleaned look-alikes; a joiner beside a cleaned letter): its reason is the one given.
    for (body, old, with) in [
        ("\u{5e9}\u{5dc}\u{5d5}\u{5dd} word ok", "word", "\u{51d}\u{4bb}"),
        ("\u{5e9}\u{5dc}\u{5d5}\u{5dd} co-pay ok", "co-pay", "c\u{43e}\u{2011}pays"),
    ] {
        let (head, tail) = body.split_once(old).unwrap();
        assert!(look_alike_residue(head, old, tail, with, with.contains('\u{43e}')), "{with}");
        assert_eq!(outcome(body, old, with), 'd', "{body} {with}");
    }
}
