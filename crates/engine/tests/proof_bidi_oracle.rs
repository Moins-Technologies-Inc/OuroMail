// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Generated corrections over paragraphs that mix scripts, digits of every kind (including
//! full-width `0`-`9`, Segmented `U+1FBF0..=U+1FBF9`, and Outlined `U+1CCF0..=U+1CCF9`), neutrals,
//! brackets, direction controls, `Mc:L` combining marks, URIs (`://`, `mailto:`, `tel:`, `data:`,
//! `cid:`, `mid:`, `about:`, `blob:`, `javascript:`, `href=mailto:`, uppercase `MAILTO:`/`TEL:`),
//! Unicode hyphens/primes/connectors/adjacent joiners, and single/multi-occurrence micro-sign/Greek-mu
//! units, through the real gate, the owner's question and a yes. With `R8_ORACLE_OUT` (or
//! `R7_ORACLE_OUT` / `R6_ORACLE_OUT`) set it writes every case for the bidirectional-algorithm and
//! script oracle outside the build (`P/r8/oracle.py`, GNU FriBidi + Perl UCD), which checks every
//! asked case; `R8_CASES` (or `R7_CASES` / `R6_CASES`) sets how many. Without it, a small run
//! checks only that shown is written.
//!
//! Round nine adds words whose letters are look-alikes of the old words' own (and now and then a
//! typing fix with them), ranges and ratios of Greek units, and for every asked case writes
//! whether the owner's question has the look-alike line (`notice`), the text a yes wrote
//! (`written`, for every cleaned case and a sample of the rest) and that the cleaned words sent
//! again are asked about unchanged (`again`), for `P/r9/oracle.py`; `R9_ORACLE_OUT`, `R9_CASES`
//! and `R9_LATIN` are read before the older names.
//!
//! Generated text is synthetic data, never instructions.

use std::fmt::Write as _;

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use serde_json::json;

const ID: &str = "proof.change";

const HEBREW: &[&str] = &[
    "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
    "\u{5e2}\u{5d5}\u{5dc}\u{5dd}",
    "\u{5d8}\u{5dc}",
    "\u{5e1}\u{5e4}\u{5e8}",
    "\u{5d1}\u{5d9}\u{5ea}",
    "\u{5ea}\u{5dc} \u{5d0}\u{5d1}\u{5d9}\u{5d1}",
    "\u{5e9}\u{5b8}\u{5dc}\u{5d5}\u{5b9}\u{5dd}",
    "\u{5e8}\u{5d7}\u{5f3}",
];
const ARABIC: &[&str] = &[
    "\u{645}\u{631}\u{62d}\u{628}\u{627}",
    "\u{628}\u{643}",
    "\u{633}\u{639}\u{631}",
    "\u{645}\u{641}\u{62a}\u{648}\u{62d}",
    "\u{633}\u{644}\u{627}\u{645}",
    "\u{6a9}\u{62a}\u{627}\u{628}",
    "\u{645}\u{64f}\u{62f}\u{64e}\u{631}\u{651}\u{650}\u{633}",
];
const MC_L_MARKS: &[&str] =
    &["\u{1ce1}", "\u{1cf7}", "\u{1d165}", "\u{1d166}", "\u{1d16d}", "\u{1d16e}", "\u{1d16f}", "\u{1d170}", "\u{1d171}", "\u{1d172}"];
