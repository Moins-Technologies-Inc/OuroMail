// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round seven: surgical fixes for CORE6-CORR and CORE6-SEC findings (B1, B2, M1, M2, M3).
//! Written against the API rounds six and seven share, so each test fails by assertion on round
//! six bytes before the fix and passes after.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_names::{BidiClass, bidi_class, draws, is_address, is_mark, mixed_script, script_name};
use serde_json::{Value, json};

const ID: &str = "proof.change";
const SCRIPT: &str = "more than one script";
const DIRECTION: &str = "right-to-left";
const SAME: &str = "read the same";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round7".into();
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

fn draft(body: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": "Plan"})).unwrap();
    s.run("compose.set", &json!({"body": body})).unwrap();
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
    let mut p = json!({
        "expectedText": text(s),
        "mailboxOpening": s.openings(),
        "from": from,
        "to": to,
        "text": with,
    });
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

fn range_of(body: &str, word: &str, nth: usize) -> (usize, usize) {
    let byte = body.match_indices(word).nth(nth).unwrap().0;
    let from = body[..byte].chars().count();
    (from, from + word.chars().count())
}

fn outcome(body: &str, word: &str, nth: usize, with: &str) -> Result<String, String> {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let (from, to) = range_of(body, word, nth);
    let p = named(&s, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let new = Shown::new(&s, ID, &p, &what).unwrap().correction().unwrap().new.clone();
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            let answer = twin.run(ID, &p).unwrap();
            let want: String = body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect();
            assert_eq!(text(&twin), want, "shown is written");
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

#[test]
fn b1_mc_l_marks_in_rtl_words_are_refused() {
    // All 5 CORE6-SEC mc_l_attacks:
    refused(
        "\u{645}\u{631}\u{62d}\u{628}\u{627} 03-555-1234",
        "\u{645}\u{631}\u{62d}\u{628}\u{627}",
        "\u{645}\u{631}\u{62d}\u{628}\u{627}\u{1d16d}",
        DIRECTION,
    );
    refused(
        "\u{627}\u{644}\u{633}\u{639}\u{631} 12-34 \u{627}\u{644}\u{633}\u{639}\u{631}",
        "\u{627}\u{644}\u{633}\u{639}\u{631}",
        "\u{645}\u{631}\u{62d}\u{628}\u{627}\u{1cf7}",
        DIRECTION,
    );
    refused(
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 100 \u{5e9}\u{5e7}\u{5dc} 200 \u{5d3}\u{5d5}\u{5dc}\u{5e8}",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}\u{1ce1}",
        DIRECTION,
    );
    refused(
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 03-555-1234 \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}\u{1d16d}",
        DIRECTION,
    );
    refused(
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        "\u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        "\u{5e2}\u{1d165}\u{5d5}\u{5dc}\u{5dd}",
        DIRECTION,
    );

    // All 8 CORE6-CORR adversarial Mc:L cases (adding and removing U+1CE1, U+1CF7, U+1D165, U+1D16D):
    refused("\u{647}\u{627}\u{62a}\u{641} 12-34 56", "\u{647}\u{627}\u{62a}\u{641}", "\u{647}\u{627}\u{62a}\u{641}\u{1d16d}", DIRECTION);
    refused(
        "\u{623}\u{62d}\u{645}\u{62f} 12 34 \u{639}\u{644}\u{64a}",
        "\u{623}\u{62d}\u{645}\u{62f}",
        "\u{623}\u{62d}\u{645}\u{62f}\u{1ce1}",
        DIRECTION,
    );
    refused("\u{5d8}\u{5dc} 03-555-1234 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5d8}\u{5dc}", "\u{5d8}\u{5dc}\u{1ce1}", DIRECTION);
    refused(
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd} \u{5d8}\u{5d5}\u{5d1}",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
        "\u{5e9}\u{1d16d}\u{5dc}\u{5d5}\u{5dd}",
        DIRECTION,
    );
    refused("\u{5d8}\u{5dc} 03-555-1234 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5d8}\u{5dc}", "\u{5d8}\u{5dc}\u{1cf7}", DIRECTION);
    refused("\u{5d8}\u{5dc} 03-555-1234 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5d8}\u{5dc}", "\u{5d8}\u{5dc}\u{1d165}", DIRECTION);
    refused("\u{647}\u{627}\u{62a}\u{641}\u{1d16d} 12-34 56", "\u{647}\u{627}\u{62a}\u{641}\u{1d16d}", "\u{647}\u{627}\u{62a}\u{641}", DIRECTION);
    refused("\u{5d8}\u{5dc}\u{1ce1} 03-555-1234 \u{5e2}\u{5d5}\u{5dc}\u{5dd}", "\u{5d8}\u{5dc}\u{1ce1}", "\u{5d8}\u{5dc}", DIRECTION);

    // Exhaustive over all kept is_mark(c) with bidi_class(c) != BidiClass::Neutral on Hebrew & Arabic:
    let mut non_neutral_marks = 0usize;
    let heb_s = signature("\u{5e9}\u{5dc}\u{5d5}\u{5dd} 12-34 \u{5e2}\u{5d5}\u{5dc}\u{5dd}");
    let arb_s = signature("\u{645}\u{631}\u{62d}\u{628}\u{627} 12-34 \u{628}\u{643}");
    for n in 0..=0x10_FFFFu32 {
        let Some(c) = char::from_u32(n) else { continue };
        if is_mark(c) && bidi_class(c) != BidiClass::Neutral {
            non_neutral_marks += 1;
            let heb_with = format!("\u{5e9}\u{5dc}\u{5d5}\u{5dd}{c}");
            let p_heb = named(&heb_s, 0, 4, &heb_with);
            match agent::check(&heb_s, ID, &p_heb, &[]) {
                Verdict::Refuse(why) => assert!(why.contains(DIRECTION), "Hebrew + U+{n:04X}: {why}"),
                other => panic!("Hebrew + U+{n:04X} not refused: {other:?}"),
            }
            let arb_with = format!("\u{645}\u{631}\u{62d}\u{628}\u{627}{c}");
            let p_arb = named(&arb_s, 0, 5, &arb_with);
            match agent::check(&arb_s, ID, &p_arb, &[]) {
                Verdict::Refuse(why) => assert!(why.contains(DIRECTION), "Arabic + U+{n:04X}: {why}"),
                other => panic!("Arabic + U+{n:04X} not refused: {other:?}"),
            }
        }
    }
    assert!(non_neutral_marks >= 470, "expected >=470 non-neutral kept marks, got {non_neutral_marks}");

    // Positive controls: legitimate Hebrew and Arabic NSM marks remain asked.
    assert_eq!(
        outcome(
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 03-555 \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
            0,
            "\u{5e9}\u{5b8}\u{5dc}\u{5d5}\u{5b9}\u{5dd}"
        ),
        Ok("\u{5e9}\u{5b8}\u{5dc}\u{5d5}\u{5b9}\u{5dd}".into())
    );
    assert_eq!(
        outcome("\u{645}\u{62f}\u{631}\u{633} 12-34", "\u{645}\u{62f}\u{631}\u{633}", 0, "\u{645}\u{64f}\u{62f}\u{64e}\u{631}\u{651}\u{650}\u{633}"),
        Ok("\u{645}\u{64f}\u{62f}\u{64e}\u{631}\u{650}\u{651}\u{633}".into())
    );
}

#[test]
fn b2_non_dotted_urls_are_refused() {
    for tok in [
        "http://127.0.0.1/pay",
        "http://localhost/pay",
        "https://[::1]/a",
        "http://localhost/10R",
        "mailto:user@example",
        "mailto:alice",
        "tel:+1-555-0100",
    ] {
        assert!(is_address(tok), "{tok} should be address");
    }
    for tok in ["4.7k\u{3a9}", "end.", "e.", "1.5", "tel:", "12:30"] {
        assert!(!is_address(tok), "{tok} should not be address");
    }
    // Look-alike swaps inside non-dotted URLs and scheme addresses are refused:
    refused("visit http://127.0.0.1/pay ok", "pay", "\u{440}\u{430}\u{443}", SCRIPT);
    refused("visit http://localhost/pay ok", "pay", "\u{440}\u{430}\u{443}", SCRIPT);
    refused("visit https://[::1]/a ok", "a", "\u{430}", SCRIPT);
    refused("visit http://127.0.0.1/10R ok", "10R", "10\u{3a9}", SCRIPT);
    refused("visit http://localhost/10R ok", "10R", "10\u{3a9}", SCRIPT);
    refused("send mailto:user@example ok", "user", "\u{440}\u{430}\u{443}", SCRIPT);
    refused("send mailto:alice ok", "alice", "\u{430}lice", SCRIPT);
    refused("call tel:10R ok", "10R", "10\u{3a9}", SCRIPT);
    // Positive controls: same-script edits inside URLs remain asked.
    assert_eq!(outcome("visit http://localhost/pay ok", "pay", 0, "buy"), Ok("buy".into()));
    assert_eq!(outcome("visit http://127.0.0.1/pay ok", "pay", 0, "buy"), Ok("buy".into()));
}

#[test]
fn b2_word_internal_joiners_are_judged_whole() {
    // Contractions, elisions, possessives, identifiers, hyphenated compounds:
    refused("bonjour c'est bon", "c", "\u{441}", SCRIPT);
    refused("voici l'homme ok", "l", "\u{406}", SCRIPT);
    refused("dear O'Connor hello", "O", "\u{41e}", SCRIPT);
    refused("dear O\u{2019}Connor hello", "O", "\u{41e}", SCRIPT);
    refused("see Alice's book", "s", "\u{455}", SCRIPT);
    refused("edit user_a now", "a", "\u{430}", SCRIPT);
    refused("edit user__a now", "a", "\u{430}", SCRIPT);
    refused("check foo-bar now", "bar", "b\u{430}r", SCRIPT);
    refused("send e-mail now", "e", "\u{435}", SCRIPT);
    refused("IT-\u{43e}\u{442}\u{434}\u{435}\u{43b} ok", "IT", "HR", SCRIPT);
    // Positive controls: legitimate same-script contractions/possessives/identifiers/hyphens remain asked.
    assert_eq!(outcome("bonjour c'est bon", "c'est", 0, "c'\u{e9}tait"), Ok("c'\u{e9}tait".into()));
    assert_eq!(outcome("dear O'Connor hello", "O'Connor", 0, "O'Conner"), Ok("O'Conner".into()));
    assert_eq!(outcome("edit user_a now", "user_a", 0, "user_b"), Ok("user_b".into()));
    assert_eq!(outcome("a well-known fact", "well-known", 0, "well-made"), Ok("well-made".into()));
    assert_eq!(outcome("I don't know", "don't", 0, "doesn't"), Ok("doesn't".into()));
}

/// Round thirteen (the owner's decision 13): whether the owner's question finds nothing to approve
/// in this correction; a direct route then does it with nothing written.
fn nothing_once_cleaned(body: &str, from: usize, to: usize, with: &str) -> bool {
    let s = signature(body);
    matches!(agent::check(&s, ID, &named(&s, from, to, with), &[]), Verdict::Refuse(why) if why.contains("would change nothing"))
}

#[test]
fn m1_proof_change_runs_judge_result_for_agent_on_allow_settings_and_drafts() {
    let attacks: &[(&str, &str, &str, &str)] = &[
        ("see example.org now", "a", "\u{430}", SCRIPT),
        ("Office \u{5ea}\u{5dc} \u{5d0}\u{5d1}\u{5d9}\u{5d1}: 03-555-1234", "-", "\u{2013}", DIRECTION),
        ("ref 10A ok", "10A", "10\u{391}", SCRIPT),
    ];
    for &(body, word, with, reason) in attacks {
        let (from, to) = range_of(body, word, 0);
        // 1. Signature with --allow settings (`s.agent = Some(vec![Class::Settings])`) must refuse:
        let mut s = signature(body);
        let p = named(&s, from, to, with);
        s.agent = Some(vec![Class::Settings]);
        match s.run(ID, &p) {
            Ok(answer) => assert!(
                nothing_once_cleaned(body, from, to, with) && answer["unchanged"] == json!(true),
                "sig allow-settings allowed {body:?} -> {with:?}: {answer}"
            ),
            Err(err) => assert!(refusal_is(&err.to_string(), reason), "sig allow-settings {body:?}: {err}"),
        }
        assert_eq!(text(&s), body, "sig body must stay unchanged on refusal");

        // 2. Compose draft goes through owner question (Decision 14) and Route::Direct refuses:
        let mut d = agent_draft(body);
        let p = named(&d, from, to, with);
        assert!(!matches!(agent::check(&d, ID, &p, &[]), Verdict::Run), "Decision 14: draft proof.change never runs silently");
        d.agent = Some(vec![Class::Settings]);
        match d.run(ID, &p) {
            Ok(answer) => assert!(
                nothing_once_cleaned(body, from, to, with) && answer["unchanged"] == json!(true),
                "draft agent allowed {body:?} -> {with:?}: {answer}"
            ),
            Err(err) => assert!(refusal_is(&err.to_string(), reason), "draft agent {body:?}: {err}"),
        }
        assert_eq!(text(&d), body, "draft body must stay unchanged on refusal");

        // 3. Owner (`s.agent = None`) is NEVER refused and writes exact bytes as sent:
        let want: String = body.chars().take(from).chain(with.chars()).chain(body.chars().skip(to)).collect();
        let mut owner_s = signature(body);
        let p = named(&owner_s, from, to, with);
        let ans = owner_s.run(ID, &p).unwrap();
        assert_eq!(text(&owner_s), want, "owner signature must write exact bytes");
        assert_eq!(ans["changed"], json!(with));
        assert!(ans.get("cleaned").is_none());

        let mut owner_d = draft(body);
        let p = named(&owner_d, from, to, with);
        let ans = owner_d.run(ID, &p).unwrap();
        assert_eq!(text(&owner_d), want, "owner draft must write exact bytes");
        assert_eq!(ans["changed"], json!(with));
        assert!(ans.get("cleaned").is_none());
    }

    // Positive controls: legitimate agent edits succeed on both --allow settings signature and draft.
    let mut s = signature("Alpha teh beta");
    let p = named(&s, 6, 9, "the");
    s.agent = Some(vec![Class::Settings]);
    s.run(ID, &p).unwrap();
    assert_eq!(text(&s), "Alpha the beta");

    let mut d = agent_draft("Alpha teh beta");
    let p = named(&d, 6, 9, "the");
    assert!(matches!(agent::check(&d, ID, &p, &[]), Verdict::Ask(Class::Settings, _)));
    assert!(matches!(agent::check(&d, ID, &p, &[Class::Settings]), Verdict::Run));
    d.agent = Some(vec![Class::Settings]);
    d.run(ID, &p).unwrap();
    assert_eq!(text(&d), "Alpha the beta");
}

#[test]
fn m2_piggybacked_micro_mu_swaps_are_refused() {
    // All 5 CORE6-SEC mu_hiding_attacks:
    refused("use teh 5\u{b5}m wire", "teh 5\u{b5}m", "the 5\u{3bc}m", SAME);
    refused("size 5\u{b5}m ok", "size 5\u{b5}m", "Size 5\u{3bc}m", SAME);
    refused("size 5\u{b5}m ok", "5\u{b5}m", "5\u{3bc}m,", SAME);
    refused("size 5\u{b5}m ok", "\u{b5}m", "\u{3bc}m.", SAME);
    refused("see http://localhost/5\u{b5}m ok", "http://localhost/5\u{b5}m", "https://localhost/5\u{3bc}m", SAME);
    // Reverse direction (Greek mu -> micro sign piggybacked):
    refused("use teh 5\u{3bc}m wire", "teh 5\u{3bc}m", "the 5\u{b5}m", SAME);

    // Positive controls:
    assert_eq!(outcome("size 5um ok", "5um", 0, "5\u{3bc}m"), Ok("5\u{3bc}m".into()));
    assert_eq!(outcome("size 5\u{b5}m ok", "5\u{b5}m", 0, "5\u{b5}m,"), Ok("5\u{b5}m,".into()));
    assert_eq!(outcome("size 5\u{3bc}m ok", "5\u{3bc}m", 0, "5\u{3bc}m,"), Ok("5\u{3bc}m,".into()));
}

#[test]
fn m3_fullwidth_digits_with_lookalike_letters_are_refused() {
    refused("val \u{ff11}\u{ff10}A ok", "A", "\u{391}", SCRIPT);
    refused("val \u{ff11}\u{ff10}O ok", "O", "\u{41e}", SCRIPT);
    // Exhaustive over Greek and Cyrillic kept letters after fullwidth digit 1 (U+FF11):
    for n in 0x370..=0x52Fu32 {
        let Some(c) = char::from_u32(n) else { continue };
        if c.is_alphabetic() && draws(c) && script_name(c).is_some() {
            assert!(mixed_script(&format!("\u{ff11}{c}")), "U+FF11 + U+{n:04X} must mix");
        }
    }
    // Positive controls: CJK Han+Latin with fullwidth digits allowed, ASCII Latin with fullwidth digits allowed:
    assert!(!mixed_script("\u{ff11}\u{ff10}\u{5186}"));
    assert_eq!(
        outcome("price \u{ff11}\u{ff10}\u{5186} ok", "\u{ff11}\u{ff10}\u{5186}", 0, "\u{ff12}\u{ff10}\u{5186}"),
        Ok("\u{ff12}\u{ff10}\u{5186}".into())
    );
    assert_eq!(outcome("val \u{ff11}\u{ff10}A ok", "A", 0, "B"), Ok("B".into()));
}
