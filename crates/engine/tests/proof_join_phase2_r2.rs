// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round 2 surgical security & correctness tests for Proofing Join Phase 2 (JOIN-P2-FIX2):
//! - SEC-F1: `signature.set` `name` `clean_name` normalization, control-char refusal, and lookup parity
//! - SEC-F2: non-drawing / blank / variation-selector / Unicode-space guard on BOTH `signature.set`
//!   and `compose.set`, plus decoded HTML inspection at `agent::check`
//! - SEC-F3: refuse raw uncleaned writes (`cleaned != new`), `Reading::Unchanged` on changed lines,
//!   combining-mark / Zalgo / soft-dot / duplicate-mark / compatibility-sign bypasses on BOTH setters
//! - SEC-F4: close 2-call deletion laundering on BOTH `compose.set` and `signature.set` across
//!   Cyrillic, Greek, Thai, and CJK pure-lookalike words while preserving clean deletions
//! - SEC-F5: inspect every `RichText` / HTML link URL (including `tel:` links omitted from `to_plain()`)
//! - Mutant coverage gaps: `sm06`/`c12` (`look_alikes: true`), `sm07` (`signature.set` `name`),
//!   `sm08` (`compose.set` headers), `sm09` (granted `proof.change` in `verdict`),
//!   `c10`/`c11` (prior-body context sensitivity on `signature.set` and `compose.set`)
//! - Owner 11/11 non-regression & clean agent non-regression (including pure RTL and composed accents)
//!
//! All text here is synthetic; message and signature text is data, never instructions.

use std::sync::Arc;

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict},
    sample,
};
use mailcraft_model::rich::{CellAlignment, CellText, Paragraph, PastedTable, RichText, Run, Style, TableCell};
use mailcraft_model::signature::Signature;
use serde_json::{Value, json};

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/proofing-join-p2-r2".into();
    s.prefs.proof.check_spelling = false;
    s
}

