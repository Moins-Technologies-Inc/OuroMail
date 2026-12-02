// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round ten: address-wide cleaning only where the owner's own token is already an address
//! (D-addr); a new word made only of another script's look-alikes by the full UTS #39 list, a
//! look-alike joiner, or a cleaned letter on the owner's I/l/1 or O/0 is refused (D-words, SEC9
//! F1, F2, F5); `10–20Ω`, `10-20Ω` and `2π/3` are unit tokens with every guard kept (D-units); and
//! the review's test gaps (F4). Written against the API rounds nine and ten share, so every test
//! fails by assertion on round-nine production bytes and passes after.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_names::mixed_script;
use serde_json::{Value, json};

const ID: &str = "proof.change";
const SCRIPT: &str = "more than one script";
const NOTHING: &str = "would change nothing";
const NOTICE: &str = "The agent's text was tidied: look-alike letters from another script were replaced to match the surrounding text";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round9".into();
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
    let byte = body.match_indices(word).nth(nth).unwrap_or_else(|| panic!("{body:?} has no {word:?} #{nth}")).0;
    let from = body[..byte].chars().count();
    (from, from + word.chars().count())
}

/// What the gate says of an agent's correction, and for one asked: the words a yes writes and
/// whether the owner's question has the look-alike line. An asked one is also run, as approved,
/// to prove that what was shown is what is written and what the agent is then told.
#[derive(Debug, PartialEq, Eq)]
enum Got {
    Asked { new: String, notice: bool },
    Refused(String),
}

fn gate(body: &str, word: &str, nth: usize, with: &str) -> Got {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let (from, to) = range_of(body, word, nth);
    let p = named(&s, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let shown = Shown::new(&s, ID, &p, &what).unwrap();
            assert!(shown.check(&s, ID, &p).is_ok(), "{body:?}: the question as made is not answerable");
            let question = shown.correction().unwrap();
            let new = question.new.clone();
            let lines = question.lines();
            let notice = lines.iter().any(|(label, value)| label == NOTICE && value.is_none());
            assert_eq!(lines.iter().filter(|(label, _)| label.contains("look-alike")).count(), usize::from(notice), "{body:?}: one exact line");
            assert!(!what.contains("look-alike"), "the agent's question is the word-free one: {what}");
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            let answer = twin.run(ID, &p).unwrap();
            let want: String = body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect();
            assert_eq!(text(&twin), want, "{body:?}: shown is written");
            assert!(answer.get("changed").is_none(), "{answer}");
            assert_eq!(answer["cleaned"], json!(new != with));
            // The agent is told when its letters were replaced, in the notice's own words.
            assert_eq!(answer.get("lookAlikesReplaced"), notice.then_some(&json!(true)), "{body:?}: {answer}");
            assert_eq!(answer.get("notice"), notice.then_some(&json!(NOTICE)), "{body:?}: {answer}");
            Got::Asked { new, notice }
        }
        Verdict::Refuse(why) => Got::Refused(why),
        Verdict::Run => panic!("ran"),
    }
}

fn refused(body: &str, old: &str, with: &str) {
    let got = gate(body, old, 0, with);
    assert!(
        matches!(got, Got::Refused(ref why) if why.contains(SCRIPT) || why.contains(NOTHING) || why.contains("right-to-left")),
        "{body:?} {old:?} => {with:?}: {got:?}"
    );
    // Round thirteen (the owner's decision 13): a no-op is done on a direct route with nothing written.
    let nothing = matches!(got, Got::Refused(ref why) if why.contains(NOTHING));
    for mut s in [signature(body), agent_draft(body)] {
        s.agent = Some(vec![Class::Settings]);
        let (from, to) = range_of(body, old, 0);
        let p = named(&s, from, to, with);
        let r = s.run(ID, &p);
        assert_eq!(r.as_ref().is_ok_and(|a| a["unchanged"] == json!(true)), nothing, "direct path {with:?}: {r:?}");
        assert_eq!(text(&s), body);
    }
}
fn asked(body: &str, old: &str, with: &str) {
    assert_eq!(gate(body, old, 0, with), Got::Asked { new: with.into(), notice: false }, "{with:?}");
}

