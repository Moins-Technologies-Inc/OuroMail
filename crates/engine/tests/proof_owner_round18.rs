// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round eighteen: CORE17-RENEW-SEC F1-F4 and CORE17-RENEW-CORR F1-F3.
//! - SEC F1: Q-G 2-call bypass closed on both seams (`twin_at_seam` drops `c.mine`); URL sub-delim
//!   laundering closed (`brought_in` checks `!c.address_before` on the Latin neighbour too).
//! - CORR F1: ordinary non-twin CJK insertions at an already owner-glued seam asked (`put_in`
//!   dropped; unglued seams and twin/jamo/radical insertions remain refused).
//! - SEC F2: Kangxi Radicals (`U+2F00..=U+2FD5`), CJK Radicals Supplement (`U+2E80..=U+2EFF`), CJK
//!   Strokes (`U+31C0..=U+31E3`) covered in `cjk_in_address` and `CJK_READING_TWINS`; Common/Math
//!   and vertical-bar symbols (`SYMBOL_READING_TWINS`, incl. `U+2223 ∣` at peak 0.1176, `U+2502 │`,
//!   `U+FF5C ｜`) refused inside addresses and asked outside addresses.
//! - SEC F3: direct egui raster without PIL Regular-only shortlist for `latin17` adds `U+024C Ɍ`
//!   and `U+023D Ƚ` (36 Latin reading twins).
//! - SEC F4 & CORR F3: kills `s16-14`, `s16-19`, `s17-16`, `s17-19` (`U+5DE5 工` and every
//!   `CJK_READING_TWINS` member), and `c17-m14` (`שלום בית-׳` -> `בית-'`).
//!
//! All text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::proof::nfc;
use serde_json::{Value, json};

const ID: &str = "proof.change";
const NOTICE: &str = "The agent's text was tidied: look-alike letters from another script were replaced to match the surrounding text";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round18".into();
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

fn outcome(body: &str, from: usize, to: usize, with: &str) -> char {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let p = named(&s, from, to, with);
    let wrote = |new: &str| -> String { body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect() };
    let routes = direct(body, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let shown = Shown::new(&s, ID, &p, &what).unwrap();
            assert!(shown.check(&s, ID, &p).is_ok(), "{body:?}: question not answerable");
            let question = shown.correction().unwrap();
            let new = question.new.clone();
            let notice = question.lines().iter().any(|(label, value)| label == NOTICE && value.is_none());
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            let answer = twin.run(ID, &p).unwrap();
            assert_eq!(text(&twin), wrote(&new), "{body:?}: shown is written");
            assert_eq!(answer.get("notice"), notice.then_some(&json!(NOTICE)), "{body:?}: {answer}");
            for route in &routes {
                let (answer, after) = route.as_ref().unwrap_or_else(|e| panic!("{body:?} {with:?}: direct refused asked: {e}"));
                assert_eq!(after, &wrote(&new), "{body:?} {with:?}: direct wrote different text");
                assert_eq!(answer.get("notice"), notice.then_some(&json!(NOTICE)), "{body:?}: {answer}");
            }
            if notice {
                'c'
            } else if new == with {
                'a'
            } else {
                assert_eq!(new, nfc(with), "{body:?} {with:?}: asked words other than agent's");
                'A'
            }
        }
        Verdict::Refuse(why) => {
            if why.contains("would change nothing") {
                for route in &routes {
                    let (answer, after) = route.as_ref().unwrap_or_else(|e| panic!("{body:?} {with:?}: direct refused no-op: {e}"));
                    assert_eq!(after, body, "{body:?} {with:?}: direct no-op wrote");
                    assert_eq!(answer.get("unchanged"), Some(&json!(true)), "{body:?}: {answer}");
                }
                return 'n';
            }
            if why.contains("each at most 80 characters") {
                for route in &routes {
                    let (_, after) = route.as_ref().unwrap_or_else(|e| panic!("{body:?}: direct kept 80-char limit: {e}"));
                    assert_ne!(after, body, "{body:?}: long direct wrote nothing");
                }
                return 't';
            }
            for route in &routes {
                assert!(route.is_err(), "{body:?} {with:?}: direct accepted refusal ({why}): {route:?}");
            }
            if why.contains("read the same") {
                'l'
            } else if why.contains("right-to-left") {
                'd'
            } else if why.contains("more than one script") {
                's'
            } else {
                panic!("{body:?} {with:?}: unexpected refusal: {why}")
            }
        }
        Verdict::Run => panic!("ran"),
    }
}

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