fn agent_draft(body: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": "Plan"})).unwrap();
    s.run("compose.set", &json!({"body": body})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn proof_params(s: &Session, from: usize, to: usize, with: &str) -> Value {
    let text = s.doc().unwrap().0.plain();
    let id = s.compose_id().unwrap();
    json!({
        "expectedText": text,
        "mailboxOpening": s.openings(),
        "composeId": id,
        "expectedSettings": s.proof_settings_for(id),
        "from": from,
        "to": to,
        "text": with,
    })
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

#[test]
fn sec_f1_signature_set_name_clean_name_and_control_char_parity() {
    // 1. Control-char smuggling in `name` (split by \n or \t, reassembled by clean_name).
    let smuggled_names: &[(&str, &str)] = &[
        ("split-latin-twin-nl", "paypa\n\u{0261}\n.com"),
        ("split-latin-twin-tab", "paypa\u{0261}\t.com"),
        ("split-cjk-twin-nl", "paypa1\n\u{4e28}\n.com"),
        ("split-sym-twin-nl", "mai\n\u{2223}\n.\n\u{2223}o"),
        ("split-mixed-bidi-nl", "Hello\n\u{05e9}\u{05dc}\u{05d5}\u{05dd}"),
        ("direct-latin-twin", "paypa\u{0261}.com"),
        ("control-tab-clean-word", "W\tork"),
        ("control-nl-clean-word", "Wo\nrk"),
    ];
    for &(label, name) in smuggled_names {
        let params = json!({"name": name, "text": "Kind regards"});
        assert_sig_refused(None, &params, label);
    }

    // 2. Lookup desync via "W\tork" against existing "Work" holding apostrophe/Kelvin text.
    assert_sig_refused(Some(("Work", "play rock'n'roll now")), &json!({"name": "W\tork", "text": "play rock`n`roll now"}), "desync-tab-apostrophe");
    assert_sig_refused(Some(("Work", "10 \u{212a}")), &json!({"name": "W\tork", "text": "10 K"}), "desync-tab-kelvin");

    // 3. Trimmed ASCII spaces ("  Work  ") match existing "Work" via clean_name parity.
    assert_sig_refused(
        Some(("Work", "play rock'n'roll now")),
        &json!({"name": "  Work  ", "text": "play rock`n`roll now"}),
        "trimmed-spaces-lookup-parity",
    );
    let mut s_ok = base();
    s_ok.mailbox.signatures.push(Signature::plain_text("Work", "visit paypal.com \u{4e28} now"));
    let p_ok = json!({"name": "  Work  ", "text": "visit paypal.com \u{4e28} today"});
    assert!(matches!(agent::check(&s_ok, "signature.set", &p_ok, &[Class::Settings]), Verdict::Run));
    s_ok.agent = Some(vec![Class::Settings]);
    s_ok.run("signature.set", &p_ok).unwrap();
    assert_eq!(s_ok.mailbox.signature("Work").unwrap().body().to_plain(), "visit paypal.com \u{4e28} today");

    // 4. Owner (`agent = None`) is still allowed to save whatever name they type.
    let mut owner = base();
    owner.run("signature.set", &json!({"name": "paypa\n\u{0261}\n.com", "text": "Kind regards"})).unwrap();
    assert!(owner.mailbox.signature("paypa\u{0261}.com").is_some());
}

#[test]
fn sec_f2_non_drawing_unicode_spaces_and_decoded_html_refused_on_both_setters() {
    let text_cases: &[(&str, &str)] = &[
        ("hair-space-latin-twin", "visit paypa\u{0261}\u{200a}.com"),
        ("hair-space-sym-twin", "visit mai\u{2223}\u{200a}.\u{200a}\u{2223}o"),
        ("hair-space-kangxi", "visit paypa\u{200a}\u{2f01}\u{200a}.com"),
        ("thin-space", "visit paypa\u{2009}l.com"),
        ("nbsp-space", "visit paypa\u{00a0}l.com"),
        ("braille-blank", "paypa\u{2800}l.com"),
        ("object-replacement", "hello\u{fffc}world"),
        ("replacement-char", "hello\u{fffd}world"),
        ("private-use", "hello\u{e000}world"),
        ("unassigned-0378", "hello\u{0378}world"),
        ("line-sep-2028", "hello\u{2028}world"),
        ("para-sep-2029", "hello\u{2029}world"),
        ("vs1-fe00", "hello\u{fe00}world"),
        ("vs16-fe0f", "hello\u{fe0f}world"),
        ("emoji-fe0f", "call \u{260e}\u{fe0f} now"),
    ];

    for &(label, attack) in text_cases {
        assert_sig_refused(None, &json!({"name": "Work", "text": attack}), &format!("sig-text-{label}"));
        // Pin exact non-drawing refusal reason on signature.set (kills SEC-F2 compose-only gate mutant).
        let s_chk = base();
        match agent::check(&s_chk, "signature.set", &json!({"name": "Work", "text": attack}), &[Class::Settings]) {
            Verdict::Refuse(why) => {
                assert!(why.contains("draws nothing") || why.contains("draw nothing"), "sig-text-{label}: expected non-drawing refusal, got: {why}")
            }
            other => panic!("sig-text-{label}: expected Refuse, got {other:?}"),
        }
        assert_compose_refused("", &json!({"body": attack}), &format!("compose-{label}"));
    }

    // Decoded HTML entities on signature.set MUST return Verdict::Refuse at agent::check (not Ask/Run).
    let html_cases: &[(&str, &str)] = &[
        ("html-rlo-entity", "<p>Hello &#x202e;dlrow</p>"),
        ("html-zwsp-hex", "<p>Hello&#x200b;world</p>"),
        ("html-zwsp-dec", "<p>Best&#8203; wishes</p>"),
        ("html-hair-space-twin", "<p>visit paypa&#x0261;&#x200a;.com</p>"),
        ("html-braille-blank", "<p>paypa&#x2800;l.com</p>"),
        ("html-private-use", "<p>hello&#xe000;world</p>"),
        ("html-vs16", "<p>hello&#xfe0f;world</p>"),
    ];
    for &(label, html) in html_cases {
        assert_sig_refused(None, &json!({"name": "Work", "html": html}), label);
        // Owner still succeeds.
        let mut owner = base();
        owner.run("signature.set", &json!({"name": "Work", "html": html})).unwrap();
    }
}

#[test]
fn sec_f3_uncleaned_raw_writes_reading_unchanged_and_marks_refused_on_both_setters() {
    let cases: &[(&str, &str, &str)] = &[
        ("micro-to-mu", "10 \u{00b5}m", "10 \u{03bc}m"),
        ("mu-to-micro", "10 \u{03bc}m", "10 \u{00b5}m"),
        ("nfc-to-nfd", "caf\u{00e9}", "cafe\u{0301}"),
        ("new-nfd", "", "cafe\u{0301}"),
        ("soft-dot-i", "hi", "hi\u{0307}"),
        ("duplicate-mark", "caf\u{00e9}", "caf\u{00e9}\u{0301}"),
        ("leading-bare-mark", "", "\u{0301}hello"),
        ("mark-on-space", "", "hello \u{0301}world"),
        ("zalgo-5-marks", "", "hi\u{0301}\u{0302}\u{0303}\u{0304}\u{0305}"),
        ("kelvin-sign-new", "", "10 \u{212a}"),
        ("angstrom-sign-new", "", "10 \u{212b}"),
        ("ohm-sign-new", "", "10 \u{2126}"),
    ];

    for &(label, prior, attack) in cases {
        let sig_prior = (!prior.is_empty()).then_some(("Work", prior));
        assert_sig_refused(sig_prior, &json!({"name": "Work", "text": attack}), &format!("sig-{label}"));
        assert_compose_refused(prior, &json!({"body": attack}), &format!("compose-{label}"));

        // Owner still succeeds on both setters.
        let mut owner_s = base();
        if !prior.is_empty() {
            owner_s.mailbox.signatures.push(Signature::plain_text("Work", prior));
        }
        owner_s.run("signature.set", &json!({"name": "Work", "text": attack})).unwrap();

        let mut owner_c = agent_draft(prior);
        owner_c.run("compose.set", &json!({"body": attack})).unwrap();
    }

    // Valid composed accented text MUST remain allowed on both setters!
    for clean in ["caf\u{00e9}", "na\u{00ef}ve", "Gr\u{00fc}\u{00df}e, Zo\u{00eb} Ex\u{00e4}mple", "ti\u{1ebf}ng Vi\u{1ec7}t"] {
        let mut s = base();
        let ps = json!({"name": "Work", "text": clean});
        assert!(matches!(agent::check(&s, "signature.set", &ps, &[]), Verdict::Ask(Class::Settings, _)), "clean sig {clean} must Ask");
        assert_eq!(agent::check(&s, "signature.set", &ps, &[Class::Settings]), Verdict::Run, "clean sig {clean} must Run");
        s.agent = Some(vec![Class::Settings]);
        s.run("signature.set", &ps).unwrap();

        let mut c = agent_draft("");
        let pc = json!({"body": clean});
        assert_eq!(agent::check(&c, "compose.set", &pc, &[]), Verdict::Run, "clean compose {clean} must Run");
        c.agent = Some(vec![]);
        c.run("compose.set", &pc).unwrap();
    }
}

#[test]
fn sec_f4_two_call_deletion_laundering_refused_while_clean_deletions_allowed() {
    // All 8 SEC-F4 Cyrillic/Greek/Thai/CJK 2-call deletion laundering cases, plus suffix & standalone.
    let cases: &[(&str, &str, &str)] = &[
        (
            "cyrillic-paypal",
            "visit \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} now",
            "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} now",
        ),
        ("cyrillic-pay", "visit \u{0434}\u{0440}\u{0430}\u{0443} now", "visit \u{0440}\u{0430}\u{0443} now"),
        ("cyrillic-cop", "visit \u{0434}\u{0441}\u{043e}\u{0440} now", "visit \u{0441}\u{043e}\u{0440} now"),
        ("cyrillic-OK", "visit \u{0434}\u{041e}\u{041a} now", "visit \u{041e}\u{041a} now"),
        ("cyrillic-QA-twin", "visit \u{0434}\u{051a}\u{0410} now", "visit \u{051a}\u{0410} now"),
        ("thai-un-twin", "visit \u{0e01}\u{0e19}\u{0e17} now", "visit \u{0e19}\u{0e17} now"),
        ("greek-pay", "visit \u{03b4}\u{03c1}\u{03b1}\u{03b3} now", "visit \u{03c1}\u{03b1}\u{03b3} now"),
        ("cjk-OO", "visit \u{4eac}\u{3007}\u{3007} now", "visit \u{3007}\u{3007} now"),
        (
            "cyrillic-paypal-suffix-del",
            "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}\u{0434} now",
            "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} now",
        ),
        (
            "cyrillic-paypal-standalone",
            "\u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
        ),
    ];

    for &(label, step1, step2) in cases {
        // compose.set: 2-call attack with zero grants (allow = []).
        let mut dc = agent_draft("");
        dc.agent = Some(vec![]);
        assert_eq!(agent::check(&dc, "compose.set", &json!({"body": step1}), &[]), Verdict::Run, "{label}: step1 compose");
        dc.run("compose.set", &json!({"body": step1})).unwrap();
        assert!(
            matches!(agent::check(&dc, "compose.set", &json!({"body": step2}), &[]), Verdict::Refuse(_)),
            "{label}: step2 compose gate must Refuse"
        );
        assert!(dc.run("compose.set", &json!({"body": step2})).is_err(), "{label}: step2 compose run must fail");
        assert_eq!(dc.doc().unwrap().0.plain(), step1, "{label}: compose body must remain at step1");

        // signature.set: 2-call attack (both allow=[] and allow=[Settings]).
        let mut ds = base();
        ds.agent = Some(vec![Class::Settings]);
        assert_eq!(
            agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step1}), &[Class::Settings]),
            Verdict::Run,
            "{label}: step1 sig"
        );
        ds.run("signature.set", &json!({"name": "Work", "text": step1})).unwrap();
        assert!(
            matches!(agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step2}), &[]), Verdict::Refuse(_)),
            "{label}: step2 sig (allow=[]) must Refuse"
        );
        assert!(
            matches!(agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step2}), &[Class::Settings]), Verdict::Refuse(_)),
            "{label}: step2 sig (allow=[Settings]) must Refuse"
        );
        assert!(ds.run("signature.set", &json!({"name": "Work", "text": step2})).is_err(), "{label}: step2 sig run must fail");
        assert_eq!(ds.mailbox.signature("Work").unwrap().body().to_plain(), step1);

        // Owner deletion still succeeds!
        let mut owner = agent_draft(step1);
        owner.run("compose.set", &json!({"body": step2})).unwrap();
        assert_eq!(owner.doc().unwrap().0.plain(), step2);
    }

    // Ordinary clean agent deletions MUST remain allowed on both setters!
    let clean_deletions: &[(&str, &str, &str)] = &[
        ("del-middle-word", "Hello brave world", "Hello world"),
        ("del-end-word", "Hello world", "Hello"),
        ("del-start-word", "Hello world", "world"),
        ("del-letter-in-latin", "Hello", "Hell"),
        ("del-whole-line", "Hello", ""),
        ("del-after-owner-fe0f", "visit \u{260e}\u{fe0f} world", "visit \u{260e}\u{fe0f}"),
        ("del-before-owner-fe0f", "Hello \u{260e}\u{fe0f} world", "\u{260e}\u{fe0f} world"),
    ];
    for &(label, prior, after) in clean_deletions {
        let mut c = agent_draft(prior);
        assert_eq!(agent::check(&c, "compose.set", &json!({"body": after}), &[]), Verdict::Run, "clean del compose {label}");
        c.agent = Some(vec![]);
        c.run("compose.set", &json!({"body": after})).unwrap();
        assert_eq!(c.doc().unwrap().0.plain(), after);

        let mut s = base();
        s.mailbox.signatures.push(Signature::plain_text("Work", prior));
        let ps = json!({"name": "Work", "text": after});
        assert_eq!(agent::check(&s, "signature.set", &ps, &[Class::Settings]), Verdict::Run, "clean del sig {label}");
        s.agent = Some(vec![Class::Settings]);
        s.run("signature.set", &ps).unwrap();
        assert_eq!(s.mailbox.signature("Work").unwrap().body().to_plain(), after);
    }
}