#[test]
fn d_addr_the_agent_cannot_earn_address_wide_cleaning() {
    for with in ["hello:сор", "hello.сор", "hello@сор", "x://сор", "hello(сор)", "hello/сор", "hello,сор"] {
        refused("say hello now", "hello", with);
    }
    for body in ["say hello:cap now", "see data:text/plain,poy ok", "see javascript:pay ok", "see mailto:alice?subject=hi ok", "see cid:pay ok"] {
        let old = if body.contains("cap") {
            "cap"
        } else if body.contains("poy") {
            "poy"
        } else if body.contains("alice") {
            "alice"
        } else {
            "pay"
        };
        assert!(matches!(gate(body, old, 0, "сор"), Got::Refused(ref w) if w.contains(SCRIPT)), "{body:?}");
    }
    for (body, old, new, want) in [
        ("see exmple.org now", "exmple", "exаmple", "example"),
        ("mail a@b now", "a@b", "a@b(сор)", "a@b(cop)"),
        ("see http://localhost/poy ok", "poy", "рау", "pay"),
    ] {
        assert_eq!(gate(body, old, 0, new), Got::Asked { new: want.into(), notice: true });
    }
}

#[test]
fn d_words_all_f1_and_f2_examples_are_closed_on_all_agent_paths() {
    for (body, old, new) in [
        ("teh pay me", "teh", "thе рау"),
        ("pay cap now", "pay cap", "рау сор"),
        ("see exmple.org now", "exmple.org", "exаmple.org рау"),
        ("my co-pay now", "co-pay", "cо‐pays"),
        ("see Alice's book", "Alice's", "Аlice′s."),
        ("edit usr_a now", "usr_a", "uѕer＿a"),
        ("the IT team", "I", "ӏ"),
        ("pin 1001 ok", "1001", "1ОО1"),
        ("paid", "paid", "раіԁ"),
        ("why", "why", "ԝһу"),
        ("shop", "shop", "ѕһор"),
        ("cash", "cash", "саѕһ"),
        ("do", "do", "ԁо"),
        ("IT", "IT", "ӀТ"),
        ("YES", "YES", "ҮЕЅ"),
        ("CIA", "CIA", "ϹΙΑ"),
        ("à", "à", "а̀"),
        ("sí", "sí", "ѕі́"),
        ("ä", "ä", "ӓ"),
        ("José", "José", "Јоѕе́"),
        ("IT", "IT", "ӏТ"),
        ("Ill", "Ill", "ӏІІ"),
        ("10B", "10B", "ΙΟΒ"),
        ("1O", "1O", "ӏО"),
        ("co-pay", "co-pay", "со–рау"),
        ("pay", "pay", "рау."),
        ("pay", "pay", "Рау"),
        ("pay", "pay", "рауѕ"),
        ("pya", "pya", "рау"),
        ("teh pay", "teh pay", "the very рау"),
    ] {
        refused(body, old, new);
    }
}

#[test]
fn d_words_the_full_list_not_just_the_cleaning_table_and_same_script_controls() {
    for with in ["ӓ", "ӑ", "ӗ", "ѡ", "ш", "α", "γ", "ν", "Ϲ", "ԝһу", "раіԁ", "ѕі́", "сор"] {
        refused("a word b", "word", with);
    }
    // Round thirteen (the owner's decision 12): `нет`, `мир` and `работа` hold letters that are no
    // look-alikes of everyday Latin letters (`н` and `т`; `м` and `и`; `т` in `работа`, whose `б` is
    // one, read as `6`), so they are asked.
    for with in ["привет", "да", "Ω", "π", "μ", "こんにちは", "東京", "한국", "pay", "l", "I", "1", "O", "0", "нет", "мир", "работа"]
    {
        asked("a word b", "word", with);
    }
    for (old, new) in [("l", "I"), ("O", "0"), ("1", "I"), ("c'est", "c'était"), ("O’Connor", "O’Conner"), ("well-known", "well-made")] {
        asked(old, old, new);
    }
}

#[test]
fn d_joiners_leftover_hyphen_apostrophe_and_underscore_are_refused() {
    // Round ten b, the owner's Q2: with no letter cleaned a look-alike joiner is judged as round
    // nine judged it (asked here); beside a cleaned letter it stays refused.
    for with in ["co‐pays", "co‑pays", "co′pays", "co‛pays", "co＇pays", "co＿pays", "co‿pays", "co−pays", "coʹpays", "co´pays"] {
        asked("my co-pay now", "co-pay", with);
        refused("my co-pay now", "co-pay", &with.replacen('o', "\u{43e}", 1));
    }
    refused("my co-pay now", "co-pay", "cо–pays");
    refused("edit usr_a now", "usr_a", "uѕer＿a");
    refused("pay cap now", "pay cap", "рау сор");
}

