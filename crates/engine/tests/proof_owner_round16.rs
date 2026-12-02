// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round sixteen: CORE15-RENEW-CORR F1. The CJK-beside-address rule of decision 19 judges the change
//! the agent makes, not how wide it draws the range: the characters the line before and after have
//! in common at each end are taken off the change before the rule reads what is the agent's
//! (`crates/names/src/lookalike_refusal.rs`, `Change`). Each row here is run as sent, in its smallest
//! form and with 1 to 3 unchanged characters more on either side, and as the whole line: the same
//! outcome every time, on the question and both direct routes.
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

/// What the two direct routes (the agent's own draft, a granted signature) do with the characters
/// `from..to` of `body` -> `with`: `Ok(answer)` with the text each holds after, or the refusal.
fn direct(body: &str, from: usize, to: usize, with: &str) -> [Result<(Value, String), String>; 2] {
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
fn outcome(body: &str, from: usize, to: usize, with: &str) -> char {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let p = named(&s, from, to, with);
    let wrote = |new: &str| -> String { body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect() };
    let routes = direct(body, from, to, with);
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

/// Every row's outcome at its exact range, all reported together.
fn rows_at(want: char, cases: &[(String, usize, usize, String)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(body, from, to, with)| {
            let got = outcome(body, *from, *to, with);
            (got != want).then(|| format!("{body:?} {from}..{to} -> {with:?}: {got}"))
        })
        .collect();
    assert!(wrong.is_empty(), "want {want} ({} of {} wrong):\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// The edit `old` -> `with` in `body` (the first place `old` stands) drawn in every width that
/// leaves the resulting text the same: as sent; as small as it can be drawn (the characters the
/// line before and after have in common at each end taken off, and, where nothing of the owner's
/// is left, one unchanged character kept on either side, `proof.change` naming a stretch); each of
/// those with 1 to 3 unchanged characters more on either side, as far as the line goes; and the
/// whole line.
fn widths(body: &str, old: &str, with: &str) -> Vec<(String, usize, usize, String)> {
    let line: Vec<char> = body.chars().collect();
    let (from, to) = range_of(body, old);
    let after: Vec<char> = line[..from].iter().chain(with.chars().collect::<Vec<char>>().iter()).chain(line[to..].iter()).copied().collect();
    let start = line.iter().zip(&after).take_while(|(a, b)| a == b).count();
    let room = line.len().min(after.len()) - start;
    let end = line.iter().rev().zip(after.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let new: String = after[start..after.len() - end].iter().collect();
    let (old_to, new_to) = (line.len() - end, after.len() - end);
    let _ = new_to;
    let mut cores: Vec<(usize, usize, String)> = Vec::new();
    if old_to > start {
        cores.push((start, old_to, new.clone()));
    } else {
        if start > 0 {
            cores.push((start - 1, old_to, format!("{}{new}", line[start - 1])));
        }
        if old_to < line.len() {
            cores.push((start, old_to + 1, format!("{new}{}", line[old_to])));
        }
    }
    let mut all: Vec<(usize, usize, String)> = vec![(from, to, with.to_string())];
    for (f, t, w) in cores {
        for k1 in 0..=3usize.min(f) {
            for k2 in 0..=3usize.min(line.len() - t) {
                let pre: String = line[f - k1..f].iter().collect();
                let post: String = line[t..t + k2].iter().collect();
                all.push((f - k1, t + k2, format!("{pre}{w}{post}")));
            }
        }
    }
    all.push((0, line.len(), after.iter().collect()));
    all.sort();
    all.dedup();
    for (f, t, w) in &all {
        let made: String = line[..*f].iter().chain(w.chars().collect::<Vec<char>>().iter()).chain(line[*t..].iter()).collect();
        assert_eq!(made, after.iter().collect::<String>(), "{body:?}: a width that is another edit");
    }
    all.into_iter().map(|(f, t, w)| (body.to_string(), f, t, w)).collect()
}

/// [`widths`] of every row.
fn every_width(cases: &[(&str, &str, &str)]) -> Vec<(String, usize, usize, String)> {
    cases.iter().flat_map(|&(body, old, with)| widths(body, old, with)).collect()
}

/// The owner's decision 19 rows (round fifteen's twelve, CORE14-RENEW-CORR F1) and CORE15-RENEW-CORR
/// F1's sixth group (`으로` -> `에`): ordinary CJK corrections beside an address the owner wrote.
const ORDINARY: [(&str, &str, &str); 13] = [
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
    ("\u{8bf7}\u{8bbf}\u{95ee}example.com\u{83b7}\u{53d6}\u{66f4}\u{591a}\u{4fe1}\u{606f}", "\u{8bf7}\u{8bbf}\u{95ee}", "\u{8bf7}\u{6d4f}\u{89c8}"),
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
    ("info@example.com\u{c73c}\u{b85c} \u{bcf4}\u{b0b4} \u{c8fc}\u{c138}\u{c694}", "\u{c73c}\u{b85c}", "\u{c5d0}"),
];

/// The ten SEC cases of decision 19 (round fifteen, `proof_owner_round15.rs`): the agent writes the
/// address, or the Latin letter its CJK letters touch, or CJK letters in place of the owner's Latin
/// letters or digits there, or makes the owner's text an address.
const EDGES: [(&str, &str, &str); 10] = [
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
];

#[test]
fn corr15_f1_an_ordinary_cjk_correction_is_asked_however_wide_its_range() {
    // CORE15-RENEW-CORR F1: the rule judges the change, not the range: the same correction with
    // the address's own `h`, or the whole line, in its range is asked like the minimal one, on the
    // question and both direct routes (`outcome` checks all three).
    let cases = every_width(&ORDINARY);
    assert!(cases.len() >= 13 * 8, "{} widths", cases.len());
    rows_at('a', &cases);
}

#[test]
fn corr15_f1_the_ten_edge_cases_are_refused_however_wide_their_range() {
    // Decision 19's ten SEC cases stay refused in their minimal form (`円x` -> `円x@` is the `@`
    // alone, which makes the owner's `円x` an address) and in every wider one.
    let cases = every_width(&EDGES);
    assert!(cases.len() >= 10 * 8, "{} widths", cases.len());
    rows_at('s', &cases);
}

#[test]
fn corr15_f1_what_the_change_itself_does_beside_an_address() {
    // Refused however wide: the agent's CJK letter put directly against the owner's Latin letter
    // with no CJK letter of his there before (an insertion at the edge, `丨` against `e`, `し` after
    // `com`), the space between his CJK letter and an address taken out, the owner's text made an
    // address beside his CJK letters, the Latin letter beside his CJK letters the agent's, and his
    // Latin letter inside a CJK run beside an address replaced by a CJK letter.
    rows_at(
        's',
        &every_width(&[
            ("visit \u{6771}\u{4eac}example.com today", "\u{4eac}", "\u{4eac}\u{4e28}"),
            ("visit \u{6771}\u{4eac}example.com today", "e", "\u{4e28}e"),
            ("see \u{4e28} paypal.com now", "\u{4e28} ", "\u{4e28}"),
            ("call \u{6771}\u{4eac}example now", "example", "example.com"),
            ("mail \u{3057} bill@example.com today", " b", "b"),
            ("mail bill@example.com today", "com", "com\u{3057}"),
            ("visit \u{6771}\u{4eac}example.com today", "e", "f"),
            ("visit \u{6771}\u{4eac}example.com today", "\u{4eac}", "\u{4eac}x"),
            ("visit \u{6771}A\u{4eac}example.com today", "A", "\u{5357}"),
        ]),
    );
    // Asked however wide: his CJK letter beside the address replaced by another, his CJK letter
    // there taken out with another CJK letter left against the address, and a CJK word written
    // further from it.
    rows_at(
        'a',
        &every_width(&[
            ("visit \u{6771}\u{4eac}example.com today", "\u{4eac}", "\u{90fd}"),
            ("visit \u{5927}\u{6771}\u{4eac}example.com today", "\u{6771}\u{4eac}", "\u{4eac}"),
            ("\u{6771}\u{4eac}\u{306e}example.com\u{3078}", "\u{3078}", "\u{306b}"),
            ("example.com\u{306b}\u{30a2}\u{30af}\u{30bb}\u{30b9}", "\u{30a2}\u{30af}\u{30bb}\u{30b9}", "\u{9023}\u{7d61}"),
        ]),
    );
}

#[test]
fn corr15_f1_the_names_rule_reads_the_change_not_the_range() {
    // The names crate's rule itself: the same document change, however much unchanged text the
    // range takes in, gives the same answer.
    let same = |head: &str, old: &str, tail: &str, new: &str| look_alike_residue(head, old, tail, new, false);
    let tail = "ttps://example.com/\u{3092}\u{3054}\u{89a7}\u{304f}\u{3060}\u{3055}\u{3044}\u{3002}";
    assert!(!same("", "\u{8a73}\u{7d30}\u{306f}", &format!("h{tail}"), "\u{8a73}\u{3057}\u{304f}\u{306f}"));
    assert!(!same("", "\u{8a73}\u{7d30}\u{306f}h", tail, "\u{8a73}\u{3057}\u{304f}\u{306f}h"));
    assert!(!same("\u{8a73}", "\u{7d30}", &format!("\u{306f}h{tail}"), "\u{3057}\u{304f}"));
    assert!(same("contact \u{5186}", "x", "", "x@"));
    assert!(same("contact ", "\u{5186}x", "", "\u{5186}x@"));
}