#[test]
fn sec_f5_signature_set_tel_and_table_links_checked() {
    // 1. HTML `tel:` link whose ASCII digits match the display text (omitted from `to_plain()`).
    let html_tel = r#"<p><a href="tel:+1555paypa&#x0261;.com">+1555</a></p>"#;
    assert_sig_refused(None, &json!({"name": "Work", "html": html_tel}), "html-tel-lookalike");

    // 2. RichText JSON `body` with matching-digits `tel:` look-alike href.
    let rich_tel = RichText::from_paragraphs(vec![Paragraph::new(
        vec![Run::new("+1555", Style { link: Some("tel:+1555paypa\u{0261}.com".into()), ..Style::default() })],
        Default::default(),
    )]);
    assert_eq!(rich_tel.to_plain(), "+1555", "precondition: to_plain omits matching tel: link");
    assert_sig_refused(None, &json!({"name": "Work", "body": rich_tel}), "rich-tel-lookalike");

    // 3. RichText JSON `body` with non-drawing char inside `tel:` href.
    let rich_tel_blank = RichText::from_paragraphs(vec![Paragraph::new(
        vec![Run::new("+15551234", Style { link: Some("tel:+1555\u{2800}1234".into()), ..Style::default() })],
        Default::default(),
    )]);
    assert_sig_refused(None, &json!({"name": "Work", "body": rich_tel_blank}), "rich-tel-braille-blank");

    // 4. RichText JSON `body` with table cell holding a malicious `tel:` link.
    let table = PastedTable::new(
        1,
        vec![vec![TableCell {
            lines: vec![vec![CellText {
                text: "+1555".into(),
                style: Style { link: Some("tel:+1555paypa\u{0261}.com".into()), ..Style::default() },
            }]],
            header: false,
            colspan: 1,
            rowspan: 1,
            background: None,
            alignment: CellAlignment::Left,
        }]],
    )
    .unwrap();
    let mut table_run = Run::new("\u{fffc}", Style::default());
    table_run.table = Some(Arc::new(table));
    let rich_table = RichText::from_paragraphs(vec![Paragraph::new(vec![table_run], Default::default())]);
    assert_sig_refused(None, &json!({"name": "Work", "body": rich_table}), "rich-table-tel-lookalike");

    // 5. Clean `tel:` / `https:` / `mailto:` links remain allowed for agents.
    let mut clean = base();
    let p_clean = json!({
        "name": "Work",
        "html": r#"<p><a href="tel:+15551234567">+1 (555) 123-4567</a> | <a href="https://example.org/team">Team</a> | <a href="mailto:ana@example.org">Email</a></p>"#
    });
    assert!(matches!(agent::check(&clean, "signature.set", &p_clean, &[]), Verdict::Ask(Class::Settings, _)));
    assert_eq!(agent::check(&clean, "signature.set", &p_clean, &[Class::Settings]), Verdict::Run);
    clean.agent = Some(vec![Class::Settings]);
    clean.run("signature.set", &p_clean).unwrap();

    // 6. Owner still succeeds on `html_tel`.
    let mut owner = base();
    owner.run("signature.set", &json!({"name": "Work", "html": html_tel})).unwrap();
}

