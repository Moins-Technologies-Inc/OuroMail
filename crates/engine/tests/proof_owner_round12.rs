// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round twelve: the round-eleven reviews (CORE11-RENEW-SEC, CORE11-RENEW-CORR), each rule a class.
//!
//! - SEC F1: only a letter of a real alphabet in the ordinary sense makes a word genuine (General
//!   category Lu, Ll, Lt or Lo with a letter in its UTS #39 skeleton and a script of its own, or a
//!   letter of the look-alike list). Every other letter (modifier letters such as `ꜝ` `ˍ` `ｰ`,
//!   number letters, letters drawn like punctuation) is neutral: it parts words and makes none
//!   genuine, and beside cleaned letters only ASCII, word letters and marks may stand.
//! - SEC F2: a new word is exempt only when it is the owner's word at its place, byte for byte;
//!   every other is judged against every script of the owner's span and the text round it.
//! - SEC F3: the owner's `〇` written as a Latin `O` beside Han is refused.
//! - CORR F1: `〇` is judged against its neighbours only, and only letters that read as ASCII
//!   letters or digits mix with Latin that way; a letter drawn like punctuation of its own
//!   script is judged against its neighbouring letters: ordinary CJK text with a Latin word is asked.
//! - CORR F2: the backstop is linear.
//! - SEC F5 and CORR F3: the surviving mutants, each pinned by an exact outcome.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::proof::nfc;
use mailcraft_names::look_alike_residue;
use serde_json::{Value, json};

const ID: &str = "proof.change";
const NOTICE: &str = "The agent's text was tidied: look-alike letters from another script were replaced to match the surrounding text";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-round12".into();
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

/// The refusal an agent gets for `old` -> `with` in `body` at the gate (`None` when asked).
fn refusal(body: &str, old: &str, with: &str) -> Option<String> {
    let s = signature(body);
    let (from, to) = range_of(body, old);
    match agent::check(&s, ID, &named(&s, from, to, with), &[]) {
        Verdict::Refuse(why) => Some(why),
        Verdict::Ask(..) => None,
        Verdict::Run => panic!("ran"),
    }
}

/// One outcome, as a letter: `a` asked as sent, `A` asked in NFC, `c` asked cleaned with the
/// notice, `s` the script refusal, `d` the direction refusal, `n` would change nothing, `l` reads
/// the same. Every path is checked: the gate, its question run as approved (shown is written, the
/// agent told exactly the notice), and the direct signature and draft paths (an asked one writes
/// the asked words, a refused one writes nothing).
fn outcome(body: &str, old: &str, with: &str) -> char {
    let s = signature(body);
    assert_eq!(text(&s), body, "fixture");
    let (from, to) = range_of(body, old);
    let p = named(&s, from, to, with);
    let wrote = |new: &str| -> String { body.chars().take(from).chain(new.chars()).chain(body.chars().skip(to)).collect() };
    let mut draft = agent_draft(body);
    draft.agent = Some(vec![Class::Settings]);
    let pd = named(&draft, from, to, with);
    let direct_draft = draft.run(ID, &pd);
    match agent::check(&s, ID, &p, &[]) {
        Verdict::Ask(_, what) => {
            let shown = Shown::new(&s, ID, &p, &what).unwrap();
            assert!(shown.check(&s, ID, &p).is_ok(), "{body:?}: the question as made is not answerable");
            let question = shown.correction().unwrap();
            let new = question.new.clone();
            let notice = question.lines().iter().any(|(label, value)| label == NOTICE && value.is_none());
            let mut twin = s;
            twin.agent = Some(vec![Class::Settings]);
            let answer = twin.run(ID, &p).unwrap();
            assert_eq!(text(&twin), wrote(&new), "{body:?}: shown is written");
            assert_eq!(answer.get("notice"), notice.then_some(&json!(NOTICE)), "{body:?}: {answer}");
            assert!(direct_draft.is_ok(), "{body:?} {with:?}: the draft path refused what the gate asks: {direct_draft:?}");
            assert_eq!(text(&draft), wrote(&new), "{body:?}: the draft path wrote other words");
            if notice {
                'c'
            } else if new == with {
                'a'
            } else {
                assert_eq!(new, nfc(with), "{body:?} {with:?}: asked words other than the agent's");
                'A'
            }
        }
        Verdict::Refuse(why) => {
            if why.contains("read the same") {
                return 'l';
            }
            // Round thirteen (the owner's decision 13): a no-op is done on a direct route with nothing
            // written; anything else the question refuses, a direct route refuses.
            let nothing = why.contains("would change nothing");
            let draft_unchanged = direct_draft.as_ref().is_ok_and(|a| a["unchanged"] == json!(true));
            assert_eq!(draft_unchanged, nothing, "{body:?} {with:?}: the draft path: {direct_draft:?}");
            assert_eq!(text(&draft), body);
            let mut direct = signature(body);
            direct.agent = Some(vec![Class::Settings]);
            let r = direct.run(ID, &p);
            assert_eq!(r.as_ref().is_ok_and(|a| a["unchanged"] == json!(true)), nothing, "{body:?} {with:?}: the signature path: {r:?}");
            assert_eq!(text(&direct), body);
            if why.contains("right-to-left") {
                'd'
            } else if why.contains("more than one script") {
                's'
            } else if why.contains("would change nothing") {
                'n'
            } else {
                panic!("{body:?} {with:?}: an unexpected refusal: {why}")
            }
        }
        Verdict::Run => panic!("ran"),
    }
}

