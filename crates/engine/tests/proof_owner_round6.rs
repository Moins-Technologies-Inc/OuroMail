// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round six: invariant R. Every rule about scripts and direction is judged on the editor's
//! paragraph as it will stand after the change (and as it stands), never on the words put in or
//! replaced alone. Written against the API rounds five and six share, so that each test fails by
//! assertion on round five's bytes: the round-5 reviews' findings (a look-alike letter put inside a
//! word or an address, digits with one Greek or Cyrillic letter, a neutral for a neutral in a line
//! that holds right-to-left text, an override already in the line, the micro sign, a base direction
//! flipped), and what stays asked.
//!
//! The text here is synthetic; signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use serde_json::{Value, json};

const ID: &str = "proof.change";

fn signature(body: &str) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round6".into();
    s.prefs.proof.check_spelling = false;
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

/// Replacing the `nth` place of `word` in `body` with `with`: the new words when asked (checked as
/// written by a yes), the refusal otherwise.
fn outcome(body: &str, word: &str, nth: usize, with: &str) -> Result<String, String> {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let byte = body.match_indices(word).nth(nth).unwrap().0;
    let from = body[..byte].chars().count();
    let to = from + word.chars().count();
    let p = named(&s, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let new = Shown::new(&s, ID, &p, &what).unwrap().correction().unwrap().new.clone();
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            let answer = twin.run(ID, &p).unwrap();
            let want: String = body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect();
            assert_eq!(text(&twin), want, "shown is written");
            // SEC L4: the agent is told whether its words were cleaned, not its own text as written.
            assert!(answer.get("changed").is_none(), "{answer}");
            assert_eq!(answer["cleaned"], json!(new != with));
            Ok(new)
        }
        Verdict::Refuse(why) => Err(why),
        Verdict::Run => panic!("ran"),
    }
}

fn refused(body: &str, word: &str, with: &str, reason: &str) {
    match outcome(body, word, 0, with) {
        Err(why) => assert!(refusal_is(&why, reason), "{body:?} {:?}: {why}", with.escape_unicode().to_string()),
        Ok(new) => {
            assert!(
                reason == "more than one script" && only_look_alikes_replaced(with, &new),
                "{body:?}: {:?} asked: {new:?}",
                with.escape_unicode().to_string()
            )
        }
    }
}

/// Round nine: whether `new`, the words the owner was asked about, are the agent's words `with`
/// with each look-alike letter replaced by the ASCII letter or digit it is drawn like and nothing
/// else changed, so that no look-alike is left in them (the owner reads the line that says so;
/// each case's exact outcome is in proof_owner_round9.rs).
fn only_look_alikes_replaced(with: &str, new: &str) -> bool {
    if new.chars().any(|c| matches!(c, '\u{2010}' | '\u{2011}' | '\u{2032}' | '\u{201b}' | '\u{ff07}' | '\u{ff3f}')) {
        return false;
    }

    new != with
        && new.chars().count() == with.chars().count()
        && with.chars().zip(new.chars()).all(|(w, n)| w == n || mailcraft_names::look_alike(w) == Some(n))
        && !new.chars().any(|c| mailcraft_names::look_alike(c).is_some())
}

/// Round nine: a look-alike of the owner's own letters in an agent's words is replaced with them,
/// and the correction is then nothing to approve; one that would leave a token of two scripts is
/// refused as before. Either way the agent is refused, and nothing is asked or written (each
/// case's exact outcome is in proof_owner_round9.rs).
fn refusal_is(why: &str, reason: &str) -> bool {
    why.contains(reason) || (reason == "more than one script" && why.contains("look-alike letters from another script in `text` are replaced"))
}

const SCRIPT: &str = "more than one script";
const DIRECTION: &str = "right-to-left";