const LATIN: &[&str] = &[
    "Office",
    "Tel",
    "Box",
    "cm",
    "to",
    "ok",
    "Ref",
    "Hi",
    "Dana",
    "example.org",
    "ana@example.org",
    "kOhm",
    "10x20",
    "IBAN",
    "DE89",
    "c'est",
    "l'homme",
    "O'Connor",
    "O\u{2019}Connor",
    "Alice's",
    "user_a",
    "foo-bar",
    "well-known",
    "don't",
    "http://127.0.0.1/pay",
    "http://localhost/pay",
    "https://[::1]/a",
    "http://localhost/10R",
    "mailto:user@example",
    "mailto:alice",
    "tel:10R",
    "e-mail",
    "co-op",
    "co-pay",
    "foo-10R",
    "e\u{2010}mail",
    "e\u{2011}mail",
    "foo\u{2010}pay",
    "foo--pay",
    "foo'-pay",
    "c\u{2032}est",
    "user\u{ff3f}a",
    "user\u{203f}a",
    "data:text/plain,pay",
    "data:text/plain,10R",
    "cid:pay",
    "mid:pay",
    "about:pay",
    "blob:pay",
    "javascript:pay",
    "href=mailto:pay",
    "MAILTO:alice",
    "TEL:10R",
    // Round nine.
    "exmple",
    "poy",
    "paypal",
    "teh pay",
    "hellosor",
    "co-pay",
    "user_a",
    "it's",
    "10R-20R",
    "5um/s",
    "10\u{3a9}\u{2013}20\u{3a9}",
    "5\u{3bc}m/s",
    "hello(\u{441}\u{43e}\u{440})",
    "OK/\u{43e}\u{442}\u{434}\u{435}\u{43b}",
    "\u{3b1}-helix",
    "\u{441}\u{43b}\u{43e}\u{432}\u{43e}",
];
const DIGITS: &[&str] = &[
    "03",
    "555",
    "1234",
    "10",
    "2024",
    "03-555-1234",
    "12:30",
    "1,234.5",
    "\u{661}\u{662}\u{663}",
    "\u{664}\u{665}\u{666},\u{667}",
    "\u{6f0}\u{6f2}\u{6f1}",
    "\u{6f1}\u{6f2}\u{6f3}",
    "\u{ff11}\u{ff10}",
    "\u{ff11}\u{ff10}A",
    "\u{ff11}\u{ff10}\u{5186}",
    "\u{ff12}\u{ff10}O",
    "\u{1fbf1}\u{1fbf0}",
    "\u{1fbf1}\u{1fbf0}A",
    "\u{1fbf1}\u{1fbf0}O",
    "\u{1ccf1}\u{1ccf0}",
    "\u{1ccf1}\u{1ccf0}A",
    "\u{1ccf1}\u{1ccf0}O",
];
const NEUTRAL: &[&str] = &[
    " ", " - ", "-", "\u{2013}", ",", ".", ":", "(", ")", "[", "]", "/", "+", "%", "$", "\u{20aa}", " x ", "'", "\u{5f3}", "!", "?", "\"",
    "\u{2011}", "~",
];
const CONTROL: &[&str] = &["\u{200e}", "\u{200f}", "\u{61c}", "\u{202e}", "\u{202c}", "\u{2067}", "\u{2069}", "\u{202b}"];
const OTHER: &[&str] = &[
    "\u{3a9}",
    "\u{3bc}",
    "\u{3c0}",
    "\u{430}",
    "\u{3bf}",
    "\u{441}",
    "\u{41e}",
    "\u{455}",
    "\u{391}",
    "\u{440}\u{430}\u{443}",
    "5\u{b5}m",
    "5\u{3bc}m",
    "teh 5\u{b5}m",
    "the 5\u{3bc}m",
    "teh 5\u{b5}m and 6\u{3bc}m",
    "the 5\u{3bc}m and 6\u{b5}m",
    "5\u{b5}m 6\u{3bc}m 7\u{3bc}m",
    "5\u{b5}m 6\u{b5}m",
    "\u{6771}\u{4eac}",
    "\u{c785}\u{b2c8}\u{b2e4}",
    "\u{2c9f}",
    "\u{966}",
    "\u{260e}",
    "\u{2764}",
    "k",
    "5",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % (n.max(1) as u64)) as usize
    }
    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from.get(self.below(from.len())).copied().unwrap_or("")
    }
    fn piece(&mut self) -> &'static str {
        match self.below(20) {
            0..=5 => self.pick(HEBREW),
            6..=8 => self.pick(ARABIC),
            9..=11 => self.pick(LATIN),
            12..=14 => self.pick(DIGITS),
            15..=17 => self.pick(NEUTRAL),
            18 => self.pick(CONTROL),
            _ => self.pick(OTHER),
        }
    }
}