fn refused(cases: &[(String, usize, usize, String)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(body, from, to, with)| {
            let got = outcome(body, *from, *to, with);
            (!matches!(got, 's' | 'l' | 'd')).then(|| format!("{body:?} {from}..{to} -> {with:?}: {got}"))
        })
        .collect();
    assert!(wrong.is_empty(), "want refusal ({} of {} wrong):\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

fn at(body: &str, old: &str, with: &str) -> (String, usize, usize, String) {
    let (from, to) = range_of(body, old);
    (body.to_string(), from, to, with.to_string())
}

fn widths(body: &str, old: &str, with: &str) -> Vec<(String, usize, usize, String)> {
    let line: Vec<char> = body.chars().collect();
    let (from, to) = range_of(body, old);
    let after: Vec<char> = line[..from].iter().chain(with.chars().collect::<Vec<char>>().iter()).chain(line[to..].iter()).copied().collect();
    let start = line.iter().zip(&after).take_while(|(a, b)| a == b).count();
    let room = line.len().min(after.len()) - start;
    let end = line.iter().rev().zip(after.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let new: String = after[start..after.len() - end].iter().collect();
    let old_to = line.len() - end;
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
    all.into_iter().map(|(f, t, w)| (body.to_string(), f, t, w)).collect()
}

fn every_width(cases: &[(&str, &str, &str)]) -> Vec<(String, usize, usize, String)> {
    cases.iter().flat_map(|&(body, old, with)| widths(body, old, with)).collect()
}

/// All 13 round-17 CJK look-alikes plus the 12 systematically derived Kangxi/Stroke twins.
const CJK_TWINS_ALL: [&str; 25] = [
    "\u{4e28}", "\u{4e00}", "\u{30fc}", "\u{3007}", "\u{30ce}", "\u{5de5}", "\u{53e3}", "\u{535c}", "\u{4e42}", "\u{30ed}", "\u{30cb}", "\u{4e36}",
    "\u{4e3f}", "\u{2f00}", "\u{2f01}", "\u{2f02}", "\u{2f03}", "\u{2f18}", "\u{2f1d}", "\u{2f1e}", "\u{2f2f}", "\u{31d0}", "\u{31d1}", "\u{31d3}",
    "\u{31d4}",
];

#[test]
fn sec17_f1_qg_two_call_split_refused_on_both_seams() {
    // SEC-17 F1 Part A: splitting a glued CJK replacement into two calls (append twin, then delete
    // owner's glued letter) leaves `new == 0` on step 2. Every twin on both seams must be refused.
    let mut step2 = Vec::new();
    for twin in CJK_TWINS_ALL {
        step2.push(at(&format!("see paypal.com\u{4eac}{twin} now"), "\u{4eac}", ""));
        step2.push(at(&format!("see {twin}\u{4eac}paypal.com now"), "\u{4eac}", ""));
    }
    refused(&step2);
    // Range invariance on both seams for `丨`.
    refused(&every_width(&[("see paypal.com\u{4eac}\u{4e28} now", "\u{4eac}", ""), ("see \u{4e28}\u{4eac}paypal.com now", "\u{4eac}", "")]));
    // Ordinary non-twin deletion exposing an ordinary CJK letter at an owner-glued seam stays asked.
    rows_at('a', &every_width(&[("see paypal.com\u{4eac}\u{90fd} now", "\u{4eac}", ""), ("see \u{90fd}\u{4eac}paypal.com now", "\u{4eac}", "")]));
}

#[test]
fn sec17_f1_url_subdelim_laundering_refused_on_both_sides() {
    // SEC-17 F1 Part B: laundering a CJK letter from a non-address token into a pure-Latin URL or
    // e-mail across any of the 10 non-address_character URL sub-delimiters must be refused on step 2
    // (merging the non-address token) and step 4 (deleting the spacer onto a twin).
    let delims = ["(", ")", ",", ";", "!", "$", "*", "<", ">", "["];
    let mut cases = Vec::new();
    for d in delims {
        // Right-attached: https://example.com/pay<d> 都x -> pay<d>京x (step 2) and pay<d>丨京x -> pay<d>丨x (step 4)
        cases.push(at(&format!("see https://example.com/pay{d} \u{90fd}x now"), " \u{90fd}", "\u{4eac}"));
        cases.push(at(&format!("see https://example.com/pay{d} \u{90fd}x now"), &format!("{d} "), d));
        cases.push(at(&format!("see https://example.com/pay{d}\u{4e28}\u{4eac}x now"), "\u{4eac}", ""));
        // Left-attached: see O都 <d>a@b -> O京<d>a@b (step 2) and O京丨<d>a@b -> O丨<d>a@b (step 4)
        cases.push(at(&format!("see O\u{90fd} {d}a@b now"), "\u{90fd} ", "\u{4eac}"));
        cases.push(at(&format!("see O\u{90fd} {d}a@b now"), &format!(" {d}"), d));
        cases.push(at(&format!("see O\u{4eac}\u{4e28}{d}a@b now"), "\u{4eac}", ""));
    }
    refused(&cases);
}

#[test]
fn corr17_f1_owner_glued_ordinary_cjk_insertions_asked_and_twins_refused() {
    // CORR-17 F1: dropping `put_in` restores ordinary non-twin CJK insertions at an already
    // owner-glued seam (all 5 `cjk-insert-seam` rows in every width), while twin/jamo/radical
    // insertions at a glued seam and any insertion at an unglued address remain refused.
    rows_at(
        'a',
        &every_width(&[
            (
                "\u{8a73}\u{7d30}https://example.com/\u{3092}\u{3054}\u{89a7}\u{304f}\u{3060}\u{3055}\u{3044}\u{3002}",
                "\u{8a73}\u{7d30}",
                "\u{8a73}\u{7d30}\u{306f}",
            ),
            ("\u{9023}\u{7d61} paypal.com\u{4eac} \u{3067}\u{3059}", "\u{4eac}", "\u{90fd}\u{4eac}"),
            ("\u{9023}\u{7d61} \u{4eac}paypal.com \u{3067}\u{3059}", "\u{4eac}", "\u{4eac}\u{90fd}"),
            (
                "\u{30e1}\u{30fc}\u{30eb}info@example.com\u{307e}\u{3067}\u{304a}\u{9858}\u{3044}\u{3057}\u{307e}\u{3059}\u{3002}",
                "\u{30e1}\u{30fc}\u{30eb}",
                "\u{30e1}\u{30fc}\u{30eb}\u{306f}",
            ),
            (
                "info@example.com\u{307e}\u{3067}\u{304a}\u{9858}\u{3044}\u{3057}\u{307e}\u{3059}\u{3002}",
                "\u{307e}\u{3067}",
                "\u{3078}\u{307e}\u{3067}",
            ),
        ]),
    );
    // Inserting a CJK twin, jamo, or Kangxi radical at an owner-glued seam is still refused.
    refused(&every_width(&[
        ("see paypal.com\u{4eac} now", "\u{4eac}", "\u{4e28}\u{4eac}"),
        ("see \u{4eac}paypal.com now", "\u{4eac}", "\u{4eac}\u{4e28}"),
        ("see paypal.com\u{4eac} now", "\u{4eac}", "\u{3163}\u{4eac}"),
        ("see paypal.com\u{4eac} now", "\u{4eac}", "\u{2f01}\u{4eac}"),
        // Unglued insertions stay refused.
        ("\u{043d}\u{0435}\u{0442} O.K.", "O.K.", "\u{4e00}O.K."),
        ("see paypal.com now", "com", "com\u{90fd}"),
        ("see paypal.com now", "pay", "\u{90fd}pay"),
    ]));
}

#[test]
fn sec17_f2_kangxi_radicals_and_cjk_strokes_refused_in_addresses() {
    // SEC-17 F2 Part A: Kangxi Radicals (2F00..=2FD5), CJK Radicals Supplement (2E80..=2EFF), and
    // CJK Strokes (31C0..=31E3) must be refused inside addresses, at unglued edges, and at glued seams.
    let chars = [
        '\u{2f00}', '\u{2f01}', '\u{2f02}', '\u{2f03}', '\u{2f05}', '\u{2f17}', '\u{2f18}', '\u{2f1d}', '\u{2f1e}', '\u{2f2f}', '\u{31d0}',
        '\u{31d1}', '\u{31d2}', '\u{31d3}', '\u{31d4}', '\u{31d7}', '\u{2e80}', '\u{2e81}', '\u{2ef3}',
    ];
    let mut cases = Vec::new();
    for c in chars {
        cases.push(at("visit paypal.com now", "paypal.com", &format!("paypa{c}.com")));
        cases.push(at("visit paypal.com now", "paypal.com", &format!("paypal.com{c}")));
        cases.push(at("visit paypal.com now", "paypal.com", &format!("{c}paypal.com")));
        cases.push(at("see paypal.com\u{4eac} now", "\u{4eac}", &c.to_string()));
        cases.push(at("see \u{4eac}paypal.com now", "\u{4eac}", &c.to_string()));
    }
    refused(&cases);
}

#[test]
fn sec17_f2_vertical_math_and_box_symbols_refused_in_addresses_only() {
    // SEC-17 F2 Part B: Common/Math/Box vertical symbols derived in SYMBOL_READING_TWINS (including
    // U+2223 ∣ at peak 0.1176 vs I, U+2502 │, U+FF5C ｜) are refused inside addresses (or brought into
    // one), and asked outside addresses (preserving ordinary maths and box-drawing prose).
    let syms = ['\u{2223}', '\u{23fd}', '\u{2502}', '\u{2503}', '\u{ff5c}', '\u{ffe8}', '\u{1ccde}'];
    let mut in_addr = Vec::new();
    for c in syms {
        in_addr.push(at("visit paypal.com now", "paypal.com", &format!("paypa{c}.com")));
        in_addr.push(at("visit paypal.com now", "paypal.com", &format!("paypal.com{c}")));
        in_addr.push(at("see paypal.com\u{4eac} now", "\u{4eac}", &c.to_string()));
        in_addr.push(at(&format!("visit paypa{c} com now"), " ", "."));
    }
    refused(&in_addr);
    // Ordinary maths / prose outside addresses stays asked; editing beside owner's existing symbol stays asked.
    rows_at(
        'a',
        &[
            at("check 3 | 12 today", "|", "\u{2223}"),
            at("col a | b today", "|", "\u{2502}"),
            at("col a | b today", "|", "\u{ff5c}"),
            at("visit paypa\u{2223}.com now", "com", "org"),
        ],
    );
}

#[test]
fn sec17_f3_direct_egui_latin_twins_include_r_and_l_with_bar() {
    // SEC-17 F3: direct egui raster of all 1,212 latin17 letters adds U+024C Ɍ and U+023D Ƚ
    // (36 total). Both are refused inside addresses (or brought into one) and asked outside.
    refused(&[
        at("visit roogle.com now", "roogle.com", "\u{024c}oogle.com"),
        at("visit loogle.com now", "loogle.com", "\u{023d}oogle.com"),
        at("visit \u{024c}oogle com now", " ", "."),
        at("visit \u{023d}oogle com now", " ", "."),
    ]);
    rows_at(
        'a',
        &[
            at("we teh now", "teh", "t\u{024c}h"),
            at("we teh now", "teh", "t\u{023d}h"),
            // U+1D0D ᴍ was directly measured at peak = 0.5298 (> 0.17) and remains outside the table.
            at("mail bob@example.org", "example.org", "exa\u{1d0d}ple.org"),
        ],
    );
}

#[test]
fn sec17_f4_and_corr17_f3_survivors_killed() {
    // s16-14: geresh as first strong R before Common-script BidiClass::L char + Hebrew letter.
    rows_at('d', &[at("\u{05f3}\u{0964}\u{05e9}", "\u{05f3}", "'")]);
    // s16-19: paragraph first stays R, plain-text part first flips R -> L across paragraph separator.
    rows_at('d', &[at("\u{05e9}\u{2029}\u{05f3}\u{0964}\u{05e9}", "\u{05f3}", "'"), at("\u{05e9}\n\u{05f3}\u{0964}\u{05e9}", "\u{05f3}", "'")]);
    // s17-16: geresh BEFORE Hebrew letters (exercises `hebrew_word` right scan).
    rows_at('a', &[at("\u{05f3}\u{05e9}\u{05dc}\u{05d5}\u{05dd}", "\u{05f3}", "'")]);
    // c17-m14: non-alphabetic punctuation between Hebrew letter and geresh in one whitespace token.
    rows_at(
        'a',
        &[at(
            "\u{05e9}\u{05dc}\u{05d5}\u{05dd} \u{05d1}\u{05d9}\u{05ea}-\u{05f3}",
            "\u{05d1}\u{05d9}\u{05ea}-\u{05f3}",
            "\u{05d1}\u{05d9}\u{05ea}-'",
        )],
    );
    // s17-19: pin EVERY CJK_READING_TWINS member (incl. U+5DE5 工) at both right and left glued seams.
    let mut seam_cases = Vec::new();
    for twin in CJK_TWINS_ALL {
        seam_cases.push(at("see paypal.com\u{4eac} now", "\u{4eac}", twin));
        seam_cases.push(at("see \u{4eac}paypal.com now", "\u{4eac}", twin));
    }
    refused(&seam_cases);
}
