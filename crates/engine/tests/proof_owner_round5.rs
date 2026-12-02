// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round five of the owner's question about an agent's correction (`proof.change`), through the
//! API rounds four and five share, so that each test fails by assertion on round four's bytes:
//! words that would be read in another order by recipients (right-to-left characters among
//! left-to-right text) are refused; the words put in are in NFC; more blanks and marks a letter
//! already carries are taken out; a word mixing scripts is refused, a number with a Greek unit
//! is not; an emoji's colour selector in the words replaced is shown; Burmese, pointed Hebrew and
//! Devanagari keep the marks their words need; the agent-side count is the count of what is
//! written; and the owner's own routes write what he sends.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use serde_json::{Value, json};

const ID: &str = "proof.change";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round5".into();
    s.prefs.proof.check_spelling = false;
    s.prefs.proof.check_grammar = true;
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

fn text(s: &Session) -> String {
    s.doc().unwrap().0.plain()
}

fn named(s: &Session, from: usize, to: usize, with: &str) -> Value {
    let cid = s.compose_id().unwrap();
    json!({
        "expectedText": text(s), "mailboxOpening": s.openings(), "composeId": cid,
        "expectedSettings": s.proof_settings_for(cid), "from": from, "to": to, "text": with,
    })
}

fn at(body: &str, word: &str) -> usize {
    body[..body.find(word).unwrap()].chars().count()
}

/// The outcome of replacing `word` (its first place in `body`) with `with`: the new words when
/// asked (checked as written by a yes), the refusal otherwise.
fn outcome(body: &str, word: &str, with: &str) -> Result<String, String> {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let from = at(body, word);
    let to = from + word.chars().count();
    let p = named(&s, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let shown = Shown::new(&s, ID, &p, &what).unwrap();
            let new = shown.correction().unwrap().new.clone();
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            twin.run(ID, &p).unwrap();
            let want: String = body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect();
            assert_eq!(text(&twin), want, "shown is written");
            Ok(new)
        }
        Verdict::Refuse(why) => Err(why),
        Verdict::Run => panic!("ran"),
    }
}

/// Round nine: a look-alike of the owner's own letters in an agent's words is replaced with them,
/// and the correction is then nothing to approve; one that would leave a token of two scripts is
/// refused as before. Either way the agent is refused, and nothing is asked or written (each
/// case's exact outcome is in proof_owner_round9.rs).
fn refusal_is(why: &str, reason: &str) -> bool {
    why.contains(reason) || (reason == "more than one script" && why.contains("look-alike letters from another script in `text` are replaced"))
}

fn esc(t: &str) -> String {
    t.escape_unicode().to_string()
}

