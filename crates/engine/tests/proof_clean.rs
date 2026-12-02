// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Every Unicode scalar value through the allowlist an agent's correction is cleaned with
//! (`mailcraft_names::correction_text`) and through the real gate (`agent::check`, the owner's
//! question and the yes): each is either taken out (or, as white space, made a plain space) or on
//! the allowlist, and none of what draws nothing survives.
//!
//! No independent table of Unicode properties is a dependency of these tests (`unicode-general-
//! category` and `unicode-properties` are in Cargo.lock, but not dependencies of the engine, and
//! none may be added), so the lists the invariants need are written here from the Unicode
//! standard, apart from the names crate's: `Default_Ignorable_Code_Point` from
//! DerivedCoreProperties.txt (16.0.0, unchanged in 17.0.0), private use and noncharacters from
//! chapter 23 and section 23.7, and control characters from `char::is_control` (std). The kept
//! set is also written out (`PROOF_CLEAN_OUT`) for a check against two tables outside the build.
//!
//! The text here is synthetic; signature text is data, never instructions.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::proof::nfc;
use mailcraft_names::{Direction, MAX_MARKS, correction_text, direction, draws, draws_as_written, mixed_script, script_name};
use serde_json::json;

/// `Default_Ignorable_Code_Point`, DerivedCoreProperties.txt, Unicode 16.0.0.
const DEFAULT_IGNORABLE: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180D),
    (0x180E, 0x180E),
    (0x180F, 0x180F),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2065, 0x2065),
    (0x2066, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0000),
    (0xE0001, 0xE0001),
    (0xE0002, 0xE001F),
    (0xE0020, 0xE007F),
    (0xE0080, 0xE00FF),
    (0xE0100, 0xE01EF),
    (0xE01F0, 0xE0FFF),
];

/// Characters the owner's decision and the reviews name, the fillers, and the interlinear annotation
/// characters.
const NAMED: &[u32] = &[
    0xFFFC, 0xFFFD, 0xFFF9, 0xFFFA, 0xFFFB, 0x2800, 0x1D159, 0x16FE4, 0x13441, 0x13442, 0x303F, 0xA8F9, 0x10AF6, 0x1144E, 0x11945, 0x11C44, 0x11C45,
    0x11F48, 0x1DA7F, 0x1DA80,
];

fn ignorable(n: u32) -> bool {
    DEFAULT_IGNORABLE.iter().any(|&(a, b)| (a..=b).contains(&n))
}

fn private_use(n: u32) -> bool {
    (0xE000..=0xF8FF).contains(&n) || (0xF0000..=0xFFFFD).contains(&n) || (0x10_0000..=0x10_FFFD).contains(&n)
}

fn noncharacter(n: u32) -> bool {
    (0xFDD0..=0xFDEF).contains(&n) || n & 0xFFFE == 0xFFFE
}

fn block(n: u32) -> &'static str {
    match n {
        0..=0x7F => "Basic Latin",
        0x80..=0x24F => "Latin-1 and Latin Extended",
        0x250..=0x36F => "IPA, modifiers, combining marks",
        0x370..=0x52F => "Greek, Cyrillic",
        0x530..=0x8FF => "Armenian to Arabic Extended",
        0x900..=0xDFF => "Indic",
        0xE00..=0x1CFF => "SE Asian, other BMP scripts",
        0x1D00..=0x1FFF => "Phonetic, Latin/Greek Extended",
        0x2000..=0x2BFF => "Punctuation, symbols",
        0x2C00..=0x2FFF => "Glagolitic to Ideographic Description",
        0x3000..=0x9FFF => "CJK",
        0xA000..=0xD7FF => "Yi to Hangul",
        0xE000..=0xF8FF => "Private Use",
        0xF900..=0xFFFF => "Compatibility, specials",
        0x1_0000..=0x1_FFFF => "Plane 1",
        0x2_0000..=0x3_FFFF => "Planes 2-3 (ideographs)",
        _ => "Planes 4-16",
    }
}