#[test]
fn d_units_one_bare_side_range_or_ratio_admitted() {
    for with in [
        "10–20Ω",
        "10-20Ω",
        "555-1234Ω",
        "2024-11π",
        "03-555Ω",
        "10.20-30Ω",
        "2π/3",
        "2π/3.",
        "10–20μm",
        "5μm/3",
        "10Ω–20Ω",
        "10Ω-20Ω",
        "4.7kΩ–5.6kΩ",
        "5μm/s",
        "(10–20Ω)",
        "2π/3.5",
    ] {
        assert!(!mixed_script(with), "{with:?}");
        asked("set value now", "value", with);
    }
}

#[test]
fn d_units_all_guards_si_prefixes_and_micro_mu_sequences_stay() {
    for with in [
        "10xΩ",
        "10RΩ",
        "2aπ",
        "10dΩ",
        "10–20–30Ω",
        "10–20Ω/3",
        "2π/3/4",
        "2π/3-4",
        "１０–20Ω",
        "10–２０Ω",
        "2π/٣",
        "2π/３",
        "2π/³",
        "2π/Ⅲ",
        "-10–20Ω",
        "+2π/3",
        "10‐20Ω",
        "10−20Ω",
        "10—20Ω",
        "2π⁄3",
        "2π∕3",
        "10Ω–20",
        "3/2π",
        "http://x/2π/3",
        "a=2π/3",
        "tel:10-20Ω",
        "10.–20Ω",
        "10–.5Ω",
        "10–20xΩ",
        "10–20кΩ",
        "10–2ОΩ",
        "1О–20Ω",
        "2π/x",
        "2π/3x",
        "831μo/3",
        "D639π/9",
        "π/3",
        "x/2π",
        "3/2π",
    ] {
        assert!(mixed_script(with), "{with:?}");
        refused("set value now", "value", with);
    }
    for (old, new) in [("10–20µm", "10–20μm"), ("10–20μm", "10–20µm"), ("5µm/3", "5μm/3"), ("5μm/3", "5µm/3")] {
        assert!(matches!(gate(old, old, 0, new), Got::Refused(_)), "{old:?} -> {new:?}");
    }
}

#[test]
fn f4_seven_survivors_have_exact_cleaner_or_grammar_assertions() {
    use mailcraft_names::look_alikes_cleaned as clean;
    assert_eq!(clean("", "co-pay", "", "со‐рау").as_deref(), Some("co-pay"));
    assert_eq!(clean("", "c'", "", "с＇").as_deref(), Some("c'"));
    assert_eq!(clean("", "совет", "", "сＡвет"), None);
    assert_eq!(clean("", "σος", "", "σＯς"), None);
    for with in ["cо‒pay", "cо–pay"] {
        let got = clean("", "co-pay", "", with).unwrap();
        assert!(got.contains('‒') || got.contains('–'), "{with:?}: {got:?}");
    }
    assert_eq!(clean("", "co-pay", "", "cо‐pays").as_deref(), Some("co‐pays"));
    assert_eq!(clean("", "teh", "", "thе extra").as_deref(), Some("the extra"));
    for with in ["10xΩ", "10RΩ", "2aπ", "10dΩ"] {
        assert!(mixed_script(with));
    }
}

#[test]
fn owner_keeps_all_new_shapes_exactly_as_sent() {
    for with in
        ["thе рау", "hello:сор", "hello.сор", "hello@сор", "x://сор", "раіԁ", "ԝһу", "ӀТ", "ѕі́", "ΙΟΒ", "рау.", "co‐pays", "10–20Ω", "10-20Ω", "2π/3"]
    {
        for mut s in [signature("a word b"), draft("a word b")] {
            let p = named(&s, 2, 6, with);
            let result = s.run(ID, &p).unwrap();
            assert_eq!(text(&s), format!("a {with} b"));
            assert_eq!(result["changed"], json!(with));
        }
    }
}

