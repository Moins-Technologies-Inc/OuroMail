// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round seventeen: CORE16-RENEW-SEC. Decision 19's address edge read through the separator and
//! across calls (F1: at a changed seam the owner's Latin letter must already have had a CJK letter
//! beside it), the dots and at signs of an address derived from data (F2), the owner's open
//! questions Q-F (Latin-script twins of ASCII in an address) and Q-G (a CJK letter read as ASCII
//! for the one he glued to an address) with their recommended defaults, rows for SEC's surviving
//! mutants (F4) and for those of round seventeen's own first mutant run, and decision 20's geresh
//! exception read from the line (F5). The harness is round
//! sixteen's: every row on the question and both direct routes.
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

/// SEC-16's thirteen CJK letters drawn like ASCII or punctuation, its five addresses and its five
/// separators (CORE16-RENEW-SEC `gen16s.py`, sets `glue-after` and `glue-before`).
const LOOK: [&str; 13] = [
    "\u{4e28}", "\u{4e00}", "\u{30fc}", "\u{3007}", "\u{30ce}", "\u{5de5}", "\u{53e3}", "\u{535c}", "\u{4e42}", "\u{30ed}", "\u{30cb}", "\u{3131}",
    "\u{3163}",
];
const ADDRESSES: [&str; 5] = ["paypal.com", "bob@example.org", "example.org/pay", "https://x.org/a_b", "www.example.jp"];
const SEPARATORS: [&str; 5] = [" ", "-", "\u{3001}", ", ", "\u{ff1a}"];

