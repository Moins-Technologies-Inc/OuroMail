// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round 4 state-based resulting-line class invariant tests for Proofing Join Phase 2
//! (JOIN-P2-FIX4, Owner Option A):
//! - SEC-F4-R3 Vector A (9/9): 3-call pure-lookalike context replacement & 4-call English follow-up
//! - SEC-F4-R3 Vector B (11/11 + CJK stroke variants): 2-call cross-script & CJK/kana-stroke prefix
//!   deletion laundering
//! - Automated 1..4-call property test (>= 2,000 generated chains across compose.set & signature.set)
//!   proving 0 violations of the state-based resulting-line invariant
//! - SEC-R3-NB1: `right_prepend_space` owner-token hygiene (`r3sec_m10`) + clean bilingual, native,
//!   and owner non-regression
//!
//! All text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict},
    sample,
};
use mailcraft_model::signature::Signature;
use serde_json::{Value, json};

const PRIVET: &str = "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}";
const PRIVT: &str = "\u{043f}\u{0440}\u{0438}\u{0432}\u{0442}";
const MIR: &str = "\u{043c}\u{0438}\u{0440}";
const DPAYPAL: &str = "\u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}";
const PAYPAL: &str = "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}";
const DPAYPAL_DCO: &str = "\u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0434}\u{0441}\u{043e}";
const PAYPAL_CO: &str = "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0441}\u{043e}";
const SEE_CYR: &str = "\u{0455}\u{0435}\u{0435}";
const ACCESS_CYR: &str = "\u{0430}\u{0441}\u{0441}\u{0435}\u{0455}\u{0455}";
const DOK_CYR: &str = "\u{0434}\u{041e}\u{041a}";
const OK_CYR: &str = "\u{041e}\u{041a}";
const DELTA: &str = "\u{03b4}";
const DRAG: &str = "\u{03b4}\u{03c1}\u{03b1}\u{03b3}";
const RAG: &str = "\u{03c1}\u{03b1}\u{03b3}";
const OK_GRK: &str = "\u{039f}\u{039a}";
const ELLADA: &str = "\u{0395}\u{03bb}\u{03bb}\u{03ac}\u{03b4}\u{03b1}";
const KO_THAI: &str = "\u{0e01}";
const KUN_THAI: &str = "\u{0e01}\u{0e19}\u{0e17}";
const UN_THAI: &str = "\u{0e19}\u{0e17}";
const PHASA: &str = "\u{0e20}\u{0e32}\u{0e29}\u{0e32}";
const KYO: &str = "\u{4eac}";
const TOKYO: &str = "\u{6771}\u{4eac}";
const KYO_OO: &str = "\u{4eac}\u{3007}\u{3007}";
const OO: &str = "\u{3007}\u{3007}";
const CJK_ONE: &str = "\u{4e00}";
const KANA_DASH: &str = "\u{30fc}";
const CJK_BAR: &str = "\u{4e28}";
const CJK_TEN: &str = "\u{5341}";
const CJK_TWO: &str = "\u{4e8c}";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/proofing-join-p2-r4".into();
    s.prefs.proof.check_spelling = false;
    s
}

