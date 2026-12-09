// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, round 6, owner decision: a message written from an agent's message is read whole
//! in the place of that message once it is gone (deleted for good, or downloaded again as a new
//! copy). Read whole, it held the lines the program itself writes above the quoted original (its
//! opening line and `From:`, `Sent:`, `To:`, `Cc:`, `Subject:` in the interface language), and in
//! French and Hebrew those words alone were refused. The reply and the forward now declare those
//! lines as they write them, a message saved from one keeps them, and the read leaves out the
//! declared lines where they stand, reading what each copied in from the original (a name and
//! address, a Subject) on its own.
//!
//! Only what the program declared is left out, never what a line looks like: the quoted original,
//! the writer's own text, the Subject, the recipients and the links are read as before, and so is
//! a line that only looks like a header line, in the quote or typed.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::Message;
use mailcraft_engine::model::agent_mark::QuoteHeaderLine;
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Class, Verdict},
    sample,
};
use mailcraft_i18n::Lang;
use serde_json::{Value, json};

/// What the owner types above the quoted original.
const OWNERS_LINE: &str = "Thanks, I will get back to you.";
/// A look-alike: its last letter but one is U+0261, not `g`.
const LOOK: &str = "Invoice from paypa\u{0261}.com";
const SAM: &str = "Sam Lee <sam@a.example>";
const AVERY: &str = "Avery Quinn <avery@lumen.example>";
const PLAIN: &str = "Hi Avery,\nCan you confirm Friday at 10?\nThanks,\nSam";
const HTML: &str = "<p>Hi Avery,</p><p>Can you confirm Friday at 10?</p><p>Thanks,<br>Sam</p>";

fn session(lang: Lang) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.interface_language = lang;
    s
}