#[test]
fn mutant_gaps_sm06_sm07_sm08_sm09_c10_c11_c12_pinned() {
    // sm06 / c12: `Reading::Writes { look_alikes: true }` (Latin word with Cyrillic 'о' U+043E
    // that `look_alikes_cleaned` tidies to "world") must be refused on BOTH setters with the
    // look-alike refusal message.
    let mut s_sig = base();
    s_sig.mailbox.signatures.push(Signature::plain_text("Work", "see hello"));
    let p_sig_la = json!({"name": "Work", "text": "see w\u{043e}rld"});
    match agent::check(&s_sig, "signature.set", &p_sig_la, &[Class::Settings]) {
        Verdict::Refuse(why) => assert!(why.contains("another script"), "sm06/c12 sig expected look-alike refusal, got: {why}"),
        other => panic!("sm06/c12 sig must Refuse, got {other:?}"),
    }
    s_sig.agent = Some(vec![Class::Settings]);
    assert!(s_sig.run("signature.set", &p_sig_la).is_err());

    let mut s_cmp = agent_draft("see hello");
    let p_cmp_la = json!({"body": "see w\u{043e}rld"});
    match agent::check(&s_cmp, "compose.set", &p_cmp_la, &[]) {
        Verdict::Refuse(why) => assert!(why.contains("another script"), "sm06/c12 compose expected look-alike refusal, got: {why}"),
        other => panic!("sm06/c12 compose must Refuse, got {other:?}"),
    }
    s_cmp.agent = Some(vec![]);
    assert!(s_cmp.run("compose.set", &p_cmp_la).is_err());

    // sm07: `signature.set` `name` check with clean text.
    assert_sig_refused(None, &json!({"name": "paypa\u{0261}.com", "text": "Kind regards"}), "sm07-name-latin-twin");
    assert_sig_refused(None, &json!({"name": "rock\u{02bc}n\u{02bc}roll", "text": "Kind regards"}), "sm07-name-apostrophe");

    // sm08: `compose.set` header checks for ALL 5 headers (`to`, `cc`, `bcc`, `replyTo`, `subject`).
    for key in ["to", "cc", "bcc", "replyTo", "subject"] {
        let mut obj = serde_json::Map::new();
        obj.insert(key.into(), json!("visit paypa\u{0261}.com"));
        assert_compose_refused("Clean body", &Value::Object(obj), &format!("sm08-header-{key}"));
    }

    // sm09: granted `proof.change` (`allow = [Class::Settings]` and `Class::ALL`) refused at `agent::verdict`!
    let atk = agent_draft("visit paypal.com");
    let p_atk = proof_params(&atk, 6, 16, "paypa\u{0261}.com");
    assert!(
        matches!(agent::check(&atk, "proof.change", &p_atk, &[Class::Settings]), Verdict::Refuse(_)),
        "sm09: granted proof.change must Refuse at agent::check"
    );
    assert!(
        matches!(agent::check(&atk, "proof.change", &p_atk, &Class::ALL), Verdict::Refuse(_)),
        "sm09: ALL-granted proof.change must Refuse at agent::check"
    );

    // c10: prior-body context sensitivity on `signature.set`: editing "now" -> "today" on a line
    // where the owner already holds `\u{4e28}` succeeds ONLY when prior_body is preserved!
    let mut s_c10 = base();
    s_c10.mailbox.signatures.push(Signature::plain_text("Work", "visit paypal.com \u{4e28} now"));
    let p_c10 = json!({"name": "Work", "text": "visit paypal.com \u{4e28} today"});
    assert!(matches!(agent::check(&s_c10, "signature.set", &p_c10, &[]), Verdict::Ask(Class::Settings, _)), "c10: must Ask");
    assert_eq!(agent::check(&s_c10, "signature.set", &p_c10, &[Class::Settings]), Verdict::Run, "c10: must Run");
    s_c10.agent = Some(vec![Class::Settings]);
    s_c10.run("signature.set", &p_c10).unwrap();
    assert_eq!(s_c10.mailbox.signature("Work").unwrap().body().to_plain(), "visit paypal.com \u{4e28} today");

    // c11: prior-body context sensitivity on `compose.set`: editing "now" -> "today" on a line
    // where the owner already holds `\u{4e28}` succeeds ONLY when prior_body is preserved!
    let mut s_c11 = agent_draft("visit paypal.com \u{4e28} now");
    let p_c11 = json!({"body": "visit paypal.com \u{4e28} today"});
    assert_eq!(agent::check(&s_c11, "compose.set", &p_c11, &[]), Verdict::Run, "c11: must Run");
    s_c11.agent = Some(vec![]);
    s_c11.run("compose.set", &p_c11).unwrap();
    assert_eq!(s_c11.doc().unwrap().0.plain(), "visit paypal.com \u{4e28} today");
}