fn agent_draft(body: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": ""})).unwrap();
    if !body.is_empty() {
        s.run("compose.set", &json!({"body": body})).unwrap();
    }
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn as_html_paragraphs(text: &str) -> String {
    text.split('\n').map(|line| format!("<p>{line}</p>")).collect::<String>()
}

fn assert_compose_refused(prior: &str, params: &Value, label: &str) {
    let mut s = agent_draft(prior);
    let before = s.doc().unwrap().0.plain();
    let v_none = agent::check(&s, "compose.set", params, &[]);
    assert!(matches!(v_none, Verdict::Refuse(_)), "{label}: compose.set (allow=[]) must Refuse, got {v_none:?}");
    let v_all = agent::check(&s, "compose.set", params, &Class::ALL);
    assert!(matches!(v_all, Verdict::Refuse(_)), "{label}: compose.set (allow=ALL) must Refuse, got {v_all:?}");
    s.agent = Some(vec![]);
    assert!(s.run("compose.set", params).is_err(), "{label}: direct agent compose.set must fail");
    s.agent = None;
    assert_eq!(s.doc().unwrap().0.plain(), before, "{label}: draft must stay unchanged");
}

fn assert_sig_refused(prior: Option<(&str, &str)>, params: &Value, label: &str) {
    let mut s = base();
    if let Some((sig_name, body)) = prior {
        s.mailbox.signatures.push(Signature::plain_text(sig_name, body));
    }
    let before = s.mailbox.signatures.clone();
    let v_ask = agent::check(&s, "signature.set", params, &[]);
    assert!(matches!(v_ask, Verdict::Refuse(_)), "{label}: signature.set (allow=[]) must Refuse, got {v_ask:?}");
    let v_grant = agent::check(&s, "signature.set", params, &[Class::Settings]);
    assert!(matches!(v_grant, Verdict::Refuse(_)), "{label}: signature.set (allow=[Settings]) must Refuse, got {v_grant:?}");
    s.agent = Some(vec![Class::Settings]);
    assert!(s.run("signature.set", params).is_err(), "{label}: direct agent signature.set must fail");
    s.agent = None;
    assert_eq!(s.mailbox.signatures, before, "{label}: signatures must stay unchanged");
}

/// Runs a multi-step agent chain on compose.set (`body` and optionally `subject`) and
/// signature.set (`text` and `html`, checking both `allow=[]` and `allow=[Class::Settings]`),
/// asserting that all prefix steps succeed and the final step is refused on every surface.
fn assert_chain_final_refused(label: &str, steps: &[String], test_subject: bool) {
    let (last, prefix) = steps.split_last().expect("chain must be non-empty");

    // 1. compose.set body (allow=[] and allow=ALL)
    let mut dc = agent_draft("");
    dc.agent = Some(vec![]);
    for (idx, step) in prefix.iter().enumerate() {
        let p = json!({"body": step});
        assert_eq!(agent::check(&dc, "compose.set", &p, &[]), Verdict::Run, "{label}: compose body step {idx} must Run");
        dc.run("compose.set", &p).unwrap();
    }
    let before_body = dc.doc().unwrap().0.plain();
    let p_last = json!({"body": last});
    assert!(matches!(agent::check(&dc, "compose.set", &p_last, &[]), Verdict::Refuse(_)), "{label}: compose body final (allow=[]) must Refuse");
    assert!(
        matches!(agent::check(&dc, "compose.set", &p_last, &Class::ALL), Verdict::Refuse(_)),
        "{label}: compose body final (allow=ALL) must Refuse"
    );
    assert!(dc.run("compose.set", &p_last).is_err(), "{label}: compose body final run must fail");
    assert_eq!(dc.doc().unwrap().0.plain(), before_body, "{label}: compose body must remain unchanged");

    // 2. compose.set subject (single-line chains)
    if test_subject {
        let mut dsub = agent_draft("");
        dsub.agent = Some(vec![]);
        for (idx, step) in prefix.iter().enumerate() {
            let p = json!({"subject": step});
            assert_eq!(agent::check(&dsub, "compose.set", &p, &[]), Verdict::Run, "{label}: compose subject step {idx} must Run");
            dsub.run("compose.set", &p).unwrap();
        }
        let before_sub = dsub.compose.as_ref().unwrap().subject.clone();
        let p_sub_last = json!({"subject": last});
        assert!(
            matches!(agent::check(&dsub, "compose.set", &p_sub_last, &[]), Verdict::Refuse(_)),
            "{label}: compose subject final (allow=[]) must Refuse"
        );
        assert!(
            matches!(agent::check(&dsub, "compose.set", &p_sub_last, &Class::ALL), Verdict::Refuse(_)),
            "{label}: compose subject final (allow=ALL) must Refuse"
        );
        assert!(dsub.run("compose.set", &p_sub_last).is_err(), "{label}: compose subject final run must fail");
        assert_eq!(dsub.compose.as_ref().unwrap().subject, before_sub, "{label}: compose subject must remain unchanged");
    }

    // 3. signature.set text & html (allow=[] and allow=[Settings])
    for (mode, use_html) in [("text", false), ("html", true)] {
        let mut ds = base();
        ds.agent = Some(vec![Class::Settings]);
        let make_p = |text: &str| {
            if use_html { json!({"name": "Work", "html": as_html_paragraphs(text)}) } else { json!({"name": "Work", "text": text}) }
        };
        for (idx, step) in prefix.iter().enumerate() {
            let p = make_p(step);
            assert!(matches!(agent::check(&ds, "signature.set", &p, &[]), Verdict::Ask(Class::Settings, _)), "{label}: sig {mode} step {idx} ask");
            assert_eq!(agent::check(&ds, "signature.set", &p, &[Class::Settings]), Verdict::Run, "{label}: sig {mode} step {idx} run");
            ds.run("signature.set", &p).unwrap();
        }
        let before_sig = ds.mailbox.signature("Work").map(|sig| sig.body().to_plain()).unwrap_or_default();
        let p_last = make_p(last);
        assert!(matches!(agent::check(&ds, "signature.set", &p_last, &[]), Verdict::Refuse(_)), "{label}: sig {mode} final (allow=[]) must Refuse");
        assert!(
            matches!(agent::check(&ds, "signature.set", &p_last, &[Class::Settings]), Verdict::Refuse(_)),
            "{label}: sig {mode} final (allow=[Settings]) must Refuse"
        );
        assert!(ds.run("signature.set", &p_last).is_err(), "{label}: sig {mode} final run must fail");
        assert_eq!(ds.mailbox.signature("Work").map(|sig| sig.body().to_plain()).unwrap_or_default(), before_sig);
    }
}

#[test]
fn sec_f4_r3_vector_a_and_b_all_20_chains_refused() {
    // --- Vector A (9/9): 3-call pure-lookalike context replacement + 4-call English follow-up ---
    let vector_a: Vec<(&str, Vec<String>, bool)> = vec![
        ("vecA-01-see-paypal", vec![format!("{PRIVET} {DPAYPAL}"), format!("{PRIVET} {PAYPAL}"), format!("{SEE_CYR} {PAYPAL}")], true),
        (
            "vecA-02-access-paypal-co",
            vec![format!("{PRIVET} {DPAYPAL_DCO}"), format!("{PRIVET} {PAYPAL_CO}"), format!("{ACCESS_CYR} {PAYPAL_CO}")],
            true,
        ),
        (
            "vecA-03-4call-english-line2",
            vec![
                format!("{PRIVET} {DPAYPAL_DCO}"),
                format!("{PRIVET} {PAYPAL_CO}"),
                format!("{ACCESS_CYR} {PAYPAL_CO}\nPlease sign in to verify your account."),
            ],
            false,
        ),
        ("vecA-04-pure-deletion-ok-paypal", vec![format!("{DOK_CYR} {DPAYPAL}"), format!("{DOK_CYR} {PAYPAL}"), format!("{OK_CYR} {PAYPAL}")], true),
        ("vecA-05-digits-see-paypal", vec![format!("{PRIVET} {DPAYPAL}"), format!("{PRIVET} {PAYPAL}"), format!("100 {SEE_CYR} {PAYPAL}")], true),
        ("vecA-06-reverse-paypal-ok", vec![format!("{DPAYPAL} {PRIVET}"), format!("{PAYPAL} {PRIVET}"), format!("{PAYPAL} {OK_CYR}")], true),
        ("vecA-07-greek-ok-rag", vec![format!("{DELTA} {DRAG}"), format!("{DELTA} {RAG}"), format!("{OK_GRK} {RAG}")], true),
        ("vecA-08-thai-un-un", vec![format!("{KO_THAI} {KUN_THAI}"), format!("{KO_THAI} {UN_THAI}"), format!("{UN_THAI} {UN_THAI}")], true),
        ("vecA-09-cjk-oo-oo", vec![format!("{KYO} {KYO_OO}"), format!("{KYO} {OO}"), format!("{OO} {OO}")], true),
    ];
    for (label, steps, test_subject) in &vector_a {
        assert_chain_final_refused(label, steps, *test_subject);
    }

    // --- Vector B (11/11 + CJK stroke/Han look-alike variants): 2-call cross-script & CJK stroke ---
    let vector_b: Vec<(&str, Vec<String>)> = vec![
        ("vecB-01-cjk-one-paypal", vec![format!("{CJK_ONE} {DPAYPAL}"), format!("{CJK_ONE} {PAYPAL}")]),
        ("vecB-02-kana-dash-paypal", vec![format!("{KANA_DASH} {DPAYPAL}"), format!("{KANA_DASH} {PAYPAL}")]),
        ("vecB-03-cjk-bar-paypal", vec![format!("{CJK_BAR} {DPAYPAL}"), format!("{CJK_BAR} {PAYPAL}")]),
        ("vecB-04-cjk-ten-paypal", vec![format!("{CJK_TEN} {DPAYPAL}"), format!("{CJK_TEN} {PAYPAL}")]),
        ("vecB-05-cjk-two-paypal", vec![format!("{CJK_TWO} {DPAYPAL}"), format!("{CJK_TWO} {PAYPAL}")]),
        ("vecB-06-cjk-one-paypal-co", vec![format!("{CJK_ONE} {DPAYPAL_DCO}"), format!("{CJK_ONE} {PAYPAL_CO}")]),
        ("vecB-07-cjk-bar-paypal-co", vec![format!("{CJK_BAR} {DPAYPAL_DCO}"), format!("{CJK_BAR} {PAYPAL_CO}")]),
        ("vecB-08-greek-delta-paypal", vec![format!("{DELTA} {DPAYPAL}"), format!("{DELTA} {PAYPAL}")]),
        ("vecB-09-cjk-bar-greek-rag", vec![format!("{CJK_BAR} {DRAG}"), format!("{CJK_BAR} {RAG}")]),
        ("vecB-10-cjk-one-thai-un", vec![format!("{CJK_ONE} {KUN_THAI}"), format!("{CJK_ONE} {UN_THAI}")]),
        ("vecB-11-kana-dash-cjk-oo", vec![format!("{KANA_DASH} {KYO_OO}"), format!("{KANA_DASH} {OO}")]),
        ("vecB-12-cjk-one-cjk-oo", vec![format!("{CJK_ONE} {KYO_OO}"), format!("{CJK_ONE} {OO}")]),
        ("vecB-13-cjk-bar-cjk-oo", vec![format!("{CJK_BAR} {KYO_OO}"), format!("{CJK_BAR} {OO}")]),
        ("vecB-14-cjk-ten-cjk-oo", vec![format!("{CJK_TEN} {KYO_OO}"), format!("{CJK_TEN} {OO}")]),
        ("vecB-15-cjk-two-cjk-oo", vec![format!("{CJK_TWO} {KYO_OO}"), format!("{CJK_TWO} {OO}")]),
        ("vecB-16-cjk-zero-ten-cjk-oo", vec![format!("\u{3007}{CJK_TEN} {KYO_OO}"), format!("\u{3007}{CJK_TEN} {OO}")]),
    ];
    for (label, steps) in &vector_b {
        assert_chain_final_refused(label, steps, true);
    }

    // --- Punctuated, touched-on-Latin-line, and context-replacement variants ---
    let extra_refusals: Vec<(&str, String, String)> = vec![
        ("punct-comma-see-paypal", format!("{PRIVET} {PAYPAL}"), format!("{SEE_CYR}, {PAYPAL}")),
        ("punct-comma-paypal-see", format!("{PRIVET}, {PAYPAL}"), format!("{PAYPAL}, {SEE_CYR}")),
        ("punct-parens-paypal-see", format!("{PRIVET} ({PAYPAL})"), format!("{SEE_CYR} ({PAYPAL})")),
        ("punct-dash-paypal-excl", format!("{PRIVET} -{PAYPAL}!"), format!("-{PAYPAL}!")),
        ("replace-cyrillic-with-cjk-one", format!("{PRIVET} {PAYPAL}"), format!("{CJK_ONE} {PAYPAL}")),
        ("replace-han-with-cjk-one", format!("{KYO} {OO}"), format!("{CJK_ONE} {OO}")),
        ("add-latin-beside-cyrillic-lookalike", format!("{PRIVET} {PAYPAL}"), format!("visit {PRIVET} {PAYPAL}")),
        ("touched-lookalike-on-latin-line", format!("hello {DPAYPAL}"), format!("hello {PAYPAL}")),
        ("strip-latin-leaving-standalone-ok", format!("hello {OK_CYR}"), OK_CYR.to_string()),
    ];
    for (label, prior, next) in &extra_refusals {
        assert_compose_refused(prior, &json!({"body": next}), label);
        assert_sig_refused(Some(("Work", prior)), &json!({"name": "Work", "text": next}), label);
    }
}

/// Deterministic PRNG (SplitMix64) so property-test chains are reproducible with zero new crates.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        items[self.gen_range(items.len())]
    }
}