/// Every row's outcome, all reported together.
fn rows(want: char, cases: &[(&str, &str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|&&(body, old, with)| outcome(body, old, with) != want)
        .map(|&(body, old, with)| format!("{body:?} {old:?} -> {with:?}"))
        .collect();
    assert!(wrong.is_empty(), "want {want}:\n{}", wrong.join("\n"));
}

/// Every letter the generated table gives as neutral (crates/names/full_table.py; the same set
/// derived independently from ICU 78.3 in the round's evidence): none makes `рау` genuine.
#[rustfmt::skip]
const NEUTRAL_ROWS: [u32; 814] = [
    0xF0, 0x1C3, 0x241, 0x294, 0x2B0, 0x2B1, 0x2B2, 0x2B4, 0x2B5, 0x2B6,
    0x2B7, 0x2B8, 0x2B9, 0x2BA, 0x2BB, 0x2BC, 0x2BD, 0x2BE, 0x2BF, 0x2C0,
    0x2C1, 0x2C6, 0x2C7, 0x2C8, 0x2C9, 0x2CA, 0x2CB, 0x2CC, 0x2CD, 0x2CE,
    0x2CF, 0x2D0, 0x2D1, 0x2E0, 0x2E3, 0x2E4, 0x2EC, 0x2EE, 0x374, 0x559,
    0x5D9, 0x5F2, 0x640, 0x6E5, 0x6E6, 0x7F4, 0x7F5, 0x7FA, 0x81A, 0x824,
    0x828, 0x8C9, 0x97D, 0xE46, 0xEC6, 0x1065, 0x10FC, 0x115F, 0x1160, 0x13AE,
    0x1427, 0x1433, 0x1437, 0x1438, 0x1440, 0x1441, 0x1444, 0x1445, 0x144A, 0x16B2,
    0x16CC, 0x16EE, 0x17D7, 0x1843, 0x1AA7, 0x1C78, 0x1C79, 0x1C7A, 0x1C7B, 0x1C7C,
    0x1C7D, 0x1CE9, 0x1CEA, 0x1CEB, 0x1CEC, 0x1CEE, 0x1CEF, 0x1CF0, 0x1CF1, 0x1CF2,
    0x1CF3, 0x1CF5, 0x1CF6, 0x1CFA, 0x1D2C, 0x1D2D, 0x1D2E, 0x1D2F, 0x1D30, 0x1D31,
    0x1D32, 0x1D33, 0x1D34, 0x1D35, 0x1D36, 0x1D37, 0x1D38, 0x1D39, 0x1D3A, 0x1D3B,
    0x1D3C, 0x1D3D, 0x1D3F, 0x1D40, 0x1D41, 0x1D42, 0x1D43, 0x1D44, 0x1D45, 0x1D46,
    0x1D47, 0x1D48, 0x1D49, 0x1D4A, 0x1D4B, 0x1D4C, 0x1D4D, 0x1D4E, 0x1D4F, 0x1D50,
    0x1D51, 0x1D52, 0x1D53, 0x1D54, 0x1D55, 0x1D56, 0x1D57, 0x1D58, 0x1D59, 0x1D5A,
    0x1D5B, 0x1D5C, 0x1D5D, 0x1D5E, 0x1D5F, 0x1D60, 0x1D61, 0x1D62, 0x1D63, 0x1D64,
    0x1D65, 0x1D66, 0x1D67, 0x1D68, 0x1D69, 0x1D6A, 0x1D78, 0x1D9B, 0x1D9C, 0x1D9D,
    0x1D9E, 0x1D9F, 0x1DA0, 0x1DA1, 0x1DA2, 0x1DA3, 0x1DA4, 0x1DA5, 0x1DA6, 0x1DA7,
    0x1DA8, 0x1DA9, 0x1DAA, 0x1DAB, 0x1DAC, 0x1DAD, 0x1DAE, 0x1DAF, 0x1DB0, 0x1DB1,
    0x1DB2, 0x1DB3, 0x1DB4, 0x1DB5, 0x1DB6, 0x1DB7, 0x1DB8, 0x1DB9, 0x1DBC, 0x1DBD,
    0x1DBE, 0x1DBF, 0x2071, 0x207F, 0x2090, 0x2091, 0x2092, 0x2093, 0x2094, 0x2095,
    0x2096, 0x2097, 0x2098, 0x2099, 0x209A, 0x209B, 0x209C, 0x2162, 0x2163, 0x2165,
    0x2166, 0x2167, 0x2168, 0x216A, 0x216B, 0x2171, 0x2172, 0x2173, 0x2175, 0x2176,
    0x2177, 0x2178, 0x217A, 0x217B, 0x2180, 0x2181, 0x2182, 0x2185, 0x2186, 0x2187,
    0x2188, 0x24B6, 0x24B7, 0x24B8, 0x24B9, 0x24BA, 0x24BB, 0x24BC, 0x24BD, 0x24BE,
    0x24BF, 0x24C0, 0x24C1, 0x24C2, 0x24C3, 0x24C4, 0x24C5, 0x24C6, 0x24C7, 0x24C8,
    0x24C9, 0x24CA, 0x24CB, 0x24CC, 0x24CD, 0x24CE, 0x24CF, 0x24D0, 0x24D1, 0x24D2,
    0x24D3, 0x24D4, 0x24D5, 0x24D6, 0x24D7, 0x24D8, 0x24D9, 0x24DA, 0x24DB, 0x24DC,
    0x24DD, 0x24DE, 0x24DF, 0x24E0, 0x24E1, 0x24E2, 0x24E3, 0x24E4, 0x24E5, 0x24E6,
    0x24E7, 0x24E8, 0x24E9, 0x2C7C, 0x2C7D, 0x2CB2, 0x2CB3, 0x2CB4, 0x2CB5, 0x2CB7,
    0x2CBA, 0x2CBB, 0x2CC6, 0x2CC7, 0x2D48, 0x2D51, 0x2D6F, 0x2E2F, 0x3005, 0x3006,
    0x3021, 0x3022, 0x3023, 0x3024, 0x3025, 0x3026, 0x3027, 0x3028, 0x3029, 0x3031,
    0x3032, 0x3033, 0x3034, 0x3035, 0x3038, 0x3039, 0x303A, 0x303B, 0x303C, 0x304F,
    0x3050, 0x309D, 0x309E, 0x30CE, 0x30FD, 0x30FE, 0x3164, 0x4E36, 0x4E3F, 0xA015,
    0xA4F8, 0xA4F9, 0xA4FA, 0xA4FB, 0xA4FC, 0xA4FD, 0xA60C, 0xA67F, 0xA69C, 0xA69D,
    0xA6E6, 0xA6E7, 0xA6E8, 0xA6E9, 0xA6EA, 0xA6EB, 0xA6EC, 0xA6ED, 0xA6EE, 0xA717,
    0xA718, 0xA719, 0xA71A, 0xA71B, 0xA71C, 0xA71D, 0xA71E, 0xA71F, 0xA770, 0xA778,
    0xA788, 0xA78C, 0xA78F, 0xA7F2, 0xA7F3, 0xA7F4, 0xA7F8, 0xA7F9, 0xA9CF, 0xA9E6,
    0xAA70, 0xAADD, 0xAAF3, 0xAAF4, 0xAB5C, 0xAB5D, 0xAB5E, 0xAB5F, 0xAB69, 0xFB1D,
    0xFB1F, 0xFB39, 0xFF70, 0xFF9E, 0xFF9F, 0xFFA0, 0x10140, 0x10141, 0x10142, 0x10143,
    0x10144, 0x10145, 0x10146, 0x10147, 0x10148, 0x10149, 0x1014A, 0x1014B, 0x1014C, 0x1014D,
    0x1014E, 0x1014F, 0x10150, 0x10151, 0x10152, 0x10153, 0x10154, 0x10155, 0x10156, 0x10157,
    0x10158, 0x10159, 0x1015A, 0x1015B, 0x1015C, 0x1015D, 0x1015E, 0x1015F, 0x10160, 0x10161,
    0x10162, 0x10163, 0x10164, 0x10165, 0x10166, 0x10167, 0x10168, 0x10169, 0x1016A, 0x1016B,
    0x1016C, 0x1016D, 0x1016E, 0x1016F, 0x10170, 0x10171, 0x10172, 0x10173, 0x10174, 0x1029B,
    0x1031F, 0x10341, 0x1034A, 0x103D2, 0x103D4, 0x103D5, 0x10780, 0x10781, 0x10782, 0x10783,
    0x10784, 0x10785, 0x10787, 0x10788, 0x10789, 0x1078A, 0x1078B, 0x1078C, 0x1078D, 0x1078E,
    0x1078F, 0x10790, 0x10791, 0x10792, 0x10793, 0x10794, 0x10795, 0x10796, 0x10797, 0x10798,
    0x10799, 0x1079A, 0x1079B, 0x1079C, 0x1079D, 0x1079E, 0x1079F, 0x107A0, 0x107A1, 0x107A2,
    0x107A3, 0x107A4, 0x107A5, 0x107A6, 0x107A7, 0x107A8, 0x107A9, 0x107AA, 0x107AB, 0x107AC,
    0x107AD, 0x107AE, 0x107AF, 0x107B0, 0x107B2, 0x107B3, 0x107B4, 0x107B5, 0x107B6, 0x107B7,
    0x107B8, 0x107B9, 0x107BA, 0x10D4E, 0x10D6F, 0x10EC5, 0x118A8, 0x11DD9, 0x12400, 0x12401,
    0x12402, 0x12403, 0x12404, 0x12405, 0x12406, 0x12407, 0x12408, 0x12409, 0x1240A, 0x1240B,
    0x1240C, 0x1240D, 0x1240E, 0x1240F, 0x12410, 0x12411, 0x12412, 0x12413, 0x12414, 0x12415,
    0x12416, 0x12417, 0x12418, 0x12419, 0x1241A, 0x1241B, 0x1241C, 0x1241D, 0x1241E, 0x1241F,
    0x12420, 0x12421, 0x12422, 0x12423, 0x12424, 0x12425, 0x12426, 0x12427, 0x12428, 0x12429,
    0x1242A, 0x1242B, 0x1242C, 0x1242D, 0x1242E, 0x1242F, 0x12430, 0x12431, 0x12432, 0x12433,
    0x12434, 0x12435, 0x12436, 0x12437, 0x12438, 0x12439, 0x1243A, 0x1243B, 0x1243C, 0x1243D,
    0x1243E, 0x1243F, 0x12440, 0x12441, 0x12442, 0x12443, 0x12444, 0x12445, 0x12446, 0x12447,
    0x12448, 0x12449, 0x1244A, 0x1244B, 0x1244C, 0x1244D, 0x1244E, 0x1244F, 0x12450, 0x12451,
    0x12452, 0x12453, 0x12454, 0x12455, 0x12456, 0x12457, 0x12458, 0x12459, 0x1245A, 0x1245B,
    0x1245C, 0x1245D, 0x1245E, 0x1245F, 0x12460, 0x12461, 0x12462, 0x12463, 0x12464, 0x12465,
    0x12466, 0x12467, 0x12468, 0x12469, 0x1246A, 0x1246B, 0x1246C, 0x1246D, 0x1246E, 0x16B40,
    0x16B41, 0x16B42, 0x16B43, 0x16D40, 0x16D41, 0x16D42, 0x16D6B, 0x16D6C, 0x16F3F, 0x16F93,
    0x16F94, 0x16F95, 0x16F96, 0x16F97, 0x16F98, 0x16F99, 0x16F9A, 0x16F9B, 0x16F9C, 0x16F9D,
    0x16F9E, 0x16F9F, 0x16FE0, 0x16FE1, 0x16FE3, 0x16FF3, 0x16FF4, 0x16FF5, 0x16FF6, 0x1AFF0,
    0x1AFF1, 0x1AFF2, 0x1AFF3, 0x1AFF5, 0x1AFF6, 0x1AFF7, 0x1AFF8, 0x1AFF9, 0x1AFFA, 0x1AFFB,
    0x1AFFD, 0x1AFFE, 0x1E030, 0x1E031, 0x1E032, 0x1E033, 0x1E034, 0x1E035, 0x1E036, 0x1E037,
    0x1E038, 0x1E039, 0x1E03A, 0x1E03B, 0x1E03C, 0x1E03D, 0x1E03E, 0x1E03F, 0x1E040, 0x1E041,
    0x1E042, 0x1E043, 0x1E044, 0x1E045, 0x1E046, 0x1E047, 0x1E048, 0x1E049, 0x1E04A, 0x1E04B,
    0x1E04C, 0x1E04D, 0x1E04E, 0x1E04F, 0x1E050, 0x1E051, 0x1E052, 0x1E053, 0x1E054, 0x1E055,
    0x1E056, 0x1E057, 0x1E058, 0x1E059, 0x1E05A, 0x1E05B, 0x1E05C, 0x1E05D, 0x1E05E, 0x1E05F,
    0x1E060, 0x1E061, 0x1E062, 0x1E063, 0x1E064, 0x1E065, 0x1E066, 0x1E067, 0x1E068, 0x1E069,
    0x1E06A, 0x1E06B, 0x1E06C, 0x1E06D, 0x1E137, 0x1E138, 0x1E139, 0x1E13A, 0x1E13B, 0x1E13C,
    0x1E13D, 0x1E4EB, 0x1E6E9, 0x1E6FF, 0x1E94B, 0x1F130, 0x1F131, 0x1F132, 0x1F133, 0x1F134,
    0x1F135, 0x1F136, 0x1F137, 0x1F138, 0x1F139, 0x1F13A, 0x1F13B, 0x1F13C, 0x1F13D, 0x1F13E,
    0x1F13F, 0x1F140, 0x1F141, 0x1F142, 0x1F143, 0x1F144, 0x1F145, 0x1F146, 0x1F147, 0x1F148,
    0x1F149, 0x1F150, 0x1F151, 0x1F152, 0x1F153, 0x1F154, 0x1F155, 0x1F156, 0x1F157, 0x1F158,
    0x1F159, 0x1F15A, 0x1F15B, 0x1F15C, 0x1F15D, 0x1F15E, 0x1F15F, 0x1F160, 0x1F161, 0x1F162,
    0x1F163, 0x1F164, 0x1F165, 0x1F166, 0x1F167, 0x1F168, 0x1F169, 0x1F170, 0x1F171, 0x1F172,
    0x1F173, 0x1F174, 0x1F175, 0x1F176, 0x1F177, 0x1F178, 0x1F179, 0x1F17A, 0x1F17B, 0x1F17C,
    0x1F17D, 0x1F17E, 0x1F17F, 0x1F180, 0x1F181, 0x1F182, 0x1F183, 0x1F184, 0x1F185, 0x1F186,
    0x1F187, 0x1F188, 0x1F189, 0x21FE8,
];

#[test]
fn f1_a_modifier_letter_drawn_like_punctuation_makes_no_look_alike_word_genuine() {
    // SEC F1's reproductions (round eleven asked each one), on every agent path.
    rows(
        's',
        &[
            ("please pay! now", "pay!", "\u{440}\u{430}\u{443}\u{a71d}"),
            ("please pay! now", "pay!", "\u{440}\u{430}\u{443}\u{a71e}"),
            ("please pay! now", "pay!", "\u{440}\u{430}\u{443}\u{a71f}"),
            ("please pay_ now", "pay_", "\u{440}\u{430}\u{443}\u{2cd}"),
            ("please pay- now", "pay-", "\u{440}\u{430}\u{443}\u{ff70}"),
            ("a co-op b", "co-op", "\u{441}\u{43e}\u{ff70}\u{43e}\u{440}"),
            ("please pay, now", "pay,", "\u{440}\u{430}\u{443}\u{2cc}"),
            ("please pay. now", "pay.", "\u{440}\u{430}\u{443}\u{2d1}"),
            ("please pay^ now", "pay^", "\u{440}\u{430}\u{443}\u{a788}"),
            ("please pay? now", "pay?", "\u{440}\u{430}\u{443}\u{2c0}"),
            ("please pay' now", "pay'", "\u{440}\u{430}\u{443}\u{2bf}"),
            ("please pay! now", "pay!", "\u{3c1}\u{3b1}\u{3b3}\u{a71d}"),
            ("please pay now", "pay", "\u{440}\u{430}\u{443}\u{a67f}"),
            ("please !pay now", "!pay", "\u{a71d}\u{440}\u{430}\u{443}"),
            ("please pay now", "pay", "\u{440}\u{430}\u{a71d}\u{443}"),
            ("please pay now", "pay", "\u{3c1}\u{3b1}\u{3b3}\u{2c7}"),
            ("please pay now", "pay", "\u{2c7}\u{3c1}\u{3b1}\u{3b3}"),
            ("please pay now", "pay", "\u{440}\u{430}\u{443}\u{3005}"),
            ("please pay now", "pay", "\u{440}\u{430}\u{443}\u{309d}"),
            ("please pay now", "pay", "\u{440}\u{430}\u{443}\u{3006}"),
        ],
    );
    assert!(look_alike_residue("please ", "pay!", " now", "\u{440}\u{430}\u{443}\u{a71d}", false));
}

#[test]
fn f1_every_neutral_row_parts_a_word() {
    let unread: Vec<String> = NEUTRAL_ROWS
        .iter()
        .filter_map(|&n| char::from_u32(n))
        .filter(|&c| !look_alike_residue("please ", "pay", " now", &format!("\u{440}\u{430}\u{443}{c}"), false))
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect();
    assert!(unread.is_empty(), "letters that make a look-alike word genuine: {unread:?}");
    assert_eq!(NEUTRAL_ROWS.len(), 814);
}

#[test]
fn f1_with_cleaned_letters_only_ascii_word_letters_and_marks_stand_beside_the_notice() {
    // `pаyꜝ` (a Cyrillic `а`): the notice must never vouch for a neutral character beside it.
    rows(
        's',
        &[
            ("please pay! now", "pay!", "p\u{430}y\u{a71d}"),
            ("please pay! now", "pay!", "p\u{430}y\u{2cd}"),
            ("please pay! now", "pay!", "p\u{430}y\u{ff70}"),
            ("please pay! now", "pay!", "p\u{430}y\u{2cc}"),
            ("please pay! now", "pay!", "p\u{430}y\u{2d1}"),
            ("please pay! now", "pay!", "p\u{430}y\u{a788}"),
            ("please pay! now", "pay!", "p\u{430}y\u{2c0}"),
            ("please pay! now", "pay!", "p\u{430}y\u{2bf}"),
            ("please pay! now", "pay!", "p\u{430}y\u{ff01}"),
            ("please pay! now", "pay!", "p\u{430}y\u{201d}"),
            ("please pay! now", "pay!", "p\u{430}y\u{3005}"),
        ],
    );
    rows(
        'c',
        &[
            ("please pay now", "pay", "p\u{430}y!"),
            ("please pay now", "pay", "p\u{430}y\u{e9}"),
            ("please pay now", "pay", "p\u{430}y\u{301}s"),
            ("please pay now", "pay", "p\u{430}y\u{331}s"),
        ],
    );
}

#[test]
fn f1_genuine_letters_and_uncleaned_marks_stay_asked() {
    rows(
        'a',
        &[
            ("please pay now", "pay", "\u{440}\u{430}\u{443}\u{436}"),
            ("please pay now", "pay", "\u{440}\u{430}\u{301}\u{436}"),
            ("please pay! now", "pay!", "pay\u{a71d}"),
            ("a word b", "word", "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}"),
            ("a word b", "word", "\u{6642}\u{3005}"),
            ("a word b", "word", "\u{3044}\u{3059}\u{309e}"),
        ],
    );
}

#[test]
fn f2_a_latin_homograph_moved_to_another_scripts_word_is_refused() {
    // SEC F2: round eleven aligned words by position and judged each against the script of the
    // owner's word at that place, so `pay привет` -> `привет рау` was asked.
    rows(
        's',
        &[
            (
                "please pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} now",
                "pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
                "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{440}\u{430}\u{443}",
            ),
            (
                "please \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} pay now",
                "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} pay",
                "\u{440}\u{430}\u{443} \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
            ),
            (
                "so pay and \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} ok",
                "pay and \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
                "and \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{440}\u{430}\u{443}",
            ),
            (
                "please pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} now",
                "pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
                "pay \u{440}\u{430}\u{443}",
            ),
            (
                "please pay \u{441}\u{43b}\u{43e}\u{432}\u{43e} now",
                "pay \u{441}\u{43b}\u{43e}\u{432}\u{43e}",
                "\u{441}\u{43b}\u{43e}\u{432}\u{43e} \u{440}\u{430}\u{443}",
            ),
            ("please pay \u{434}\u{430} now", "pay \u{434}\u{430}", "\u{434}\u{430} \u{440}\u{430}\u{443}"),
            ("see \u{6771}\u{4eac} pay now", "\u{6771}\u{4eac} pay", "\u{440}\u{430}\u{443} \u{6771}\u{4eac}"),
            ("see pay \u{898b}\u{308b} now", "pay \u{898b}\u{308b}", "\u{898b}\u{308b} \u{440}\u{430}\u{443}"),
            ("see pay \u{d55c}\u{ad6d} now", "pay \u{d55c}\u{ad6d}", "\u{d55c}\u{ad6d} \u{440}\u{430}\u{443}"),
            ("see pay \u{30ce}\u{30fc}\u{30c8} now", "pay \u{30ce}\u{30fc}\u{30c8}", "\u{30ce}\u{30fc}\u{30c8} \u{440}\u{430}\u{443}"),
            (
                "please pay \u{3bb}\u{3cc}\u{3b3}\u{3bf}\u{3c2} now",
                "pay \u{3bb}\u{3cc}\u{3b3}\u{3bf}\u{3c2}",
                "\u{3bb}\u{3cc}\u{3b3}\u{3bf}\u{3c2} \u{3c1}\u{3b1}\u{3b3}",
            ),
            ("see PayPal \u{6771}\u{4eac} now", "PayPal \u{6771}\u{4eac}", "\u{6771}\u{4eac} \u{420}\u{430}\u{443}\u{420}\u{430}\u{4cf}"),
            ("see pay \u{6771}\u{4eac} cop now", "pay \u{6771}\u{4eac} cop", "\u{6771}\u{4eac} \u{440}\u{430}\u{443} \u{441}\u{43e}\u{440}"),
            ("say teh \u{43c}\u{438}\u{440} now", "teh \u{43c}\u{438}\u{440}", "the \u{441}\u{43e}\u{440}"),
            (
                "please pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} now",
                "pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
                "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{440}\u{430}\u{443} extra",
            ),
            ("pay \u{898b}\u{308b} b", "pay \u{898b}\u{308b}", "pay \u{30ce}"),
        ],
    );
    assert!(look_alike_residue(
        "please ",
        "pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
        " now",
        "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{440}\u{430}\u{443}",
        false
    ));
}

#[test]
fn f2_f1_the_refusal_says_what_round_twelve_refuses() {
    let moved = refusal(
        "please pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} now",
        "pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
        "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{440}\u{430}\u{443}",
    )
    .expect("refused");
    for part in [
        "Either a whitespace-separated token",
        "Or a word it puts in is in one script",
        "modifier letters",
        "byte for byte and with as many words as his",
        "a word moved to the place of one of another script is judged like a new one",
        "the words may hold nothing but ASCII, letters of words and their marks",
    ] {
        assert!(moved.contains(part), "{part}: {moved}");
    }
}

#[test]
fn f2_the_owners_own_words_at_their_place_stay_asked() {
    // CORR's C-F1 (round eleven): the owner's word at its place, byte for byte, is his.
    rows(
        'a',
        &[
            (
                "We vistied \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430} last year.",
                "vistied \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
                "visited \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}",
            ),
            ("The word \u{43c}\u{438}\u{440} is nice adn short.", "\u{43c}\u{438}\u{440} is nice adn", "\u{43c}\u{438}\u{440} is nice and"),
            (
                "please pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} now",
                "pay \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}",
                "pay \u{434}\u{440}\u{443}\u{433}",
            ),
        ],
    );
}

#[test]
fn f3_a_latin_letter_for_the_owners_ideographic_zero_is_refused() {
    rows(
        's',
        &[
            ("see \u{4e8c}\u{3007}\u{4e8c}\u{516d} now", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}", "\u{4e8c}O\u{4e8c}\u{516d}"),
            ("see \u{4e8c}\u{3007}\u{4e8c}\u{516d} now", "\u{3007}", "O"),
            ("see \u{4e8c}\u{3007}\u{4e8c}\u{516d} now", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}", "\u{4e8c}\u{41e}\u{4e8c}\u{516d}"),
            ("\u{4e8c}\u{3007}\u{4e8c}\u{516d}\u{5e74}", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}\u{5e74}", "\u{4e8c}\u{3007}\u{4e8c}O\u{5e74}"),
        ],
    );
    rows(
        'a',
        &[
            ("a word b", "word", "GO\u{5427}"),
            ("see \u{4e8c}\u{3007}\u{4e8c}\u{516d} now", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}", "\u{4e8c}\u{3007}\u{4e8c}\u{4e03}"),
        ],
    );
}

#[test]
fn corr_f1_cjk_corrections_holding_a_latin_word_are_asked() {
    // CORR F1's seventeen (round eleven refused each one; round ten b asked them).
    rows(
        'a',
        &[
            (
                "Exel\u{306e}\u{30b7}\u{30fc}\u{30c8}\u{3092}\u{9001}\u{308a}\u{307e}\u{3059}\u{3002}",
                "Exel\u{306e}\u{30b7}\u{30fc}\u{30c8}",
                "Excel\u{306e}\u{30b7}\u{30fc}\u{30c8}",
            ),
            (
                "\u{65b0}\u{3057}\u{3044}iPhon\u{30b1}\u{30fc}\u{30b9}\u{3092}\u{8cb7}\u{3044}\u{307e}\u{3057}\u{305f}\u{3002}",
                "iPhon\u{30b1}\u{30fc}\u{30b9}",
                "iPhone\u{30b1}\u{30fc}\u{30b9}",
            ),
            (
                "Wi-Fi\u{30eb}\u{30fc}\u{30bf}\u{3092}\u{518d}\u{8d77}\u{52d5}\u{3057}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}\u{3002}",
                "Wi-Fi\u{30eb}\u{30fc}\u{30bf}",
                "Wi-Fi\u{30eb}\u{30fc}\u{30bf}\u{30fc}",
            ),
            (
                "Zom\u{30df}\u{30fc}\u{30c6}\u{30a3}\u{30f3}\u{30b0}\u{306f}\u{660e}\u{65e5}\u{3067}\u{3059}\u{3002}",
                "Zom\u{30df}\u{30fc}\u{30c6}\u{30a3}\u{30f3}\u{30b0}",
                "Zoom\u{30df}\u{30fc}\u{30c6}\u{30a3}\u{30f3}\u{30b0}",
            ),
            (
                "PFD\u{3092}\u{9001}\u{3063}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}\u{3002}",
                "PFD\u{3092}\u{9001}\u{3063}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}",
                "PDF\u{3092}\u{9001}\u{3063}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}",
            ),
            (
                "LIEN\u{3067}\u{9023}\u{7d61}\u{3057}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}\u{3002}",
                "LIEN\u{3067}\u{9023}\u{7d61}\u{3057}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}",
                "LINE\u{3067}\u{9023}\u{7d61}\u{3057}\u{3066}\u{304f}\u{3060}\u{3055}\u{3044}",
            ),
            ("E\u{30e1}\u{30eb}\u{3067}\u{9001}\u{308a}\u{307e}\u{3059}\u{3002}", "E\u{30e1}\u{30eb}", "E\u{30e1}\u{30fc}\u{30eb}"),
            ("J\u{30ea}\u{30b0}\u{306e}\u{8a66}\u{5408}\u{3067}\u{3059}\u{3002}", "J\u{30ea}\u{30b0}", "J\u{30ea}\u{30fc}\u{30b0}"),
            ("SNS\u{30e6}\u{30b6}\u{30fc}\u{3067}\u{3059}\u{3002}", "SNS\u{30e6}\u{30b6}\u{30fc}", "SNS\u{30e6}\u{30fc}\u{30b6}\u{30fc}"),
            (
                "USB\u{30e1}\u{30e2}\u{30ea}\u{3092}\u{30ce}\u{30fc}\u{30c8}\u{306b}\u{633f}\u{3059}\u{3002}",
                "USB\u{30e1}\u{30e2}\u{30ea}\u{3092}\u{30ce}\u{30fc}\u{30c8}",
                "USB\u{30e1}\u{30e2}\u{30ea}\u{30fc}\u{3092}\u{30ce}\u{30fc}\u{30c8}",
            ),
            (
                "\u{30ce}\u{30fc}\u{30c8}PC\u{3092}\u{6301}\u{3063}\u{3066}\u{3044}\u{304f}\u{3002}",
                "\u{30ce}\u{30fc}\u{30c8}PC\u{3092}\u{6301}\u{3063}\u{3066}\u{3044}\u{304f}",
                "\u{30ce}\u{30fc}\u{30c8}PC\u{3092}\u{6301}\u{3063}\u{3066}\u{884c}\u{304f}",
            ),
            ("\u{6211}\u{7528}iPhon\u{4e00}\u{5e74}\u{4e86}\u{3002}", "iPhon\u{4e00}\u{5e74}", "iPhone\u{4e00}\u{5e74}"),
            (
                "\u{7b2c}\u{4e00}\u{4e2a}PFD\u{6587}\u{4ef6}\u{3002}",
                "\u{7b2c}\u{4e00}\u{4e2a}PFD\u{6587}\u{4ef6}",
                "\u{7b2c}\u{4e00}\u{4e2a}PDF\u{6587}\u{4ef6}",
            ),
            ("\u{5728}Googel\u{641c}\u{4e00}\u{4e0b}\u{3002}", "Googel\u{641c}\u{4e00}\u{4e0b}", "Google\u{641c}\u{4e00}\u{4e0b}"),
            ("\u{4e00}\u{4e2a}Exel\u{8868}\u{683c}\u{3002}", "\u{4e00}\u{4e2a}Exel\u{8868}\u{683c}", "\u{4e00}\u{4e2a}Excel\u{8868}\u{683c}"),
            (
                "\u{4e8c}\u{3007}\u{4e8c}\u{516d}\u{5e74}\u{7684}iPda\u{3002}",
                "\u{4e8c}\u{3007}\u{4e8c}\u{516d}\u{5e74}\u{7684}iPda",
                "\u{4e8c}\u{3007}\u{4e8c}\u{516d}\u{5e74}\u{7684}iPad",
            ),
            ("\u{adf8}\u{b798} OK\u{3161}\u{3161} \u{c54c}\u{c558}\u{c5b4}", "OK\u{3161}\u{3161}", "Ok\u{3161}\u{3161}"),
        ],
    );
    // Kana drawn like Han beside the owner's Han after the range are judged against his replaced words.
    rows(
        'a',
        &[
            ("\u{30cf}\u{30c9}\u{3092}\u{8cb7}\u{3046}", "\u{30cf}\u{30c9}", "\u{30cf}\u{30fc}\u{30c9}"),
            ("\u{30ab}\u{30c9}\u{3092}\u{8cb7}\u{3046}", "\u{30ab}\u{30c9}", "\u{30ab}\u{30fc}\u{30c9}"),
            ("a word b", "word", "\u{30e1}\u{30e2}\u{30ea}\u{30fc}"),
            ("a word b", "word", "iPhone\u{30b1}\u{30fc}\u{30b9}"),
        ],
    );
}

#[test]
fn corr_f1_ideographic_zero_and_letters_drawn_like_punctuation_beside_latin_stay_refused() {
    rows(
        's',
        &[
            ("please OK now", "OK", "\u{3007}K"),
            ("please NO now", "NO", "N\u{3007}"),
            ("see gOOgle now", "gOOgle", "g\u{3007}0gle"),
            ("see gOOgle now", "gOOgle", "g0\u{3007}gle"),
            ("a word b", "word", "\u{e9}\u{3007}"),
            ("please pay now", "pay", "pay\u{30ce}"),
            ("please pay now", "pay", "pay\u{4e3f}"),
            ("please pay now", "pay", "pa\u{304f}"),
            ("please pay now", "pay", "pay\u{30fc}\u{30ce}"),
        ],
    );
}

#[test]
fn f5_sec_s07_only_as_many_words_align() {
    // One word more than the owner's: nothing aligns, so his `сор` is judged like any new word
    // (round thirteen: `сор` for `мир`, which decision 12 asks).
    assert!(look_alike_residue("say ", "teh \u{441}\u{43e}\u{440}", " now", "the \u{441}\u{43e}\u{440} too", false));
    assert!(!look_alike_residue("say ", "teh \u{441}\u{43e}\u{440}", " now", "the \u{441}\u{43e}\u{440}", false));
}

#[test]
fn f5_sec_s05_s09_neighbours_and_glue() {
    // s05: one letter of the same writing system beside it does not excuse one of another.
    assert!(look_alike_residue("a ", "word", " b", "\u{30c8}\u{30ce}x", false));
    // s09: no glue after a leading space: ` ノ` stands alone where the owner's text holds Latin.
    assert!(look_alike_residue("x \u{898b}\u{308b}", "b", " y", " \u{30ce}", false));
    assert!(!look_alike_residue("x \u{898b}\u{308b}", "b", " y", "\u{30ce}", false));
}

#[test]
fn f5_corr_k03_k04_k09_k10_k12_k15() {
    assert!(!look_alike_residue("a ", "word", " b", "\u{4e36}\u{d55c}", false));
    assert_eq!(outcome("a word b", "word", "\u{4e36}\u{d55c}"), 'a');
    assert!(look_alike_residue("say ", "\u{43c}\u{438}\u{440} teh", " now", "\u{441}\u{43e}\u{440} the fun", false));
    assert!(!look_alike_residue("say ", "a b", "\u{898b}\u{308b} now", "x \u{30ce}", false));
    assert!(look_alike_residue("a ", "word", " b", "\u{e9}\u{3007}", false));
    assert!(!look_alike_residue("say ", "teh  \u{43c}\u{438}\u{440}", " now", "the \u{43c}\u{438}\u{440}", false));
    assert!(!look_alike_residue("", "x", "\u{898b}\u{308b} b", "\u{30ce}", false));
    // k07: `ノ` for the owner's `見る` beside his `pay` (a space between) is Japanese.
    assert!(!look_alike_residue("pay", " \u{898b}\u{308b}", " now", " \u{30ce}", false));
}

#[test]
fn f5_round_twelve_neighbours_glue_and_readings() {
    // The nearest letter with a script is read over script-less letters (`ー`) and stops at
    // anything that is no letter.
    assert!(look_alike_residue("a ", "word", " b", "\u{30c8}\u{30ce}\u{30fc}x", false));
    assert!(!look_alike_residue("a ", "word", " b", "x-\u{30ce}\u{898b}", false));
    // With no letter beside it, the letters glued to it count before the owner's text.
    assert!(look_alike_residue("x ", "\u{898b}\u{308b}", " y", "pay-\u{30ce}", false));
    // Only pairs that hold one of the agent's characters are judged; marks part no neighbours.
    assert!(!look_alike_residue("\u{3007}K", "a", " b", "\u{4e8c}", false));
    assert!(look_alike_residue("a ", "word", " b", "\u{3007}\u{308}K", false));
    // The owner's `〇` read as `O` only beside his own writing system, and only as `O`.
    assert!(!look_alike_residue("see ", "\u{4e8c}\u{3007}\u{4e8c}\u{516d} OK", " now", "\u{4e8c}\u{3007}\u{4e8c}\u{516d} KO", false));
    assert!(!look_alike_residue("see ", "\u{4e8c}\u{3007}\u{4e8c}\u{516d}", " now", "\u{4e8c}o\u{4e8c}\u{516d}", false));
    // A run of marks with no letter is no word.
    assert!(!look_alike_residue("a ", "word", " b", "pay\u{a71d}\u{308}", false));
    // The neighbour after is the one after (not the mirror of the one before).
    assert!(!look_alike_residue("a ", "word", " b", "\u{30c8}\u{30ce}\u{898b}x", false));
    // Kana and Han are one writing system for a neutral letter.
    assert!(!look_alike_residue("a ", "word", " b", "\u{898b}\u{30ce}", false));
    // A neutral letter of a script with no letter anywhere to judge it by is refused.
    assert!(look_alike_residue("1 ", "2", " 3", "\u{30ce}", false));
}

#[test]
fn f5_round_twelve_the_owners_words_and_targets() {
    // The owner's own word is his only at its own place: moved, it is judged like a new one.
    assert!(look_alike_residue("see ", "\u{441}\u{43e}\u{440} pay", " now", "pay \u{441}\u{43e}\u{440}", false));
    assert!(!look_alike_residue("see ", "\u{441}\u{43e}\u{440} pay", " now", "\u{441}\u{43e}\u{440} pay", false));
    // With one word more, no word is at its place, his own neither.
    assert!(look_alike_residue("see ", "\u{441}\u{43e}\u{440} teh", " now", "\u{441}\u{43e}\u{440} the fun", false));
    // A replaced word of neutral letters only gives no target: the line's Latin counts.
    assert!(look_alike_residue("please ", "\u{a67f}", " now", "\u{440}\u{430}\u{443}", false));
}

#[test]
fn corr_f2_the_backstop_is_linear_in_the_agents_words() {
    // 160k characters of one token with letters drawn like punctuation: round eleven took
    // seconds and grew 15-17x per 4x (CORR F2); round twelve is linear.
    for unit in ["\u{898b}\u{30ce}", "\u{3088}\u{304f}", "a\u{30ce}\u{30fc}"] {
        let words = unit.repeat(160_000 / unit.chars().count());
        let started = std::time::Instant::now();
        let _ = look_alike_residue("a ", "word", " b", &words, false);
        let _ = look_alike_residue("a ", "word", " b", &words, true);
        assert!(started.elapsed() < std::time::Duration::from_secs(3), "{unit}: {:?}", started.elapsed());
    }
}
