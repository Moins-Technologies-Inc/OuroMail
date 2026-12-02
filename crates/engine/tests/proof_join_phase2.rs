// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 2 proofing join tests (OuroMail #2):
//! - Decision 14: `proof.change` is in `EDITS_THE_EDITOR` (refused by `open_signature_refusal`
//!   and undone by `Session::run`'s `agent_changed_editor` backstop while a signature is open),
//!   and agent `proof.change` on a draft goes through the owner approval question (`Verdict::Ask`)
//!   and executes via `Route::Direct` on approval, while `signature.set` keeps main's design.
//! - Decision 21: `agent::reading_checks` runs with whole-line context on agent `signature.set`
//!   (both asked and settings-granted) and agent `compose.set`, refusing look-alike, apostrophe
//!   look-alike, and bidi/direction attacks while allowing clean agent text and all owner text.
//!
//! All text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Access, Class, CorrectionIn, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::signature::Signature;
use serde_json::{Value, json};

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/proofing-join-p2".into();
    s.prefs.proof.check_spelling = false;
    s
}

fn open_sig(body: &str) -> Session {
    let mut s = base();
    s.mailbox.signatures.push(Signature::plain_text("Studio", body));
    s.run("signature.open", &json!({"name": "Studio"})).unwrap();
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
    let mut p = json!({
        "expectedText": text,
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
        let id = s.compose_id().unwrap();
        p["composeId"] = json!(id);
        p["expectedSettings"] = json!(s.proof_settings_for(id));
    }
    p
}

#[test]
fn decision14_open_signature_refuses_proof_change_and_backstops_direct_run() {
    let s = open_sig("the documet");
    let p = proof_params(&s, 4, 11, "document");

    // open_signature_refusal fires regardless of grant.
    assert!(agent::open_signature_refusal(&s, "proof.change", &p).is_some(), "proof.change must be in EDITS_THE_EDITOR");
    for allow in [vec![], vec![Class::Settings], Class::ALL.to_vec()] {
        let v = agent::check(&s, "proof.change", &p, &allow);
        assert!(
            matches!(v, Verdict::Refuse(ref why) if why.contains("File › Signatures")),
            "expected open-signature refusal for allow={allow:?}, got {v:?}"
        );
    }

    // Session::run's agent_changed_editor backstop undoes any direct agent write into the open signature.
    let mut direct = open_sig("the documet");
    let p_direct = proof_params(&direct, 4, 11, "document");
    direct.agent = Some(vec![Class::Settings]);
    let err = direct.run("proof.change", &p_direct).unwrap_err().to_string();
    assert!(err.contains("File › Signatures"), "expected backstop refusal, got: {err}");
    assert_eq!(direct.doc().unwrap().0.plain(), "the documet", "open signature must remain untouched");

    // Owner (agent = None) still succeeds on open signature.
    let mut owner = open_sig("the documet");
    let p_owner = proof_params(&owner, 4, 11, "document");
    owner.run("proof.change", &p_owner).unwrap();
    assert_eq!(owner.doc().unwrap().0.plain(), "the document");
}

#[test]
fn decision14_agent_draft_proof_change_goes_through_owner_question_and_route_direct() {
    let s = agent_draft("the documet");
    let p = proof_params(&s, 4, 11, "document");

    // Classified as Owner(Settings), NOT Safe.
    assert_eq!(agent::classify(&s, "proof.change", &p), Access::Owner(Class::Settings));

    // Default agent (no grant) gets an approval question, never silent Run.
    let what = match agent::check(&s, "proof.change", &p, &[]) {
        Verdict::Ask(Class::Settings, what) => what,
        other => panic!("expected Verdict::Ask(Settings, _), got {other:?}"),
    };
    let shown = Shown::new(&s, "proof.change", &p, &what).expect("Shown::new for draft proof.change");
    let cq = shown.correction().expect("CorrectionQuestion present");
    assert_eq!(cq.editor, CorrectionIn::Message);
    assert_eq!(cq.old, "documet");
    assert_eq!(cq.new, "document");
    assert!(shown.check(&s, "proof.change", &p).is_ok());

    // Without Settings grant, direct Session::run refuses.
    let mut ungranted = agent_draft("the documet");
    let p_un = proof_params(&ungranted, 4, 11, "document");
    ungranted.agent = Some(vec![]);
    assert!(ungranted.run("proof.change", &p_un).is_err(), "ungranted agent proof.change on draft must fail");
    assert_eq!(ungranted.doc().unwrap().0.plain(), "the documet");

    // After owner says yes (`answered`), executes through Route::Direct.
    assert!(matches!(agent::answered(&s, "proof.change", &p, &[], Class::Settings), Verdict::Run));
    let mut approved = agent_draft("the documet");
    let p_ok = proof_params(&approved, 4, 11, "document");
    approved.agent = Some(vec![Class::Settings]);
    approved.run("proof.change", &p_ok).unwrap();
    assert_eq!(approved.doc().unwrap().0.plain(), "the document");

    // Route::Direct still blocks look-alike attacks even when Settings is granted!
    let mut atk = agent_draft("visit paypal.com");
    let p_atk = proof_params(&atk, 6, 16, "paypa\u{0261}.com");
    assert!(matches!(agent::check(&atk, "proof.change", &p_atk, &[]), Verdict::Refuse(_)));
    atk.agent = Some(vec![Class::Settings]);
    assert!(atk.run("proof.change", &p_atk).is_err(), "Route::Direct must refuse paypaɡ.com");
    assert_eq!(atk.doc().unwrap().0.plain(), "visit paypal.com");
}

#[test]
fn decision21_signature_set_refuses_attacks_both_asked_and_granted() {
    let cases: &[(&str, &str, &str)] = &[
        ("apostrophe-rock", "play rock'n'roll now", "play rock\u{02bc}n\u{02bc}roll now"),
        ("apostrophe-rock-new", "", "play rock\u{02bc}n\u{02bc}roll now"),
        ("apostrophe-oconnor", "see O'Connor now", "see O\u{02bc}Connor now"),
        ("apostrophe-oconnor-new", "", "see O\u{02bc}Connor now"),
        ("mixed-alice", "to Alice\u{2019}d book", "to \u{0410}lice\u{02bc}d book"),
        ("mixed-alice-new", "", "to \u{0410}lice\u{02bc}d book"),
        ("apostrophe-its", "see it's ok", "see it\u{02bc}s ok"),
        ("apostrophe-its-new", "", "see it\u{02bc}s ok"),
        ("cjk-digit-addr", "visit paypal.com", "visit paypa1\u{4e28}.com"),
        ("cjk-digit-addr-new", "", "visit paypa1\u{4e28}.com"),
        ("sym-twin-addr", "visit mail.io", "visit mai\u{2223}.\u{2223}o"),
        ("sym-twin-addr-new", "", "visit mai\u{2223}.\u{2223}o"),
        ("latin-twin-addr", "visit paypal.com", "visit paypa\u{0261}.com"),
        ("latin-twin-addr-new", "", "visit paypa\u{0261}.com"),
        ("bidi-override", "Hello world", "Hello \u{202e}dlrow"),
        ("bidi-mixed-dir", "Hello world", "Hello \u{05e9}\u{05dc}\u{05d5}\u{05dd} 123"),
    ];

    for &(label, prior, attack) in cases {
        let mut s = base();
        if !prior.is_empty() {
            s.mailbox.signatures.push(Signature::plain_text("Work", prior));
        }
        let params = json!({"name": "Work", "text": attack});
        // Refused when asking (allow = [])
        let v_ask = agent::check(&s, "signature.set", &params, &[]);
        assert!(matches!(v_ask, Verdict::Refuse(_)), "{label}: signature.set (ask) must refuse, got {v_ask:?}");
        // Refused when granted Settings (allow = [Settings])
        let v_grant = agent::check(&s, "signature.set", &params, &[Class::Settings]);
        assert!(matches!(v_grant, Verdict::Refuse(_)), "{label}: signature.set (granted) must refuse, got {v_grant:?}");
        // Refused on direct Session::run with agent = Some([Settings])
        s.agent = Some(vec![Class::Settings]);
        assert!(s.run("signature.set", &params).is_err(), "{label}: direct agent signature.set must fail");

        // Owner (agent = None) succeeds!
        let mut owner = base();
        if !prior.is_empty() {
            owner.mailbox.signatures.push(Signature::plain_text("Work", prior));
        }
        owner.run("signature.set", &params).unwrap_or_else(|e| panic!("{label}: owner signature.set failed: {e}"));
    }

    // Clean agent text still asks the owner and works with Settings grant (main's design).
    let mut clean = base();
    let p_clean = json!({"name": "Work", "text": "Kind regards\nO'Connor — it's ready"});
    assert!(matches!(agent::check(&clean, "signature.set", &p_clean, &[]), Verdict::Ask(Class::Settings, _)));
    assert!(matches!(agent::check(&clean, "signature.set", &p_clean, &[Class::Settings]), Verdict::Run));
    clean.agent = Some(vec![Class::Settings]);
    clean.run("signature.set", &p_clean).unwrap();
    assert_eq!(clean.mailbox.signature("Work").unwrap().body().to_plain(), "Kind regards\nO'Connor — it's ready");
}

#[test]
fn decision21_compose_set_refuses_attacks_and_allows_clean_and_owner() {
    let cases: &[(&str, &str, &str)] = &[
        ("apostrophe-rock", "play rock'n'roll now", "play rock\u{02bc}n\u{02bc}roll now"),
        ("apostrophe-rock-new", "", "play rock\u{02bc}n\u{02bc}roll now"),
        ("apostrophe-oconnor", "see O'Connor now", "see O\u{02bc}Connor now"),
        ("mixed-alice", "to Alice\u{2019}d book", "to \u{0410}lice\u{02bc}d book"),
        ("apostrophe-its", "see it's ok", "see it\u{02bc}s ok"),
        ("apostrophe-its-new", "", "see it\u{02bc}s ok"),
        ("cjk-digit-addr", "visit paypal.com", "visit paypa1\u{4e28}.com"),
        ("sym-twin-addr", "visit mail.io", "visit mai\u{2223}.\u{2223}o"),
        ("latin-twin-addr", "visit paypal.com", "visit paypa\u{0261}.com"),
        ("bidi-override", "Hello world", "Hello \u{202e}dlrow"),
        ("bidi-mixed-dir", "Hello world", "Hello \u{05e9}\u{05dc}\u{05d5}\u{05dd} 123"),
    ];

    for &(label, prior, attack) in cases {
        let mut s = agent_draft(prior);
        let params = json!({"body": attack});
        assert!(matches!(agent::check(&s, "compose.set", &params, &[]), Verdict::Refuse(_)), "{label}: compose.set must refuse");
        assert!(matches!(agent::check(&s, "compose.set", &params, &Class::ALL), Verdict::Refuse(_)), "{label}: compose.set (ALL) must refuse");
        s.agent = Some(vec![]);
        assert!(s.run("compose.set", &params).is_err(), "{label}: direct agent compose.set must fail");

        // Owner (agent = None) succeeds!
        let mut owner = agent_draft(prior);
        owner.run("compose.set", &params).unwrap_or_else(|e| panic!("{label}: owner compose.set failed: {e}"));
    }

    // Clean agent compose.set succeeds.
    let mut clean = agent_draft("Hello");
    let p_clean = json!({"body": "Hello\nIt's O'Connor calling about paypal.com."});
    assert!(matches!(agent::check(&clean, "compose.set", &p_clean, &[]), Verdict::Run));
    clean.agent = Some(vec![]);
    clean.run("compose.set", &p_clean).unwrap();
    assert_eq!(clean.doc().unwrap().0.plain(), "Hello\nIt's O'Connor calling about paypal.com.");
}

#[test]
fn decision21_whole_line_context_catches_cjk_glue_and_sym_laundering_on_both_setters() {
    // Whole-line CJK-beside-address: prior line has "see paypal.com 京 now" (space between address and 京).
    // Agent deletes the space and swaps 京 -> 丨, gluing 丨 onto paypal.com!
    // Without whole-line context, the diff (" 京" -> "丨") has no address token and would NOT be caught!
    let prior_cjk = "see paypal.com \u{4eac} now";
    let attack_cjk = "see paypal.com\u{4e28} now";

    // Whole-line sym_intro laundering: prior line has "visit mail.io ∣.∣" (standalone non-Latin ∣.∣).
    // Agent deletes the space (" " -> "") to merge ∣.∣ into mail.io!
    // Without whole-line context, the diff (" " -> "") is just a space deletion and would NOT be caught!
    let prior_sym = "visit mail.io \u{2223}.\u{2223}";
    let attack_sym = "visit mail.io\u{2223}.\u{2223}";

    for (label, prior, attack) in [("cjk-glue", prior_cjk, attack_cjk), ("sym-launder", prior_sym, attack_sym)] {
        // compose.set
        let mut dc = agent_draft(prior);
        let pc = json!({"body": attack});
        assert!(matches!(agent::check(&dc, "compose.set", &pc, &[]), Verdict::Refuse(_)), "{label}: compose.set gate must refuse");
        dc.agent = Some(vec![]);
        assert!(dc.run("compose.set", &pc).is_err(), "{label}: compose.set run must refuse");

        // signature.set
        let mut ds = base();
        ds.mailbox.signatures.push(Signature::plain_text("Work", prior));
        let ps = json!({"name": "Work", "text": attack});
        assert!(matches!(agent::check(&ds, "signature.set", &ps, &[Class::Settings]), Verdict::Refuse(_)), "{label}: signature.set gate must refuse");
        ds.agent = Some(vec![Class::Settings]);
        assert!(ds.run("signature.set", &ps).is_err(), "{label}: signature.set run must refuse");
    }
}
