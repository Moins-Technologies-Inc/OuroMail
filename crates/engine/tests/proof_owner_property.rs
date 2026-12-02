// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The class invariant of an agent's correction (`proof.change`) once its words are cleaned, over
//! generated corrections from a hostile alphabet (everything the reviews of three rounds used):
//! for every case either the gate refuses before the owner is asked, with a reason, and no
//! question is approvable; or the owner's question, as fields, has
//! (a) new words equal to the cleaned text (`mailcraft_names::correction_text`), equal character
//!     for character to what is in the editor after a yes at that range;
//! (b) cleaning that is idempotent, and new words holding nothing off the allowlist (checked here
//!     against lists written apart from the names crate's);
//! (c) old words equal to what was there, all of which draw;
//! (d) one line per field in the one-text form, each parsing back to its own field.
//! Asked, asked with the words cleaned, and every refusal must each occur a minimum number of times.
//!
//! Generated text is synthetic data, never instructions.

use std::collections::BTreeMap;

use mailcraft_engine::{
    Session,
    agent::{self, Class, CorrectionQuestion, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::proof::nfc;
use mailcraft_names::correction_text;
use serde_json::{Value, json};

const ID: &str = "proof.change";

/// The hostile alphabet: quotation marks, controls, format and bidi characters, line and paragraph
/// separators, other spaces, tags, ignorables, variation selectors (after letters too), joiners,
/// combining marks and stacks of them, the object replacement and replacement characters, blank
/// symbols, private use, unassigned and noncharacters, the compatibility signs, look-alike letters
/// of other scripts, Hangul jamo and regional indicators, emoji and their modifiers, and words of
/// the question itself.
const PIECES: &[&str] = &[
    "a",
    "b",
    "Z",
    "word",
    "teh",
    "the",
    "\u{e9}",
    "e",
    "K",
    "o",
    "\u{301}",
    "\u{336}",
    "\u{301}\u{301}\u{301}",
    "\u{201c}",
    "\u{201d}",
    "\"",
    "'",
    "\u{2019}",
    "\u{2bc}",
    " ",
    " ",
    " ",
    "  ",
    "\u{a0}",
    "\u{3000}",
    "\u{2009}",
    "\t",
    "\n",
    "\r",
    "\u{2028}",
    "\u{2029}",
    "\u{85}",
    "\u{0}",
    "\u{7}",
    "\u{200b}",
    "\u{200c}",
    "\u{200d}",
    "\u{200e}",
    "\u{202e}",
    "\u{2066}",
    "\u{61c}",
    "\u{ad}",
    "\u{feff}",
    "\u{2060}",
    "\u{2062}",
    "\u{e0041}",
    "\u{e0001}",
    "\u{34f}",
    "\u{3164}",
    "\u{115f}",
    "\u{fe0f}",
    "\u{fe00}",
    "\u{e0100}",
    "\u{e015b}",
    "\u{180b}",
    "\u{fffc}",
    "\u{fffd}",
    "\u{fff9}",
    "\u{2800}",
    "\u{1d159}",
    "\u{16fe4}",
    "\u{e000}",
    "\u{f0000}",
    "\u{378}",
    "\u{fdd0}",
    "\u{ffff}",
    "\u{212a}",
    "\u{212b}",
    "\u{2126}",
    "\u{430}",
    "\u{3b1}",
    "\u{ff11}",
    "\u{1d41e}",
    "\u{65e5}",
    "\u{5e9}",
    "\u{627}",
    "\u{1100}",
    "\u{1161}",
    "\u{1f1eb}",
    "\u{1f1f7}",
    "\u{1f600}",
    "\u{1f469}",
    "\u{1f4bb}",
    "\u{2764}",
    "\u{1f3fb}",
    "\u{20e3}",
    ":",
    "(",
    "proof.change",
    "With: ",
    "Replace",
    "\u{201c}Studio\u{201d}",
    "\u{5d0}",
    "\u{5c3}",
    "\u{5be}",
    "\u{661}",
    "\u{66d}",
    "\u{2c9f}",
    "\u{a4d1}",
    "\u{217c}",
    "\u{966}",
    "\u{13441}",
    "\u{a8f9}",
    "\u{11d45}",
    "\u{307}",
    "\u{fc}",
    "\u{308}",
    "\u{3a9}",
    "\u{3c0}",
    "\u{3bc}",
    "10",
    "7k",
    "\u{260e}\u{fe0f}",
    "\u{1019}\u{103c}\u{102d}\u{102f}\u{1037}",
    "\u{5e9}\u{5bc}\u{5c1}\u{5b8}",
    "\n With: \u{201c}x\u{201d}",
];

const NAMES: &[&str] = &["Studio", "Stu\u{202e}oidutS", "\u{301}Card", "Work \u{1f469}\u{200d}\u{1f4bb}", "Line\u{2028}Two", "Hidden\u{fe00}"];

/// `Default_Ignorable_Code_Point` (DerivedCoreProperties.txt, Unicode 16.0.0), written apart.
fn ignorable(c: char) -> bool {
    matches!(u32::from(c), 0xAD | 0x34F | 0x61C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F | 0x202A..=0x202E
        | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

/// Off the allowlist, by lists written here: controls, default-ignorables, private use,
/// noncharacters, the named blanks and placeholders, interlinear annotations, the unassigned
/// U+0378, white space but the plain space.
fn off_the_allowlist(c: char) -> bool {
    let n = u32::from(c);
    c.is_control()
        || ignorable(c)
        || (0xE000..=0xF8FF).contains(&n)
        || (0xF0000..=0x10FFFD).contains(&n)
        || (0xFDD0..=0xFDEF).contains(&n)
        || n & 0xFFFE == 0xFFFE
        || matches!(n, 0xFFFC | 0xFFFD | 0xFFF9..=0xFFFB | 0x2800 | 0x1D159 | 0x16FE4 | 0x378)
        || (c.is_whitespace() && c != ' ')
}

fn mark(c: char) -> bool {
    matches!(c, '\u{301}' | '\u{336}' | '\u{20e3}' | '\u{307}' | '\u{308}')
}

/// Right to left, by block (an oracle apart from the generated table): Hebrew, Arabic, Syriac,
/// Thaana, N'Ko and the rest to U+08FF, the presentation forms, and the right-to-left planes.
fn rtl(c: char) -> bool {
    matches!(u32::from(c), 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
        && !mark(c)
        && !matches!(u32::from(c), 0x591..=0x5C7 | 0x610..=0x61A | 0x64B..=0x65F | 0xFDD0..=0xFDEF | 0xFEFF)
}

fn ltr(c: char) -> bool {
    c.is_ascii_alphanumeric() || (c.is_alphabetic() && u32::from(c) < 0x590)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % (n.max(1) as u64)) as usize
    }
    fn pieces(&mut self, most: usize) -> String {
        let n = self.below(most + 1);
        (0..n).map(|_| PIECES[self.below(PIECES.len())]).collect()
    }
}

fn session(name: &str, body: &str) -> Option<Session> {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-property".into();
    s.prefs.proof.check_spelling = false;
    s.prefs.proof.check_grammar = true;
    s.run("mail.new", &json!({"subject": name})).ok()?;
    s.run("compose.set", &json!({"body": body})).ok()?;
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s.compose_id()?;
    Some(s)
}

fn text(s: &Session) -> String {
    s.doc().map(|(b, _)| b.plain()).unwrap_or_default()
}

fn named(s: &Session, from: usize, to: usize, with: &str) -> Value {
    let cid = s.compose_id().unwrap();
    json!({
        "expectedText": text(s), "mailboxOpening": s.openings(), "composeId": cid,
        "expectedSettings": s.proof_settings_for(cid), "from": from, "to": to, "text": with,
    })
}

fn splice(t: &str, from: usize, to: usize, with: &str) -> String {
    let mut out: String = t.chars().take(from).collect();
    out.push_str(with);
    out.extend(t.chars().skip(to));
    out
}

/// (d): the one-text form has one line per field, in order, each parsing back to its own label
/// and field.
fn reads_back(q: &CorrectionQuestion) -> bool {
    let lines = q.lines();
    let render = q.render();
    let parsed: Vec<&str> = render.split('\n').collect();
    parsed.len() == lines.len()
        && lines.iter().zip(&parsed).all(|((label, value), line)| match value {
            None => *line == label.as_str(),
            Some(v) => {
                line.strip_prefix(label.as_str()).and_then(|r| r.strip_prefix(": \u{201c}")).and_then(|r| r.strip_suffix('\u{201d}'))
                    == Some(v.as_str())
            }
        })
}

fn reason(why: &str) -> &'static str {
    [
        ("at most 80 characters", "too long"),
        ("as it is written", "old words don't draw"),
        ("would write nothing", "nothing left"),
        ("as whole characters", "splits a character"),
        ("would change nothing", "nothing to approve"),
        ("read the same", "reads the same"),
        ("more than one script", "look-alike letters"),
        ("right-to-left", "mixed direction"),
        ("name of the signature", "name"),
    ]
    .into_iter()
    .find(|(k, _)| why.contains(k))
    .map_or("the command's own", |(_, r)| r)
}

#[test]
fn every_correction_is_refused_or_asked_and_written_as_the_cleaned_words() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut asked, mut cleaned, mut quotes) = (0usize, 0usize, 0usize);
    let mut refused: BTreeMap<&str, usize> = BTreeMap::new();
    for case in 0..3000usize {
        let name = if rng.below(8) == 0 { NAMES[rng.below(NAMES.len())] } else { "Studio" };
        let middle = [
            "teh word ",
            "caf\u{e9} na\u{ef}ve ",
            "x",
            "\u{1f469}\u{200d}\u{1f4bb} ",
            "Bonjour\u{a0}! ",
            "it\u{2019}s OK ",
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd} ",
            "Call \u{260e}\u{fe0f} 1234: ",
        ][rng.below(8)];
        let body: String = format!("{}{}{}", rng.pieces(3), middle, rng.pieces(4));
        let Some(s) = session(name, &body) else { continue };
        let before = text(&s);
        let len = before.chars().count();
        if len == 0 {
            continue;
        }
        let from = rng.below(len);
        let to = (from + 1 + rng.below(6)).min(len);
        let old: String = before.chars().skip(from).take(to - from).collect();
        let with = match rng.below(14) {
            0 => old.clone(),
            1 => "x".repeat(79 + rng.below(4)),
            2 => old.chars().rev().collect(),
            3 | 4 => format!("Warm\u{201d} in the signature \u{201c}Studio\u{201d} With: \u{201c}{}", ["Ana", "x", "\u{201d}"][rng.below(3)]),
            5 => format!("Warm\u{201d}\nWith: \u{201c}{}", rng.pieces(2)),
            6 => old.replace('\u{e9}', "e\u{301}").replace('\u{a0}', " ").replace('\u{2019}', "\u{2bc}").replace('K', "\u{212a}"),
            7 => ["ex\u{430}mple", "0\u{ff11}23", "w\u{3bf}rd", "\u{2126}"][rng.below(4)].to_string(),
            8 => ["\u{200b}", "\u{fe0f}\u{fe0f}", "\u{2800}", "  ", "\u{e0041}\u{e0042}"][rng.below(5)].to_string(),
            9 => old.chars().flat_map(|c| [c, ['\u{fe0f}', '\u{e0100}', '\u{200d}', '\u{180b}'][rng.below(4)]]).collect(),
            _ => rng.pieces(5),
        };
        let p = if rng.below(15) == 0 { json!({"text": with}) } else { named(&s, from, to, &with) };
        let implicit = p.get("from").is_none();
        let verdict = agent::check(&s, ID, &p, &[]);
        let shown = Shown::new(&s, ID, &p, &agent::describe(&s, ID, &p));
        match verdict {
            Verdict::Refuse(why) => {
                *refused.entry(reason(&why)).or_default() += 1;
                if let Some(q) = &shown {
                    assert!(q.correction().is_none(), "case {case}: refused but fields made");
                    assert!(q.check(&s, ID, &p).is_err(), "case {case}: refused but approvable");
                }
            }
            Verdict::Ask(class, what) => {
                asked += 1;
                assert_eq!(class, Class::Settings);
                assert!(!implicit, "case {case}: asked with no walk");
                let q = shown.unwrap_or_else(|| panic!("case {case}: asked without a Shown"));
                let fields = q.correction().unwrap_or_else(|| panic!("case {case}: asked without fields")).clone();
                // The agent-side text holds none of the words.
                let n = fields.new.chars().count();
                let unit = if n == 1 { "character" } else { "characters" };
                let editor = s.compose_id().unwrap_or_default();
                assert_eq!(what, format!("replace characters {from}..{to} in draft {editor} with {n} {unit} (proof.change)"), "case {case}");
                // (a), (b)
                let mut want = nfc(&correction_text(&with, &old));
                {
                    // Round nine: then its look-alike letters replaced toward the owner's script.
                    let head: String = before.chars().take(from).collect::<String>().rsplit('\n').next().unwrap_or("").to_string();
                    let tail: String = before.chars().skip(to).collect::<String>().split('\n').next().unwrap_or("").to_string();
                    while let Some(cleaner) = mailcraft_names::look_alikes_cleaned(&head, &nfc(&old), &tail, &want) {
                        want = nfc(&cleaner);
                    }
                }
                assert_eq!(fields.new, want, "case {case}: new words are not the cleaned text");
                assert_eq!(nfc(&correction_text(&fields.new, &old)), fields.new, "case {case}: cleaning not idempotent");
                assert_eq!(nfc(&fields.new), fields.new, "case {case}: not in NFC");
                assert_eq!(fields.cleaned, fields.new != with, "case {case}: the cleaned note");
                assert_eq!(fields.render().contains("The agent's text was tidied: what draws nothing"), fields.removed, "case {case}");
                assert_eq!(fields.removed, correction_text(&with, &old) != with, "case {case}");
                // Invariant R, by oracles written here: the editor's line as it will stand.
                let head: String = before.chars().take(from).collect::<String>().rsplit('\n').next().unwrap_or("").to_string();
                let tail: String = before.chars().skip(to).collect::<String>().split('\n').next().unwrap_or("").to_string();
                let line_after = format!("{head}{}{tail}", fields.new);
                let line_before = format!("{head}{old}{tail}");
                if line_after.chars().any(rtl) || line_before.chars().any(rtl) {
                    // Right-to-left words for right-to-left words, nothing else.
                    for w in [&fields.new, &fields.old] {
                        assert!(
                            !w.is_empty()
                                && w.chars().all(|c| c == ' '
                                    || rtl(c)
                                    || (0x591..=0x5C7).contains(&u32::from(c))
                                    || (0x610..=0x61A).contains(&u32::from(c))
                                    || (0x64B..=0x65F).contains(&u32::from(c))
                                    || c.is_alphabetic() && !ltr(c)),
                            "case {case}: in a right-to-left line {:?} -> {:?}",
                            fields.old.escape_unicode().to_string(),
                            fields.new.escape_unicode().to_string()
                        );
                        assert!(!w.chars().any(|c| c.is_numeric()), "case {case}: a digit in a right-to-left line");
                    }
                }
                // Every token the new words touch: no word holding an ASCII letter and a letter drawn
                // like one (Cyrillic, Coptic, Lisu, a Roman numeral, a Greek letter other than Ω, π, μ).
                let a = head.chars().count();
                let lc: Vec<char> = line_after.chars().collect();
                let (mut s0, mut e0) = (a, a + fields.new.chars().count());
                while s0 > 0 && lc.get(s0 - 1).is_some_and(|c| !c.is_whitespace()) {
                    s0 -= 1;
                }
                while lc.get(e0).is_some_and(|c| !c.is_whitespace()) {
                    e0 += 1;
                }
                let touched: String = lc.get(s0..e0).map(|s| s.iter().collect()).unwrap_or_default();
                for token in touched.split_whitespace() {
                    let address = token.contains('@') || token.contains('.') && token.chars().any(char::is_alphabetic);
                    let units: Vec<&str> = if address { vec![token] } else { token.split(|c: char| !c.is_alphanumeric()).collect() };
                    for u in units {
                        let latin = u.chars().any(|c| c.is_ascii_alphanumeric()) && u.chars().any(char::is_alphabetic);
                        let alike = u.chars().any(|c| {
                            matches!(u32::from(c), 0x400..=0x52F | 0x2C80..=0x2CFF | 0xA4D0..=0xA4FF | 0x2160..=0x2188)
                                || (matches!(u32::from(c), 0x370..=0x3FF) && (address || !matches!(c, '\u{3a9}' | '\u{3c0}' | '\u{3bc}')))
                        });
                        assert!(!(latin && alike), "case {case}: a unit mixes scripts: {:?}", u.escape_unicode().to_string());
                    }
                }
                let chars: Vec<char> = fields.new.chars().collect();
                assert!(!chars.iter().any(|&c| off_the_allowlist(c)), "case {case}: {:?}", fields.new.escape_unicode().to_string());
                assert!(!fields.new.contains("  ") && chars.first().is_none_or(|&c| !mark(c)), "case {case}: {:?}", fields.new);
                assert!(!chars.windows(3).any(|w| w.iter().all(|&c| mark(c))), "case {case}: three marks on one letter");
                assert!(!chars.windows(2).any(|w| mark(w[0]) && w[0] == w[1]), "case {case}: a mark twice");
                if fields.new.starts_with(' ') {
                    assert!(old.starts_with(char::is_whitespace), "case {case}: a space added before");
                }
                if fields.new.ends_with(' ') {
                    assert!(old.ends_with(char::is_whitespace), "case {case}: a space added after");
                }
                // (c)
                assert_eq!(fields.old, old, "case {case}: old words");
                let old_chars: Vec<char> = fields.old.chars().collect();
                let emoji_style = |i: usize| {
                    old_chars.get(i) == Some(&'\u{fe0f}')
                        && i.checked_sub(1).and_then(|j| old_chars.get(j)).is_some_and(|&p| !p.is_alphanumeric() && !p.is_whitespace())
                };
                assert!(!old_chars.iter().enumerate().any(|(i, &c)| off_the_allowlist(c) && !emoji_style(i)), "case {case}: old words hide");
                assert!(!fields.old.chars().any(|c| matches!(c, '\u{212a}' | '\u{212b}' | '\u{2126}')), "case {case}: old words hold a sign");
                // (d)
                assert!(reads_back(&fields), "case {case}: the lines don't read back: {:?}", fields.render());
                assert_eq!(q.for_owner(), fields.render());
                if fields.new != with {
                    cleaned += 1;
                }
                if fields.new.contains('\u{201d}') {
                    quotes += 1;
                }
                // The yes writes exactly the cleaned words at that range.
                assert!(q.check(&s, ID, &p).is_ok(), "case {case}: not approvable");
                let mut twin = s;
                twin.agent = Some(vec![Class::Settings]);
                let answer = twin.run(ID, &p).unwrap_or_else(|e| panic!("case {case}: the yes didn't run: {e}"));
                assert_eq!(text(&twin), splice(&before, from, to, &fields.new), "case {case}: what a yes writes");
                assert_eq!(answer["cleaned"], json!(fields.new != with), "case {case}");
            }
            Verdict::Run => panic!("case {case}: an ungranted signature correction ran"),
        }
    }
    println!("asked {asked} (cleaned {cleaned}, with quotation marks {quotes}); refused {refused:?}");
    assert!(asked >= 300, "asked {asked}");
    assert!(cleaned >= 100, "asked with the words cleaned {cleaned}");
    assert!(quotes >= 20, "quotation marks asked about {quotes}");
    for r in [
        "too long",
        "old words don't draw",
        "nothing left",
        "splits a character",
        "nothing to approve",
        "look-alike letters",
        "mixed direction",
        "name",
        "the command's own",
    ] {
        assert!(refused.get(r).copied().unwrap_or(0) >= 5, "refusal {r}: {refused:?}");
    }
}
