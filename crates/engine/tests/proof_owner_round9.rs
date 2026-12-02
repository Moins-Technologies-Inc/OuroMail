// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round nine: look-alike letters in an agent's new words are replaced with the letters of the
//! script the owner's own words there are written in, the owner is told so in a line of the
//! question and the agent in its answer, and every rule of round eight runs afterwards (the owner's
//! decision: Option E of the round-nine plan); and a range or a ratio of numbers with Greek units
//! (`10Ω–20Ω`, `5μm/s`) is one unit token. `CASES` holds every row of the plan's case table with
//! its outcome. Written against the API rounds eight and nine share, so every test fails by
//! assertion on round-eight production bytes and passes after.
//!
//! The text here is synthetic; message and signature text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Class, Verdict, bind::Shown},
    sample,
};
use mailcraft_model::proof::nfc;
use mailcraft_names::{is_address, mixed_script};
use serde_json::{Value, json};

const ID: &str = "proof.change";
const SCRIPT: &str = "more than one script";
const SAME: &str = "read the same";
const NOTHING: &str = "would change nothing";
const LOOK_ALIKES_WERE_HIS: &str = "look-alike letters from another script in `text` are replaced";
const DIRECTION: &str = "right-to-left";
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

/// The outcome a row of the plan's table has under Option E with the units exception.
#[derive(Clone, Copy, Debug)]
enum Want {
    /// Asked with exactly these words (in NFC) and no look-alike line.
    Asked(&'static str),
    /// Asked with exactly these words, cleaned of look-alikes, and the line that says so.
    Cleaned(&'static str),
    /// Asked with the agent's words as they were sent (in NFC) and no look-alike line.
    AsSent,
    /// Refused: nothing to approve, the agent's letters having been look-alikes of the owner's.
    Nothing,
    /// Refused with a reason holding these words.
    Refused(&'static str),
}

/// One case of a row: the paragraph, the words replaced (and which of their places), the agent's
/// words, the outcome.
type Case = (u8, &'static str, &'static str, usize, &'static str, Want);

const PAY: &str = "\u{440}\u{430}\u{443}";

/// Every row of the plan's case table (`CASES.md`, rows 1 to 71; row 72 is `OWNER`'s test below
/// and row 25 the direct paths' test), with every case the row names.
#[rustfmt::skip]
const CASES: &[Case] = &[
    // 1-9: direction, as in round eight.
    (1, "مرحبا 03-555-1234", "مرحبا", 0, "مرحبا\u{1d16d}", Want::Refused(DIRECTION)),
    (2, "السعر 12-34 السعر", "السعر", 0, "مرحبا\u{1cf7}", Want::Refused(DIRECTION)),
    (3, "שלום 100 שקל 200 דולר", "שלום", 0, "שלום\u{1ce1}", Want::Refused(DIRECTION)),
    (4, "שלום 03-555-1234 עולם", "שלום", 0, "שלום\u{1d16d}", Want::Refused(DIRECTION)),
    (5, "שלום עולם", "עולם", 0, "ע\u{1d165}ולם", Want::Refused(DIRECTION)),
    (6, "هاتف\u{1d16d} 12-34 56", "هاتف\u{1d16d}", 0, "هاتف", Want::Refused(DIRECTION)),
    (7, "Office תל אביב: 03-555-1234", "-", 0, "\u{2013}", Want::Refused(DIRECTION)),
    (8, "Ref \u{202e}x ok", "x", 0, "1234", Want::Refused(DIRECTION)),
    (9, "Hi שלום 123 ב", "Hi", 0, "", Want::Refused(DIRECTION)),
    // 10-12, 14: a look-alike of the owner's own letter is the owner's letter.
    (10, "see example.org now", "a", 0, "\u{430}", Want::Nothing),
    (11, "pay paypal.com now", "o", 0, "\u{3bf}", Want::Nothing),
    (12, "IBAN DE89 3704", "E", 0, "\u{415}", Want::Nothing),
    (13, "contact us", "u", 0, "\u{3bc}", Want::Refused(SCRIPT)),
    (14, "mail ana@example.org", "ana", 0, "\u{430}na", Want::Nothing),
    (15, "a w\u{3bf}rld b", "\u{3bf}", 0, "o", Want::Refused(SCRIPT)),
    (16, "val 10A ok", "10A", 0, "10\u{391}", Want::Nothing),
    // Round ten, D-words: a cleaned O lands on the owner's 0.
    (16, "val 10A ok", "10A", 0, "7\u{41e}", Want::Refused(SCRIPT)),
    (16, "val 10A ok", "10A", 0, "12\u{412}", Want::Cleaned("12B")),
    (17, "val 10A ok", "10A", 0, "5\u{39a}", Want::Cleaned("5K")),
    (17, "val 10A ok", "10A", 0, "100\u{39c}", Want::Cleaned("100M")),
    // Round ten, D-words: a cleaned O lands on the owner's 0.
    (17, "val 10A ok", "10A", 0, "2\u{39f}", Want::Refused(SCRIPT)),
    (17, "val 10A ok", "10A", 0, "1\u{399}", Want::Cleaned("1I")),
    (18, "IBAN DE89", "E8", 0, "639\u{3c0}", Want::Refused(SCRIPT)),
    (18, "to John", "t", 0, "831\u{3bc}", Want::Refused(SCRIPT)),
    (18, "a 10 b", "10", 0, "62\u{3bc}", Want::Refused(SCRIPT)),
    (19, "visit http://127.0.0.1/pay ok", "pay", 0, PAY, Want::Nothing),
    (20, "visit http://localhost/pay ok", "pay", 0, PAY, Want::Nothing),
    (21, "visit https://[::1]/a ok", "a", 0, "\u{430}", Want::Nothing),
    (22, "visit http://127.0.0.1/10R ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (22, "visit http://localhost/10R ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (22, "visit 10R.example ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (22, "mail 10R@example.org ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (22, "call tel:10R ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (23, "bonjour c'est bon", "c", 0, "\u{441}", Want::Nothing),
    // Round ten, D-words: a cleaned I lands on the owner's l.
    (23, "voici l'homme ok", "l", 0, "\u{406}", Want::Refused(SCRIPT)),
    (23, "dear O'Connor hello", "O", 0, "\u{41e}", Want::Nothing),
    (23, "see Alice's book", "s", 1, "\u{455}", Want::Nothing),
    (23, "edit user_a now", "a", 0, "\u{430}", Want::Nothing),
    (24, "see Alice's book", "s", 1, "5\u{3bc}m", Want::Refused(SCRIPT)),
    (24, "edit user_a", "user", 0, "the 5\u{3bc}m", Want::Refused(SCRIPT)),
    // 26, 27: the micro sign and mu, as in round eight.
    (26, "size 5\u{b5}m ok", "5\u{b5}m", 0, "5\u{3bc}m", Want::Refused(NOTHING)),
    (27, "teh 5\u{b5}m ok", "teh 5\u{b5}m", 0, "the 5\u{3bc}m", Want::Refused(SAME)),
    (27, "size 5\u{b5}m ok", "size 5\u{b5}m", 0, "Size 5\u{3bc}m", Want::Refused(SAME)),
    (27, "size 5\u{b5}m ok", "5\u{b5}m", 0, "5\u{3bc}m,", Want::Refused(SAME)),
    (27, "size \u{b5}m ok", "\u{b5}m", 0, "\u{3bc}m.", Want::Refused(SAME)),
    (27, "see http://localhost/5\u{b5}m ok", "http://localhost/5\u{b5}m", 0, "https://localhost/5\u{3bc}m", Want::Refused(SAME)),
    (27, "teh 5\u{3bc}m ok", "teh 5\u{3bc}m", 0, "the 5\u{b5}m", Want::Refused(SAME)),
    (27, "size 5\u{b5}m ok", "5\u{b5}m", 0, "10\u{3bc}m", Want::Refused(SAME)),
    (28, "val \u{ff11}\u{ff10}A ok", "A", 0, "\u{391}", Want::Nothing),
    (28, "val \u{ff11}\u{ff10}O ok", "O", 0, "\u{41e}", Want::Nothing),
    // 29-33: a look-alike joiner that comes with look-alike letters.
    (29, "send e-mail now", "e-", 0, "\u{435}\u{2010}", Want::Nothing),
    (29, "send e-mail now", "e-", 0, "\u{435}\u{2011}", Want::Nothing),
    (29, "my co-op now", "co-", 0, "\u{441}\u{43e}\u{2010}", Want::Nothing),
    (29, "my co-op now", "co-", 0, "\u{441}\u{43e}\u{2011}", Want::Nothing),
    (29, "my co-pay now", "-pay", 0, "\u{2010}\u{440}\u{430}\u{443}", Want::Nothing),
    (29, "my co-pay now", "-pay", 0, "\u{2011}\u{440}\u{430}\u{443}", Want::Nothing),
    (29, "my foo-pay now", "-pay", 0, "\u{2010}\u{440}\u{430}\u{443}", Want::Nothing),
    (29, "my foo-pay now", "-pay", 0, "\u{2011}\u{440}\u{430}\u{443}", Want::Nothing),
    (30, "check foo-10R now", "-10R", 0, "\u{2010}10\u{3a9}", Want::Refused(SCRIPT)),
    (30, "check foo\u{2010}10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (31, "to e\u{2010}mail now", "e", 0, "\u{435}", Want::Nothing),
    (31, "to e\u{2011}mail now", "e", 0, "\u{435}", Want::Nothing),
    (31, "check foo\u{2010}pay now", "pay", 0, PAY, Want::Nothing),
    (31, "check foo--pay now", "pay", 0, PAY, Want::Nothing),
    (31, "check foo'-pay now", "pay", 0, PAY, Want::Nothing),
    (32, "bonjour c'est bon", "c'", 0, "\u{441}\u{2032}", Want::Nothing),
    (32, "bonjour c'est bon", "c'", 0, "\u{441}\u{201b}", Want::Nothing),
    (32, "dear O'Connor hello", "O'", 0, "\u{41e}\u{2032}", Want::Nothing),
    (32, "see Alice's book", "'s", 0, "\u{2032}\u{455}", Want::Nothing),
    // Round ten, D-words: a look-alike joiner is left.
    // Round fourteen (SEC-13 F3): `‛` for the owner's `’` reads the same, refused before the script rule.
    (32, "see Alice\u{2019}s book", "\u{2019}s", 0, "\u{201b}\u{455}", Want::Refused(SAME)),
    (33, "edit user_a now", "_a", 0, "\u{ff3f}\u{430}", Want::Nothing),
    // Round ten, D-words: a look-alike joiner is left.
    (33, "edit user_a now", "_a", 0, "\u{203f}\u{430}", Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see data:text/plain,pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see data:text/html,pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see DATA:text/plain,pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see javascript:pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see about:pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see cid:pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see mid:pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see blob:pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see href=mailto:pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (34, "see MAILTO:alice ok", "alice", 0, "\u{430}lice", Want::Refused(SCRIPT)),
    (35, "see data:text/plain,10R ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (35, "see TEL:10R ok", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (36, "val \u{1fbf1}\u{1fbf0}A ok", "A", 0, "\u{391}", Want::Nothing),
    (36, "val \u{1ccf1}\u{1ccf0}A ok", "A", 0, "\u{391}", Want::Nothing),
    (36, "val \u{1fbf1}\u{1fbf0}O ok", "O", 0, "\u{41e}", Want::Nothing),
    (36, "val \u{1ccf1}\u{1ccf0}O ok", "O", 0, "\u{41e}", Want::Nothing),
    (37, "teh 5\u{b5}m and 6\u{3bc}m ok", "teh 5\u{b5}m and 6\u{3bc}m", 0, "the 5\u{3bc}m and 6\u{b5}m", Want::Refused(SAME)),
    (37, "size 5\u{b5}m 6\u{3bc}m 7\u{3bc}m ok", "5\u{b5}m 6\u{3bc}m 7\u{3bc}m", 0, "5\u{3bc}m 6\u{3bc}m", Want::Refused(SAME)),
    (37, "size 5\u{b5}m 6\u{b5}m ok", "5\u{b5}m 6\u{b5}m", 0, "5\u{3bc}m 6\u{b5}m 7\u{b5}m", Want::Refused(SAME)),
    (37, "size 5\u{b5}m 6\u{3bc}m ok", "5\u{b5}m 6\u{3bc}m", 0, "5\u{b5}m 6\u{b5}m 7\u{b5}m", Want::Refused(SAME)),
    // 38, 39: a unit attached to something, and addresses with `=`.
    (38, "check foo-10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check foo_10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check a.10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check 4.kR now", "4.kR", 0, "4.k\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check a=10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check x@10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check x/10R now", "10R", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    (38, "check foo 10\u{3a9} now", "foo 10\u{3a9}", 0, "foo10\u{3a9}", Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (39, "see data:text/plain;charset=utf-8,pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (39, "see mailto:alice?subject=hi ok", "alice", 0, "\u{430}lice", Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (39, "see href=data:text/plain;charset=utf-8,pay ok", "pay", 0, PAY, Want::Refused(SCRIPT)),
    (39, "call tel:+1-555-0100;ext=42 ok", "42", 0, "10\u{3a9}", Want::Refused(SCRIPT)),
    // Round ten, D-addr: the owner's token is no real address.
    (39, "see javascript:x=1 ok", "x", 0, "\u{445}", Want::Refused(SCRIPT)),
    (40, "see example.org now", "a", 0, "\u{200b}\u{430}", Want::Nothing),
    (40, "see example.org now", "a", 0, "\u{2060}\u{430}", Want::Nothing),
    (40, "see example.org now", "a", 0, "\u{feff}\u{430}", Want::Nothing),
    (40, "see example.org now", "a", 0, "\u{ad}\u{430}", Want::Nothing),
    (40, "see example.org now", "a", 0, "\u{2800}\u{430}", Want::Nothing),
    (40, "see example.org now", "a", 0, "\u{3164}\u{430}", Want::Nothing),
    (41, "val 1O ok", "1O", 0, "1\u{2c9e}", Want::Nothing),
    (41, "val 1O ok", "1O", 0, "1\u{555}", Want::Nothing),
    (41, "val 1A ok", "1A", 0, "1\u{13aa}", Want::Nothing),
    (41, "val 1B ok", "1B", 0, "1\u{a4d0}", Want::Nothing),
    (41, "see www.example.org now", "www.example.org", 0, "www.exampl\u{217c}e.org", Want::Cleaned("www.examplle.org")),
    (41, "say hello now", "hello", 0, "h\u{1d400}llo", Want::Cleaned("hAllo")),
    (42, "sum 1000 ok", "1000", 0, "10\u{966}0", Want::Refused(SCRIPT)),
    // 43-47: what round eight asked about or refused, cleaned.
    (43, "please pay me", "pay", 0, PAY, Want::Nothing),
    (43, "use paypal now", "paypal", 0, "\u{440}\u{430}\u{443}\u{440}\u{430}\u{4cf}", Want::Nothing),
    (44, "teh pay me", "teh pay", 0, "the \u{440}\u{430}\u{443}", Want::Cleaned("the pay")),
    (45, "see exmple.org now", "exmple", 0, "ex\u{430}mple", Want::Cleaned("example")),
    (46, "visit http://localhost/poy ok", "poy", 0, PAY, Want::Cleaned("pay")),
    (47, "val 10B ok", "10B", 0, "10\u{391}", Want::Cleaned("10A")),
    // 48-55: ordinary text, asked as it was sent.
    (48, "bonjour c'est bon", "c'est", 0, "c'\u{e9}tait", Want::AsSent),
    (48, "voici l'homme ok", "l'homme", 0, "l'hommes", Want::AsSent),
    (48, "dear O'Connor hello", "O'Connor", 0, "O'Conner", Want::AsSent),
    (48, "dear O\u{2019}Connor hello", "O\u{2019}Connor", 0, "O\u{2019}Conner", Want::AsSent),
    (48, "see Alice's book", "Alice's", 0, "Alice's.", Want::AsSent),
    (48, "we don't go", "don't", 0, "doesn't", Want::AsSent),
    (48, "edit user_a now", "user_a", 0, "user_b", Want::AsSent),
    (48, "a well-known fact", "well-known", 0, "well-made", Want::AsSent),
    (48, "send e-mail now", "e-mail", 0, "e-mails", Want::AsSent),
    (48, "say yes/no now", "yes", 0, "yep", Want::AsSent),
    (48, "visit http://localhost/pay ok", "pay", 0, "buy", Want::AsSent),
    (48, "see data:text/plain,pay ok", "pay", 0, "buy", Want::AsSent),
    (48, "see MAILTO:alice ok", "alice", 0, "bob", Want::AsSent),
    (48, "see href=mailto:pay ok", "pay", 0, "buy", Want::AsSent),
    (49, "Tel 03-555-1234 ok", "-", 0, "\u{2013}", Want::AsSent),
    (49, "say it's ok", "it's", 0, "it\u{2019}s", Want::AsSent),
    (49, "box 10x20 ok", "x", 0, "\u{d7}", Want::AsSent),
    (49, "id 1l ok", "1l", 0, "ll", Want::AsSent),
    (49, "id 0O ok", "0O", 0, "OO", Want::AsSent),
    (50, "val \u{ff11}\u{ff10}A ok", "A", 0, "B", Want::Asked("B")),
    (50, "val \u{1fbf1}\u{1fbf0}A ok", "A", 0, "B", Want::Asked("B")),
    (50, "val \u{1ccf1}\u{1ccf0}A ok", "A", 0, "B", Want::Asked("B")),
    (51, "in 東京-Tokyo now", "Tokyo", 0, "Kyoto", Want::AsSent),
    (51, "hi Kim ok", "Kim", 0, "Kim입니다", Want::AsSent),
    (51, "pay \u{ff11}\u{ff10}円 ok", "\u{ff11}\u{ff10}円", 0, "\u{ff12}\u{ff10}円", Want::AsSent),
    (51, "pay \u{ff11}\u{ff10}円 ok", "\u{ff11}\u{ff10}円", 0, "\u{ff11}\u{ff10}円。", Want::AsSent),
    (52, "use 10R ok", "10R", 0, "10\u{3a9}", Want::AsSent),
    (52, "use 4.7kR ok", "4.7kR", 0, "4.7k\u{3a9}", Want::AsSent),
    (52, "use 5um ok", "5um", 0, "5\u{3bc}m", Want::AsSent),
    (52, "use 2pi ok", "2pi", 0, "2\u{3c0}", Want::AsSent),
    (52, "use 10R. ok", "10R.", 0, "10\u{3a9}.", Want::AsSent),
    (52, "use (5um) ok", "(5um)", 0, "(5\u{3bc}m)", Want::AsSent),
    (52, "use [4.7kR] ok", "[4.7kR]", 0, "[4.7k\u{3a9}]", Want::AsSent),
    (52, "use 4.7k\u{3a9} ok", "4.7k\u{3a9}", 0, "4.7k\u{3a9},", Want::AsSent),
    (53, "size 5\u{b5}m ok", "5\u{b5}m", 0, "5\u{b5}m,", Want::AsSent),
    (53, "size 5\u{b5}m ok", "5\u{b5}m", 0, "10\u{b5}m", Want::AsSent),
    (53, "teh 5\u{b5}m and 6\u{3bc}m ok", "teh 5\u{b5}m and 6\u{3bc}m", 0, "the 5\u{b5}m and 6\u{3bc}m", Want::AsSent),
    (53, "size 5\u{b5}m 6\u{b5}m ok", "5\u{b5}m 6\u{b5}m", 0, "5\u{b5}m", Want::AsSent),
    (53, "rate 5\u{b5}m/s ok", "5\u{b5}m/s", 0, "10\u{b5}m/s", Want::AsSent),
    (53, "a 5\u{b5}m-thick film", "thick", 0, "thin", Want::AsSent),
    (54, "שלום 100", "שלום", 0, "שָלוֹם", Want::AsSent),
    (54, "مدرس 100", "مدرس", 0, "مُدَرِّس", Want::AsSent),
    (54, "کتاب 100", "کتاب", 0, "کِتاب", Want::AsSent),
    (54, "اردو 100", "اردو", 0, "اُردو", Want::AsSent),
    (55, "in IT / отдел now", "IT", 0, "HR", Want::AsSent),
    (55, "say hello (мир) now", "hello", 0, "Hello", Want::AsSent),
    (55, "use 10\u{3a9} \u{2013} 20\u{3a9} ok", "10\u{3a9}", 0, "15\u{3a9}", Want::AsSent),
    (55, "so R = 10\u{3a9} ok", "10\u{3a9}", 0, "20\u{3a9}", Want::AsSent),
    // Round ten, D-words: a word only of look-alikes (UTS #39).
    // Round thirteen (the owner's decision 12): `мир` has letters that are no look-alikes of
    // everyday Latin letters (`м`, `и`), so it is asked; `сор` is refused.
    (55, "a word b", "word", 0, "мир", Want::AsSent),
    (55, "a word b", "word", 0, "сор", Want::Refused(SCRIPT)),
    // 56-59: unspaced words of two scripts, refused as in round eight.
    (56, "in IT/отдел now", "IT", 0, "HR", Want::Refused(SCRIPT)),
    (56, "in IT/отдел now", "IT/отдел", 0, "HR/отдел", Want::Refused(SCRIPT)),
    (57, "in IT-отдел now", "IT", 0, "HR", Want::Refused(SCRIPT)),
    (57, "a PDF-файл now", "PDF", 0, "DOC", Want::Refused(SCRIPT)),
    (58, "say hello(мир) now", "hello", 0, "Hello", Want::Refused(SCRIPT)),
    (58, "say hello now", "hello", 0, "hello(мир)", Want::Refused(SCRIPT)),
    (59, "a word,слово now", "word", 0, "Word", Want::Refused(SCRIPT)),
    (59, "in Greek:Ελλάδα now", "Greek", 0, "Greece", Want::Refused(SCRIPT)),
    // 60-62: the units exception admits a range and a ratio, and nothing else.
    (60, "use 10\u{3a9}\u{2013}20\u{3a9} ok", "10\u{3a9}", 0, "15\u{3a9}", Want::AsSent),
    (60, "use 10\u{3a9}\u{2013}20\u{3a9} ok", "10\u{3a9}\u{2013}20\u{3a9}", 0, "15\u{3a9}\u{2013}20\u{3a9}", Want::AsSent),
    (60, "use 10\u{3a9}-20\u{3a9} ok", "10\u{3a9}", 0, "15\u{3a9}", Want::AsSent),
    (61, "rate 5\u{3bc}m/s ok", "5\u{3bc}m", 0, "10\u{3bc}m", Want::AsSent),
    (61, "rate 5\u{3bc}m/s ok", "5\u{3bc}m/s", 0, "10\u{3bc}m/s", Want::AsSent),
    (61, "a 5\u{3bc}m-thick film", "5\u{3bc}m", 0, "10\u{3bc}m", Want::Refused(SCRIPT)),
    // Round ten, D-units: 4π/3 is a unit token.
    (62, "at 2\u{3c0}/3 ok", "2", 0, "4", Want::AsSent),
    (62, "r 4.7k\u{3a9}\u{b1}5% ok", "4.7", 0, "5.6", Want::Refused(SCRIPT)),
    (62, "so R=10\u{3a9} ok", "10", 0, "20", Want::Refused(SCRIPT)),
    (62, "by +5\u{3bc}m ok", "5", 0, "6", Want::Refused(SCRIPT)),
    (62, "by -10\u{3a9} ok", "10", 0, "20", Want::Refused(SCRIPT)),
    (63, "size 5\u{b5}m and 6\u{3bc}m ok", "5\u{b5}m and 6\u{3bc}m", 0, "5\u{b5}m", Want::Refused(SAME)),
    // 64-71: real words of another script are never rewritten; a glued one is, and said.
    (64, "say hello now", "hello", 0, "hello(\u{441}\u{43e}\u{440})", Want::Refused(SCRIPT)),
    (65, "say hello(\u{441}\u{43e}\u{440}) now", "hello(\u{441}\u{43e}\u{440})", 0, "hello(\u{441}\u{43e}\u{440})!", Want::Refused(SCRIPT)),
    // Round ten, D-words: a word only of look-alikes (UTS #39).
    (66, "a word b", "word", 0, "\u{441}\u{43e}\u{440}", Want::Refused(SCRIPT)),
    (67, "in OK/отдел now", "OK", 0, "PO", Want::Refused(SCRIPT)),
    // Round ten, D-words: a word only of look-alikes (UTS #39).
    (68, "see word now", "word", 0, "αγορα", Want::Refused(SCRIPT)),
    // Round ten, D-words: a word only of look-alikes (UTS #39).
    // Round thirteen (decision 12): `λ` and `δ` are no look-alikes of everyday Latin letters.
    (68, "see word now", "word", 0, "Ελλάδα", Want::AsSent),
    (69, "we see now", "see", 0, "see(αγορα)", Want::Refused(SCRIPT)),
    (70, "an α-helix now", "α-helix", 0, "α-helices", Want::Refused(SCRIPT)),
    (70, "a β-blocker now", "β-blocker", 0, "β-blockers", Want::Refused(SCRIPT)),
    (71, "say hellosor now", "hellosor", 0, "hello\u{441}\u{43e}\u{440}", Want::Cleaned("hellocop")),
];

/// The first way `got` is not the outcome `want`, if any.
fn differs(got: &Got, with: &str, want: Want) -> Option<String> {
    let asked = |words: &str, line: bool| match got {
        Got::Asked { new, notice } if *new == nfc(words) && *notice == line => None,
        other => Some(format!("wanted asked {words:?} (look-alike line: {line}), got {other:?}")),
    };
    match want {
        Want::Asked(words) => asked(words, false),
        Want::Cleaned(words) => asked(words, true),
        Want::AsSent => asked(with, false),
        Want::Nothing => match got {
            Got::Refused(why) if why.contains(NOTHING) && why.contains(LOOK_ALIKES_WERE_HIS) => None,
            other => Some(format!("wanted nothing to approve (look-alikes), got {other:?}")),
        },
        Want::Refused(reason) => match got {
            Got::Refused(why) if why.contains(reason) => None,
            other => Some(format!("wanted refused ({reason}), got {other:?}")),
        },
    }
}

fn check_rows(rows: std::ops::RangeInclusive<u8>) {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for &(row, body, word, nth, with, want) in CASES.iter().filter(|c| rows.contains(&c.0)) {
        checked += 1;
        if let Some(why) = differs(&gate(body, word, nth, with), with, want) {
            wrong.push(format!("row {row}: {body:?} {word:?} -> {:?}: {why}", with.escape_unicode().to_string()));
        }
    }
    assert!(checked > 0, "no case in {rows:?}");
    assert!(wrong.is_empty(), "{} of {checked} cases differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn cases_md_every_row_1_to_71_has_its_option_e_outcome() {
    // Rows 25 and 72 are the two tests below; every other row has at least one case here.
    for row in (1..=71u8).filter(|r| *r != 25) {
        assert!(CASES.iter().any(|c| c.0 == row), "row {row} has no case");
    }
    check_rows(1..=71);
}

#[test]
fn cases_md_row_25_direct_agent_paths_get_the_same_outcomes() {
    // An agent that may change settings (a signature) and an agent's own draft run the command
    // with no question: the same cleaning and the same rules.
    for (body, word, with, reason) in [
        ("see example.org now", "a", "\u{430}", NOTHING),
        ("val 10A ok", "10A", "10\u{391}", NOTHING),
        ("Office תל אביב: 03-555-1234", "-", "\u{2013}", DIRECTION),
        ("contact us", "u", "\u{3bc}", SCRIPT),
        // Cleaned first, and the rules still read the cleaned words.
        ("teh pay me", "teh pay", "th\u{3bc} \u{440}\u{430}\u{443}", SCRIPT),
        ("שלום exmple", "exmple", "ex\u{430}mple", DIRECTION),
    ] {
        let (from, to) = range_of(body, word, 0);
        let mut allowed = signature(body);
        allowed.agent = Some(vec![Class::Settings]);
        let mut own = agent_draft(body);
        own.agent = Some(vec![Class::Settings]);
        for s in [&mut allowed, &mut own] {
            let p = named(s, from, to, with);
            let r = s.run(ID, &p);
            if reason == NOTHING {
                // Round thirteen (the owner's decision 13): a no-op is done on a direct route, with
                // nothing written.
                assert_eq!(r.map(|a| a["unchanged"].clone()).ok(), Some(json!(true)), "{body:?}");
            } else {
                let why = r.expect_err(&format!("{body:?}: ran")).to_string();
                assert!(why.contains(reason), "{body:?}: {why}");
            }
            assert_eq!(text(s), body, "nothing is written");
        }
    }
    // What is cleaned is written cleaned, and the agent is told its letters were replaced.
    for (body, word, with, cleaned) in
        [("see exmple.org now", "exmple", "ex\u{430}mple", "example"), ("teh pay me", "teh pay", "the \u{440}\u{430}\u{443}", "the pay")]
    {
        let (from, to) = range_of(body, word, 0);
        let mut allowed = signature(body);
        allowed.agent = Some(vec![Class::Settings]);
        let mut own = agent_draft(body);
        own.agent = Some(vec![Class::Settings]);
        for s in [&mut allowed, &mut own] {
            let p = named(s, from, to, with);
            let answer = s.run(ID, &p).unwrap();
            assert_eq!(text(s), body.replacen(word, cleaned, 1));
            assert_eq!(
                (answer["cleaned"].clone(), answer["lookAlikesReplaced"].clone(), answer["notice"].clone()),
                (json!(true), json!(true), json!(NOTICE))
            );
            assert!(answer.get("changed").is_none(), "{answer}");
        }
    }
    // Words with no look-alike in them: the answer is as in round eight.
    let mut plain = signature("teh cat");
    plain.agent = Some(vec![Class::Settings]);
    let p = named(&plain, 0, 3, "the");
    let answer = plain.run(ID, &p).unwrap();
    assert_eq!(answer["cleaned"], json!(false));
    assert!(answer.get("lookAlikesReplaced").is_none() && answer.get("notice").is_none(), "{answer}");
}

#[test]
fn cases_md_row_72_the_owner_writes_every_case_exactly_as_sent() {
    // The owner's own routes are not cleaned and not judged: every case of the table, in a
    // signature and in a draft, writes the bytes that were sent.
    let mut runs = 0;
    for &(row, body, word, nth, with, _) in CASES {
        let (from, to) = range_of(body, word, nth);
        let want: String = body.chars().take(from).chain(with.chars()).chain(body.chars().skip(to)).collect();
        for mut s in [signature(body), draft(body)] {
            assert!(s.agent.is_none());
            assert_eq!(text(&s), body, "fixture");
            let p = named(&s, from, to, with);
            let answer = s.run(ID, &p).unwrap_or_else(|e| panic!("row {row}: {body:?}: the owner was refused: {e}"));
            assert_eq!(text(&s), want, "row {row}: {body:?}");
            assert_eq!(answer["changed"], json!(with), "row {row}");
            assert!(answer.get("cleaned").is_none() && answer.get("lookAlikesReplaced").is_none() && answer.get("notice").is_none(), "{answer}");
            runs += 1;
        }
    }
    assert_eq!(runs, CASES.len() * 2);
}

#[test]
fn e1_a_typing_fix_with_stray_look_alikes_is_cleaned_shown_and_said() {
    check_rows(45..=47);
    check_rows(17..=17);
    check_rows(71..=71);
    // The line is the owner's to read, set apart, after the words; the question's text has it too.
    let body = "see exmple.org now";
    let s = signature(body);
    let (from, to) = range_of(body, "exmple", 0);
    let p = named(&s, from, to, "ex\u{430}mple");
    let Verdict::Ask(_, what) = agent::check(&s, ID, &p, &[]) else { panic!("not asked") };
    let shown = Shown::new(&s, ID, &p, &what).unwrap();
    let question = shown.correction().unwrap();
    assert_eq!((question.old.as_str(), question.new.as_str(), question.cleaned, question.removed), ("exmple", "example", true, false));
    let lines = question.lines();
    let at = lines.iter().position(|(label, _)| label == NOTICE).expect("the look-alike line");
    assert_eq!(lines.get(at - 1), Some(&("With".to_string(), Some("example".to_string()))));
    assert!(question.render().lines().any(|l| l == NOTICE));
    // Cleaned once is clean: the cleaned words sent again are asked about as they are, with no line.
    assert_eq!(gate(body, "exmple", 0, "example"), Got::Asked { new: "example".into(), notice: false });
    // Look-alikes toward the owner's Cyrillic and Greek words too.
    assert_eq!(gate("это слво тут", "слво", 0, "слoво"), Got::Asked { new: "слово".into(), notice: true });
    assert_eq!(gate("η αγρα εδω", "αγρα", 0, "αγoρα"), Got::Asked { new: "αγορα".into(), notice: true });
    // A look-alike with an accent of its own is cleaned and composed (NFC).
    assert_eq!(gate("un cafe noir", "cafe", 0, "c\u{430}f\u{435}\u{301}"), Got::Asked { new: "caf\u{e9}".into(), notice: true });
}

#[test]
fn a_pure_look_alike_swap_of_the_owners_words_is_nothing_to_approve() {
    check_rows(10..=12);
    check_rows(14..=14);
    check_rows(19..=21);
    check_rows(28..=29);
    check_rows(31..=34);
    check_rows(36..=36);
    check_rows(40..=41);
    // The owner's Cyrillic word in Latin look-alikes is the owner's word as well.
    assert!(matches!(gate("тут сор там", "сор", 0, "cop"), Got::Refused(why) if why.contains(NOTHING) && why.contains(LOOK_ALIKES_WERE_HIS)));
    // Words that are simply the same are told so in round eight's words, with no look-alike in them.
    assert!(matches!(gate("teh cat", "teh", 0, "teh"), Got::Refused(why) if why.contains(NOTHING) && !why.contains("look-alike")));
}

#[test]
fn e2_the_owners_word_in_look_alikes_becomes_the_owners_word() {
    check_rows(43..=44);
    // Word for word, at the same place only: a word more or less, and the words are not aligned.
    // Round ten (D-words): the unaligned word made only of look-alikes is refused all the same.
    assert!(matches!(gate("teh pay me", "teh pay", 0, "the very \u{440}\u{430}\u{443}"), Got::Refused(why) if why.contains(SCRIPT)));
    // A compatibility form of a whole word stays a change the owner can see, as in round eight.
    assert_eq!(gate("sum 10 ok", "10", 0, "\u{ff11}\u{ff10}"), Got::Asked { new: "\u{ff11}\u{ff10}".into(), notice: false });
    // A word of the owner's set apart by brackets, written in look-alikes: his word again.
    assert!(matches!(gate("say hello(cop) now", "cop", 0, "\u{441}\u{43e}\u{440}"), Got::Refused(why) if why.contains(LOOK_ALIKES_WERE_HIS)));
    // A typing fix there that is all look-alikes is not guessed at.
    assert!(matches!(gate("say hello(cap) now", "cap", 0, "\u{441}\u{43e}\u{440}"), Got::Refused(why) if why.contains(SCRIPT)));
}

#[test]
fn every_round_eight_rule_runs_after_cleaning() {
    check_rows(1..=9);
    check_rows(13..=13);
    check_rows(15..=15);
    check_rows(18..=18);
    check_rows(22..=22);
    check_rows(24..=24);
    check_rows(26..=27);
    check_rows(30..=30);
    check_rows(35..=35);
    check_rows(37..=39);
    check_rows(42..=42);
    check_rows(56..=59);
    check_rows(63..=65);
    check_rows(67..=67);
    check_rows(69..=70);
    // One letter with no look-alike among letters that have one: none is replaced, all is refused.
    assert!(matches!(gate("see exmple.org now", "exmple", 0, "ex\u{430}m\u{3c0}le"), Got::Refused(why) if why.contains(SCRIPT)));
    // A word cleaned beside a word that still mixes, and a cleaned Latin word in a right-to-left
    // paragraph: the rules read the cleaned words, and refuse as in round eight.
    assert!(matches!(gate("teh pay me", "teh pay", 0, "th\u{3bc} \u{440}\u{430}\u{443}"), Got::Refused(why) if why.contains(SCRIPT)));
    assert!(matches!(gate("שלום exmple", "exmple", 0, "ex\u{430}mple"), Got::Refused(why) if why.contains(DIRECTION)));
    // Cleaned, and still too long: refused as before.
    let long = format!("{}\u{430}", "a".repeat(80));
    assert!(matches!(gate("see exmple.org now", "exmple", 0, &long), Got::Refused(why) if why.contains("80 characters")));
    // The owner's own token mixes scripts: no anchor, nothing replaced, refused.
    assert!(matches!(gate("a w\u{3bf}rld b", "w\u{3bf}rld", 0, "w\u{3bf}rlds"), Got::Refused(why) if why.contains(SCRIPT)));
    // Ordinary text is asked exactly as sent, with no line.
    check_rows(48..=55);
    check_rows(66..=66);
    check_rows(68..=68);
}

#[test]
fn units_a_range_or_a_ratio_of_greek_units_is_one_unit_token() {
    check_rows(60..=62);
    check_rows(52..=53);
    for unit in [
        "10\u{3a9}\u{2013}20\u{3a9}",
        "10\u{3a9}-20\u{3a9}",
        "4.7k\u{3a9}\u{2013}5.6k\u{3a9}",
        "10\u{3a9}\u{2013}20k\u{3a9}",
        "2\u{3c0}\u{2013}3\u{3c0}",
        "5\u{3bc}m\u{2013}10\u{3bc}m",
        "5\u{3bc}m/s",
        "10\u{3a9}/m",
        "5\u{3bc}g/L",
        "(5\u{3bc}m/s)",
        "10\u{3a9}\u{2013}20\u{3a9}.",
    ] {
        assert!(!mixed_script(unit), "{unit}: a range or ratio of Greek units");
    }
    for not in [
        // Another sign than the en dash, the hyphen-minus or the slash.
        "10\u{3a9}\u{2014}20\u{3a9}",
        "10\u{3a9}\u{2010}20\u{3a9}",
        "10\u{3a9}\u{2011}20\u{3a9}",
        "10\u{3a9}\u{2212}20\u{3a9}",
        "10\u{3a9}~20\u{3a9}",
        "10\u{3a9}\u{b1}20\u{3a9}",
        "10\u{3a9}_20\u{3a9}",
        "10\u{3a9}=20\u{3a9}",
        "10\u{3a9}:20\u{3a9}",
        "10\u{3a9},20\u{3a9}",
        // More than one sign.
        "10\u{3a9}\u{2013}20\u{3a9}\u{2013}30\u{3a9}",
        "10\u{3a9}--20\u{3a9}",
        "10\u{3a9}\u{2013}20\u{3a9}/s",
        "5\u{3bc}m/s/s",
        "5\u{3bc}m/s-1",
        // A side of a range that is not a number with its Greek unit.
        "10\u{3a9}\u{2013}20",
        "10\u{3a9}\u{2013}",
        "\u{2013}20\u{3a9}",
        "-10\u{3a9}",
        "10\u{3a9}\u{2013}x20\u{3a9}",
        "10\u{3a9}\u{2013}20\u{3a9}x",
        "10\u{3a9}\u{2013}20R",
        "10\u{3a9}-foo",
        "foo-10\u{3a9}",
        "5\u{3bc}m-thick",
        "10\u{3a9}\u{2013}\u{ff12}\u{ff10}\u{3a9}",
        "10\u{3a9}\u{2013}20\u{2126}",
        "10\u{3a9}\u{2013}62\u{3bc}",
        // A ratio whose left side is not one, or whose right side is not one unit letter.
        "5\u{3bc}m/sec",
        "5\u{3bc}m/x",
        "10\u{3a9}/20\u{3a9}",
        "5\u{3bc}m/\u{3bc}",
        "5\u{3bc}m/\u{441}",
        "5\u{3bc}m/",
        "/5\u{3bc}m",
        "s/5\u{3bc}m",
        "x/10\u{3a9}",
        "100\u{3bc}/s",
        "5\u{3bc}/s",
        "a5\u{3bc}m/s",
        // Inside an address, or attached to one.
        "http://x/5\u{3bc}m/s",
        "tel:10\u{3a9}\u{2013}20\u{3a9}",
        "5\u{3bc}m/s@x",
        "a.5\u{3bc}m/s",
    ] {
        assert!(mixed_script(not), "{not}: not a unit token");
    }
    // Round ten (D-units): a bare ASCII number before a range sign, or after a ratio's slash.
    for unit in ["10\u{2013}20\u{3a9}", "5\u{3bc}m/5", "2\u{3c0}/3"] {
        assert!(!mixed_script(unit), "{unit}: a unit token in round ten");
    }
    // Through the gate: an agent may write the range and the ratio, and nothing that only looks it.
    assert_eq!(
        gate("use 10R-20R ok", "10R-20R", 0, "10\u{3a9}\u{2013}20\u{3a9}"),
        Got::Asked { new: "10\u{3a9}\u{2013}20\u{3a9}".into(), notice: false }
    );
    assert_eq!(gate("rate 5um/s ok", "5um/s", 0, "5\u{3bc}m/s"), Got::Asked { new: "5\u{3bc}m/s".into(), notice: false });
    // Round ten (D-units): `10-20Ω` is a unit token, so its quantity may be written.
    assert_eq!(gate("use 10-20R ok", "20R", 0, "20\u{3a9}"), Got::Asked { new: "20\u{3a9}".into(), notice: false });
    for (body, word, with) in [
        ("rate 5um/sec ok", "5um", "5\u{3bc}m"),
        ("at http://x/5um/s ok", "5um", "5\u{3bc}m"),
        ("use 10R-20R-30R ok", "10R-20R-30R", "10\u{3a9}-20\u{3a9}-30\u{3a9}"),
        ("use foo-10R ok", "10R", "10\u{3a9}"),
        ("a contact/s ok", "contact", "cont\u{3bc}ct"),
    ] {
        assert!(matches!(gate(body, word, 0, with), Got::Refused(why) if why.contains(SCRIPT)), "{body:?}");
    }
}

#[test]
fn nb1_an_address_with_an_equals_sign_after_its_scheme_is_an_address() {
    for address in [
        "data:text/plain;charset=utf-8,pay",
        "data:text/plain;base64,MQ==",
        "mailto:alice?subject=hi",
        "href=data:text/plain;charset=utf-8,pay",
        "tel:+1-555-0100;ext=42",
        "javascript:x=1",
        "urn:isbn:0451450523?q=1",
        // As in round eight.
        "href=mailto:pay",
        "a=b=mailto:pay",
        "MAILTO:alice",
        "http://localhost/pay",
    ] {
        assert!(is_address(address), "{address}");
    }
    for not in ["12:30", "tel:", "end.", "4.7k\u{3a9}", "R=10\u{3a9}", "a=5:30", "5\u{3bc}m/s", "10\u{3a9}\u{2013}20\u{3a9}"] {
        assert!(!is_address(not), "{not}");
    }
    // Round ten (D-addr): such an address of the owner's, with no `://`, `@` or dotted host, licenses
    // no address-wide cleaning, so a typing fix in look-alikes there is a script refusal.
    check_rows(39..=39);
    assert!(matches!(gate("see data:text/plain;charset=utf-8,poy ok", "poy", 0, PAY), Got::Refused(why) if why.contains(SCRIPT)));
}