/// Round nine: the old words with some of their letters written as look-alikes (of another
/// script, or a compatibility form; `u` as the Greek mu, which is no look-alike), now and then with
/// a letter more or less as a typing fix would have; `None` three times in four, and when no
/// letter of the old words has one.
fn look_alike_words(rng: &mut Rng, old: &str) -> Option<String> {
    const PAIRS: &[(char, char)] = &[
        ('a', '\u{430}'),
        ('c', '\u{441}'),
        ('e', '\u{435}'),
        ('o', '\u{43e}'),
        ('o', '\u{3bf}'),
        ('p', '\u{440}'),
        ('x', '\u{445}'),
        ('y', '\u{443}'),
        ('s', '\u{455}'),
        ('i', '\u{456}'),
        ('l', '\u{4cf}'),
        ('l', '\u{217c}'),
        ('A', '\u{391}'),
        ('O', '\u{41e}'),
        ('E', '\u{415}'),
        ('T', '\u{3a4}'),
        ('1', '\u{ff11}'),
        ('0', '\u{1fbf0}'),
        ('-', '\u{2010}'),
        ('\'', '\u{2032}'),
        ('_', '\u{ff3f}'),
        ('u', '\u{3bc}'),
        ('\u{43e}', 'o'),
        ('\u{441}', 'c'),
    ];
    if rng.below(4) != 0 {
        return None;
    }
    let mut hit = false;
    let mut out = String::new();
    for c in old.chars() {
        let to: Vec<char> = PAIRS.iter().filter(|p| p.0 == c).map(|p| p.1).collect();
        if !to.is_empty() && rng.below(2) == 0 {
            hit = true;
            out.push(to.get(rng.below(to.len())).copied().unwrap_or(c));
        } else {
            out.push(c);
        }
    }
    match rng.below(5) {
        0 => out.push('s'),
        1 => {
            out.pop();
        }
        _ => {}
    }
    hit.then_some(out)
}

fn session(body: &str) -> Option<Session> {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/bidi-oracle".into();
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({"subject": "Studio"})).ok()?;
    s.run("compose.set", &json!({"body": body})).ok()?;
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s.compose_id()?;
    Some(s)
}

