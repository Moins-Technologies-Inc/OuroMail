// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the owner reads when an agent asks to make a proofreading correction (`proof.change`):
//! the words it replaces and the words it puts in, quoted whole, and the editor by the name the
//! owner knows it by; and that those words reach the owner's question alone, never what the agent
//! is answered (a waiting or refused call's text, a stale approval's error, `Debug`). A correction
//! that can't be worked out is refused with the command's own reason instead of being asked about,
//! and the edit lands in the editor it was worked out for or nowhere.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Access, Class, CorrectionIn, CorrectionPlace, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::signature::Signature;
use serde_json::{Value, json};

const ID: &str = "proof.change";
/// The word a correction replaces and the word it puts in: neither may reach the agent.
const OLD: &str = "QuoinCanary";
const NEW: &str = "QuillFixCanary";
const BODY: &str = "Alpha QuoinCanary beta";

fn base() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.mailbox.signatures.clear();
    s.prefs.proof.dictionary_dir = "/nonexistent/owner-question".into();
    s.prefs.proof.check_spelling = false;
    s.prefs.proof.check_grammar = true;
    s
}

fn signature(text: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": "Studio"})).unwrap();
    s.run("compose.set", &json!({"body": text})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn draft(subject: &str, text: &str) -> Session {
    let mut s = base();
    s.run("mail.new", &json!({"subject": subject})).unwrap();
    s.run("compose.set", &json!({"body": text})).unwrap();
    s
}

fn text(s: &Session) -> String {
    s.doc().unwrap().0.plain()
}

fn guard(s: &Session) -> Value {
    let mut p = json!({"expectedText": text(s), "mailboxOpening": s.openings()});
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

/// The byte span of the `nth` (from 0) place `word` is written in `text`.
fn span(text: &str, word: &str, nth: usize) -> (usize, usize) {
    let start = text.match_indices(word).nth(nth).unwrap().0;
    (start, start + word.len())
}

/// Review › Spelling & Grammar started by the owner on the editor in front, with these places.
fn review(s: &mut Session, places: &[((usize, usize), &[&str])]) -> Value {
    let mut p = guard(s);
    p["again"] = json!(true);
    p["spelling"] = json!([]);
    p["grammar"] = json!(
        places
            .iter()
            .map(|((start, end), suggestions)| json!({"start": start, "end": end, "kind": "grammar", "suggestions": suggestions}))
            .collect::<Vec<_>>()
    );
    s.run("review.spelling", &p).unwrap()
}

/// A signature whose review is at `OLD`, suggesting `NEW`.
fn walking_signature() -> Session {
    let mut s = signature(BODY);
    let at = span(BODY, OLD, 0);
    assert_eq!(review(&mut s, &[(at, &[NEW])])["total"], 1);
    s
}

fn quoted(t: &str) -> String {
    format!("\u{201c}{t}\u{201d}")
}

fn shown(s: &Session, p: &Value) -> Shown {
    Shown::new(s, ID, p, &agent::describe(s, ID, p)).unwrap()
}

/// The question the gate asks, by its class and the text it hands on.
fn asked(s: &Session, p: &Value) -> (Class, String) {
    match agent::check(s, ID, p, &[]) {
        Verdict::Ask(class, what) => (class, what),
        other => panic!("expected a question, got {other:?}"),
    }
}

fn refused(s: &Session, p: &Value) -> String {
    match agent::check(s, ID, p, &[]) {
        Verdict::Refuse(why) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Runs as an agent the owner said yes to (a signature needs Settings).
fn approved_run(s: &mut Session, p: &Value) -> Result<Value, String> {
    s.agent = Some(vec![Class::Settings]);
    let r = s.run(ID, p).map_err(|e| e.to_string());
    s.agent = None;
    r
}

fn no_words(label: &str, t: &str) {
    for w in [OLD, NEW] {
        assert!(!t.contains(w), "{label} carries {w}: {t}");
    }
}

#[test]
fn an_implicit_signature_correction_shows_the_words_and_the_signature_by_name() {
    let mut s = walking_signature();
    let p = json!({});
    let (class, what) = asked(&s, &p);
    assert_eq!(class, Class::Settings);
    let question = Shown::new(&s, ID, &p, &what).unwrap();
    let fields = question.correction().unwrap();
    assert_eq!((fields.editor, fields.name.as_str(), fields.number), (CorrectionIn::Message, "Studio", None));
    assert_eq!((fields.old.as_str(), fields.new.as_str(), fields.place), (OLD, NEW, None));
    // Each field on a labelled line of its own; no surrounding words, no place note for a word
    // written once.
    let owner = question.for_owner().to_string();
    assert_eq!(
        owner,
        format!(
            "make a proofreading correction (proof.change)\nIn the message: {}\nReplace: {}\nWith: {}",
            quoted("Studio"),
            quoted(OLD),
            quoted(NEW)
        )
    );
    assert!(!owner.contains("Alpha") && !owner.contains("beta"), "{owner}");
    assert!(owner.chars().count() <= agent::MAX_QUESTION);
    // The yes runs what was shown, and nothing else.
    assert!(question.check(&s, ID, &p).is_ok());
    assert!(matches!(agent::answered(&s, ID, &p, &[], Class::Settings), Verdict::Run));
    approved_run(&mut s, &p).unwrap();
    assert_eq!(text(&s), "Alpha QuillFixCanary beta");
}

#[test]
fn explicit_named_and_deleting_corrections_show_what_they_write() {
    // An explicit replacement at the walk's place.
    let mut s = walking_signature();
    let p = json!({"text": "Sharp"});
    let fields = shown(&s, &p).correction().unwrap().clone();
    assert_eq!((fields.old.as_str(), fields.new.as_str()), (OLD, "Sharp"));
    approved_run(&mut s, &p).unwrap();
    assert_eq!(text(&s), "Alpha Sharp beta");
    // A named range, without a walk.
    let mut s = signature(BODY);
    let mut p = guard(&s);
    p["from"] = json!(0);
    p["to"] = json!(5);
    p["text"] = json!("Omega");
    let fields = shown(&s, &p).correction().unwrap().clone();
    assert_eq!((fields.old.as_str(), fields.new.as_str()), ("Alpha", "Omega"));
    approved_run(&mut s, &p).unwrap();
    assert_eq!(text(&s), "Omega QuoinCanary beta");
    // Nothing put in: the words are deleted, said as such, spaces kept inside the quotes.
    let mut s = signature(BODY);
    let mut p = guard(&s);
    p["from"] = json!(5);
    p["to"] = json!(17);
    p["text"] = json!("");
    let question = shown(&s, &p);
    let fields = question.correction().unwrap();
    assert_eq!((fields.old.as_str(), fields.new.as_str()), (" QuoinCanary", ""));
    assert_eq!(
        question.for_owner(),
        format!("make a proofreading correction (proof.change)\nIn the message: {}\nDelete: {}", quoted("Studio"), quoted(" QuoinCanary"))
    );
    approved_run(&mut s, &p).unwrap();
    assert_eq!(text(&s), "Alpha beta");
}

#[test]
fn a_draft_is_named_by_its_subject_and_a_repeated_word_by_its_place() {
    let body = "not this, not that";
    let mut s = draft("Quarterly plan", body);
    assert_eq!(review(&mut s, &[(span(body, "not", 1), &["now"])])["total"], 1);
    let question = shown(&s, &json!({}));
    let fields = question.correction().unwrap();
    assert_eq!(
        (fields.editor, fields.name.as_str(), fields.old.as_str(), fields.new.as_str()),
        (CorrectionIn::Message, "Quarterly plan", "not", "now")
    );
    assert_eq!(fields.place, Some(CorrectionPlace { number: 2, of: 2, whole_words: true }));
    let owner = question.for_owner();
    assert!(owner.ends_with("\nIt is place 2 of the 2 places where these words stand on their own"), "{owner}");
    assert!(!owner.contains("this") && !owner.contains("that"), "{owner}");
    // The first of them is place 1.
    let mut s = draft("Quarterly plan", body);
    assert_eq!(review(&mut s, &[(span(body, "not", 0), &["now"])])["total"], 1);
    let place = shown(&s, &json!({})).correction().unwrap().place;
    assert_eq!(place, Some(CorrectionPlace { number: 1, of: 2, whole_words: true }));
    // Decision 14: a draft's correction goes through the owner approval question.
    assert_eq!(agent::classify(&s, ID, &json!({})), Access::Owner(Class::Settings));
}

#[test]
fn the_words_reach_the_owners_question_and_nothing_the_agent_gets() {
    // Asked: what the gate hands on (the headless server's refusal, the window's record of the
    // question, `Debug`) has neither word; the owner's text has both.
    let s = walking_signature();
    let p = json!({});
    let verdict = agent::check(&s, ID, &p, &[]);
    no_words("verdict", &format!("{verdict:?}"));
    let Verdict::Ask(class, what) = verdict else { panic!("not asked") };
    no_words("question handed on", &what);
    no_words("headless refusal", &agent::needs_owner_for(ID, &[class], false, &what));
    no_words("headless refusal (asked every time)", &agent::needs_owner(ID, class, true, &what));
    no_words("describe", &agent::describe(&s, ID, &p));
    let question = Shown::new(&s, ID, &p, &what).unwrap();
    no_words("Shown Debug", &format!("{question:?}"));
    assert!(question.for_owner().contains(OLD) && question.for_owner().contains(NEW), "{}", question.for_owner());

    // Stale: the place's suggestion changed after the owner was asked.
    let mut stale = walking_signature();
    let question = shown(&stale, &p);
    stale.proof.walk.as_mut().unwrap().items[0].suggestions[0] = "OtherWord".into();
    let why = question.check(&stale, ID, &p).unwrap_err();
    no_words("stale approval", &why);
    no_words("stale verdict", &format!("{:?}", agent::answered(&stale, ID, &p, &[], Class::Settings)));

    // Refused: words too long to show whole.
    let s = walking_signature();
    let long = json!({"text": NEW.repeat(8)});
    let verdict = agent::check(&s, ID, &long, &[]);
    assert!(matches!(verdict, Verdict::Refuse(_)), "{verdict:?}");
    no_words("refusal", &format!("{verdict:?}"));

    // Approved: the gate says run, and the command's answer doesn't echo the replaced word.
    let mut s = walking_signature();
    let question = shown(&s, &p);
    assert!(question.check(&s, ID, &p).is_ok());
    let verdict = agent::answered(&s, ID, &p, &[], Class::Settings);
    assert_eq!(verdict, Verdict::Run);
    let answer = approved_run(&mut s, &p).unwrap().to_string();
    assert!(!answer.contains(OLD), "{answer}");
}

#[test]
fn words_too_long_are_refused_and_what_draws_nothing_is_cleaned() {
    let long_body = format!("{} tail", "a".repeat(100));
    let named = |s: &Session, to: usize, with: &str| {
        let mut p = guard(s);
        p["from"] = json!(0);
        p["to"] = json!(to);
        p["text"] = json!(with);
        p
    };
    let long_range = {
        let s = signature(&long_body);
        let p = named(&s, 81, "b");
        (s, p)
    };
    let cases: Vec<(&str, Session, Value)> = vec![
        ("replacement of 81 characters", walking_signature(), json!({"text": "x".repeat(81)})),
        ("replaced text of 81 characters", long_range.0, long_range.1),
    ];
    for (label, s, p) in cases {
        let why = refused(&s, &p);
        assert!(why.contains("can't be shown to the owner"), "{label}: {why}");
        no_words(label, &why);
        // A question made anyway (a window that skipped the gate) is never approvable, though
        // the command itself would run.
        assert!(shown(&s, &p).check(&s, ID, &p).is_err(), "{label}: approvable");
        let mut twin = s;
        let runs = approved_run(&mut twin, &p).is_ok();
        if label.starts_with("replace") {
            assert!(runs, "{label}: the control must be runnable");
        }
    }
    // What draws nothing is taken out of the agent's words (round 4: cleaned, no longer refused):
    // the owner is asked about the cleaned words, and they are what a yes writes.
    for (label, with, want) in [
        ("a line break", "a\nb", "a b"),
        ("a control character", "a\u{7}", "a"),
        ("a bidirectional override", "a\u{202e}b", "ab"),
        ("a zero-width space", "a\u{200b}", "a"),
        ("an ignorable filler", "a\u{3164}", "a"),
    ] {
        let mut s = walking_signature();
        let p = json!({"text": with});
        let question = shown(&s, &p);
        assert_eq!(question.correction().unwrap().new, want, "{label}");
        assert!(question.check(&s, ID, &p).is_ok(), "{label}");
        approved_run(&mut s, &p).unwrap();
        assert!(!text(&s).contains(with), "{label}: the uncleaned words were written");
    }
    // At the cap, the words are asked about and shown whole.
    let s = walking_signature();
    let p = json!({"text": "x".repeat(80)});
    let (_, what) = asked(&s, &p);
    let owner = Shown::new(&s, ID, &p, &what).unwrap().for_owner().to_string();
    assert!(owner.contains(&quoted(&"x".repeat(80))), "{owner}");
    let s = signature(&long_body);
    let p = named(&s, 80, "b");
    let (_, what) = asked(&s, &p);
    let owner = Shown::new(&s, ID, &p, &what).unwrap().for_owner().to_string();
    assert!(owner.contains(&quoted(&"a".repeat(80))), "{owner}");
}

#[test]
fn the_words_shown_and_the_words_applied_cannot_differ() {
    // The default replacement changes to another of the same length after the owner was asked.
    let mut s = walking_signature();
    let p = json!({});
    let question = shown(&s, &p);
    assert!(question.for_owner().contains(&quoted(NEW)));
    s.proof.walk.as_mut().unwrap().items[0].suggestions[0] = "QuillFixCanarZ".into();
    assert!(question.check(&s, ID, &p).is_err(), "approved with other words than shown");
    // An explicit replacement other than the one shown.
    let s = walking_signature();
    let question = shown(&s, &json!({"text": "Sharp"}));
    assert!(question.check(&s, ID, &json!({"text": "Shard"})).is_err());
}

#[test]
fn an_unworkable_correction_is_refused_with_the_commands_reason_and_never_asked() {
    let html = || {
        let mut s = base();
        let mut sig = Signature::plain_text("Card", "Card text");
        sig.set_html(Some("<html><body><p>Card text bad</p></body></html>".into())).unwrap();
        s.mailbox.signatures.push(sig);
        s.run("signature.open", &json!({"name": "Card"})).unwrap();
        s
    };
    let closed = || {
        let mut s = walking_signature();
        s.run("proof.close", &json!({})).unwrap();
        s
    };
    let bare = || {
        let mut s = signature(BODY);
        assert_eq!(review(&mut s, &[(span(BODY, OLD, 0), &[])])["total"], 1);
        s
    };
    let empty_range = {
        let s = signature(BODY);
        let mut p = guard(&s);
        p["from"] = json!(2);
        p["to"] = json!(2);
        p["text"] = json!("x");
        (s, p)
    };
    let stale_text = {
        let s = walking_signature();
        (s, json!({"expectedText": "Alpha beta"}))
    };
    let cases: Vec<(&str, Session, Value, &str)> = vec![
        ("no walk", signature(BODY), json!({}), "Review › Spelling & Grammar was not started"),
        ("closed walk", closed(), json!({}), "Review › Spelling & Grammar was not started"),
        ("no suggestion", bare(), json!({}), "this one has no suggestion"),
        ("empty range", empty_range.0, empty_range.1, "are not a stretch of the message"),
        ("stale text", stale_text.0, stale_text.1, "the message changed after this correction was offered"),
        ("open signature (Decision 14)", html(), json!({}), "File › Signatures"),
        ("params not an object", walking_signature(), json!([]), "the parameters are an object"),
    ];
    for (label, s, p, reason) in cases {
        assert_eq!(agent::classify(&s, ID, &p), Access::Owner(Class::Settings), "{label}");
        let why = refused(&s, &p);
        assert!(why.contains(reason), "{label}: {why}");
        assert!(!why.contains("Alpha") && !why.contains("Card text"), "{label}: {why}");
        // The command, run as the owner allowed, refuses for the same reason and changes nothing.
        let mut twin = s;
        let before = text(&twin);
        let error = approved_run(&mut twin, &p).unwrap_err();
        assert!(error.contains(reason), "{label}: {error}");
        assert_eq!(text(&twin), before, "{label}");
    }
}

#[test]
fn params_that_are_not_an_object_are_refused_in_every_editor() {
    for sig in [true, false] {
        for p in [json!([]), json!("x"), json!(5), json!(true)] {
            let mut s = if sig { walking_signature() } else { draft("Plan", BODY) };
            if !sig {
                assert_eq!(review(&mut s, &[(span(BODY, OLD, 0), &[NEW])])["total"], 1);
            }
            // A signature as an agent the owner said yes to; a draft as its owner (an agent may
            // not change the owner's own message at all).
            let run = |s: &mut Session, p: &Value| if sig { approved_run(s, p) } else { s.run(ID, p).map_err(|e| e.to_string()) };
            let before = text(&s);
            let error = run(&mut s, &p).unwrap_err();
            assert!(error.contains("the parameters are an object"), "{sig} {p}: {error}");
            assert_eq!(text(&s), before, "{sig} {p}");
            // The walk's own correction still runs with object params: the refusal is the shape's.
            if sig {
                let why = refused(&s, &p);
                assert!(why.contains("the parameters are an object"), "{p}: {why}");
            } else {
                assert_eq!(agent::classify(&s, ID, &p), Access::Owner(Class::Settings));
            }
            run(&mut s, &json!({})).unwrap();
            assert_eq!(text(&s), "Alpha QuillFixCanary beta", "{sig} {p}");
        }
    }
}

#[test]
fn a_correction_edits_only_the_editor_it_was_worked_out_for() {
    let mut s = base();
    s.run("mail.new", &json!({"subject": "A"})).unwrap();
    s.run("compose.set", &json!({"body": "bad alpha"})).unwrap();
    let a = s.compose_id().unwrap();
    let mut p = guard(&s);
    s.run("mail.new", &json!({"subject": "B"})).unwrap();
    s.run("compose.set", &json!({"body": "bad beta"})).unwrap();
    let b = s.compose_id().unwrap();
    assert_ne!(a, b);
    p["compose"] = json!(a);
    p["from"] = json!(0);
    p["to"] = json!(3);
    p["text"] = json!("good");
    let body = |s: &Session, id: u64| s.composing_by_id(id).unwrap().body.plain();
    // Called without Session::run's routing, the correction is worked out for A while B is in
    // front: it is refused, and neither draft changes.
    let run = s.registry.get(ID).unwrap().run;
    let error = run(&mut s, &p).unwrap_err().to_string();
    assert!(error.contains("different editor"), "{error}");
    assert_eq!((body(&s, a), body(&s, b)), ("bad alpha".to_string(), "bad beta".to_string()));
    // Routed as every caller is, it edits A alone.
    s.run(ID, &p).unwrap();
    assert_eq!((body(&s, a), body(&s, b)), ("good alpha".to_string(), "bad beta".to_string()));
}

/// A draft with an HTML signature shown below what is typed, as the account's default.
fn html_signature_draft(s: &mut Session) -> u64 {
    let account = s.mailbox.default_account().map(|a| a.id);
    let mut sig = Signature::plain_text("Studio card", "Northwind card\nPriya Raman");
    sig.set_html(Some("<html><body><div>Northwind card</div><div>Priya Raman</div></body></html>".into())).unwrap();
    s.mailbox.signatures.push(sig);
    s.run("signature.defaults", &json!({"account": account, "new": "Studio card"})).unwrap();
    s.run("mail.new", &json!({"account": account, "to": "ada@example.org", "subject": "Card"})).unwrap();
    s.run("compose.type", &json!({"text": "bad wurd é here"})).unwrap();
    s.compose_id().unwrap()
}

#[test]
fn the_correction_and_the_review_agree_on_where_editable_prose_ends() {
    let mut probe = base();
    html_signature_draft(&mut probe);
    let whole = text(&probe);
    let chars: Vec<(usize, char)> = whole.char_indices().collect();
    let (mut kept, mut refused_ends) = (0, 0);
    for (n, (at, c)) in chars.iter().enumerate() {
        let end = n + 1;
        // The review keeps a place that ends here only within editable prose.
        let mut s = base();
        html_signature_draft(&mut s);
        let mut p = guard(&s);
        p["again"] = json!(true);
        p["spelling"] = json!([]);
        p["grammar"] = json!([{"start": at, "end": at + c.len_utf8(), "kind": "grammar", "suggestions": ["x"]}]);
        let review_keeps = s.run("review.spelling", &p).unwrap()["total"] == 1;
        // A named correction of that one character, in front.
        let mut s = base();
        html_signature_draft(&mut s);
        let mut p = guard(&s);
        p["from"] = json!(n);
        p["to"] = json!(end);
        p["text"] = json!(c.to_string());
        let in_front = s.run(ID, &p).is_ok();
        // The same correction named for that draft while another is in front: worked out before
        // routing (the gate's reading) and run with it.
        let mut s = base();
        let id = html_signature_draft(&mut s);
        let mut p = guard(&s);
        s.run("mail.new", &json!({})).unwrap();
        p["compose"] = json!(id);
        p["from"] = json!(n);
        p["to"] = json!(end);
        p["text"] = json!(c.to_string());
        let gate_reads = !agent::describe(&s, ID, &p).contains("no current correction");
        let routed = s.run(ID, &p).is_ok();
        assert_eq!((in_front, routed, gate_reads), (review_keeps, review_keeps, review_keeps), "end {end} of {whole:?}");
        if review_keeps { kept += 1 } else { refused_ends += 1 }
    }
    assert!(kept >= 10 && refused_ends >= 10, "both sides of the boundary are exercised: {kept} {refused_ends}");
}