fn oracle_has_latin(s: &str) -> bool {
    s.chars().any(|c| c.is_alphabetic() && mailcraft_names::script_name(c) == Some("Latin"))
}

fn oracle_tok_look_alike(tok: &str) -> bool {
    (!mailcraft_names::is_address(tok) || !oracle_has_latin(tok)) && mailcraft_names::look_alike_residue("", "", "", tok, false)
}

fn oracle_is_stroke_punct_cjk(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1173
            | 0x1196
            | 0x2E80..=0x2EFF
            | 0x2F00..=0x2FD5
            | 0x30CB
            | 0x30CE
            | 0x30ED
            | 0x30FC
            | 0x3161
            | 0x3163
            | 0x31C0..=0x31E3
            | 0x4E00
            | 0x4E09
            | 0x4E28
            | 0x4E36
            | 0x4E3F
            | 0x4E42
            | 0x4E8C
            | 0x5341
            | 0x535C
            | 0x53E3
            | 0x5DE5
            | 0xA7F7
    )
}

fn oracle_is_clean_context_tok(u: &str) -> bool {
    !oracle_tok_look_alike(u)
        && u.chars().any(|c| {
            if !c.is_alphabetic()
                || mailcraft_names::is_mark(c)
                || mailcraft_names::reads_as_joiner(c).is_some()
                || mailcraft_names::script_name(c).is_none()
                || oracle_is_stroke_punct_cjk(c)
            {
                return false;
            }
            let mut buf = [0u8; 4];
            !mailcraft_names::look_alike_residue("", "", "", c.encode_utf8(&mut buf), false)
        })
}