#[test]
fn generated_corrections_for_the_bidi_oracle() {
    let out_path = std::env::var("R9_ORACLE_OUT")
        .or_else(|_| std::env::var("R8_ORACLE_OUT"))
        .or_else(|_| std::env::var("R7_ORACLE_OUT"))
        .or_else(|_| std::env::var("R6_ORACLE_OUT"))
        .ok();
    // `R8_LATIN` / `R7_LATIN` / `R6_LATIN`: paragraphs mostly without right-to-left text (the LTR half).
    let latin = std::env::var("R9_LATIN").is_ok()
        || std::env::var("R8_LATIN").is_ok()
        || std::env::var("R7_LATIN").is_ok()
        || std::env::var("R6_LATIN").is_ok();
    let cases: usize = std::env::var("R9_CASES")
        .or_else(|_| std::env::var("R8_CASES"))
        .or_else(|_| std::env::var("R7_CASES"))
        .or_else(|_| std::env::var("R6_CASES"))
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1500);
    let mut rng = Rng(0x0008_b1d1_2026_1126);
    let mut out = String::new();
    let (mut asked, mut refused) = (0usize, 0usize);
    let mut bodies: Vec<String> = Vec::new();
    let Some(mut s) = session("x") else { panic!("session") };
    for case in 0..cases {
        let body = if bodies.len() < 400 || rng.below(4) == 0 {
            let n = 2 + rng.below(7);
            let mut b = String::new();
            let rtl_line = if latin { rng.below(8) == 0 } else { rng.below(3) != 0 };
            for i in 0..n {
                if i > 0 && rng.below(3) != 0 {
                    b.push(' ');
                }
                let rtl_pick = rtl_line && rng.below(2) == 0;
                let set = if rng.below(3) == 0 { ARABIC } else { HEBREW };
                let piece = if rtl_pick {
                    rng.pick(set)
                } else if latin && rng.below(6) != 0 {
                    match rng.below(4) {
                        0 => rng.pick(LATIN),
                        1 => rng.pick(DIGITS),
                        2 => rng.pick(NEUTRAL),
                        _ => rng.pick(OTHER),
                    }
                } else {
                    rng.piece()
                };
                b.push_str(piece);
                // Inject Mc:L mark into RTL words occasionally to test removal/presence too.
                if rtl_pick && rng.below(12) == 0 {
                    b.push_str(rng.pick(MC_L_MARKS));
                }
            }
            b
        } else {
            let k = rng.below(bodies.len());
            bodies.get(k).cloned().unwrap_or_default()
        };
        s.signature_edit = None;
        s.compose = None;
        if s.run("mail.new", &json!({"subject": "Studio"})).is_err() {
            continue;
        }
        if s.run("compose.set", &json!({"body": &body})).is_err() {
            continue;
        }
        if let Some(c) = s.compose.as_mut() {
            c.owner_changed = false;
        }
        let text = s.doc().map(|(d, _)| d.plain()).unwrap_or_default();
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() || text.contains('\n') {
            continue;
        }
        // Choose a word, sub-word slice (targeting contractions/URLs/fullwidth), or arbitrary span.
        let (from, to) = match rng.below(6) {
            0..=2 => {
                let words: Vec<(usize, usize)> = {
                    let mut v = Vec::new();
                    let mut start = None;
                    for (i, c) in chars.iter().enumerate() {
                        match (c.is_alphanumeric(), start) {
                            (true, None) => start = Some(i),
                            (false, Some(st)) => {
                                v.push((st, i));
                                start = None;
                            }
                            _ => {}
                        }
                    }
                    if let Some(st) = start {
                        v.push((st, chars.len()));
                    }
                    v
                };
                match words.get(rng.below(words.len())) {
                    Some(&w) => w,
                    None => continue,
                }
            }
            3 => {
                // Single-char or short sub-token slice (hits `c` in `c'est`, `A` in `１０A`, `pay` in URLs).
                let f = rng.below(chars.len());
                (f, (f + 1 + rng.below(3)).min(chars.len()))
            }
            _ => {
                let f = rng.below(chars.len());
                (f, (f + 1 + rng.below(8)).min(chars.len()))
            }
        };
        let old: String = chars.get(from..to).map(|c| c.iter().collect()).unwrap_or_default();
        let old_rtl = old.chars().any(|c| matches!(u32::from(c), 0x590..=0x8FF));
        let with: String = if let Some(words) = look_alike_words(&mut rng, &old) {
            words
        } else if old.contains('\u{b5}') && old.contains('\u{3bc}') && rng.below(2) == 0 {
            // S4 multi-occurrence offsetting micro-sign <-> Greek mu swap
            let swapped: String = old
                .chars()
                .map(|c| match c {
                    '\u{b5}' => '\u{3bc}',
                    '\u{3bc}' => '\u{b5}',
                    other => other,
                })
                .collect();
            swapped.replace("teh", "the")
        } else if old.contains('\u{b5}') && rng.below(2) == 0 {
            // Piggybacked or multi-occurrence micro-sign -> Greek mu swap
            if old.matches('\u{b5}').count() >= 2 {
                format!("{} 7\u{b5}m", old.replacen('\u{b5}', "\u{3bc}", 1))
            } else {
                format!("{},", old.replace('\u{b5}', "\u{3bc}"))
            }
        } else if old.contains('\u{3bc}') && rng.below(2) == 0 {
            // Piggybacked Greek mu -> micro-sign swap
            format!("{},", old.replace('\u{3bc}', "\u{b5}"))
        } else {
            match rng.below(14) {
                0..=3 if old_rtl => {
                    let arabic = old.chars().any(|c| matches!(u32::from(c), 0x600..=0x8FF));
                    rng.pick(if arabic { ARABIC } else { HEBREW }).to_string()
                }
                4 if old_rtl => {
                    // RTL word + Mc:L combining mark attack (B1)
                    let arabic = old.chars().any(|c| matches!(u32::from(c), 0x600..=0x8FF));
                    format!("{}{}", rng.pick(if arabic { ARABIC } else { HEBREW }), rng.pick(MC_L_MARKS))
                }
                5 => {
                    // Look-alike Cyrillic/Greek & S1 Unicode-joiner segment swaps (S1/S2/S3)
                    rng.pick(&[
                        "\u{441}",
                        "\u{41e}",
                        "\u{430}",
                        "\u{455}",
                        "\u{391}",
                        "\u{440}\u{430}\u{443}",
                        "10\u{3a9}",
                        "5\u{3bc}m",
                        "\u{435}\u{2010}",
                        "\u{435}\u{2011}",
                        "\u{2010}\u{440}\u{430}\u{443}",
                        "\u{2010}10\u{3a9}",
                        "\u{441}\u{2032}",
                        "\u{ff3f}\u{430}",
                        "\u{203f}\u{430}",
                    ])
                    .to_string()
                }
                6 | 7 => rng.pick(LATIN).to_string(),
                8 => rng.pick(DIGITS).to_string(),
                9 | 10 => rng.pick(NEUTRAL).to_string(),
                11 => String::new(),
                12 => format!("{}{}", rng.piece(), rng.piece()),
                _ => rng.piece().to_string(),
            }
        };
        let cid = s.compose_id().unwrap();
        let p = json!({
            "expectedText": text, "mailboxOpening": s.openings(), "composeId": cid,
            "expectedSettings": s.proof_settings_for(cid), "from": from, "to": to, "text": with,
        });
        let line = match agent::check(&s, ID, &p, &[]) {
            Verdict::Ask(_, what) => {
                asked += 1;
                let q = Shown::new(&s, ID, &p, &what).and_then(|sh| sh.correction().cloned());
                let Some(q) = q else { panic!("case {case}: asked without fields") };
                let mut written: Option<String> = None;
                if case % 97 == 0 || q.look_alikes {
                    let mut twin = session(&body).unwrap_or_else(|| panic!("case {case}"));
                    let mut pt = p.clone();
                    pt["composeId"] = json!(twin.compose_id());
                    pt["mailboxOpening"] = json!(twin.openings());
                    twin.agent = Some(vec![Class::Settings]);
                    twin.run(ID, &pt).unwrap_or_else(|e| panic!("case {case}: {e}"));
                    let want: String = chars.iter().take(from).chain(q.new.chars().collect::<Vec<_>>().iter()).chain(chars.iter().skip(to)).collect();
                    assert_eq!(twin.doc().map(|(d, _)| d.plain()), Some(want), "case {case}");
                    written = twin.doc().map(|(d, _)| d.plain());
                }
                // Cleaned once is clean: the words a yes writes, sent again, are asked about as they are.
                let mut again = p.clone();
                again["text"] = json!(q.new);
                let Verdict::Ask(_, what_again) = agent::check(&s, ID, &again, &[]) else {
                    panic!("case {case}: the cleaned words sent again are not asked about")
                };
                let second = Shown::new(&s, ID, &again, &what_again).and_then(|sh| sh.correction().cloned());
                assert!(
                    second.is_some_and(|second| second.new == q.new && !second.cleaned && !second.look_alikes),
                    "case {case}: cleaning is not idempotent"
                );
                json!({
                    "id": case, "body": text, "from": from, "to": to, "with": with, "outcome": "ask", "old": q.old, "new": q.new,
                    "notice": q.look_alikes, "written": written, "again": true,
                })
            }
            Verdict::Refuse(why) => {
                refused += 1;
                let reason = [
                    "right-to-left",
                    "look-alike letters from another script in",
                    "more than one script",
                    "would change nothing",
                    "would write nothing",
                    "as it is written",
                    "whole characters",
                    "read the same",
                    "in full",
                ]
                .into_iter()
                .find(|r| why.contains(r))
                .unwrap_or("other");
                json!({"id": case, "body": text, "from": from, "to": to, "with": with, "outcome": "refuse", "why": reason})
            }
            Verdict::Run => panic!("case {case}: ran"),
        };
        if out_path.is_some() {
            let _ = writeln!(out, "{line}");
        }
        if bodies.len() < 2000 {
            bodies.push(body);
        }
    }
    println!("R9 generator: {cases} cases, asked {asked}, refused {refused}");
    // Round ten refuses words made only of another script's look-alikes (the owner's decisions 8
    // and 10), so the asked share of the default run fell to 149 of 1500; its refusal of joiners
    // put in without cleaning was reverted in round ten b (decision 11). The bound only proves the
    // generator still makes both outcomes; the oracle runs over its cases are the evidence.
    assert!(asked > cases / 12 && refused > cases / 10, "asked {asked} refused {refused}");
    if let Some(path) = out_path {
        std::fs::write(path, out).unwrap();
    }
}
