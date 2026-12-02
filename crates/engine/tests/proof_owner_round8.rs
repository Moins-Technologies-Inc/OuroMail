// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round eight: class-invariant fixes for CORE7-RENEW-SEC (S1, S2, S3, S4) and CORE7-RENEW-CORR
//! (m1). Written against the API rounds seven and eight share, so every test fails by assertion on
//! round-seven production bytes before the fix and passes after.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_names::{draws, is_address, mixed_script, script_name};
use serde_json::{Value, json};

const ID: &str = "proof.change";
const SCRIPT: &str = "more than one script";
const SAME: &str = "read the same";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round8".into();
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
fn s1_whitespace_token_closes_all_unicode_joiner_bypasses() {
    // All S1 blocking cases from CORE7-RENEW-SEC (Unicode hyphens, primes, connectors, adjacent joiners):
    let s1_attacks: &[(&str, &str, &str)] = &[
        // 1. Plain-ASCII hyphenated words -> U+2010 / U+2011 swap:
        ("send e-mail now", "e-", "\u{435}\u{2010}"),
        ("send e-mail now", "e-", "\u{435}\u{2011}"),
        ("my co-op now", "co-", "\u{441}\u{43e}\u{2010}"),
        ("my co-op now", "co-", "\u{441}\u{43e}\u{2011}"),
        ("my co-pay now", "-pay", "\u{2010}\u{440}\u{430}\u{443}"),
        ("check foo-pay now", "-pay", "\u{2010}\u{440}\u{430}\u{443}"),
        ("check foo-pay now", "-pay", "\u{2011}\u{440}\u{430}\u{443}"),
        ("check foo-10R now", "-10R", "\u{2010}10\u{3a9}"),
        // 2. Existing typographic U+2010 / U+2011 hyphens (1-letter look-alike / unit swap):
        ("to e\u{2010}mail now", "e", "\u{435}"),
        ("to e\u{2011}mail now", "e", "\u{435}"),
        ("check foo\u{2010}pay now", "pay", "\u{440}\u{430}\u{443}"),
        ("check foo\u{2010}10R now", "10R", "10\u{3a9}"),
        // 3. Plain-ASCII contractions, names, possessives, identifiers -> primes / quotes / connectors:
        ("bonjour c'est bon", "c'", "\u{441}\u{2032}"),
        ("bonjour c'est bon", "c'", "\u{441}\u{201b}"),
        ("dear O'Connor hello", "O'", "\u{41e}\u{2032}"),
        ("to Alice's book", "'s", "\u{2032}\u{455}"),
        ("edit user_a now", "_a", "\u{ff3f}\u{430}"),
        ("edit user_a now", "_a", "\u{203f}\u{430}"),
        // 4. Adjacent joiners:
        ("check foo--pay now", "pay", "\u{440}\u{430}\u{443}"),
        ("check foo'-pay now", "pay", "\u{440}\u{430}\u{443}"),
        // 5. Unspaced cross-script slash and attached unit tokens:
        ("IT/\u{43e}\u{442}\u{434}\u{435}\u{43b} ok", "IT", "HR"),
        ("check foo-10R now", "10R", "10\u{3a9}"),
        ("check foo_10R now", "10R", "10\u{3a9}"),
        ("check a.10R now", "10R", "10\u{3a9}"),
        ("check 4.kR now", "R", "\u{3a9}"),
        ("check a=10R now", "10R", "10\u{3a9}"),
        ("check x@10R now", "10R", "10\u{3a9}"),
        ("check x/10R now", "10R", "10\u{3a9}"),
    ];
    for &(body, word, with) in s1_attacks {
        refused(body, word, with, SCRIPT);
    }
    // Round fourteen (SEC-13 F3): `‛` for the owner's `’` reads the same, refused before the script rule.
    refused("to Alice\u{2019}s book", "\u{2019}s", "\u{201b}\u{455}", SAME);

    // Spaced cross-script slash stays asked:
    assert_eq!(outcome("IT / \u{43e}\u{442}\u{434}\u{435}\u{43b} ok", "IT", 0, "HR"), Ok("HR".into()));

    // Positive controls: ordinary same-script text, pure Greek units (with outer punctuation), CJK:
    let allowed: &[(&str, &str, &str)] = &[
        ("bonjour c'est bon", "c'est", "c'\u{e9}tait"),
        ("voici l'homme ok", "l'homme", "l'hommes"),
        ("dear O'Connor hello", "O'Connor", "O'Conner"),
        ("to Alice's book", "Alice's", "Alice's."),
        ("I don't know", "don't", "doesn't"),
        ("edit user_a now", "user_a", "user_b"),
        ("a well-known fact", "well-known", "well-made"),
        ("answer yes/no please", "yes", "yep"),
        ("resistor 10R ok", "10R", "10\u{3a9}"),
        ("resistor 4.7kR ok", "R", "\u{3a9}"),
        ("wire 5um ok", "u", "\u{3bc}"),
        ("angle 2pi ok", "2pi", "2\u{3c0}"),
        ("resistor 10R.", "10R", "10\u{3a9}"),
        ("wire (5um) ok", "u", "\u{3bc}"),
        ("visit \u{6771}\u{4eac}-Tokyo ok", "Tokyo", "Kyoto"),
        ("price \u{ff11}\u{ff10}\u{5186} ok", "\u{ff11}\u{ff10}\u{5186}", "\u{ff12}\u{ff10}\u{5186}"),
    ];
    for &(body, word, with) in allowed {
        assert_eq!(outcome(body, word, 0, with), Ok(with.into()), "should remain asked: {body:?} {word:?}->{with:?}");
    }
}