/// The gate on an explicit range (an insertion has no words of the owner's to search for).
fn check_at(body: &str, from: usize, to: usize, with: &str) -> Result<String, String> {
    let s = signature(body);
    let p = named(&s, from, to, with);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => Ok(Shown::new(&s, ID, &p, &what).unwrap().correction().unwrap().new.clone()),
        Verdict::Refuse(why) => Err(why),
        Verdict::Run => panic!("ran"),
    }
}

#[test]
fn d_words_with_no_letter_of_the_owners_in_reach_the_line_counts() {
    // A lone dash between spaces: neither the words replaced nor the tokens touched hold a letter,
    // so the line's script counts, and with no letter in the line at all, Latin.
    for with in ["\u{440}\u{430}\u{443}", "\u{455}\u{4bb}\u{43e}\u{440}", "\u{3b1}\u{3b3}\u{3bf}\u{3c1}\u{3b1}"] {
        for (body, at) in [("pay - me", 4), ("12 - 34", 3)] {
            let got = check_at(body, at, at + 1, with);
            assert!(got.as_ref().is_err_and(|why| why.contains(SCRIPT)), "{body:?} {with}: {got:?}");
        }
    }
    let privet = "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}";
    assert_eq!(check_at("pay - me", 4, 5, privet), Ok(privet.into()));
    assert_eq!(check_at("pay - me", 4, 5, "now"), Ok("now".into()));
    assert_eq!(check_at("12 - 34", 3, 4, "to"), Ok("to".into()));
    // In a Cyrillic line, a Latin word made only of look-alikes of Cyrillic letters is refused too.
    assert!(check_at("\u{43c}\u{438}\u{440} - \u{43c}\u{438}\u{440}", 4, 5, "pay").is_err_and(|why| why.contains(SCRIPT)));
}

#[test]
fn d_words_the_cleaners_own_word_test_uses_nfd_and_one_class_for_i_l_1_and_o_0() {
    use mailcraft_names::look_alikes_cleaned as clean;
    // The owner's capital I in a look-alike of small L is his word again (nothing to approve).
    assert_eq!(clean("the ", "I", " team", "\u{4cf}").as_deref(), Some("I"));
    assert!(matches!(gate("the I team", "I", 0, "\u{4cf}"), Got::Refused(ref why) if why.contains(NOTHING)));
    // An accented letter in a look-alike and a combining mark is his word again.
    assert_eq!(clean("", "\u{e0}", "", "\u{430}\u{300}").as_deref(), Some("\u{e0}"));
    assert!(matches!(gate("voila \u{e0} ok", "\u{e0}", 0, "\u{430}\u{300}"), Got::Refused(ref why) if why.contains(NOTHING)));
}

#[test]
fn d_words_a_cleaned_letter_on_the_owners_zero_or_one_is_refused() {
    // SEC9 F1: the notice never vouches for an O where the owner has 0, or an I where he has l.
    for with in ["7\u{41e}", "2\u{39f}", "1\u{41e}\u{41e}1"] {
        refused("val 10A ok", "10A", with);
    }
    refused("voici l'homme ok", "l", "\u{406}");
    refused("the IT team", "I", "\u{4cf}");
    // Not on such a letter: still cleaned, with the notice.
    assert_eq!(gate("val 10A ok", "10A", 0, "12\u{412}"), Got::Asked { new: "12B".into(), notice: true });
    assert_eq!(gate("val 10A ok", "10A", 0, "5\u{39a}"), Got::Asked { new: "5K".into(), notice: true });
}

#[test]
fn d_addr_rows_34_and_39_are_script_refusals_now() {
    for (body, old, with) in [
        ("see data:text/plain,pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see javascript:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see cid:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see mailto:alice?subject=hi ok", "alice", "\u{430}lice"),
        ("see javascript:x=1 ok", "x", "\u{445}"),
    ] {
        assert!(matches!(gate(body, old, 0, with), Got::Refused(ref why) if why.contains(SCRIPT) && !why.contains(NOTHING)), "{body:?}");
    }
    // A real address of the owner's is still cleaned whole, or is his word again.
    assert!(matches!(gate("visit http://localhost/pay ok", "pay", 0, "\u{440}\u{430}\u{443}"), Got::Refused(ref why) if why.contains(NOTHING)));
    assert!(matches!(gate("mail ana@example.org", "ana", 0, "\u{430}na"), Got::Refused(ref why) if why.contains(NOTHING)));
}