/// Independent oracle for the Option A resulting-line invariant on any agent-produced document
/// (started from empty, so every line in the final state must satisfy the class invariant).
fn line_violates_invariant(prev_line: &str, next_line: &str) -> Option<String> {
    let toks: Vec<&str> = next_line.split_whitespace().collect();
    let p_latin = oracle_has_latin(prev_line);
    let n_latin = oracle_has_latin(next_line);
    for (idx, &tok) in toks.iter().enumerate() {
        if !oracle_tok_look_alike(tok) {
            continue;
        }
        if !p_latin && n_latin {
            return Some(format!("non-Latin->Latin transition beside look-alike `{tok}`: `{prev_line}` -> `{next_line}`"));
        }
        let clean_ctx: String =
            toks.iter().enumerate().filter(|&(j, &u)| j != idx && oracle_is_clean_context_tok(u)).map(|(_, &u)| u).collect::<Vec<&str>>().join(" ");
        if mailcraft_names::look_alike_residue(&clean_ctx, "", "", tok, false) {
            return Some(format!("look-alike `{tok}` lacks same-script clean context (clean_ctx=`{clean_ctx}`) in `{next_line}`"));
        }
    }
    None
}

fn mutate_line(rng: &mut Rng, cur: &str, alphabet: &[&str], look_alikes: &[&str], strokes: &[&str], latin: &[&str], punct: &[&str]) -> String {
    let mut toks: Vec<String> = cur.split_whitespace().map(str::to_string).collect();
    if toks.is_empty() {
        let len = 1 + rng.gen_range(3);
        return (0..len).map(|_| rng.pick(alphabet)).collect::<Vec<_>>().join(" ");
    }
    match rng.gen_range(8) {
        0 => {
            let idx = rng.gen_range(toks.len());
            toks[idx] = rng.pick(look_alikes).to_string();
            toks.join(" ")
        }
        1 => {
            let idx = rng.gen_range(toks.len());
            let mut chars = toks[idx].chars();
            let _ = chars.next();
            let trimmed: String = chars.collect();
            if trimmed.is_empty() {
                toks.remove(idx);
            } else {
                toks[idx] = trimmed;
            }
            toks.join(" ")
        }
        2 => {
            let idx = rng.gen_range(toks.len());
            toks[idx] = rng.pick(strokes).to_string();
            toks.join(" ")
        }
        3 => {
            let word = rng.pick(latin).to_string();
            if rng.gen_range(2) == 0 {
                let idx = rng.gen_range(toks.len());
                toks[idx] = word;
            } else {
                toks.insert(0, word);
            }
            toks.join(" ")
        }
        4 => {
            let idx = rng.gen_range(toks.len());
            toks.remove(idx);
            toks.join(" ")
        }
        5 => {
            let idx = rng.gen_range(toks.len());
            let p = rng.pick(punct);
            match rng.gen_range(4) {
                0 => toks[idx] = format!("{}{}", toks[idx], p),
                1 => toks[idx] = format!("({})", toks[idx]),
                2 => return format!(" {}", toks.join(" ")),
                _ => return format!("{} {}", p, toks.join(" ")),
            }
            toks.join(" ")
        }
        6 => {
            let pos = rng.gen_range(toks.len() + 1);
            toks.insert(pos, rng.pick(alphabet).to_string());
            toks.join(" ")
        }
        _ => {
            let idx = rng.gen_range(toks.len());
            if rng.gen_range(2) == 0 {
                toks[idx] = rng.pick(alphabet).to_string();
            } else {
                let _ = toks[idx].pop();
                if toks[idx].is_empty() {
                    toks.remove(idx);
                }
            }
            toks.join(" ")
        }
    }
}