#[test]
fn words_that_recipients_would_read_in_another_order_are_refused() {
    // SEC B1: a Hebrew sign drawn like Latin punctuation, among Latin text and numbers.
    for (body, word, with) in [
        ("Account: 1234 5678", ":", "\u{5c3}"),
        ("IBAN DE89 3704 0044 0532", "3704 0044", "3704\u{5c3} 0044"),
        ("Call 555 0100 today", "555 0100", "\u{5c3} 555 0100"),
        ("Tel 555-1234", "-", "\u{5be}"),
        ("a*b", "*", "\u{66d}"),
        ("Box x", "x", "\u{5d0}"),
        ("Call 0100", "0100", "\u{661}\u{662}"),
    ] {
        let why = outcome(body, word, with).expect_err(&esc(with));
        assert!(why.contains("right-to-left") && why.contains("owner's to correct"), "{}: {why}", esc(with));
    }
    // Round fourteen (SEC-13 F3): the geresh is drawn as an apostrophe, so for the owner's `'` it
    // reads the same, refused before the direction rule.
    let why = outcome("it's", "'", "\u{5f3}").expect_err("geresh");
    assert!(why.contains("read the same"), "{why}");
    // The words replaced mixing directions can't be shown in the order recipients see.
    let why = outcome("abc \u{5d0}\u{5d1}\u{5d2} def", "c \u{5d0}", "x").expect_err("old mixes");
    assert!(why.contains("right-to-left"), "{why}");
    // The words replaced alone mixing (the words put in run as the rest of the line).
    let why = outcome("1 \u{5d0}\u{5d1}", "1 \u{5d0}", "\u{5d1}").expect_err("only the old words mix");
    assert!(why.contains("right-to-left"), "{why}");
    // Another paragraph doesn't count: a Latin correction above a Hebrew line is asked.
    assert_eq!(outcome("Alpha teh\n\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "teh", "the"), Ok("the".into()));
    assert_eq!(outcome("\u{5e9}\u{5dc}\u{5d5}\u{5dd}\nAlpha teh", "teh", "the"), Ok("the".into()));
    // A correction inside wholly right-to-left text, in right-to-left words, is asked.
    assert_eq!(
        outcome("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5e2}\u{5d5}\u{5dc}\u{5de}"),
        Ok("\u{5e2}\u{5d5}\u{5dc}\u{5de}".into())
    );
    assert_eq!(
        outcome("\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{643}", "\u{628}\u{643}", "\u{628}\u{643}\u{645}"),
        Ok("\u{628}\u{643}\u{645}".into())
    );
    // Neutral words in a right-to-left line, and Latin words in a Latin line, are asked.
    // (Round 6, invariant R: a neutral for a neutral in a right-to-left paragraph is refused.)
    assert!(outcome("\u{5e9}\u{5dc}\u{5d5}\u{5dd}, \u{5e2}\u{5d5}\u{5dc}\u{5dd}", ",", ".").is_err());
    assert_eq!(outcome("Account: 1234", ":", ";"), Ok(";".into()));
}

#[test]
fn the_words_put_in_are_in_nfc() {
    // SEC M1: two encodings of the same visible text become one string.
    assert_eq!(outcome("a Cafe b", "Cafe", "Cafe\u{301}"), Ok("Caf\u{e9}".into()));
    assert_eq!(outcome("a xo b", "xo", "o\u{31b}\u{309}"), outcome("a xo b", "xo", "o\u{309}\u{31b}"));
    assert_eq!(outcome("a x b", "x", "\u{37e}"), Ok(";".into()));
    assert_eq!(outcome("a x b", "x", "5 \u{212a}m"), Ok("5 Km".into()));
    // Equal to the words already there, compared in NFC: nothing to approve.
    let why = outcome("a Cafe\u{301} b", "Cafe\u{301}", "Caf\u{e9}").expect_err("same in NFC");
    assert!(why.contains("would change nothing"), "{why}");
}

#[test]
fn blanks_and_marks_a_letter_already_carries_are_taken_out() {
    // SEC m2: blank-drawing letters and fillers.
    for odd in ["\u{13441}", "\u{13442}", "\u{a8f9}", "\u{303f}", "\u{11f48}"] {
        assert_eq!(outcome("a teh b", "teh", &format!("th{odd}e")), Ok("the".into()), "{}", esc(odd));
    }
    // SEC l1: a mark the precomposed letter already holds, the same mark by another code point,
    // a second dot over i: taken out (the same pixels or none, never kept).
    assert_eq!(outcome("a Cafe b", "Cafe", "Caf\u{e9}\u{301}"), Ok("Caf\u{e9}".into()));
    assert_eq!(outcome("a Gruss b", "Gruss", "Gr\u{fc}\u{308}ss"), Ok("Gr\u{fc}ss".into()));
    assert_eq!(outcome("a likes b", "likes", "li\u{307}ke"), Ok("like".into()));
    assert_eq!(outcome("a Cafe b", "Cafe", "Cafe\u{301}\u{341}"), Ok("Caf\u{e9}".into()));
}

#[test]
fn a_word_that_mixes_scripts_is_refused_and_a_number_with_a_greek_unit_is_not() {
    // SEC m3, m1: Coptic, Lisu, a Roman numeral letter, another script's zero, a Gondi virama.
    for (body, word, with) in [
        ("say ok now", "ok", "\u{2c9f}k"),
        ("pay PAYPAL now", "PAYPAL", "PAY\u{a4d1}AL"),
        ("see www.example.org", "example", "examp\u{217c}e"),
        ("pay 1000 now", "1000", "10\u{966}0"),
        ("pay 1000 now", "1000", "100\u{9e6}"),
        ("pay 1000 now", "1000", "1\u{1040}00"),
        ("an a b", "a", "a\u{11d45}"),
        ("a word", "word", "w\u{3bf}rd"),
        ("see example", "example", "ex\u{430}mple"),
        ("contact us", "us", "\u{3bc}s"),
        ("see example", "example", "\u{ff45}xample"),
    ] {
        let why = outcome(body, word, with).expect_err(&esc(with));
        assert!(refusal_is(&why, "more than one script"), "{}: {why}", esc(with));
    }
    // CORR N1: a number with a Greek unit or constant is asked.
    for (body, word, with) in
        [("a 10R b", "10R", "10\u{3a9}"), ("a 4.7kR b", "7kR", "7k\u{3a9}"), ("a 2pi b", "2pi", "2\u{3c0}"), ("a 5um b", "5um", "5\u{3bc}m")]
    {
        assert_eq!(outcome(body, word, with), Ok(with.to_string()));
    }
    // Japanese mixes Han, Hiragana and Katakana in a word, and Latin with them.
    for with in ["\u{6771}\u{4eac}\u{30bf}\u{30ef}\u{30fc}", "\u{98df}\u{3079}\u{308b}", "T\u{30b7}\u{30e3}\u{30c4}"] {
        assert_eq!(outcome("a word b", "word", with), Ok(with.to_string()));
    }
}

#[test]
fn an_emojis_colour_selector_in_the_words_replaced_is_shown() {
    // CORR N1: an emoji with U+FE0F in the old words is asked about, shown as it is.
    assert_eq!(outcome("Call \u{260e}\u{fe0f} now", "\u{260e}\u{fe0f}", "\u{1f4de}"), Ok("\u{1f4de}".into()));
    assert_eq!(outcome("Done \u{2714}\u{fe0f} ok", "Done \u{2714}\u{fe0f}", "Done"), Ok("Done".into()));
    // A joiner, or a selector after a letter, in the old words stays refused.
    for body in ["Hi \u{1f469}\u{200d}\u{1f4bb} ok", "Hi a\u{fe0f} ok"] {
        let n = body.chars().count();
        let why = outcome(body, &body.chars().skip(3).take(n - 6).collect::<String>(), "x").expect_err(body);
        assert!(why.contains("as it is written"), "{why}");
    }
}

#[test]
fn burmese_pointed_hebrew_and_devanagari_keep_the_marks_their_words_need() {
    // CORR N1: မြို့ (four marks on မ), שָּׁ (three on ש), ज़ों (three on ज).
    for (body, word, with, marks) in [
        ("\u{1000}\u{1014} \u{1019}", "\u{1019}", "\u{1019}\u{103c}\u{102d}\u{102f}\u{1037}", 4),
        ("\u{5e9}\u{5de} \u{5d0}", "\u{5d0}", "\u{5e9}\u{5bc}\u{5c1}\u{5b8}", 3),
        ("\u{915}\u{93e} \u{91c}", "\u{91c}", "\u{91c}\u{93c}\u{94b}\u{902}", 3),
    ] {
        let new = outcome(body, word, with).unwrap_or_else(|e| panic!("{}: {e}", esc(with)));
        assert_eq!(new.chars().count(), marks + 1, "{}", esc(&new));
    }
    // Latin keeps two (here composed into one letter by NFC: ệ).
    assert_eq!(outcome("a teh b", "teh", "e\u{323}\u{302}\u{301}"), Ok("\u{1ec7}".into()));
}

#[test]
fn the_agent_side_count_is_the_count_of_what_is_written() {
    // CORR J4: `describe` counts the cleaned words.
    let s = signature("Alpha teh beta");
    let p = named(&s, 6, 9, "t\u{200d}h\u{fe0f}e");
    assert!(agent::describe(&s, ID, &p).ends_with("with 3 characters (proof.change)"), "{}", agent::describe(&s, ID, &p));
    // CORR L2 / c4m2: a long text that cleans down to the cap is asked.
    let long = format!("x{}", "\u{200b}".repeat(500));
    assert_eq!(outcome("a teh b", "teh", &long), Ok("x".into()));
    let at_cap = format!("{}{}", "y".repeat(80), "\u{fe0f}".repeat(100));
    assert_eq!(outcome("a teh b", "teh", &at_cap), Ok("y".repeat(80)));
}

#[test]
fn the_owners_own_routes_write_what_he_sends() {
    // CORR L2: the owner's window (no agent) writes every shape as sent: a signature, a draft,
    // and a review walk with typed words.
    let shapes = [
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        "Bonjour\u{a0}!",
        "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
        "Wei\u{ad}ter",
        "the     end",
        "\u{5c3}",
        "Cafe\u{301}",
        "\u{2764}\u{fe0f}",
    ];
    for with in shapes {
        // Signature, named range.
        let mut s = signature("Alpha teh beta");
        let p = named(&s, 6, 9, with);
        let answer = s.run(ID, &p).unwrap();
        assert_eq!(text(&s), format!("Alpha {with} beta"), "signature {}", esc(with));
        assert!(answer.get("cleaned").is_none());
        // Draft, named range.
        let mut d = base();
        d.run("mail.new", &json!({"subject": "Plan"})).unwrap();
        d.run("compose.set", &json!({"body": "Alpha teh beta"})).unwrap();
        let id = d.compose_id().unwrap();
        let p = json!({"expectedText": text(&d), "mailboxOpening": d.openings(), "composeId": id, "expectedSettings": d.proof_settings_for(id),
                       "from": 6, "to": 9, "text": with});
        d.run(ID, &p).unwrap();
        assert_eq!(text(&d), format!("Alpha {with} beta"), "draft {}", esc(with));
        // A review walk, the owner's typed words.
        let mut w = signature("Alpha teh beta");
        let wid = w.compose_id().unwrap();
        let mut g = json!({"expectedText": text(&w), "mailboxOpening": w.openings(), "composeId": wid,
                           "expectedSettings": w.proof_settings_for(wid), "again": true, "spelling": [],
                           "grammar": [{"start": 6, "end": 9, "kind": "grammar", "suggestions": ["the"]}]});
        assert_eq!(w.run("review.spelling", &g).unwrap()["total"], 1);
        g = json!({"text": with});
        w.run(ID, &g).unwrap();
        assert_eq!(text(&w), format!("Alpha {with} beta"), "walk {}", esc(with));
    }
}