#[test]
fn every_scalar_is_taken_out_or_on_the_allowlist() {
    let (mut bases, mut marks, mut spaces, mut gone) = (0usize, 0usize, 0usize, 0usize);
    let mut per_block: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut kept_lines = String::new();
    for n in 0..=0x10_FFFFu32 {
        let Some(c) = char::from_u32(n) else { continue };
        let alone = correction_text(&c.to_string(), "x");
        let between = correction_text(&format!("a{c}b"), "x");
        let after = correction_text(&format!("a{c}"), "x");
        // Idempotent in every shape.
        for t in [&alone, &between, &after] {
            assert_eq!(&correction_text(t, "x"), t, "U+{n:04X} not idempotent");
            assert!(draws_as_written(t), "U+{n:04X}: what is written doesn't draw as written");
        }
        let kind = if c.is_whitespace() {
            assert_eq!((alone.as_str(), between.as_str(), after.as_str()), ("", "a b", "a"), "U+{n:04X} white space");
            assert!(!draws(c));
            spaces += 1;
            None
        } else if draws(c) {
            assert_eq!(between, format!("a{c}b"), "U+{n:04X} kept between letters");
            assert_eq!(after, format!("a{c}"), "U+{n:04X} kept after a letter");
            if alone.is_empty() {
                marks += 1;
                Some('M')
            } else {
                assert_eq!(alone, c.to_string());
                bases += 1;
                Some('B')
            }
        } else {
            assert_eq!((alone.as_str(), between.as_str(), after.as_str()), ("", "ab", "a"), "U+{n:04X} taken out");
            gone += 1;
            None
        };
        if let Some(k) = kind {
            assert!(!ignorable(n), "U+{n:04X}: a default-ignorable code point is kept");
            assert!(!c.is_control(), "U+{n:04X}: a control character is kept");
            assert!(!private_use(n) && !noncharacter(n), "U+{n:04X}: private use or a noncharacter is kept");
            assert!(!NAMED.contains(&n), "U+{n:04X}: a named blank or placeholder is kept");
            // Every kept character has a direction the rule judges.
            assert_ne!(direction(c), Direction::Other, "U+{n:04X}: a kept character of a bidi class no rule judges");
            let _ = writeln!(kept_lines, "{n:X} {k} {:?} {}", direction(c), script_name(c).unwrap_or("-"));
            let e = per_block.entry(block(n)).or_default();
            if k == 'M' { e.1 += 1 } else { e.0 += 1 }
        }
    }
    println!("kept {bases} bases and {marks} marks; {spaces} white space made a space; {gone} taken out");
    for (b, (base, mark)) in &per_block {
        println!("  {b}: {base} bases, {mark} marks");
    }
    // The table's own totals (crates/names/draws_table.py on Unicode 16.0.0: 152,288 and 2,237);
    // the white space is the 25 code points of `White_Space`.
    assert_eq!((bases, marks, spaces), (152_288, 2_237, 25));
    if let Ok(path) = std::env::var("PROOF_CLEAN_OUT") {
        std::fs::write(path, kept_lines).unwrap();
    }
}

#[test]
fn marks_sit_on_a_character_and_at_most_two_on_one() {
    let acute = '\u{301}';
    assert_eq!(MAX_MARKS, 2);
    // A stack of the same mark keeps one (a second would only draw over it); of two different, two.
    assert_eq!(correction_text(&format!("e{}", acute.to_string().repeat(40)), "x"), format!("e{acute}"));
    assert_eq!(correction_text("e\u{301}\u{300}\u{301}\u{300}", "x"), "e\u{301}\u{300}");
    assert_eq!(correction_text("e\u{323}\u{302}\u{301}", "x"), "e\u{323}\u{302}");
    assert_eq!(correction_text(&format!("{acute}e"), "x"), "e");
    assert_eq!(correction_text(&format!("a {acute}b"), "x"), "a b");
    // A mark after something taken out sits on the character before that.
    assert_eq!(correction_text(&format!("e\u{200b}{acute}"), "x"), format!("e{acute}"));
    assert!(!draws_as_written(&format!("e{acute}{acute}{acute}")));
    assert!(!draws_as_written(&format!("{acute}e")));
    assert!(!draws_as_written(&format!("e{acute}{acute}")));
    assert!(!draws_as_written("a\u{a0}b") && !draws_as_written("a\tb"));
    assert!(draws_as_written("e\u{323}\u{302} a  b"));
}