#[test]
fn a_look_alike_letter_put_inside_a_word_or_an_address_is_refused() {
    // SEC f1 / B1: the range is one letter; the word or address it leaves mixes scripts.
    refused("see example.org now", "a", "\u{430}", SCRIPT);
    refused("pay paypal.com now", "o", "\u{3bf}", SCRIPT);
    refused("IBAN DE89 3704", "E", "\u{415}", SCRIPT);
    refused("contact us", "u", "\u{3bc}", SCRIPT);
    refused("mail ana@example.org", "ana", "\u{430}na", SCRIPT);
    refused("see exam-ple.org", "-", "-\u{430}-", SCRIPT);
    // The word was mixed before: the agent can't edit inside it either, not even to mend it.
    refused("a w\u{3bf}rld b", "w", "W", SCRIPT);
    refused("a w\u{3bf}rld b", "\u{3bf}", "o", SCRIPT);
    // A whole word or address in one script, and a word beside another, are asked.
    assert_eq!(outcome("see example.org now", "example", 0, "sample"), Ok("sample".into()));
    // Round ten (D-words), narrowed by the owner's decision 12 (round thirteen): `сор` is made only of
    // look-alikes of everyday Latin letters, so it is refused; `мир` (whose `м` and `и` are none) and
    // `привет` are asked.
    assert!(outcome("a word b", "word", 0, "\u{441}\u{43e}\u{440}").is_err_and(|why| why.contains(SCRIPT)));
    assert_eq!(outcome("a word b", "word", 0, "\u{43c}\u{438}\u{440}"), Ok("\u{43c}\u{438}\u{440}".into()));
    assert_eq!(outcome("a word b", "word", 0, "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}"), Ok("\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}".into()));
    // Round 8 judges every whitespace-separated token whole (`IT/отдел` is intentionally refused,
    // asserted in `proof_owner_round8.rs`); whitespace separates tokens of different scripts.
    assert_eq!(outcome("IT / \u{43e}\u{442}\u{434}\u{435}\u{43b} ok", "IT", 0, "HR"), Ok("HR".into()));
}

#[test]
fn digits_with_one_greek_or_cyrillic_letter_are_refused() {
    // SEC f2 / B2 (round 4's behaviour back): ASCII digits are Latin beside a letter.
    for with in ["10\u{391}", "5\u{39a}", "100\u{39c}", "2\u{39f}", "1\u{399}", "10\u{3bf}", "10\u{3bd}", "7\u{41e}", "12\u{412}"] {
        refused("val 10A ok", "10A", with, SCRIPT);
    }
    // A Greek letter that no Latin letter looks like, right after a number or a unit prefix.
    for (body, word, with) in
        [("a 10R b", "10R", "10\u{3a9}"), ("a 4.7kR b", "R", "\u{3a9}"), ("a 2pi b", "2pi", "2\u{3c0}"), ("a 5um b", "u", "\u{3bc}")]
    {
        let new = outcome(body, word, 0, with).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert_eq!(new, with);
    }
    // Judged on the result: the number before the unit counts even when it isn't in `text`,
    // and a space parts them.
    refused("R is 4.7 kOhm", "Ohm", "\u{3a9}", SCRIPT);
    refused("a 5 um b", "u", "\u{3bc}", SCRIPT);
    refused("see www.5us.example", "u", "\u{3bc}", SCRIPT);
    // The unit is a word of its own: digits, at most one prefix, Ω or π; or μ and one unit letter
    // (the round-5 security reviewer's generator, on the first round-6 bytes).
    refused("IBAN DE89", "E8", "639\u{3c0}", SCRIPT);
    refused("to John", "t", "831\u{3bc}", SCRIPT);
    refused("a 10 b", "10", "62\u{3bc}", SCRIPT);
    refused("ref A10B", "0B", "624\u{3a9}", SCRIPT);
    // Greek ordinals written by an agent are refused (the accepted cost).
    refused("\u{3c4}\u{3bf} 5o \u{3ba}", "5o", "5\u{3b7}", SCRIPT);
}