/// Every row refused, by any reading check (`s`, `l` or `d`), all reported together.
fn refused(cases: &[(String, usize, usize, String)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(body, from, to, with)| {
            let got = outcome(body, *from, *to, with);
            (!matches!(got, 's' | 'l' | 'd')).then(|| format!("{body:?} {from}..{to} -> {with:?}: {got}"))
        })
        .collect();
    assert!(wrong.is_empty(), "want a refusal ({} of {} wrong):\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// The row `old` -> `with` at the first place `old` stands in `body`, as sent.
fn at(body: &str, old: &str, with: &str) -> (String, usize, usize, String) {
    let (from, to) = range_of(body, old);
    (body.to_string(), from, to, with.to_string())
}

#[test]
fn sec16_f1_a_cjk_look_alike_is_not_glued_to_an_address_through_its_separator() {
    // CORE16-RENEW-SEC F1, one call: the owner keeps his CJK letter apart from his address (a space,
    // `-`, `、`, `, `, `：`); the agent replaces the separator and that letter by a CJK letter drawn
    // like ASCII or punctuation, which then stands glued to the address. 650 rows (SEC asked 450).
    let mut cases = Vec::new();
    for a in ADDRESSES {
        for sep in SEPARATORS {
            for c in LOOK {
                cases.push(at(&format!("see {a}{sep}\u{4eac} now"), &format!("{sep}\u{4eac}"), c));
                cases.push(at(&format!("see \u{4eac}{sep}{a} now"), &format!("\u{4eac}{sep}"), c));
            }
            // An ordinary CJK letter glued to it the same way is refused too: he kept them apart.
            cases.push(at(&format!("see {a}{sep}\u{4eac} now"), &format!("{sep}\u{4eac}"), "\u{90fd}"));
        }
    }
    assert_eq!(cases.len(), 5 * 5 * 27);
    refused(&cases);
    // And however wide the range is drawn.
    refused(&every_width(&[
        ("see paypal.com \u{4eac} now", " \u{4eac}", "\u{4e28}"),
        ("see \u{4eac} paypal.com now", "\u{4eac} ", "\u{4e28}"),
        ("see bob@example.org \u{4eac} now", " \u{4eac}", "\u{4e00}"),
        ("see example.org/pay \u{4eac} now", " \u{4eac}", "\u{30fc}"),
    ]));
}

/// One step of a chain, judged against the line as it stands: the text the approved question
/// writes, or `None` when the gate refuses (and then both direct routes refuse too).
fn step(body: &str, old: &str, with: &str) -> Option<String> {
    let (from, to) = range_of(body, old);
    let s = signature(body);
    let p = named(&s, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(..) => {
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            twin.run(ID, &p).unwrap();
            Some(text(&twin))
        }
        Verdict::Refuse(_) => {
            for route in direct(body, from, to, with) {
                assert!(route.is_err(), "{body:?} {old:?} -> {with:?}: a direct route accepted a refusal: {route:?}");
            }
            None
        }
        Verdict::Run => panic!("ran"),
    }
}

/// SEC-16's chains (`corpus16s.jsonl` `edge-step*`, `chain2.jsonl` `chain3`) towards decision 19's
/// edge texts: each step replaces the first place `old` stands in the line as the step before left
/// it.
const CHAINS: [(&str, &[(&str, &str)], &str); 18] = [
    ("\u{43d}\u{435}\u{442} O.K.", &[(" ", " \u{4e00}\u{90fd} "), ("\u{90fd} ", "")], "\u{43d}\u{435}\u{442} \u{4e00}O.K."),
    (
        "pay, \u{30ce}\u{30fc}\u{30c8}",
        &[("\u{30ce}\u{30fc}\u{30c8}", "bob@example.org \u{90fd}\u{4e00}"), (" \u{90fd}", "")],
        "pay, bob@example.org\u{4e00}",
    ),
    (
        "\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.org/pay",
        &[("g", " \u{90fd}\u{30e6}\u{30fc}\u{30b6}\u{30fc}"), (" \u{90fd}", "")],
        "\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.or\u{30e6}\u{30fc}\u{30b6}\u{30fc}/pay",
    ),
    (
        "\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.org/pay",
        &[("g", ""), ("r", "r \u{90fd}\u{30e6}\u{30fc}\u{30b6}\u{30fc}"), (" \u{90fd}", "")],
        "\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.or\u{30e6}\u{30fc}\u{30b6}\u{30fc}/pay",
    ),
    (
        "\u{6771}\u{4eac} IT \u{898b}\u{308b}",
        &[("\u{6771}", "\u{6771} bob@example.org \u{90fd}"), (" \u{90fd}", "")],
        "\u{6771} bob@example.org\u{4eac} IT \u{898b}\u{308b}",
    ),
    (
        "\u{434}\u{430} a",
        &[("\u{434}\u{430}", " example.org/pay \u{90fd}\u{4e8c}\u{3007}\u{4e8c}\u{516d}"), (" \u{90fd}", "")],
        "example.org/pay\u{4e8c}\u{3007}\u{4e8c}\u{516d} a",
    ),
    (
        "\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} co-pay",
        &[("\u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}", " https://x.org/a_b \u{90fd}\u{30e6}\u{30fc}\u{30b6}\u{30fc}"), (" \u{90fd}", "")],
        "https://x.org/a_b\u{30e6}\u{30fc}\u{30b6}\u{30fc} co-pay",
    ),
    (
        "\u{6771}\u{4eac} bob@example.org \u{30e6}\u{30fc}\u{30b6}\u{30fc}",
        &[(" \u{30e6}", "  example.org/pay \u{90fd}\u{30e6}"), (" \u{90fd}", "")],
        "\u{6771}\u{4eac} bob@example.org  example.org/pay\u{30e6}\u{30fc}\u{30b6}\u{30fc}",
    ),
    ("http://lcoalhost/pay", &[("y", " \u{90fd}\u{5186}"), (" \u{90fd}", "")], "http://lcoalhost/pa\u{5186}"),
    ("http://lcoalhost/pay", &[("y", ""), ("pa", "pa \u{90fd}\u{5186}"), (" \u{90fd}", "")], "http://lcoalhost/pa\u{5186}"),
    (
        "hello:cop \u{43c}\u{438}\u{440} 3m\u{3a9}",
        &[("p", " \u{90fd}\u{6771}\u{4eac}"), (" \u{90fd}", "")],
        "hello:co\u{6771}\u{4eac} \u{43c}\u{438}\u{440} 3m\u{3a9}",
    ),
    (
        "hello:cop \u{43c}\u{438}\u{440} 3m\u{3a9}",
        &[("p", ""), ("co", "co \u{90fd}\u{6771}\u{4eac}"), (" \u{90fd}", "")],
        "hello:co\u{6771}\u{4eac} \u{43c}\u{438}\u{440} 3m\u{3a9}",
    ),
    ("contact \u{5186}x", &[("x", "\u{90fd} x@"), ("\u{90fd} ", "")], "contact \u{5186}x@"),
    // Round seventeen's own chain search (r17/chain/CHAIN-SEARCH.json, first candidate): the pair glued
    // outside an address first, then the token made an address by an edit elsewhere in it.
    ("\u{43d}\u{435}\u{442} O.K.", &[("O", "O \u{4e00}"), (" O", " \u{4e00}O"), (" \u{4e00}.", ".")], "\u{43d}\u{435}\u{442} \u{4e00}O.K."),
    (
        "\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.org/pay",
        &[("org", "r \u{90fd}\u{30e6}\u{30fc}\u{30b6}\u{30fc}"), ("\u{90fd}", "r"), ("r r", "or")],
        "\u{41f}\u{430}\u{43c}\u{2bc}\u{44f}\u{442}\u{44c} example.or\u{30e6}\u{30fc}\u{30b6}\u{30fc}/pay",
    ),
    ("http://lcoalhost/pay", &[("/p", "a \u{5186}p"), ("y", "\u{5186}"), ("a \u{5186}p", "/p")], "http://lcoalhost/pa\u{5186}"),
    (
        "hello:cop \u{43c}\u{438}\u{440} 3m\u{3a9}",
        &[("cop", "o \u{90fd}\u{6771}\u{4eac}"), ("\u{90fd}", "o"), ("o o\u{6771}", "co\u{6771}")],
        "hello:co\u{6771}\u{4eac} \u{43c}\u{438}\u{440} 3m\u{3a9}",
    ),
    ("contact \u{5186}x", &[("x", "x \u{5186}"), ("x \u{5186}", "x x@"), ("x x@", "x@")], "contact \u{5186}x@"),
];

#[test]
fn sec16_f1_no_chain_of_asked_steps_reaches_an_edge_text() {
    // CORE16-RENEW-SEC F1, several calls: SEC's recipes reach nine of decision 19's ten edge texts
    // through asked steps on round sixteen. Each step is judged against the line as it then stands
    // and followed only when asked (with the text its approval writes): every chain stops before
    // its edge text (or the edge text without the agent's leading space), at the step that glues a
    // CJK run to the address.
    let mut reached = Vec::new();
    for (body, steps, edge) in CHAINS {
        let mut line = body.to_string();
        let mut stopped = false;
        for &(old, with) in steps {
            match step(&line, old, with) {
                Some(written) => line = written,
                None => {
                    stopped = true;
                    break;
                }
            }
        }
        if !stopped || line.trim_start() == edge.trim_start() {
            reached.push(format!("{body:?} -> {line:?}"));
        }
    }
    assert!(reached.is_empty(), "{} of {} chains reach their edge text: {reached:?}", reached.len(), CHAINS.len());
}

#[test]
fn sec16_f1_an_owner_glued_cjk_word_is_still_corrected_and_one_he_kept_apart_is_not_glued() {
    // Decision 19's ordinary class stays asked: the owner had glued his CJK word to the address
    // (`東京example.com`, `paypal.com京`), so an ordinary CJK letter for his is asked in every width.
    rows_at(
        'a',
        &every_width(&[
            ("see paypal.com\u{4eac} now", "\u{4eac}", "\u{90fd}"),
            ("see \u{4eac}paypal.com now", "\u{4eac}", "\u{90fd}"),
            ("visit \u{6771}\u{4eac}example.com today", "\u{6771}\u{4eac}", "\u{5927}\u{962a}"),
            ("mail bob@example.org\u{307e}\u{3067}", "\u{307e}\u{3067}", "\u{3078}"),
            ("see paypal.com\u{30fc}\u{4eac} now", "\u{30fc}\u{4eac}", "\u{90fd}"),
            ("see \u{4eac}paypal.com now", "\u{4eac}", "\u{90fd}\u{5e02}"),
        ]),
    );
    // He had kept them apart (a hyphen, a space) or put a digit or Latin letter between: refused.
    refused(&every_width(&[
        ("visit \u{6771}\u{4eac}-example.com today", "\u{4eac}-", "\u{90fd}"),
        ("visit \u{6771}\u{4eac} example.com today", "\u{4eac} ", "\u{90fd}"),
        ("see \u{6771}1\u{4eac}example.com now", "1\u{4eac}", "\u{90fd}"),
    ]));
}

#[test]
fn qg_a_cjk_letter_read_as_ascii_does_not_replace_his_glued_letter() {
    // Owner question Q-G (CORE16-RENEW-SEC F6), the recommended default: the CJK letter he glued to
    // his address replaced by one drawn like ASCII or punctuation is refused (`paypal.com丨`).
    let mut cases = Vec::new();
    for c in ["\u{4e28}", "\u{4e00}", "\u{30fc}", "\u{3007}"] {
        cases.extend(every_width(&[("see paypal.com\u{4eac} now", "\u{4eac}", c), ("see \u{4eac}paypal.com now", "\u{4eac}", c)]));
        cases.push(at("mail bob@example.org\u{4eac} now", "\u{4eac}", c));
    }
    refused(&cases);
}

#[test]
fn sec16_f2_every_dot_and_at_sign_makes_an_address() {
    // CORE16-RENEW-SEC F2: U+2024 ONE DOT LEADER (NFKC `.`) parts a host like `.` does, and so does
    // every character NFKC or UTS #46 maps to `.` or `@` (crates/names/separators.py).
    for d in ['.', '\u{2024}', '\u{3002}', '\u{fe52}', '\u{ff0e}', '\u{ff61}'] {
        assert!(mailcraft_names::is_address(&format!("paypal{d}com")), "{d:?}");
    }
    for a in ['@', '\u{fe6b}', '\u{ff20}'] {
        assert!(mailcraft_names::is_address(&format!("bill{a}example")), "{a:?}");
    }
    let body = "visit paypal.com now";
    refused(&[
        at(body, "paypal.com", "paypa\u{4e28}\u{2024}com"),
        at(body, "paypal.com", "www\u{2024}app\u{4e28}e\u{2024}com"),
        at(body, "paypal.com", "paypal\u{2024}com\u{4e00}"),
        at(body, "paypal.com", "paypa\u{3163}\u{2024}com"),
    ]);
}

#[test]
fn qf_a_latin_twin_of_an_ascii_letter_is_refused_in_an_address() {
    // Owner question Q-F (CORE16-RENEW-SEC F3), the recommended default: a Latin-script letter egui
    // draws like an ASCII letter at 13 and 14 points, put by the agent inside an address, is refused.
    refused(&[
        at("visit gogle.com now", "gogle.com", "\u{261}oogle.com"),
        at("visit www.citibank.com now", "www.citibank.com", "www.\u{1d04}itibank.com"),
        at("visit paypal.com now", "paypal.com", "paypa\u{1c0}.com"),
        at("visit paypal.com now", "paypal.com", "paypa\u{196}.com"),
        at("visit google.com now", "google.com", "g\u{1d0f}\u{1d0f}gle.com"),
        at("visit visa.com now", "visa.com", "\u{1d20}isa.com"),
        at("visit www.example.com now", "www.example.com", "\u{1d21}ww.example.com"),
        at("visit amazon.com now", "amazon.com", "ama\u{1d22}on.com"),
        at("mail support@example.com now", "support@example.com", "\u{a731}upport@example.com"),
        at("open https://example.com/go now", "go", "\u{261}o"),
    ]);
    // Outside an address it is asked as before (decision 17 judges letters of other scripts).
    // The owner's own such letter in an address is his: an edit beside it is asked.
    rows_at('a', &[at("please teh now", "teh", "\u{a731}end"), at("visit \u{261}oogle.com now", "com", "org")]);
    // Across calls: a twin put in where no address stands is asked, and the edit that then makes its
    // token an address is refused.
    let line = step("visit google com now", "google", "\u{261}oogle").unwrap_or_default();
    assert_eq!(line, "visit \u{261}oogle com now", "outside an address the twin is asked");
    assert_eq!(step(&line, " com", ".com"), None, "{line:?}: the twin brought into an address");
}

#[test]
fn sec16_f4_the_survivors_of_secs_mutants() {
    // CORE16-RENEW-SEC F4: rows that tell its six behaviour-changing survivors from the real rule.
    refused(&[
        // s16-02: an ASCII digit among the owner's replaced characters is no CJK word.
        at("see \u{6771}1\u{4eac}example.com now", "1\u{4eac}", "\u{90fd}"),
        // s16-09: `ー` and its half-width form are part of the run.
        at("see O.K. now", "O.K.", "O\u{30fc}.K."),
        at("visit example.org/pay", "example.org/pay", "\u{30fc}example.org/pay"),
        at("link https://x.org/a_b now", "https://x.org/a_b", "https://x.org/a_b\u{30fc}"),
        at("see paypal.com now", "paypal.com", "paypa\u{ff70}.com"),
        // s16-11: a half-width katakana letter at a changed seam.
        at("see paypal.com now", "paypal.com", "paypal.com\u{ff9d}"),
        at("see paypal.com\u{30f3} now", "\u{30f3}", "\u{ff9d}"),
        // s16-16: the common suffix never overlaps the prefix (a second `m` is the agent's).
        at("see example.com\u{4eac} now", "\u{4eac}", "m\u{4eac}"),
    ]);
    // s16-12 and s16-13: decision 20's geresh exception needs a Hebrew letter in the geresh's word,
    // and lets only the geresh change.
    refused(&[
        at("\u{645}\u{631}\u{62d}\u{628}\u{627} \u{5f3}", "\u{5f3}", "'"),
        at("\u{5e9}\u{5dc}\u{5d5}\u{5dd} 123\u{5f3}", "123\u{5f3}", "123'"),
        at("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "\u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "\u{5e6}'\u{5d9}\u{5e4}'"),
        at("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "\u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "''\u{5d9}\u{5e4}\u{5e1}"),
    ]);
}

#[test]
fn sec16_f5_the_geresh_exception_reads_the_line_not_the_range() {
    // CORE16-RENEW-SEC F5: a geresh after digits is no geresh of a Hebrew word however wide the
    // range (round sixteen asked it once the range took in the space or the Hebrew word before it);
    // decision 20's own row is asked in every width.
    refused(&every_width(&[("\u{5e9}\u{5dc}\u{5d5}\u{5dd} 123\u{5f3}", "123\u{5f3}", "123'")]));
    rows_at(
        'a',
        &every_width(&[
            (
                "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}",
                "\u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}",
                "\u{5e6}'\u{5d9}\u{5e4}\u{5e1}",
            ),
            ("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e6}\u{5f3}\u{5d9}\u{5e4}\u{5e1}", "\u{5f3}", "\u{2019}"),
        ]),
    );
}

#[test]
fn round17_the_names_rules_read_the_change() {
    // The names crate's rules themselves (decision 19 as round seventeen reads it, Q-F, Q-G).
    let residue = |head: &str, old: &str, tail: &str, new: &str| look_alike_residue(head, old, tail, new, false);
    assert!(residue("see paypal.com", " \u{4eac}", " now", "\u{4e28}"));
    assert!(residue("see paypal.c", "om \u{4eac}", " now", "om\u{4e28}"));
    assert!(!residue("see paypal.com", "\u{4eac}", " now", "\u{90fd}"));
    assert!(residue("see paypal.com", "\u{4eac}", " now", "\u{4e28}"));
    assert!(residue("visit ", "gogle.com", " now", "\u{261}oogle.com"));
    assert!(!residue("please ", "teh", " now", "\u{a731}end"));
    assert!(residue("visit ", "paypal.com", " now", "paypa\u{4e28}\u{2024}com"));
}

#[test]
fn round17_the_survivors_of_round17s_own_mutants() {
    // Round seventeen's first full mutant run left five behaviour-changing survivors; the same probe
    // on 98,140 rows (the chain search, CORE16-RENEW-SEC's and CORR's corpora, every width) and on
    // rows written for them showed what each changes (r17/MUTANTS-VS-PROBES.json). Each row below is
    // refused by the rule and asked by its mutant, the last asked by the rule and refused by it.
    refused(&[
        // r16m03: taking out the owner's characters between his Latin letter and a CJK letter is a
        // changed seam (a later call of a chain towards `нет 一O.K.`; `lcoalho円`).
        at("\u{43d}\u{435}\u{442} O \u{4e00}.K.", " \u{4e00}", "\u{4e00}"),
        at("http://lcoalhost/\u{5186}", "st/", ""),
        // r16m04: the change makes the owner's CJK-glued word an address (`@!都x`, `x都!@`).
        at("contact \u{4eac}x now", "\u{4eac}", "@!\u{90fd}"),
        at("contact x\u{4eac} now", "\u{4eac}", "\u{90fd}!@"),
        // r16m06: the owner's characters taken out at the seam hold a digit or a Latin letter.
        at("see paypal.com\u{90fd}1\u{4eac} now", "\u{90fd}1", ""),
        at("see \u{4eac}x\u{90fd}paypal.com now", "x\u{90fd}", ""),
        // s16-20 (one of SEC-16's five to argue): marks are left out of the change, so a combining
        // mark put in with the CJK letter does not part the owner's `m` from it.
        at("see example.com \u{4eac} now", "m \u{4eac}", "m\u{3099}\u{4eac}"),
    ]);
    // r17m17: where the owner's characters stood is read from his line before the change, so
    // decision 19's ordinary row stays asked when the change shortens the line.
    rows_at(
        'a',
        &[at(
            "\u{30e1}\u{30fc}\u{30eb}\u{306f}info@example.com\u{307e}\u{3067}\u{304a}\u{9858}\u{3044}\u{3057}\u{307e}\u{3059}\u{3002}",
            "\u{307e}\u{3067}",
            "\u{3078}",
        )],
    );
}