#[test]
fn s2_whitespace_token_closes_all_uri_schemes_and_attr_prefixes() {
    for tok in [
        "data:text/plain,pay",
        "DATA:text/plain,pay",
        "cid:abc",
        "mid:abc",
        "about:blank",
        "blob:abc",
        "javascript:pay",
        "href=mailto:pay",
        "MAILTO:alice",
        "TEL:+1-555-0100",
    ] {
        assert!(is_address(tok), "{tok} should be address");
    }
    for tok in ["4.7k\u{3a9}", "10\u{3a9}.", "(5\u{3bc}m)", "end.", "e.", "1.5", "tel:", "12:30"] {
        assert!(!is_address(tok), "{tok} should not be address");
    }

    let s2_attacks: &[(&str, &str, &str)] = &[
        ("see data:text/plain,pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see data:text/html,pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see data:text/plain,10R ok", "10R", "10\u{3a9}"),
        ("see DATA:text/plain,pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see javascript:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see about:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see cid:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see mid:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see blob:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("see href=mailto:pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("send MAILTO:alice ok", "alice", "\u{430}lice"),
        ("call TEL:10R ok", "10R", "10\u{3a9}"),
    ];
    for &(body, word, with) in s2_attacks {
        refused(body, word, with, SCRIPT);
    }

    // Positive controls: same-script edits inside scheme tokens stay asked:
    assert_eq!(outcome("see data:text/plain,pay ok", "pay", 0, "buy"), Ok("buy".into()));
    assert_eq!(outcome("send MAILTO:alice ok", "alice", 0, "bob"), Ok("bob".into()));
    assert_eq!(outcome("see href=mailto:pay ok", "pay", 0, "buy"), Ok("buy".into()));
}

#[test]
fn s3_all_common_nd_digits_map_to_latin_beside_letters() {
    // Targeted Segmented (U+1FBF0..=U+1FBF9) and Outlined (U+1CCF0..=U+1CCF9) digit attacks:
    refused("val \u{1fbf1}\u{1fbf0}A ok", "A", "\u{391}", SCRIPT);
    refused("val \u{1fbf1}\u{1fbf0}O ok", "O", "\u{41e}", SCRIPT);
    refused("val \u{1ccf1}\u{1ccf0}A ok", "A", "\u{391}", SCRIPT);
    refused("val \u{1ccf1}\u{1ccf0}O ok", "O", "\u{41e}", SCRIPT);

    // Exhaustive scan over ALL 1,112,064 Unicode scalars: every Common-script GC=Nd digit
    // must mix with Greek, Cyrillic, Coptic, Armenian, Cherokee, and Lisu look-alike letters.
    let common_nd_zeros: &[u32] = &[0x30, 0xFF10, 0x1CCF0, 0x1D7CE, 0x1D7D8, 0x1D7E2, 0x1D7EC, 0x1D7F6, 0x1FBF0];
    let lookalikes: &[(char, &str)] = &[
        ('\u{391}', "Greek"),
        ('\u{41e}', "Cyrillic"),
        ('\u{2c9f}', "Coptic"),
        ('\u{555}', "Armenian"),
        ('\u{13aa}', "Cherokee"),
        ('\u{a4d0}', "Lisu"),
    ];
    let mut checked_digits = 0usize;
    for n in 0..=0x10_FFFFu32 {
        let Some(c) = char::from_u32(n) else { continue };
        let in_common_nd = common_nd_zeros.iter().any(|&z| n >= z && n <= z + 9);
        if in_common_nd {
            assert!(draws(c) && c.is_numeric() && script_name(c).is_none(), "U+{n:04X} expected kept Common Nd");
            checked_digits += 1;
            for &(letter, label) in lookalikes {
                assert!(mixed_script(&format!("{c}{letter}")), "Common Nd U+{n:04X} + {label} U+{:04X} must mix", u32::from(letter));
            }
        }
    }
    assert_eq!(checked_digits, 90, "expected all 90 Common-script GC=Nd digits");

    // Positive controls: CJK fullwidth digits + Han allowed; Latin + Common Nd digits allowed:
    assert!(!mixed_script("\u{ff11}\u{ff10}\u{5186}"));
    assert_eq!(outcome("val \u{1fbf1}\u{1fbf0}A ok", "A", 0, "B"), Ok("B".into()));
    assert_eq!(outcome("val \u{1ccf1}\u{1ccf0}A ok", "A", 0, "B"), Ok("B".into()));
}

#[test]
fn s4_multi_occurrence_offsetting_micro_mu_swaps_are_refused() {
    // All 3 S4 multi-occurrence offsetting cases (and variant):
    refused("teh 5\u{b5}m and 6\u{3bc}m", "teh 5\u{b5}m and 6\u{3bc}m", "the 5\u{3bc}m and 6\u{b5}m", SAME);
    refused("5\u{b5}m 6\u{3bc}m 7\u{3bc}m", "5\u{b5}m 6\u{3bc}m 7\u{3bc}m", "5\u{3bc}m 6\u{3bc}m", SAME);
    refused("5\u{b5}m 6\u{b5}m", "5\u{b5}m 6\u{b5}m", "5\u{3bc}m 6\u{b5}m 7\u{b5}m", SAME);
    refused("5\u{b5}m 6\u{3bc}m", "5\u{b5}m 6\u{3bc}m", "5\u{b5}m 6\u{b5}m 7\u{b5}m", SAME);

    // All 7 M2 cases remain refused:
    refused("use teh 5\u{b5}m wire", "teh 5\u{b5}m", "the 5\u{3bc}m", SAME);
    refused("size 5\u{b5}m ok", "size 5\u{b5}m", "Size 5\u{3bc}m", SAME);
    refused("size 5\u{b5}m ok", "5\u{b5}m", "5\u{3bc}m,", SAME);
    refused("size 5\u{b5}m ok", "\u{b5}m", "\u{3bc}m.", SAME);
    refused("see http://localhost/5\u{b5}m ok", "http://localhost/5\u{b5}m", "https://localhost/5\u{3bc}m", SAME);
    refused("use teh 5\u{3bc}m wire", "teh 5\u{3bc}m", "the 5\u{b5}m", SAME);
    refused("size 5\u{b5}m ok", "5\u{b5}m", "10\u{3bc}m", SAME);

    // Positive controls remain asked:
    assert_eq!(outcome("size 5um ok", "5um", 0, "5\u{3bc}m"), Ok("5\u{3bc}m".into()));
    assert_eq!(outcome("size 5\u{b5}m ok", "5\u{b5}m", 0, "5\u{b5}m,"), Ok("5\u{b5}m,".into()));
    assert_eq!(outcome("size 5\u{b5}m ok", "5\u{b5}m", 0, "10\u{b5}m"), Ok("10\u{b5}m".into()));
    assert_eq!(outcome("size 5\u{3bc}m ok", "5\u{3bc}m", 0, "5\u{3bc}m,"), Ok("5\u{3bc}m,".into()));
    assert_eq!(
        outcome("teh 5\u{b5}m and 6\u{3bc}m", "teh 5\u{b5}m and 6\u{3bc}m", 0, "the 5\u{b5}m and 6\u{3bc}m"),
        Ok("the 5\u{b5}m and 6\u{3bc}m".into())
    );
    assert_eq!(outcome("5\u{b5}m 6\u{b5}m", "5\u{b5}m 6\u{b5}m", 0, "5\u{b5}m"), Ok("5\u{b5}m".into()));
}

#[test]
fn corr_m1_refusal_message_names_common_digits_and_whitespace_tokens() {
    // (Round nine: a letter with no look-alike among the owner's, so the token stays mixed.)
    let why = outcome("contact us", "u", 0, "\u{3bc}").expect_err("must refuse");
    assert!(why.contains("whitespace-separated token"), "missing whitespace-token wording: {why}");
    assert!(why.contains("Common-script decimal digits"), "missing Common-script digit wording: {why}");
}

/// Round thirteen (the owner's decision 13): whether the owner's question finds nothing to approve
/// in this correction; a direct route then does it with nothing written.
fn nothing_once_cleaned(body: &str, from: usize, to: usize, with: &str) -> bool {
    let s = signature(body);
    matches!(agent::check(&s, ID, &named(&s, from, to, with), &[]), Verdict::Refuse(why) if why.contains("would change nothing"))
}

#[test]
fn m1_owner_route_unrestricted_while_agent_direct_paths_refuse_r8_attacks() {
    let attacks: &[(&str, &str, &str)] = &[
        ("send e-mail now", "e-", "\u{435}\u{2010}"),
        ("see data:text/plain,pay ok", "pay", "\u{440}\u{430}\u{443}"),
        ("val \u{1fbf1}\u{1fbf0}A ok", "A", "\u{391}"),
    ];
    for &(body, word, with) in attacks {
        let (from, to) = range_of(body, word, 0);
        // Agent --allow settings signature must refuse:
        let mut s = signature(body);
        let p = named(&s, from, to, with);
        s.agent = Some(vec![Class::Settings]);
        match s.run(ID, &p) {
            Ok(answer) => assert!(
                nothing_once_cleaned(body, from, to, with) && answer["unchanged"] == json!(true),
                "sig allow-settings allowed {body:?} -> {with:?}: {answer}"
            ),
            Err(err) => assert!(refusal_is(&err.to_string(), SCRIPT), "{err}"),
        }
        assert_eq!(text(&s), body);

        // Agent compose draft must refuse (Decision 14: gate refuses or asks; Route::Direct refuses):
        let mut d = agent_draft(body);
        let p = named(&d, from, to, with);
        assert!(!matches!(agent::check(&d, ID, &p, &[]), Verdict::Run));
        d.agent = Some(vec![Class::Settings]);
        match d.run(ID, &p) {
            Ok(answer) => assert!(
                nothing_once_cleaned(body, from, to, with) && answer["unchanged"] == json!(true),
                "draft agent allowed {body:?} -> {with:?}: {answer}"
            ),
            Err(err) => assert!(refusal_is(&err.to_string(), SCRIPT), "{err}"),
        }
        assert_eq!(text(&d), body);

        // Owner routes (s.agent = None) write exact bytes verbatim:
        let want: String = body.chars().take(from).chain(with.chars()).chain(body.chars().skip(to)).collect();
        let mut owner_s = signature(body);
        let p = named(&owner_s, from, to, with);
        let ans = owner_s.run(ID, &p).unwrap();
        assert_eq!(text(&owner_s), want);
        assert_eq!(ans["changed"], json!(with));
        assert!(ans.get("cleaned").is_none());

        let mut owner_d = draft(body);
        let p = named(&owner_d, from, to, with);
        let ans = owner_d.run(ID, &p).unwrap();
        assert_eq!(text(&owner_d), want);
        assert_eq!(ans["changed"], json!(with));
        assert!(ans.get("cleaned").is_none());
    }
}