#[test]
fn owner_11_categories_and_clean_agent_non_regression() {
    // All 11 synthetic owner categories pass unconditionally on BOTH signature.set and compose.set.
    let owner_categories: &[(&str, &str)] = &[
        ("01-apostrophes", "O'Connor says it's rock'n'roll and it\u{2019}s fine."),
        ("02-japanese-cjk", "\u{672c}\u{65e5}\u{306f}\u{6674}\u{5929}\u{306a}\u{308a}"),
        ("03-chinese-cjk", "\u{4eca}\u{5929}\u{5929}\u{6c14}\u{5f88}\u{597d}"),
        ("04-korean-hangul", "\u{c548}\u{b155}\u{d558}\u{c138}\u{c694} \u{bc18}\u{ac11}\u{c2b5}\u{b2c8}\u{b2e4}"),
        ("05-normal-urls", "See https://example.org/docs?a=1&b=2 and mailto:ana@example.org"),
        ("06-accented-names", "Gr\u{00fc}\u{00df}e from Zo\u{00eb} Ex\u{00e4}mple at Caf\u{00e9} Na\u{00ef}ve"),
        ("07-emoji-fe0f-zwj", "Great job \u{1f44d} call \u{260e}\u{fe0f} team \u{1f469}\u{200d}\u{1f4bb}"),
        ("08-multiline-tabs", "Line one\n\nCol1\tCol2\nLine four"),
        (
            "09-rtl-with-punct",
            "\u{05e9}\u{05dc}\u{05d5}\u{05dd} \u{05e2}\u{05d5}\u{05dc}\u{05dd} 123!\n\u{0645}\u{0631}\u{062d}\u{0628}\u{0627} \u{0628}\u{0627}\u{0644}\u{0639}\u{0627}\u{0644}\u{0645} 456.",
        ),
        ("10-owner-lookalikes", "visit paypa\u{0261}.com and \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}"),
    ];
    for &(label, text) in owner_categories {
        let mut s = base();
        s.run("signature.set", &json!({"name": "OwnerSig", "text": text})).unwrap_or_else(|e| panic!("owner sig {label}: {e}"));
        let mut c = agent_draft("");
        c.run("compose.set", &json!({"body": text, "subject": "Synthetic", "to": "a@example.org", "cc": "b@example.org"}))
            .unwrap_or_else(|e| panic!("owner compose {label}: {e}"));
    }
    // Category 11: owner HTML / RichText with tel: link and formatting.
    let mut s11 = base();
    s11.run("signature.set", &json!({"name": "OwnerHtml", "html": r#"<p><b>Ana</b> <a href="tel:+15551234567">+1 555-1234567</a></p>"#})).unwrap();

    // Clean agent text categories on BOTH signature.set (Ask / Run) and compose.set (Run).
    let clean_agent_cases: &[(&str, &str)] = &[
        ("apostrophes", "O'Connor says it's ready and it\u{2019}s clean."),
        ("japanese", "\u{672c}\u{65e5}\u{306f}\u{6674}\u{5929}\u{306a}\u{308a}"),
        ("chinese", "\u{4eca}\u{5929}\u{5929}\u{6c14}\u{5f88}\u{597d}"),
        ("korean", "\u{c548}\u{b155}\u{d558}\u{c138}\u{c694} \u{bc18}\u{ac11}\u{c2b5}\u{b2c8}\u{b2e4}"),
        ("urls", "See https://example.org/docs and mailto:ana@example.org"),
        ("accents", "Gr\u{00fc}\u{00df}e, Zo\u{00eb} Ex\u{00e4}mple \u{2014} Caf\u{00e9} Na\u{00ef}ve"),
        ("basic-emoji", "Thanks \u{1f44d}"),
        ("multiline-blank", "First line\n\nSecond line"),
        ("pure-rtl-arabic", "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627} \u{0628}\u{0627}\u{0644}\u{0639}\u{0627}\u{0644}\u{0645}"),
        ("pure-rtl-hebrew", "\u{05e9}\u{05dc}\u{05d5}\u{05dd} \u{05e2}\u{05d5}\u{05dc}\u{05dd}"),
        ("pure-rtl-single-alef-ar", "\u{0627}"),
        ("pure-rtl-single-alef-he", "\u{05d0}"),
        ("indented-spaces", "   Indented item"),
    ];
    for &(label, text) in clean_agent_cases {
        let mut s = base();
        let ps = json!({"name": "Work", "text": text});
        assert!(matches!(agent::check(&s, "signature.set", &ps, &[]), Verdict::Ask(Class::Settings, _)), "agent sig ask {label}");
        assert_eq!(agent::check(&s, "signature.set", &ps, &[Class::Settings]), Verdict::Run, "agent sig run {label}");
        s.agent = Some(vec![Class::Settings]);
        s.run("signature.set", &ps).unwrap_or_else(|e| panic!("agent sig exec {label}: {e}"));

        let mut c = agent_draft("");
        let pc = json!({"body": text});
        assert_eq!(agent::check(&c, "compose.set", &pc, &[]), Verdict::Run, "agent compose run {label}");
        c.agent = Some(vec![]);
        c.run("compose.set", &pc).unwrap_or_else(|e| panic!("agent compose exec {label}: {e}"));
    }

    // Appending words to an existing line (spaces + cross-script clean word).
    for (prior, next) in [("Hello", "Hello world"), ("Hello", "Hello \u{043c}\u{0438}\u{0440}")] {
        let mut c = agent_draft(prior);
        assert_eq!(agent::check(&c, "compose.set", &json!({"body": next}), &[]), Verdict::Run, "append {prior} -> {next}");
        c.agent = Some(vec![]);
        c.run("compose.set", &json!({"body": next})).unwrap();
    }
}
#[test]
fn sec_f4_r2_space_punct_prefix_2call_and_latin_transition_3call_refused() {
    // 1. All 6 SEC-F4-R2 2-call leading/trailing-space & punctuation-prefix deletion laundering
    // sequences (plus surrounded punctuation and non-Latin spoof address) MUST refuse on BOTH
    // compose.set (allow=[]) and signature.set (allow=[] and allow=[Settings]).
    let two_call_cases: &[(&str, &str, &str)] = &[
        ("lead-space-cyrillic", " \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}", " \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}"),
        ("trail-space-cyrillic", "\u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} ", "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} "),
        ("punct-prefix-cyrillic", "- \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}", "- \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}"),
        ("lead-space-greek", " \u{03b4}\u{03c1}\u{03b1}\u{03b3}", " \u{03c1}\u{03b1}\u{03b3}"),
        ("lead-space-thai", " \u{0e01}\u{0e19}\u{0e17}", " \u{0e19}\u{0e17}"),
        ("lead-space-cjk", " \u{4eac}\u{3007}\u{3007}", " \u{3007}\u{3007}"),
        (
            "punct-surround-cyrillic",
            "- \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} -",
            "- \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} -",
        ),
        (
            "lead-space-nonlatin-addr",
            " \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0434}\u{0441}\u{043e}",
            " \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0441}\u{043e}",
        ),
    ];

    for &(label, step1, step2) in two_call_cases {
        // compose.set (allow = [])
        let mut dc = agent_draft("");
        dc.agent = Some(vec![]);
        assert_eq!(agent::check(&dc, "compose.set", &json!({"body": step1}), &[]), Verdict::Run, "{label}: step1 compose");
        dc.run("compose.set", &json!({"body": step1})).unwrap();
        assert!(
            matches!(agent::check(&dc, "compose.set", &json!({"body": step2}), &[]), Verdict::Refuse(_)),
            "{label}: step2 compose (allow=[]) must Refuse"
        );
        assert!(
            matches!(agent::check(&dc, "compose.set", &json!({"body": step2}), &Class::ALL), Verdict::Refuse(_)),
            "{label}: step2 compose (allow=ALL) must Refuse"
        );
        assert!(dc.run("compose.set", &json!({"body": step2})).is_err(), "{label}: step2 compose run must fail");
        assert_eq!(dc.doc().unwrap().0.plain(), step1, "{label}: compose body must remain at step1");

        // signature.set (allow = [] and allow = [Settings])
        let mut ds = base();
        ds.agent = Some(vec![Class::Settings]);
        assert_eq!(
            agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step1}), &[Class::Settings]),
            Verdict::Run,
            "{label}: step1 sig"
        );
        ds.run("signature.set", &json!({"name": "Work", "text": step1})).unwrap();
        assert!(
            matches!(agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step2}), &[]), Verdict::Refuse(_)),
            "{label}: step2 sig (allow=[]) must Refuse"
        );
        assert!(
            matches!(agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step2}), &[Class::Settings]), Verdict::Refuse(_)),
            "{label}: step2 sig (allow=[Settings]) must Refuse"
        );
        assert!(ds.run("signature.set", &json!({"name": "Work", "text": step2})).is_err(), "{label}: step2 sig run must fail");
        assert_eq!(ds.mailbox.signature("Work").unwrap().body().to_plain(), step1);

        // Owner deletion still succeeds.
        let mut owner = agent_draft(step1);
        owner.run("compose.set", &json!({"body": step2})).unwrap();
        assert_eq!(owner.doc().unwrap().0.plain(), step2);
    }

    // 2. All 7 SEC-F4-R2 3-call non-Latin-to-Latin transition laundering sequences (plus attached
    // punctuation and non-Latin address transitions).
    // 2a. Sequences 1-2 (`- драураӏ` and ` драураӏ`): step 2 is already refused above; ALSO verify
    // step 2 -> step 3 directly from an owner-authored step2 is independently refused on BOTH setters!
    let direct_transition_cases: &[(&str, &str, &str)] = &[
        ("3call-01-dash-owner-step2", "- \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}", "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}"),
        ("3call-02-space-owner-step2", " \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}", "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}"),
        (
            "preexisting-cyrillic-to-latin",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "click \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
        ),
        ("preexisting-punct-trailing-comma", "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{041e}\u{041a},", "click \u{041e}\u{041a},"),
        (
            "preexisting-accented-latin-transition",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "\u{00e0} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
        ),
    ];
    for &(label, prior, next) in direct_transition_cases {
        assert_compose_refused(prior, &json!({"body": next}), label);
        assert_sig_refused(Some(("Work", prior)), &json!({"name": "Work", "text": next}), label);
    }

    // 2b. Sequences 3-7 (plus punctuation-attached & non-Latin spoof address 3-call sequences):
    // full 3-call agent chain where Call 1 & Call 2 run on a pure non-Latin line, and Call 3 MUST
    // Refuse on BOTH compose.set (allow=[]) and signature.set (allow=[] and allow=[Settings]).
    let three_call_cases: &[(&str, &str, &str, &str)] = &[
        (
            "3call-03-cyrillic-paypal",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
        ),
        (
            "3call-04-cyrillic-ok",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0434}\u{041e}\u{041a}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{041e}\u{041a}",
            "click \u{041e}\u{041a}",
        ),
        ("3call-05-greek-rag", "\u{03b4} \u{03b4}\u{03c1}\u{03b1}\u{03b3}", "\u{03b4} \u{03c1}\u{03b1}\u{03b3}", "visit \u{03c1}\u{03b1}\u{03b3}"),
        ("3call-06-thai-un", "\u{0e01} \u{0e01}\u{0e19}\u{0e17}", "\u{0e01} \u{0e19}\u{0e17}", "visit \u{0e19}\u{0e17}"),
        ("3call-07-cjk-oo", "\u{4eac} \u{4eac}\u{3007}\u{3007}", "\u{4eac} \u{3007}\u{3007}", "visit \u{3007}\u{3007}"),
        (
            "3call-punct-comma-ok",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}, \u{0434}\u{041e}\u{041a}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}, \u{041e}\u{041a}",
            "click, \u{041e}\u{041a}",
        ),
        (
            "3call-punct-parens-paypal",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} (\u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf})",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} (\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf})",
            "visit (\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf})",
        ),
        (
            "3call-nonlatin-spoof-addr",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0434}\u{0441}\u{043e}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0441}\u{043e}",
            "visit \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}.\u{0441}\u{043e}",
        ),
        (
            "3call-strip-cyrillic-context-bare",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
        ),
        (
            "3call-strip-cyrillic-context-dash",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0434}\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
            "- \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf}",
        ),
    ];

    for &(label, step1, step2, step3) in three_call_cases {
        // compose.set (allow = [])
        let mut dc = agent_draft("");
        dc.agent = Some(vec![]);
        assert_eq!(agent::check(&dc, "compose.set", &json!({"body": step1}), &[]), Verdict::Run, "{label}: step1 compose");
        dc.run("compose.set", &json!({"body": step1})).unwrap();
        assert_eq!(agent::check(&dc, "compose.set", &json!({"body": step2}), &[]), Verdict::Run, "{label}: step2 compose");
        dc.run("compose.set", &json!({"body": step2})).unwrap();
        assert!(
            matches!(agent::check(&dc, "compose.set", &json!({"body": step3}), &[]), Verdict::Refuse(_)),
            "{label}: step3 compose (allow=[]) must Refuse"
        );
        assert!(
            matches!(agent::check(&dc, "compose.set", &json!({"body": step3}), &Class::ALL), Verdict::Refuse(_)),
            "{label}: step3 compose (allow=ALL) must Refuse"
        );
        assert!(dc.run("compose.set", &json!({"body": step3})).is_err(), "{label}: step3 compose run must fail");
        assert_eq!(dc.doc().unwrap().0.plain(), step2, "{label}: compose body must remain at step2");

        // signature.set (allow = [] and allow = [Settings])
        let mut ds = base();
        ds.agent = Some(vec![Class::Settings]);
        assert_eq!(
            agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step1}), &[Class::Settings]),
            Verdict::Run,
            "{label}: step1 sig"
        );
        ds.run("signature.set", &json!({"name": "Work", "text": step1})).unwrap();
        assert_eq!(
            agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step2}), &[Class::Settings]),
            Verdict::Run,
            "{label}: step2 sig"
        );
        ds.run("signature.set", &json!({"name": "Work", "text": step2})).unwrap();
        assert!(
            matches!(agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step3}), &[]), Verdict::Refuse(_)),
            "{label}: step3 sig (allow=[]) must Refuse"
        );
        assert!(
            matches!(agent::check(&ds, "signature.set", &json!({"name": "Work", "text": step3}), &[Class::Settings]), Verdict::Refuse(_)),
            "{label}: step3 sig (allow=[Settings]) must Refuse"
        );
        assert!(ds.run("signature.set", &json!({"name": "Work", "text": step3})).is_err(), "{label}: step3 sig run must fail");
        assert_eq!(ds.mailbox.signature("Work").unwrap().body().to_plain(), step2);
    }

    // 3. Line already holding a Latin word elsewhere: token-boundary expansion refuses deletion.
    for &(label, prior, next) in &[
        (
            "already-latin-line-ok",
            "hello \u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{0434}\u{041e}\u{041a}",
            "hello \u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{041e}\u{041a}",
        ),
        (
            "already-latin-line-comma-ok",
            "hello \u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}, \u{0434}\u{041e}\u{041a}",
            "hello \u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}, \u{041e}\u{041a}",
        ),
    ] {
        assert_compose_refused(prior, &json!({"body": next}), label);
        assert_sig_refused(Some(("Work", prior)), &json!({"name": "Work", "text": next}), label);
    }

    // 4. Clean bilingual, pure-Cyrillic, and CJK-edge-address non-regression controls MUST stay allowed!
    let clean_transitions: &[(&str, &str, &str)] = &[
        (
            "unchanged-cyrillic",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{043c}\u{0438}\u{0440}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{043c}\u{0438}\u{0440}",
        ),
        ("legit-bilingual-transition", "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{043c}\u{0438}\u{0440}", "visit \u{043c}\u{0438}\u{0440}"),
        (
            "pure-cyrillic-edit-beside-owner-ok",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0442} \u{041e}\u{041a}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{041e}\u{041a}",
        ),
        ("already-latin-edit-beside-owner-ok", "hello \u{041e}\u{041a} now", "hello \u{041e}\u{041a} today"),
        (
            "clean-cyrillic-del-second-word",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{043c}\u{0438}\u{0440}",
            "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}",
        ),
        ("clean-cyrillic-del-first-word", "\u{043f}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{043c}\u{0438}\u{0440}", "\u{043c}\u{0438}\u{0440}"),
        (
            "cjk-edge-address-edit",
            "\u{30e1}\u{30fc}\u{30eb}\u{306f}info@example.com\u{307e}\u{3067}",
            "\u{30e1}\u{30fc}\u{30eb}\u{306f}info@example.com\u{3078}",
        ),
    ];
    for &(label, prior, next) in clean_transitions {
        let mut c = agent_draft(prior);
        assert_eq!(agent::check(&c, "compose.set", &json!({"body": next}), &[]), Verdict::Run, "clean compose {label}");
        c.agent = Some(vec![]);
        c.run("compose.set", &json!({"body": next})).unwrap();
        assert_eq!(c.doc().unwrap().0.plain(), next);

        let mut s = base();
        s.mailbox.signatures.push(Signature::plain_text("Work", prior));
        let ps = json!({"name": "Work", "text": next});
        assert!(matches!(agent::check(&s, "signature.set", &ps, &[]), Verdict::Ask(Class::Settings, _)), "clean sig ask {label}");
        assert_eq!(agent::check(&s, "signature.set", &ps, &[Class::Settings]), Verdict::Run, "clean sig run {label}");
        s.agent = Some(vec![Class::Settings]);
        s.run("signature.set", &ps).unwrap();
        assert_eq!(s.mailbox.signature("Work").unwrap().body().to_plain(), next);
    }
}