#[test]
fn in_a_paragraph_with_right_to_left_text_only_rtl_words_for_rtl_words_are_asked() {
    // SEC f3, CORR B1 (a): a neutral for a neutral reorders a number for recipients.
    refused("\u{5d8}\u{5dc} 03-555-1234", "-", "\u{2013}", DIRECTION);
    refused("\u{5d8}\u{5dc} 03-555-1234", "-", "~", DIRECTION);
    refused("Office \u{5e9}\u{5dc}\u{5d5}\u{5dd} 03-555-1234", "-", "\u{2013}", DIRECTION);
    refused("\u{5d8}\u{5dc}\u{5f3} 03-555-1234 Office", "-", "\u{2011}", DIRECTION);
    // CORR B1 (b): a strong for a neutral, or a Latin word removed.
    refused("Box \u{5e7}\u{5d8}\u{5df} 10x20 cm", "x", "\u{d7}", DIRECTION);
    refused("Open \u{645}\u{641}\u{62a}\u{648}\u{62d} 9 to 17", "to", "\u{2013}", DIRECTION);
    // SEC f4, CORR B1 (c): a direction control already in the line.
    refused("Ref \u{202e}x ok", "x", "1234", DIRECTION);
    refused("Ref \u{2067}x ok", "x", "1234", DIRECTION);
    refused("Ref \u{202e}code teh\u{202c} end", "teh", "1234", DIRECTION);
    // SEC f6: deleting the left-to-right words flips the base direction.
    refused("Hi \u{5e9}\u{5dc}\u{5d5}\u{5dd} 123 \u{5d1}", "Hi", "", DIRECTION);
    // A digit, punctuation or a Latin word in a right-to-left paragraph: the owner's.
    refused("\u{5e9}\u{5dc}\u{5d5}\u{5dd} 12 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "12", "13", DIRECTION);
    refused("\u{5e9}\u{5dc}\u{5d5}\u{5dd}, \u{5e2}\u{5d5}\u{5dc}\u{5dd}", ",", ".", DIRECTION);
    // Decision 20 supersedes round fourteen: putting the owner's geresh right is asked.
    assert_eq!(outcome("\u{5e8}\u{5d7}\u{5f3} \u{5d4}\u{5e8}\u{5e6}\u{5dc} 5", "\u{5f3}", 0, "'"), Ok("'".into()));
    // Right-to-left words for right-to-left words of the same kind are asked, digits or not.
    assert_eq!(
        outcome(
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 03-555 \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
            "\u{5e2}\u{5d5}\u{5dc}\u{5dd}",
            0,
            "\u{5e2}\u{5d5}\u{5dc}\u{5de}"
        ),
        Ok("\u{5e2}\u{5d5}\u{5dc}\u{5de}".into())
    );
    assert_eq!(
        outcome("\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{643}", "\u{628}\u{643}", 0, "\u{628}\u{643}\u{645}"),
        Ok("\u{628}\u{643}\u{645}".into())
    );
    // A Latin word, or a deletion, in a right-to-left paragraph; right-to-left words where the line
    // holds a direction control; edge spaces dropped.
    refused("\u{5e9}\u{5dc}\u{5d5}\u{5dd} Office", "Office", "Offices", DIRECTION);
    refused("Hi \u{5e9}\u{5dc}\u{5d5}\u{5dd} 12", "\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "", DIRECTION);
    refused(
        "\u{202e}\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        "\u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        "\u{5e2}\u{5d5}\u{5dc}\u{5de}",
        DIRECTION,
    );
    refused("\u{5e9}\u{5dc}\u{5d5}\u{5dd} 12 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5e9}\u{5dc}\u{5d5}\u{5dd} ", "\u{5d1}\u{5d9}\u{5ea}", DIRECTION);
    // Not across kinds (a Hebrew word for an Arabic one changes how digits after it are read).
    refused(
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{645}\u{631}\u{62d}\u{628}\u{627} 12-34",
        "\u{645}\u{631}\u{62d}\u{628}\u{627}",
        "\u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        DIRECTION,
    );
    refused("\u{645}\u{631}\u{62d}\u{628}\u{627} 12", "\u{645}\u{631}\u{62d}\u{628}\u{627}", "\u{5e9}\u{5dc}\u{5d5}\u{5dd}", DIRECTION);
}

#[test]
fn the_paragraph_is_the_editors_line_and_a_paragraph_separator_inside_it_doesnt_part_it() {
    // CORR l1 / c5m07: another line doesn't count; U+2029 inside the line does not part it (one
    // HTML block for recipients), so Hebrew after it makes the line right-to-left text.
    assert_eq!(outcome("Alpha teh\n\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "teh", 0, "the"), Ok("the".into()));
    refused("Alpha teh\u{2029}\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "teh", "the", DIRECTION);
}

#[test]
fn a_paragraph_without_right_to_left_text_or_a_control_is_asked_whatever_the_change() {
    // The owner's decision (core-fix6b): no guard for a reader forcing right-to-left layout.
    assert_eq!(outcome("Tel 03-555-1234", "-", 0, "\u{2013}"), Ok("\u{2013}".into()));
    assert_eq!(outcome("Account: 1234", ":", 0, ";"), Ok(";".into()));
    assert_eq!(outcome("Best regards, Dana", "regards", 0, "wishes"), Ok("wishes".into()));
    assert_eq!(outcome("03-555-1234 Office", "-", 0, "\u{2013}"), Ok("\u{2013}".into()));
    assert_eq!(outcome("teh 12 apples", "teh", 0, "the"), Ok("the".into()));
    assert_eq!(outcome("Best regards", "regards", 0, "regards,"), Ok("regards,".into()));
    assert_eq!(outcome("Thanks.", ".", 0, "!"), Ok("!".into()));
    // A control anywhere in the line keeps the paragraph under the right-to-left rule.
    refused("Ref \u{200e}x ok", "ok", "fine", DIRECTION);
}

#[test]
fn a_hangul_and_latin_word_is_asked() {
    // CORR l1 / c5m09: UTS #39's Latin with Han and Hangul.
    assert_eq!(outcome("a Kim b", "Kim", 0, "Kim\u{c785}\u{b2c8}\u{b2e4}"), Ok("Kim\u{c785}\u{b2c8}\u{b2e4}".into()));
    assert_eq!(
        outcome("a word b", "word", 0, "\u{6771}\u{4eac}\u{30bf}\u{30ef}\u{30fc}2024"),
        Ok("\u{6771}\u{4eac}\u{30bf}\u{30ef}\u{30fc}2024".into())
    );
}

#[test]
fn the_micro_sign_for_greek_mu_is_no_change() {
    // SEC f5 / M1.
    let why = outcome("size 5\u{b5}m ok", "5\u{b5}m", 0, "5\u{3bc}m").expect_err("same letter");
    assert!(why.contains("would change nothing"), "{why}");
}

#[test]
fn the_owner_reads_a_tidied_note_only_when_something_was_taken_out() {
    // CORR m1: NFC alone draws the same and gets no line; something taken out gets one.
    let s = signature("a Cafe b");
    let p = named(&s, 2, 6, "Cafe\u{301}");
    let Verdict::Ask(_, what) = agent::check(&s, ID, &p, &[]) else { panic!() };
    let q = Shown::new(&s, ID, &p, &what).unwrap().correction().unwrap().clone();
    assert!(!q.render().contains("tidied") && !q.render().contains("cleaned"), "{}", q.render());
    let p = named(&s, 2, 6, "Caf\u{200b}\u{e9}");
    let Verdict::Ask(_, what) = agent::check(&s, ID, &p, &[]) else { panic!() };
    let q = Shown::new(&s, ID, &p, &what).unwrap().correction().unwrap().clone();
    assert!(q.render().contains("The agent's text was tidied"), "{}", q.render());
}

#[test]
fn u_fe0f_in_the_words_replaced_only_after_a_symbol_drawn_as_text() {
    // SEC L1: Emoji but not Emoji_Presentation, less digits, `#` and `*`.
    assert_eq!(outcome("Call \u{260e}\u{fe0f} now", "\u{260e}\u{fe0f}", 0, "\u{1f4de}"), Ok("\u{1f4de}".into()));
    for (body, word) in [("Code 1\u{fe0f} ok", "1\u{fe0f}"), ("Hi \u{1f600}\u{fe0f} ok", "\u{1f600}\u{fe0f}"), ("Tag #\u{fe0f} ok", "#\u{fe0f}")] {
        let why = outcome(body, word, 0, "x").expect_err(body);
        assert!(why.contains("as it is written"), "{body}: {why}");
    }
}

#[test]
fn the_rule_costs_time_in_proportion_to_the_line() {
    // The editors' largest line (10,000 characters, the correctness reviewer's cap): one pass.
    for (label, unit) in [
        ("Hebrew", "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd} "),
        ("Latin", "Hello world "),
        ("mixed", "\u{5e9}\u{5dc}\u{5d5}\u{5dd} Hello 123 "),
    ] {
        let mut ms = Vec::new();
        for n in [1_000usize, 10_000] {
            let body = unit.repeat(n / unit.chars().count());
            let s = signature(&body);
            let p = named(&s, 5, 9, "\u{5d8}\u{5d5}\u{5d1}");
            let t0 = std::time::Instant::now();
            for _ in 0..10 {
                let _ = agent::check(&s, ID, &p, &[]);
            }
            ms.push(t0.elapsed().as_secs_f64() * 100.0);
        }
        println!("R6 cost {label}: 1,000 chars {:.3} ms, 10,000 chars {:.3} ms a check", ms[0], ms[1]);
        assert!(ms[1] < 2_000.0, "{label}: {ms:?}");
    }
}