#[test]
fn white_space_is_one_plain_space_and_the_ends_follow_the_replaced_words() {
    for t in ["a\tb", "a\nb", "a\r\nb", "a\u{2028}b", "a\u{2029}b", "a\u{85}b", "a\u{a0}b", "a\u{3000}b", "a   \u{2009} b", "a \u{200b} b"] {
        assert_eq!(correction_text(t, "x"), "a b", "{t:?}");
    }
    assert_eq!(correction_text("  the  ", "teh"), "the");
    assert_eq!(correction_text("  the  ", " teh"), " the");
    assert_eq!(correction_text("  the  ", "teh "), "the ");
    assert_eq!(correction_text("the", " teh "), "the");
    assert_eq!(correction_text("   ", "  "), " ");
    assert_eq!(correction_text("   ", "x"), "");
    // Words that are one space alone, only where the replaced words have white space at both ends.
    assert_eq!(correction_text("  ", "x "), "");
    assert_eq!(correction_text("  ", " x"), "");
    assert_eq!(correction_text("\t", " x "), " ");
    assert_eq!(correction_text("\u{200b}", " "), "");
    // Linear: a long hostile text is read once and comes out bounded by what it holds.
    let long = "a\u{fe0f}\u{200d} \u{301}\u{301}\u{301}\t".repeat(200_000);
    let out = correction_text(&long, "x");
    assert_eq!(out, vec!["a"; 200_000].join(" "));
}

/// Every scalar value as the middle of the new words of a real correction: the gate refuses it
/// with a reason, or asks with the new words the cleaned text, all of whose characters draw, and
/// a yes writes exactly that.
#[test]
fn every_scalar_through_the_gate_is_cleaned_or_refused() {
    let session = || {
        let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
        s.mailbox.signatures.clear();
        s.prefs.proof.dictionary_dir = "/nonexistent/clean-every".into();
        s.prefs.proof.check_spelling = false;
        s.run("mail.new", &json!({"subject": "Studio"})).unwrap();
        s.run("compose.set", &json!({"body": "Alpha teh beta"})).unwrap();
        if let Some(c) = s.compose.as_mut() {
            c.owner_changed = false;
        }
        s
    };
    let s = session();
    let body = s.doc().unwrap().0.plain();
    let cid = s.compose_id().unwrap();
    let base = json!({
        "expectedText": body, "mailboxOpening": s.openings(), "composeId": cid,
        "expectedSettings": s.proof_settings_for(cid), "from": 6, "to": 9,
    });
    let mut outcomes: BTreeMap<String, usize> = BTreeMap::new();
    let mut cleaned_asked = 0usize;
    for n in 0..=0x10_FFFFu32 {
        let Some(c) = char::from_u32(n) else { continue };
        let with = format!("t{c}e");
        let mut p = base.clone();
        p["text"] = json!(with);
        // Round nine: then its look-alike letters replaced toward the owner's script, in NFC.
        let mut expected = nfc(&correction_text(&with, "teh"));
        while let Some(cleaner) = mailcraft_names::look_alikes_cleaned("Alpha ", "teh", " beta", &expected) {
            expected = nfc(&cleaner);
        }
        match agent::check(&s, "proof.change", &p, &[]) {
            Verdict::Ask(class, what) => {
                assert_eq!(class, Class::Settings, "U+{n:04X}");
                let shown = Shown::new(&s, "proof.change", &p, &what).unwrap();
                let q = shown.correction().unwrap();
                assert_eq!(q.new, expected, "U+{n:04X}");
                assert!(q.new.chars().all(|c| c == ' ' || draws(c)), "U+{n:04X}: a field holds what doesn't draw");
                assert!(!q.new.chars().any(|c| ignorable(u32::from(c)) || c.is_control() || private_use(u32::from(c))));
                if q.new != with {
                    cleaned_asked += 1;
                }
                // A yes, now and then (it is the costly part): it writes exactly the new words.
                if n % 4099 == 0 || q.new != with && n % 97 == 0 {
                    let mut twin = session();
                    twin.agent = Some(vec![Class::Settings]);
                    twin.run("proof.change", &p).unwrap();
                    assert_eq!(twin.doc().unwrap().0.plain(), format!("Alpha {} beta", q.new), "U+{n:04X}");
                }
                *outcomes.entry("asked".into()).or_default() += 1;
            }
            Verdict::Refuse(why) => {
                let reason = ["more than one script", "right-to-left", "whole characters", "read the same", "would change nothing"]
                    .into_iter()
                    .find(|r| why.contains(r))
                    .unwrap_or_else(|| panic!("U+{n:04X}: an unexpected refusal: {why}"));
                *outcomes.entry(reason.into()).or_default() += 1;
            }
            Verdict::Run => panic!("U+{n:04X}: ran ungranted"),
        }
    }
    println!("{outcomes:?}; asked with the words cleaned: {cleaned_asked}");
    assert!(outcomes.get("asked").copied().unwrap_or(0) > 150_000);
    assert!(cleaned_asked > 900_000, "{cleaned_asked}");
}