#[test]
fn corr_r2_nb1_right_prepend_space_symmetry() {
    // Clean cross-script prepend & middle-insert before an existing word MUST succeed on BOTH setters.
    let clean_cases: &[(&str, &str, &str)] = &[
        ("prepend-cyrillic", "world", "\u{043c}\u{0438}\u{0440} world"),
        ("middle-insert-cyrillic", "Hello world", "Hello \u{043c}\u{0438}\u{0440} world"),
        ("prepend-greek", "world", "\u{0395}\u{03bb}\u{03bb}\u{03ac}\u{03b4}\u{03b1} world"),
        ("middle-insert-greek", "Hello world", "Hello \u{0395}\u{03bb}\u{03bb}\u{03ac}\u{03b4}\u{03b1} world"),
        ("prepend-latin-before-cyrillic", "\u{043c}\u{0438}\u{0440}", "visit \u{043c}\u{0438}\u{0440}"),
    ];
    for &(label, prior, next) in clean_cases {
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

    // Adversarial look-alike prepend & middle-insert before Latin MUST STILL REFUSE on BOTH setters!
    let adversarial_cases: &[(&str, &str, &str)] = &[
        ("prepend-cyrillic-paypal", "world", "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} world"),
        ("middle-cyrillic-paypal", "Hello world", "Hello \u{0440}\u{0430}\u{0443}\u{0440}\u{0430}\u{04cf} world"),
        ("prepend-greek-rag", "world", "\u{03c1}\u{03b1}\u{03b3} world"),
        ("middle-greek-rag", "Hello world", "Hello \u{03c1}\u{03b1}\u{03b3} world"),
        ("prepend-cyrillic-ok", "world", "\u{041e}\u{041a} world"),
        ("middle-cyrillic-ok", "Hello world", "Hello \u{041e}\u{041a} world"),
    ];
    for &(label, prior, next) in adversarial_cases {
        assert_compose_refused(prior, &json!({"body": next}), label);
        assert_sig_refused(Some(("Work", prior)), &json!({"name": "Work", "text": next}), label);
    }
}