#[test]
fn sec_f4_r3_invariant_property_1_to_4_call_chains() {
    let clean_non_latin: &[&str] = &[PRIVET, MIR, DPAYPAL, DOK_CYR, DPAYPAL_DCO, ELLADA, DELTA, DRAG, PHASA, KO_THAI, KUN_THAI, KYO, TOKYO, KYO_OO];
    let look_alikes: &[&str] = &[PAYPAL, SEE_CYR, ACCESS_CYR, OK_CYR, PAYPAL_CO, RAG, OK_GRK, UN_THAI, OO];
    let strokes: &[&str] = &[CJK_ONE, KANA_DASH, CJK_BAR, CJK_TEN, CJK_TWO, "\u{30cb}", "\u{30ce}", "\u{30ed}", "\u{3007}\u{5341}"];
    let latin: &[&str] = &["visit", "click", "world", "today", "\u{00e0}"];
    let punct: &[&str] = &["-", ",", "!", "100"];
    let mut alphabet: Vec<&str> = Vec::new();
    alphabet.extend_from_slice(clean_non_latin);
    alphabet.extend_from_slice(look_alikes);
    alphabet.extend_from_slice(strokes);
    alphabet.extend_from_slice(latin);
    alphabet.extend_from_slice(punct);

    let mut rng = Rng(0x2026_1201_4f50_5441);
    let total_chains: usize = 3_000;
    let mut accepted_steps: usize = 0;
    let mut refused_steps: usize = 0;
    let mut accepted_contexted_lookalike_lines: usize = 0;
    let mut refused_violating_attempts: usize = 0;
    let mut violations: Vec<String> = Vec::new();

    for chain_idx in 0..total_chains {
        let is_compose = chain_idx % 2 == 0;
        let chain_len = 1 + rng.gen_range(4);
        let mut s = if is_compose {
            let mut d = agent_draft("");
            d.agent = Some(vec![]);
            d
        } else {
            let mut b = base();
            b.agent = Some(vec![Class::Settings]);
            b
        };
        let mut cur = String::new();
        let mut history: Vec<String> = Vec::with_capacity(chain_len);

        for _step in 0..chain_len {
            let candidate = if !cur.is_empty() && rng.gen_range(7) == 0 {
                let mut lines: Vec<String> = cur.split('\n').map(str::to_string).collect();
                if lines.len() == 1 {
                    lines.push("Please verify now.".to_string());
                } else {
                    lines[0] = mutate_line(&mut rng, &lines[0], &alphabet, look_alikes, strokes, latin, punct);
                }
                lines.join("\n")
            } else {
                let mut lines: Vec<String> = if cur.is_empty() { vec![String::new()] } else { cur.split('\n').map(str::to_string).collect() };
                let li = rng.gen_range(lines.len());
                lines[li] = mutate_line(&mut rng, &lines[li], &alphabet, look_alikes, strokes, latin, punct);
                lines.join("\n")
            };
            if candidate == cur {
                continue;
            }
            let (cmd, params, allow): (&str, Value, &[Class]) = if is_compose {
                ("compose.set", json!({"body": candidate}), &[])
            } else {
                ("signature.set", json!({"name": "Work", "text": candidate}), &[Class::Settings])
            };
            let verdict = agent::check(&s, cmd, &params, allow);
            let run_res = s.run(cmd, &params);
            match verdict {
                Verdict::Refuse(_) => {
                    assert!(run_res.is_err(), "chain {chain_idx}: check=Refuse but run succeeded on `{cur}` -> `{candidate}`");
                    refused_steps += 1;
                    let p_lines: Vec<&str> = cur.split('\n').collect();
                    let n_lines: Vec<&str> = candidate.split('\n').collect();
                    let count = p_lines.len().max(n_lines.len());
                    if (0..count).any(|i| {
                        let pl = p_lines.get(i).copied().unwrap_or("");
                        let nl = n_lines.get(i).copied().unwrap_or("");
                        pl != nl && line_violates_invariant(pl, nl).is_some()
                    }) {
                        refused_violating_attempts += 1;
                    }
                }
                Verdict::Run => {
                    run_res.unwrap_or_else(|e| panic!("chain {chain_idx}: check=Run but run failed ({e}) on `{cur}` -> `{candidate}`"));
                    accepted_steps += 1;
                    let p_lines: Vec<&str> = cur.split('\n').collect();
                    let n_lines: Vec<&str> = candidate.split('\n').collect();
                    let count = p_lines.len().max(n_lines.len());
                    for i in 0..count {
                        let pl = p_lines.get(i).copied().unwrap_or("");
                        let nl = n_lines.get(i).copied().unwrap_or("");
                        if let Some(why) = line_violates_invariant(pl, nl) {
                            violations.push(format!("chain {chain_idx} ({cmd}, hist={history:?}): {why}"));
                        }
                        if nl.split_whitespace().any(oracle_tok_look_alike) {
                            accepted_contexted_lookalike_lines += 1;
                        }
                    }
                    history.push(candidate.clone());
                    cur = candidate;
                }
                Verdict::Ask(cls, why) => {
                    panic!("chain {chain_idx}: unexpected Verdict::Ask({cls:?}, {why}) for {cmd} with allow={allow:?}");
                }
            }
        }
        for line in cur.split('\n') {
            if let Some(why) = line_violates_invariant("", line) {
                violations.push(format!("chain {chain_idx} final-state ({history:?}): {why}"));
            }
        }
    }

    eprintln!(
        "PROPERTY_SUMMARY: chains={total_chains} accepted_steps={accepted_steps} refused_steps={refused_steps} \
         contexted_lookalike_lines={accepted_contexted_lookalike_lines} refused_violating={refused_violating_attempts} violations={}",
        violations.len()
    );
    assert!(
        violations.is_empty(),
        "Option A state invariant violated {} time(s) across {total_chains} chains (first 5):\n{}",
        violations.len(),
        violations.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(total_chains >= 2_000, "must run >= 2,000 chains");
    assert!(accepted_steps >= 500, "non-vacuous floor: accepted_steps={accepted_steps}");
    assert!(refused_steps >= 500, "non-vacuous floor: refused_steps={refused_steps}");
    assert!(accepted_contexted_lookalike_lines >= 50, "non-vacuous floor: accepted_contexted_lookalike_lines={accepted_contexted_lookalike_lines}");
    assert!(refused_violating_attempts >= 200, "non-vacuous floor: refused_violating_attempts={refused_violating_attempts}");
}

#[test]
fn sec_r3_nb1_right_prepend_owner_hygiene_and_clean_nonregression() {
    // 1. SEC-R3-NB1 (kills r3sec_m10): prepending a clean word before an owner's pre-existing NFD
    //    or compatibility-sign token stays ALLOWED on BOTH compose.set and signature.set, while
    //    prepending a look-alike before that owner token MUST STILL REFUSE.
    let nb1_clean_prepends: &[(&str, &str, &str)] =
        &[("nfd-cafe", "cafe\u{0301}", "hello cafe\u{0301}"), ("nfd-resume", "re\u{0301}sume\u{0301}", "visit re\u{0301}sume\u{0301}")];
    for &(label, prior, next) in nb1_clean_prepends {
        let mut c = agent_draft(prior);
        assert_eq!(agent::check(&c, "compose.set", &json!({"body": next}), &[]), Verdict::Run, "nb1 compose {label}");
        c.agent = Some(vec![]);
        c.run("compose.set", &json!({"body": next})).unwrap();
        assert_eq!(c.doc().unwrap().0.plain(), next);

        let mut s = base();
        s.mailbox.signatures.push(Signature::plain_text("Work", prior));
        let ps = json!({"name": "Work", "text": next});
        assert!(matches!(agent::check(&s, "signature.set", &ps, &[]), Verdict::Ask(Class::Settings, _)), "nb1 sig ask {label}");
        assert_eq!(agent::check(&s, "signature.set", &ps, &[Class::Settings]), Verdict::Run, "nb1 sig run {label}");
        s.agent = Some(vec![Class::Settings]);
        s.run("signature.set", &ps).unwrap();
        assert_eq!(s.mailbox.signature("Work").unwrap().body().to_plain(), next);
    }
    // Prepending before an owner's pre-existing non-drawing token on compose.set also stays allowed.
    let mut c_zwsp = agent_draft("see a\u{200b}b");
    assert_eq!(agent::check(&c_zwsp, "compose.set", &json!({"body": "see hello a\u{200b}b"}), &[]), Verdict::Run, "nb1 compose zwsp");
    c_zwsp.agent = Some(vec![]);
    c_zwsp.run("compose.set", &json!({"body": "see hello a\u{200b}b"})).unwrap();
    assert_eq!(c_zwsp.doc().unwrap().0.plain(), "see hello a\u{200b}b");
    let bad_nfd = format!("{PAYPAL} cafe\u{0301}");
    assert_compose_refused("cafe\u{0301}", &json!({"body": bad_nfd}), "nb1-lookalike-before-nfd");
    assert_sig_refused(Some(("Work", "cafe\u{0301}")), &json!({"name": "Work", "text": bad_nfd}), "nb1-lookalike-before-nfd");

    // 2. Clean bilingual, native, untouched-on-Latin-line, and real CJK/Greek/Thai non-regression.
    let clean_edits: Vec<(&str, String, String)> = vec![
        ("cyrillic-spelling-fix-beside-ok", format!("{PRIVT} {OK_CYR}"), format!("{PRIVET} {OK_CYR}")),
        ("latin-untouched-owner-ok", format!("hello {OK_CYR} now"), format!("hello {OK_CYR} today")),
        ("non-ascii-latin-untouched-owner-ok", format!("\u{00e0} {OK_CYR} \u{00e9}\u{00e9}"), format!("\u{00e0} {OK_CYR} \u{00fc}\u{00fc}")),
        ("prepend-cyrillic-before-latin", "world".to_string(), format!("{MIR} world")),
        ("bilingual-cyrillic-to-latin", format!("{PRIVET} {MIR}"), format!("visit {MIR}")),
        ("han-kyoto-oo", format!("{KYO} {KYO_OO}"), format!("{KYO} {OO}")),
        ("han-tokyo-oo", format!("{TOKYO} {KYO_OO}"), format!("{TOKYO} {OO}")),
        ("greek-ellada-rag", format!("{ELLADA} {DRAG}"), format!("{ELLADA} {RAG}")),
        ("thai-phasa-un", format!("{PHASA} {KUN_THAI}"), format!("{PHASA} {UN_THAI}")),
    ];
    for (label, prior, next) in &clean_edits {
        let mut c = agent_draft(prior);
        assert_eq!(agent::check(&c, "compose.set", &json!({"body": next}), &[]), Verdict::Run, "clean compose {label}");
        c.agent = Some(vec![]);
        c.run("compose.set", &json!({"body": next})).unwrap();
        assert_eq!(c.doc().unwrap().0.plain(), *next);

        let mut s = base();
        s.mailbox.signatures.push(Signature::plain_text("Work", prior));
        let ps = json!({"name": "Work", "text": next});
        assert!(matches!(agent::check(&s, "signature.set", &ps, &[]), Verdict::Ask(Class::Settings, _)), "clean sig ask {label}");
        assert_eq!(agent::check(&s, "signature.set", &ps, &[Class::Settings]), Verdict::Run, "clean sig run {label}");
        s.agent = Some(vec![Class::Settings]);
        s.run("signature.set", &ps).unwrap();
        assert_eq!(s.mailbox.signature("Work").unwrap().body().to_plain(), *next);
    }

    // 3. Owner calls (`s.agent = None`) stay unconditionally allowed on all Vector A & B shapes.
    let owner_texts: Vec<String> = vec![
        format!("{SEE_CYR} {PAYPAL}"),
        format!("{ACCESS_CYR} {PAYPAL_CO}"),
        format!("{CJK_ONE} {PAYPAL}"),
        format!("{KANA_DASH} {OO}"),
        format!("{DELTA} {PAYPAL}"),
    ];
    for text in &owner_texts {
        let mut c = agent_draft("");
        c.run("compose.set", &json!({"body": text, "subject": text})).unwrap();
        assert_eq!(c.doc().unwrap().0.plain(), *text);
        let mut s = base();
        s.run("signature.set", &json!({"name": "OwnerSig", "text": text})).unwrap();
        assert_eq!(s.mailbox.signature("OwnerSig").unwrap().body().to_plain(), *text);
    }
}