#[test]
fn bidi_classes_and_units_are_judged_as_the_rules_say() {
    use mailcraft_names::{BidiClass, bidi_class, is_address};
    assert_eq!(direction('a'), Direction::LeftToRight);
    assert_eq!(direction('1'), Direction::LeftToRight);
    assert_eq!(direction('\u{5d0}'), Direction::RightToLeft);
    assert_eq!(direction(':'), Direction::Neutral);
    assert_eq!(direction('\u{202e}'), Direction::Other);
    for (c, k) in [
        ('a', BidiClass::L),
        ('1', BidiClass::EN),
        ('\u{6f1}', BidiClass::EN),
        ('\u{5d0}', BidiClass::R),
        ('\u{627}', BidiClass::AL),
        ('\u{661}', BidiClass::AN),
        ('-', BidiClass::Neutral),
        ('\u{2067}', BidiClass::Other),
    ] {
        assert_eq!(bidi_class(c), k, "{}", c.escape_unicode());
    }
    assert_eq!(script_name('a'), Some("Latin"));
    assert_eq!(script_name('1'), None);
    assert_eq!(script_name('\u{2c9f}'), Some("Coptic"));
    // Units of a paragraph as it stands (the gate passes those, never the words put in alone).
    for w in [
        "ex\u{430}mple",
        "\u{2c9f}k",
        "10\u{966}0",
        "0\u{ff11}23",
        "examp\u{217c}e",
        "\u{3bc}s",
        "a\u{11d45}",
        "\u{1d41e}xample",
        "10\u{391}",
        "7\u{41e}",
        "1\u{3bf}",
        "www.5\u{3bc}s.example",
        "\u{3bc}m",
        "k\u{3a9}",
        "5\u{3b7}",
        "831\u{3bc}o",
        "62\u{3bc}",
        "D639\u{3c0}9",
        "A1624\u{3a9}",
        "t537\u{3bc}m",
        "10\u{3a9}x",
        "10\u{3bc}q",
    ] {
        assert!(mixed_script(w), "{}", w.escape_unicode());
    }
    for w in [
        "example",
        "10\u{3a9}",
        "7k\u{3a9}",
        "2\u{3c0}",
        "5\u{3bc}m",
        "\u{6771}\u{4eac}\u{30bf}\u{30ef}\u{30fc}",
        "T\u{30b7}\u{30e3}\u{30c4}",
        "Kim\u{c785}\u{b2c8}\u{b2e4}",
        "\u{966}\u{967}",
        "1234",
        "\u{3a9}",
        "5\u{b5}m",
    ] {
        assert!(!mixed_script(w), "{}", w.escape_unicode());
    }
    for t in ["example.org", "ana@x", "www.5\u{b5}s.example"] {
        assert!(is_address(t), "{t}");
    }
    for t in ["4.7k\u{3a9}", "end.", "e.", "1.5"] {
        assert!(!is_address(t), "{t}");
    }
    // Every kept letter of a script drawn like Latin, after a digit, mixes (sec B2's 1,224), but
    // for the three units.
    for n in 0x370..=0x52Fu32 {
        let Some(c) = char::from_u32(n) else { continue };
        if c.is_alphabetic() && draws(c) && script_name(c).is_some() && !matches!(c, '\u{3a9}' | '\u{3c0}' | '\u{3bc}') {
            assert!(mixed_script(&format!("1{c}")), "U+{n:04X}");
        }
    }
}