fn as_agent(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    match agent::check(s, id, p, &[]) {
        Verdict::Run => {}
        other => panic!("{id}: the gate lets it run ({other:?})"),
    }
    s.agent = Some(Vec::new());
    let r = s.run(id, p);
    s.agent = None;
    r
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            out.push(if i <= chunk.len() { T[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A name with letters outside ASCII as a header line carries it.
fn encoded(name: &str) -> String {
    format!("=?utf-8?B?{}?=", b64(name.as_bytes()))
}

/// A message file from `from` to `to`, its text `text`, in HTML when `html`.
fn eml(from: &str, to: &str, text: &str, html: bool) -> String {
    let kind = if html { "html" } else { "plain" };
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: Friday meeting\r\nMessage-ID: <r6@a.example>\r\n\
         Date: Mon, 16 Jun 2025 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/{kind}; charset=utf-8\r\n\r\n{}\r\n",
        text.replace('\n', "\r\n")
    )
}

/// An ordinary message from Sam, its text `text`.
fn ordinary(text: &str, html: bool) -> String {
    eml(SAM, AVERY, text, html)
}

fn brought_in(s: &mut Session, raw: &str, by_agent: bool) -> u64 {
    let p = json!({"name": "in.eml", "data": b64(raw.as_bytes())});
    let r = if by_agent { as_agent(s, "file.import", &p) } else { s.run("file.import", &p) };
    r.expect("imported")["ids"][0].as_u64().expect("an id")
}

/// The owner's `command` of the message `m`, `line` typed above the original, saved as a draft
/// and closed.
fn owners_draft(s: &mut Session, command: &str, m: u64, line: &str) -> u64 {
    s.run(command, &json!({"id": m})).unwrap_or_else(|e| panic!("the owner's {command}: {e:?}"));
    s.run("compose.select", &json!({"from": 0, "to": 0})).expect("at the start");
    s.run("compose.type", &json!({"text": format!("{line}\n")})).expect("typed");
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    d
}

/// An agent's Open Draft of `d`.
fn agent_opens(s: &mut Session, d: u64) -> Result<Value, CmdError> {
    let r = as_agent(s, "mail.editDraft", &json!({"id": d}));
    if r.is_ok() {
        s.run("compose.close", &json!({"discard": true})).expect("closed");
    }
    r
}

fn refused(r: &Result<Value, CmdError>) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains("won't write this"))
}

/// The owner's draft (`command`, with `line` typed) made from the message `raw` an agent's
/// command brought in, in the interface language `lang`; then that message gone for good, and an
/// agent's Open Draft of the draft.
fn opened_once_the_original_is_gone(lang: Lang, raw: &str, command: &str, line: &str) -> Result<Value, CmdError> {
    let mut s = session(lang);
    let m = brought_in(&mut s, raw, true);
    let d = owners_draft(&mut s, command, m, line);
    s.mailbox.remove_message(m).expect("removed");
    agent_opens(&mut s, d)
}

/// The header lines the program writes are not what refuses the owner's reply or forward, in any
/// interface language, whether the original was plain text or HTML.
#[test]
fn the_programs_own_header_lines_refuse_no_message_once_the_original_is_gone() {
    let mut refused_in: Vec<String> = Vec::new();
    for lang in Lang::ALL {
        for html in [false, true] {
            for command in ["mail.reply", "mail.replyAll", "mail.forward"] {
                let raw = ordinary(if html { HTML } else { PLAIN }, html);
                if let Err(why) = opened_once_the_original_is_gone(lang, &raw, command, OWNERS_LINE) {
                    refused_in.push(format!("{lang:?}, {command}, html: {html}: {why:?}"));
                }
            }
        }
    }
    assert!(refused_in.is_empty(), "{} refused:\n{}", refused_in.len(), refused_in.join("\n"));
}

/// While the original is there it is read in the draft's place, as before.
#[test]
fn the_original_is_read_in_its_place_while_it_is_there() {
    for lang in [Lang::English, Lang::French, Lang::Hebrew] {
        for (text, html, opens) in [(PLAIN.to_string(), false, true), (HTML.to_string(), true, true), (format!("Hello,\n{LOOK}\nSam"), false, false)]
        {
            let mut s = session(lang);
            let m = brought_in(&mut s, &ordinary(&text, html), true);
            let d = owners_draft(&mut s, "mail.reply", m, OWNERS_LINE);
            let r = agent_opens(&mut s, d);
            assert_eq!(r.is_ok(), opens, "{lang:?}, html: {html}: {r:?}");
            assert!(opens || refused(&r), "{lang:?}: {r:?}");
        }
    }
}

/// What a header line copied in from the original is the sender's, not the program's: a name
/// on the original's From, To or Cc line that an agent's `compose.set` would not write (it holds
/// a look-alike of a domain), which the owner's forward holds in its header lines only, is still
/// refused once the original is gone.
#[test]
fn what_a_header_line_copied_from_the_original_is_still_read() {
    const NAME: &str = "paypa\u{0261}.com Billing";
    // The measure: `compose.set` refuses the name on a recipient line and in the text.
    let mut writing = session(Lang::English);
    writing.run("mail.new", &json!({})).expect("opened");
    for field in ["to", "body"] {
        let gate = agent::check(&writing, "compose.set", &json!({field: format!("{NAME} <billing@a.example>")}), &[]);
        assert!(matches!(gate, Verdict::Refuse(_)), "compose.set, {field}: {gate:?}");
    }
    let look = format!("{} <billing@a.example>", encoded(NAME));
    for html in [false, true] {
        let text = if html { HTML } else { PLAIN };
        for (what, raw) in [
            ("From", eml(&look, AVERY, text, html)),
            ("To", eml(SAM, &format!("{AVERY}, {look}"), text, html)),
            ("Cc", eml(SAM, &format!("{AVERY}\r\nCc: {look}"), text, html)),
        ] {
            for lang in [Lang::English, Lang::French] {
                let r = opened_once_the_original_is_gone(lang, &raw, "mail.forward", OWNERS_LINE);
                assert!(refused(&r), "{what}, {lang:?}, html: {html}: {r:?}");
            }
        }
        // The same forward with ordinary names on those lines opens.
        let raw = eml(SAM, &format!("{AVERY}\r\nCc: Lin Park <lin@b.example>"), text, html);
        for lang in [Lang::English, Lang::French] {
            let r = opened_once_the_original_is_gone(lang, &raw, "mail.forward", OWNERS_LINE);
            assert!(r.is_ok(), "ordinary names, {lang:?}, html: {html}: {r:?}");
        }
    }
}

/// The quoted original under the header lines stays read: a look-alike in it is refused.
#[test]
fn a_look_alike_in_the_quoted_original_is_still_refused() {
    for lang in [Lang::English, Lang::French, Lang::Hebrew] {
        for html in [false, true] {
            let text = if html { format!("<p>Hello,</p><p>{LOOK}</p><p>Sam</p>") } else { format!("Hello,\n{LOOK}\nSam") };
            for command in ["mail.reply", "mail.forward"] {
                let r = opened_once_the_original_is_gone(lang, &ordinary(&text, html), command, OWNERS_LINE);
                assert!(refused(&r), "{lang:?}, {command}, html: {html}: {r:?}");
            }
        }
    }
}

/// A line of the quoted original that only looks like a header line (the program's own word and
/// colon before it) is the sender's, and read: the program declared no such line.
#[test]
fn a_line_of_the_quote_that_looks_like_a_header_line_is_read() {
    for lang in [Lang::English, Lang::French, Lang::German] {
        for name in ["From:", "Sent:", "To:", "Cc:", "Subject:"] {
            let said = lang.t(name);
            for html in [false, true] {
                let text =
                    if html { format!("<p>Hello,</p><div><b>{said}</b> {LOOK}<br></div><p>Sam</p>") } else { format!("Hello,\n{said} {LOOK}\nSam") };
                let r = opened_once_the_original_is_gone(lang, &ordinary(&text, html), "mail.reply", OWNERS_LINE);
                assert!(refused(&r), "{lang:?}, {said:?}, html: {html}: {r:?}");
            }
        }
    }
}

/// A second copy of a real header line, in the quoted original, is the sender's too: the declared
/// lines are left out once, where the program wrote them. (In French the line's own narrow
/// no-break space refuses it, so the copy is seen to be read.)
#[test]
fn a_copy_of_a_header_line_in_the_quote_is_read() {
    let copy = format!("{} {SAM}", Lang::French.t("From:"));
    let r = opened_once_the_original_is_gone(Lang::French, &ordinary(&format!("Bonjour,\n{copy}\nSam"), false), "mail.reply", OWNERS_LINE);
    assert!(refused(&r), "{copy:?}: {r:?}");
    // Without the copy the same reply opens.
    let r = opened_once_the_original_is_gone(Lang::French, &ordinary("Bonjour,\nSam", false), "mail.reply", OWNERS_LINE);
    assert!(r.is_ok(), "{r:?}");
}

/// A line typed above the original that looks like a header line is the writer's text, and read
/// with the rest of the message.
#[test]
fn a_typed_line_that_looks_like_a_header_line_is_read() {
    for lang in [Lang::English, Lang::French] {
        for name in ["From:", "Subject:"] {
            let line = format!("{} {LOOK}", lang.t(name));
            for html in [false, true] {
                let r = opened_once_the_original_is_gone(lang, &ordinary(if html { HTML } else { PLAIN }, html), "mail.reply", &line);
                assert!(refused(&r), "{lang:?}, {line:?}, html: {html}: {r:?}");
            }
        }
    }
}

/// The owner's draft opened and saved again keeps what the reply declared.
#[test]
fn a_draft_saved_again_keeps_the_declared_lines() {
    for html in [false, true] {
        let mut s = session(Lang::French);
        let m = brought_in(&mut s, &ordinary(if html { HTML } else { PLAIN }, html), true);
        let d = owners_draft(&mut s, "mail.reply", m, OWNERS_LINE);
        s.run("mail.editDraft", &json!({"id": d})).expect("opened again");
        s.run("compose.select", &json!({"from": 0, "to": 0})).expect("at the start");
        s.run("compose.type", &json!({"text": "One more line.\n"})).expect("typed");
        let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
        s.run("compose.close", &json!({"discard": true})).expect("closed");
        s.mailbox.remove_message(m).expect("removed");
        let r = agent_opens(&mut s, d);
        assert!(r.is_ok(), "html: {html}: {r:?}");
    }
}

/// `text` (a mailbox file) with `value` in the place of the one declaration it holds.
fn with_declared(text: &str, value: &str) -> String {
    let key = "\"quoteHeader\":";
    assert_eq!(text.matches(key).count(), 1, "one message declares its header lines");
    let at = text.find(key).expect("declared") + key.len();
    let mut values = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>();
    values.next().expect("a value").expect("read");
    format!("{}{value}{}", &text[..at], &text[at + values.byte_offset()..])
}

/// The mailbox file `text` read in, the message `m` gone, and an agent's Open Draft of `d`.
fn opened_from_the_file(text: &str, m: u64, d: u64) -> Result<Value, CmdError> {
    let mut mailbox = mailcraft_engine::io::read_mailbox(text.as_bytes()).unwrap_or_else(|e| panic!("the mailbox is read: {e:?}"));
    mailbox.remove_message(m).expect("removed");
    let mut s = Session::at(mailbox, 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.interface_language = Lang::French;
    agent_opens(&mut s, d)
}

/// The owner's French reply draft to an agent's message, and the mailbox file with both.
fn french_draft_in_a_file() -> (Session, u64, u64, String) {
    let mut s = session(Lang::French);
    let m = brought_in(&mut s, &ordinary(PLAIN, false), true);
    let d = owners_draft(&mut s, "mail.reply", m, OWNERS_LINE);
    let text = String::from_utf8(mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")).expect("text");
    (s, m, d, text)
}

/// Kept in the mailbox file with a message made from an agent's, and only with such a one; this
/// computer's alone, as the numbers of the agent's messages are.
#[test]
fn the_declared_lines_are_kept_in_the_mailbox_file_and_from_servers() {
    let (s, m, d, text) = french_draft_in_a_file();
    assert_eq!(text.matches("\"quoteHeader\":[").count(), 1, "kept with the owner's draft");
    let r = opened_from_the_file(&text, m, d);
    assert!(r.is_ok(), "read back from the file: {r:?}");

    let kept: Message = s.mailbox.message(d).cloned().expect("the draft");
    assert!(serde_json::to_string(&kept).expect("written").contains("quoteHeader"));
    assert!(!serde_json::to_string(&kept.for_server()).expect("written").contains("quoteHeader"), "this computer's alone");

    // The owner's reply to a message the owner brought in keeps nothing of this.
    let mut own = session(Lang::French);
    let m = brought_in(&mut own, &ordinary(PLAIN, false), false);
    owners_draft(&mut own, "mail.reply", m, OWNERS_LINE);
    let plain = mailcraft_engine::io::write_mailbox(&own.mailbox).expect("written");
    assert!(!String::from_utf8_lossy(&plain).contains("quoteHeader"));
}

/// What a mailbox file holds in the place of the declared lines and isn't such a list doesn't stop
/// the mailbox being read, and nothing is left out of that message then: it errs toward reading.
/// (In French the header lines themselves are refused, so the read is seen to be whole.)
#[test]
fn declared_lines_that_cannot_be_read_leave_nothing_out() {
    let (_, m, d, text) = french_draft_in_a_file();
    for odd in ["null", "7", "\"x\"", "{}", "[]", "[7]", "[{\"line\":7}]", "[[\"x\"]]", "[{\"line\":\"a\\nb\"}]"] {
        let r = opened_from_the_file(&with_declared(&text, odd), m, d);
        assert!(refused(&r), "{odd}: read whole: {r:?}");
    }
    // A line declared that the message doesn't hold leaves the lines it does hold read.
    let r = opened_from_the_file(&with_declared(&text, "[{\"line\":\"De : somebody else\"}]"), m, d);
    assert!(refused(&r), "another line declared: {r:?}");
}

/// A message an agent's command brought in is read whole whatever lines it declares: only a
/// message written here from an agent's message has lines of the program's left out.
#[test]
fn a_message_an_agent_brought_in_has_no_line_left_out() {
    let (_, m, d, text) = french_draft_in_a_file();
    let sources = format!("\"agentSources\":[{m}]");
    assert_eq!(text.matches(&sources).count(), 1);
    let marked = text.replace(&sources, &format!("\"agentMade\":true,{sources}"));
    let r = opened_from_the_file(&marked, m, d);
    assert!(refused(&r), "marked as an agent's: {r:?}");
    let r = opened_from_the_file(&text, m, d);
    assert!(r.is_ok(), "as written: {r:?}");
}

/// A message being written takes no declaration from a saved form of it (it is never written
/// into one, and one that holds it is not believed): read back from such a form it declares
/// nothing, and the message saved from it is read whole. (In French the header lines themselves
/// are refused, so the read is seen to be whole.)
#[test]
fn a_message_being_written_takes_no_declaration_from_a_saved_form() {
    let (mut s, m, _, text) = french_draft_in_a_file();
    // What the owner's draft declares, as the mailbox file holds it.
    let key = "\"quoteHeader\":";
    let at = text.find(key).expect("declared") + key.len();
    let declared = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>().next().expect("a value").expect("read");
    assert!(declared.as_array().is_some_and(|lines| lines.len() >= 4), "{declared}");
    s.run("mail.reply", &json!({"id": m})).expect("the owner's reply");
    let written = s.compose.take().expect("being written");
    let mut saved = serde_json::to_value(&written).expect("written");
    assert!(saved.get("quoteHeader").is_none(), "not in its saved form: {saved}");
    saved["quoteHeader"] = declared;
    s.compose = Some(serde_json::from_value(saved).expect("read back"));
    let d = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
    s.mailbox.remove_message(m).expect("removed");
    let r = agent_opens(&mut s, d);
    assert!(refused(&r), "read whole: {r:?}");
}

/// What the declared lines copied in is read when only one form of the message holds the lines
/// (here what is shown of it, its text part's From line being another): they are left out of
/// that form, so their values are read on their own.
#[test]
fn the_copied_values_are_read_when_only_one_form_of_the_message_holds_the_lines() {
    for (name, address, opens) in [("paypa\u{0261}.com Billing", "billing@a.example", false), ("Lin Park", "lin@b.example", true)] {
        let mut s = session(Lang::English);
        let m = brought_in(&mut s, &eml(&format!("{} <{address}>", encoded(name)), AVERY, HTML, true), true);
        let d = owners_draft(&mut s, "mail.forward", m, OWNERS_LINE);
        let text = String::from_utf8(mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")).expect("text");
        let line = format!("From: {name} <{address}>\\n");
        assert_eq!(text.matches(&line).count(), 1, "{name}: the From line of the text part");
        let other = text.replace(&line, "From: Somebody Else <else@a.example>\\n");
        let r = opened_from_the_file(&other, m, d);
        assert_eq!(r.is_ok(), opens, "{name}: {r:?}");
        assert!(opens || refused(&r), "{name}: {r:?}");
    }
}

/// A declaration that says a line copied in what isn't at that line's end is not such as the
/// program makes: nothing is left out for it, and the message is read whole. (In French the
/// header lines themselves are refused, so the read is seen to be whole.)
#[test]
fn a_declaration_whose_copied_value_is_not_at_its_lines_end_leaves_nothing_out() {
    let (_, m, d, text) = french_draft_in_a_file();
    let key = "\"quoteHeader\":";
    let at = text.find(key).expect("declared") + key.len();
    let mut declared = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>().next().expect("a value").expect("read");
    let line = declared
        .as_array_mut()
        .and_then(|lines| lines.iter_mut().find(|line| line.get("copied").is_some()))
        .expect("a line that copied something in");
    line["copied"] = json!("not what the line ends in");
    let r = opened_from_the_file(&with_declared(&text, &declared.to_string()), m, d);
    assert!(refused(&r), "read whole: {r:?}");
}

/// The mailbox file an agent hands over: the sample mailbox and one more message, from the owner's
/// own address (a draft when `draft`), a look-alike on a line of its text, and, when `declares`,
/// that line declared as a header line of the program's.
fn agents_mailbox_file(draft: bool, declares: bool) -> Vec<u8> {
    let mut s = session(Lang::English);
    let owner = s.mailbox.accounts.first().map(|a| a.email.clone()).expect("an account");
    let d = brought_in(&mut s, &eml(&format!("Owner <{owner}>"), AVERY, &format!("Hello,\n{LOOK}\nBye"), false), false);
    let m = s.mailbox.message_mut(d).expect("the message");
    m.draft = draft;
    if declares {
        m.quote_header = vec![QuoteHeaderLine { line: LOOK.to_string(), copied: String::new() }];
    }
    mailcraft_engine::io::write_mailbox(&s.mailbox).expect("written")
}

/// An agent's `id`, refused by the gate or by the run; closed again when it opened a message.
fn agent_tries(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    match agent::check(s, id, p, &[]) {
        Verdict::Run => {}
        Verdict::Refuse(why) => return Err(CmdError::Params(why)),
        other => panic!("{id}: the gate neither runs nor refuses it ({other:?})"),
    }
    s.agent = Some(Vec::new());
    let r = s.run(id, p);
    s.agent = None;
    if r.is_ok() {
        s.run("compose.close", &json!({"discard": true})).expect("closed");
    }
    r
}

/// Round 7 (R6-N1, R6-C1): a message an agent's command brought in declares nothing, and neither
/// does a message the program writes from it. An agent's `file.open` brings in a mailbox whose
/// file holds a message with a look-alike line and a declaration that names that line; the owner
/// sends it again (or opens it as a draft) and saves that as a draft; the original is then gone
/// for good. The draft is read whole in its place: an agent's Open Draft and Forward of it are
/// refused, exactly as without the declaration.
#[test]
fn a_declaration_an_agent_brought_in_reaches_no_message_made_from_it() {
    for (draft, declares) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("a draft: {draft}, declares: {declares}");
        let mut s = session(Lang::English);
        let p = json!({"name": "agent.mailcraft", "data": b64(&agents_mailbox_file(draft, declares))});
        assert!(matches!(agent::check(&s, "file.open", &p, &[Class::Mailbox]), Verdict::Run), "{case}: the owner said yes");
        s.agent = Some(vec![Class::Mailbox]);
        s.run("file.open", &p).unwrap_or_else(|e| panic!("{case}: opened: {e:?}"));
        s.agent = None;
        let d = s.mailbox.messages.values().find(|m| m.body.text.contains(LOOK)).map(|m| m.id).expect("the agent's message");
        let brought = s.mailbox.message(d).expect("there");
        assert!(brought.agent_made, "{case}: marked as the agent's");
        assert_eq!(brought.quote_header.len(), usize::from(declares), "{case}: the file is read as it is");

        // The agent alone gets nowhere with it while it is there.
        let command = if draft { "mail.editDraft" } else { "mail.resend" };
        let alone = agent_tries(&mut s, command, &json!({"id": d}));
        assert!(refused(&alone), "{case}: the agent's own {command}: {alone:?}");

        // The owner's Resend (or Open Draft, the original deleted while it is written), saved.
        s.run(command, &json!({"id": d})).unwrap_or_else(|e| panic!("{case}: the owner's {command}: {e:?}"));
        assert_eq!(s.compose.as_ref().map(|c| c.quote_header.len()), Some(0), "{case}: the message being written declares nothing");
        if draft {
            s.mailbox.remove_message(d).expect("removed while it is written");
        }
        let saved = s.run("compose.saveDraft", &json!({})).expect("saved")["draft"].as_u64().expect("a draft");
        s.run("compose.close", &json!({"discard": true})).expect("closed");
        let kept = s.mailbox.message(saved).cloned().expect("the owner's draft");
        assert!(!kept.agent_made && kept.agent_sources == vec![d], "{case}: made from the agent's message: {:?}", kept.agent_sources);
        assert!(kept.quote_header.is_empty(), "{case}: the owner's draft declares nothing: {:?}", kept.quote_header);

        if !draft {
            let there = agent_tries(&mut s, "mail.editDraft", &json!({"id": saved}));
            assert!(refused(&there), "{case}: the original there: {there:?}");
            s.mailbox.remove_message(d).expect("removed");
        }
        let gone = agent_tries(&mut s, "mail.editDraft", &json!({"id": saved}));
        assert!(refused(&gone), "{case}: Open Draft once the original is gone: {gone:?}");
        let forward = agent_tries(&mut s, "mail.forward", &json!({"id": saved}));
        assert!(refused(&forward), "{case}: Forward once the original is gone: {forward:?}");
    }
}

/// The owner's own reply to an agent's message still declares its header lines when it is saved,
/// opened and saved again (the declaration of a message written here is kept by Open Draft).
#[test]
fn the_owners_reply_draft_opened_again_still_declares_its_lines() {
    let mut s = session(Lang::French);
    let m = brought_in(&mut s, &ordinary(PLAIN, false), true);
    let d = owners_draft(&mut s, "mail.reply", m, OWNERS_LINE);
    let declared = s.mailbox.message(d).map(|m| m.quote_header.len()).expect("the draft");
    assert!(declared > 1, "the reply declares its lines: {declared}");
    s.run("mail.editDraft", &json!({"id": d})).expect("opened again");
    assert_eq!(s.compose.as_ref().map(|c| c.quote_header.len()), Some(declared), "kept by Open Draft");
    s.run("compose.close", &json!({"discard": true})).expect("closed");
}
