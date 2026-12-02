// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round nineteen: CORE18-RENEW-SEC F1-F3 and CORE18-RENEW-CORR F1-F3.
//! - SEC F1: `draws::is_address` uses `letter_like` (alphabetic, `cjk_radical_or_stroke`,
//!   `symbol_twin`) on BOTH the label and alphabetic-side checks, closing all bare domains where
//!   `.` is flanked by two symbol/radical/stroke twins or by a digit and one twin (`mai∣.∣o`,
//!   `paypa∣.∣n`, `paypa∣.∣nfo`, `pay1.∣o`, `paypa∣.123`, `mai⼁.⼁o`, `mai㇑.㇑o`, `mai│.│o`,
//!   `mai｜.｜o`, `mai∣.⼁o`).
//! - SEC F2: `latin_twin_in_address` refuses agent-introduced/brought-in `jamo_like` (incl.
//!   `cjk_radical_or_stroke`) anywhere inside an address and agent-introduced/brought-in/seam-exposed
//!   `cjk_twin` beside ASCII digits or address punctuation (`paypa1丨.com`, `paypa1⼁.com`,
//!   `paypa1㇑.com`, `paypa1ㅣ.com`, `pay1⼁.com`, `pay-丨.com`, `a.丨.com`, `bob1丨@example.com`,
//!   `丨@example.com`, `https://example.com/pay/⼁`, `https://example.com/1丨`), while preserving
//!   `ー` flanked by kana (`メールinfo@example.com`), ordinary Han (`https://example.com/1年`),
//!   pure Japanese sentences (`今日は晴れ。一月です`), and untouched owner pre-existing tokens.
//! - CORR F1: `latin_twin_in_address` requires at least one Latin letter in the address token before
//!   refusing a `symbol_twin`, so pure-Japanese `詳細。次を見る` (`。次` -> `。｜次`) stays `ask`,
//!   while Latin-letter dotted tokens (`mai∣.∣o`, `pay1.∣o`, `end.|col2`, `fig.|table`) stay refused.
//! - SEC F3: pins the three disproved equivalent mutants (`r16m04`, `v-sec16-s16-07`,
//!   `v-sec16-s16-08`) plus pre-existing radical deletion (`r18m09`).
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
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round19".into();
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
            } else if new == with || new == with.trim() {
                'a'
            } else {
                assert_eq!(new, nfc(with).trim(), "{body:?} {with:?}: asked words other than agent's");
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

#[test]
fn sec18_f1_draws_is_address_dot_flanked_by_twins_and_digits() {
    // SEC-18 F1: bare domains where `.` is flanked by two symbol/radical/stroke twins or by an
    // ASCII digit and one twin must parse as addresses (`draws::is_address`) and be refused.
    let twins = [
        '\u{2223}',
        '\u{23fd}',
        '\u{2502}',
        '\u{2503}',
        '\u{ff5c}',
        '\u{ffe8}',
        '\u{1ccde}',
        '\u{2f00}',
        '\u{2f01}',
        '\u{2f03}',
        '\u{2f1d}',
        '\u{31d1}',
    ];
    let mut cases = Vec::new();
    for c in twins {
        cases.push(at("visit mail.io now", "mail.io", &format!("mai{c}.{c}o")));
        cases.push(at("visit paypal.in now", "paypal.in", &format!("paypa{c}.{c}n")));
        cases.push(at("visit paypal.info now", "paypal.info", &format!("paypa{c}.{c}nfo")));
        cases.push(at("visit mail.it now", "mail.it", &format!("mai{c}.{c}t")));
        cases.push(at("visit pay1.io now", "pay1.io", &format!("pay1.{c}o")));
        cases.push(at("visit paypa1.123 now", "paypa1.123", &format!("paypa{c}.123")));
    }
    // Mixed symbol + Kangxi across `.`
    cases.push(at("visit mail.io now", "mail.io", "mai\u{2223}.\u{2f01}o"));
    cases.push(at("visit mail.io now", "mail.io", "mai\u{2f01}.\u{2223}o"));
    refused(&cases);
    // Numeric decimal maths with `∣` stays asked (no dot flanked by letter_like).
    rows_at('a', &every_width(&[("Check 3.14|6.28 in table", "|", "\u{2223}")]));
}

#[test]
fn sec18_f2_cjk_twins_radicals_strokes_jamo_beside_digits_and_punct() {
    // SEC-18 F2: CJK twins, Kangxi Radicals, CJK Strokes, and Jamo beside ASCII digits or address
    // punctuation inside domains/URLs/emails must be refused across every width and route.
    let chars = ['\u{4e28}', '\u{2f01}', '\u{31d1}', '\u{3163}', '\u{4e00}', '\u{30fc}', '\u{53e3}', '\u{30ed}', '\u{5de5}'];
    let mut cases = Vec::new();
    for c in chars {
        cases.push(at("visit pay1.com now", "pay1.com", &format!("pay1{c}.com")));
        cases.push(at("visit paypal.com now", "paypal.com", &format!("paypa1{c}.com")));
        cases.push(at("visit pay-pal.com now", "pay-pal.com", &format!("pay-{c}.com")));
        cases.push(at("visit a.b.com now", "a.b.com", &format!("a.{c}.com")));
        cases.push(at("visit https://example.com/pay now", "pay", &format!("pay/{c}")));
        cases.push(at("visit https://example.com/1 now", "/1", &format!("/1{c}")));
        cases.push(at("mail bob1@example.com now", "bob1", &format!("bob1{c}")));
        cases.push(at("mail a@example.com now", "a@", &format!("{c}@")));
    }
    // 2-call deletion split exposing a CJK twin beside a digit/slash, and space-deletion bringing one adjacent.
    cases.push(at("visit https://example.com/1\u{4eac}\u{4e28} now", "\u{4eac}", ""));
    cases.push(at("visit https://example.com/pay/\u{4eac}\u{4e28} now", "\u{4eac}", ""));
    cases.push(at("visit paypa1 \u{4e28}.com now", "1 ", "1"));
    // Non-twin radical/jamo introduced anywhere inside an address (including after ordinary CJK).
    cases.push(at("visit https://example.com/1\u{4eac} now", "\u{4eac}", "\u{4eac}\u{2e80}"));
    cases.push(at("visit https://example.com/1\u{4eac} now", "\u{4eac}", "\u{4eac}\u{3163}"));
    // Brought-in from outside an address into an address.
    cases.push(at("visit pay1\u{4e28} com now", " ", "."));
    cases.push(at("visit pay1\u{2f01} com now", " ", "."));
    cases.push(at("visit pay1\u{3163} com now", " ", "."));
    // Pre-existing radical exposed beside Latin by deleting intervening CJK (pins `cjk_radical_or_stroke` in `in_run`, r18m09).
    cases.push(at("see paypal.com\u{4eac}\u{2e80} now", "\u{4eac}", ""));
    // Non-twin radical exposed beside digit by deleting intervening CJK.
    cases.push(at("visit https://example.com/1\u{4eac}\u{2e80} now", "\u{4eac}", ""));
    // CJK twin next to fullwidth dot followed by Latin (`paypa1丨。com`).
    cases.push(at("visit paypa1\u{3002}com now", "1\u{3002}", "1\u{4e28}\u{3002}"));
    cases.push(at("mail \u{4e28}\u{4eac}@example.com now", "\u{4eac}", ""));
    cases.push(at("visit \u{4eac}\u{3002}com now", "\u{4eac}", "\u{4eac}\u{4e28}"));
    // Hangul syllable glued inside an address (non-jamo, pins "Hangul" in `cjk_letter`, r14m07).
    cases.push(at("visit paypal.com now", "paypal.com", "paypa\u{d55c}.com"));
    refused(&cases);

    // Must stay asked: `ー` flanked by kana, ordinary Han beside digit, pure JP sentence with `。` + `一`,
    // and editing elsewhere beside owner's untouched pre-existing tokens.
    rows_at(
        'a',
        &every_width(&[
            (
                "\u{30e1}\u{30fc}\u{30eb}info@example.com\u{307e}\u{3067}\u{304a}\u{9858}\u{3044}\u{3057}\u{307e}\u{3059}\u{3002}",
                "\u{30e1}\u{30fc}\u{30eb}",
                "\u{30e1}\u{30fc}\u{30eb}\u{306f}",
            ),
            ("visit https://example.com/1\u{5e74} now", "\u{5e74}", "\u{6708}"),
            ("\u{4eca}\u{65e5}\u{306f}\u{6674}\u{308c}\u{3002}\u{4e8c}\u{6708}\u{3067}\u{3059}", "\u{4e8c}", "\u{4e00}"),
            ("visit pay1\u{4e28}.com now", "com", "org"),
            ("visit paypa\u{2f01}.com now", "com", "org"),
            ("visit https://example.com/1\u{4e28} now", "example", "sample"),
            ("visit https://example.com/pay/\u{2f01} now", "example", "sample"),
            ("visit paypa1\u{3163}.com now", "com", "org"),
        ]),
    );
}

#[test]
fn corr18_f1_pure_non_latin_symbol_twin_asked_latin_domains_refused() {
    // CORR-18 F1: pure non-Latin prose with zero Latin letters (`詳細。次を見る` -> `詳細。｜次を見る`)
    // stays asked in every width across all routes; Latin-letter dotted tokens stay refused.
    rows_at(
        'a',
        &every_width(&[
            ("\u{8a73}\u{7d30}\u{3002}\u{6b21}\u{3092}\u{898b}\u{308b}", "\u{3002}\u{6b21}", "\u{3002}\u{ff5c}\u{6b21}"),
            ("\u{8a73}\u{7d30}\u{3002}\u{ff5c}\u{6b21}\u{3092}\u{898b}\u{308b}", "\u{6b21}", "\u{8a73}\u{7d30}"),
        ]),
    );
    refused(&[
        at("end.|col2", "|", "\u{2502}"),
        at("fig.|table", "|", "\u{ff5c}"),
        at("end. next", " ", "\u{2502}"),
        at("visit mail.io now", "mail.io", "mai\u{2223}.\u{2223}o"),
        at("visit pay1.io now", "pay1.io", "pay1.\u{2223}o"),
        // 3-step symbol_twin laundering: merging non-Latin `∣.∣` into Latin `pay1.io` must be refused.
        at("visit pay1.io \u{2223}.\u{2223}", "io ", ""),
        at("visit \u{2223}.\u{2223}", "\u{2223}.\u{2223}", "pay1.\u{2223}.\u{2223}"),
    ]);
}

#[test]
fn sec18_f3_disproved_equivalent_mutants_killed() {
    // SEC-18 F3: exact counterexamples from CORE18-RENEW-SEC EQUIV-DISPROOF.json killing all three
    // previously surviving/argued mutants (`r16m04`, `v-sec16-s16-07`, `v-sec16-s16-08`).
    // r16m04: `created` (`!owner_had_address(span)`) catches splitting `a.b/x京` into `a.b http://x京`.
    rows_at('s', &[("a.b/x\u{4eac}".into(), 2, 4, "b http://".into())]);
    // v-sec16-s16-07: `Change::tokens` `.saturating_add(1)` catches pure deletion at token start.
    rows_at('s', &[("0http:paypa\u{0261}".into(), 0, 1, "".into())]);
    // v-sec16-s16-08: `owner_had_address` `span.start.min(self.at)` sees `"a.b"` before `span.start`.
    rows_at('a', &[("a.b Xx.y\u{4eac}".into(), 0, 5, "hello world ".into()), ("a.b Xx.y\u{4eac}".into(), 0, 5, "hello world".into())]);
}
