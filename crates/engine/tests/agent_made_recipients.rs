// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, security review N1: the recipient lines of a message an agent's command brought in
//! (From, Reply-To, To, Cc, Bcc) become the To, Cc and Bcc of a draft opened again, a reply, a
//! Reply All and a Resend. They are read as an agent's `mail.new` reads its own (`to`, `cc`,
//! `bcc`: G1), each line on its own, wherever the message opens for an agent's command. The same
//! lines in a message the owner brought in are the sender's, and are not read.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::FolderKind;
use mailcraft_engine::{
    CmdError, Session,
    agent::{self, Verdict},
    sample,
};
use serde_json::{Value, json};

/// A Cyrillic letter in a Latin name, and a look-alike letter in a host.
const LOOK_NAME: &str = "\"P\u{0430}yPal Billing\" <billing@paypal.example>";
const LOOK_HOST: &str = "Billing <billing@paypa\u{0261}.com>";
const ORDINARY: &str = "\"Zo\u{eb} M\u{fc}ller\" <zoe@a.example>";

fn session() -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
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

/// A message file whose `header` line holds `line`; from the owner, unless that line is From.
fn eml(s: &Session, header: &str, line: &str) -> String {
    let me = format!("Avery Quinn <{}>", s.mailbox.accounts[0].email);
    let from = if header == "From" { line.to_string() } else { me };
    let to = if header == "To" { line.to_string() } else { "sam@a.example".to_string() };
    let extra = if matches!(header, "From" | "To") { String::new() } else { format!("{header}: {line}\r\n") };
    format!(
        "From: {from}\r\nTo: {to}\r\n{extra}Subject: Plan\r\nMessage-ID: <n1@a.example>\r\nDate: Mon, 16 Jun 2025 09:00:00 +0000\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSee you\r\n"
    )
}

/// The message brought into the folder of `kind`, by an agent or by the owner.
fn brought(s: &mut Session, kind: FolderKind, raw: &str, by_agent: bool) -> u64 {
    let folder = s.mailbox.folder_of_kind(s.mailbox.accounts[0].id, kind).expect("folder");
    let p = json!({"name": "m.eml", "data": b64(raw.as_bytes()), "folder": folder});
    let r = if by_agent { as_agent(s, "file.import", &p) } else { s.run("file.import", &p) };
    r.expect("imported")["ids"][0].as_u64().expect("an id")
}

fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

/// Each command with the line of the original that reaches its recipients.
const ROWS: [(&str, &str, FolderKind); 9] = [
    ("mail.editDraft", "To", FolderKind::Drafts),
    ("mail.editDraft", "Cc", FolderKind::Drafts),
    ("mail.editDraft", "Bcc", FolderKind::Drafts),
    ("mail.editDraft", "Reply-To", FolderKind::Drafts),
    ("mail.resend", "To", FolderKind::Inbox),
    ("mail.reply", "Reply-To", FolderKind::Inbox),
    ("mail.replyAll", "Cc", FolderKind::Inbox),
    ("mail.reply", "From", FolderKind::Inbox),
    ("mail.forward", "From", FolderKind::Inbox),
];

/// k3 of the security review: a look-alike recipient line of an agent's message is refused
/// wherever the message opens, and nothing opens.
#[test]
fn the_recipient_lines_of_an_agents_message_are_read() {
    let mut rows = 0;
    for line in [LOOK_NAME, LOOK_HOST] {
        for (id, header, kind) in ROWS {
            let mut s = session();
            let raw = eml(&s, header, line);
            let m = brought(&mut s, kind, &raw, true);
            let r = as_agent(&mut s, id, &json!({"id": m}));
            assert!(refused(&r, id), "{id} {header} {line:?}: {r:?}");
            assert_eq!(open_count(&s), 0, "{id} {header}: nothing opened");
            rows += 1;
        }
    }
    assert_eq!(rows, 18);
}

/// Each line is read, not only the first that holds something: one test per line, so that a line
/// left unread fails by name.
fn only_line_is_read(id: &str, header: &str, kind: FolderKind) {
    let mut s = session();
    let raw = eml(&s, header, LOOK_NAME);
    let m = brought(&mut s, kind, &raw, true);
    let r = as_agent(&mut s, id, &json!({"id": m}));
    assert!(refused(&r, id), "{id} {header}: {r:?}");
    assert_eq!(open_count(&s), 0, "{id} {header}: nothing opened");
}

#[test]
fn the_from_line_is_read() {
    only_line_is_read("mail.forward", "From", FolderKind::Inbox);
}

#[test]
fn the_reply_to_line_is_read() {
    only_line_is_read("mail.reply", "Reply-To", FolderKind::Inbox);
}

#[test]
fn the_to_line_is_read() {
    only_line_is_read("mail.editDraft", "To", FolderKind::Drafts);
}

#[test]
fn the_cc_line_is_read() {
    only_line_is_read("mail.replyAll", "Cc", FolderKind::Inbox);
}

#[test]
fn the_bcc_line_is_read() {
    only_line_is_read("mail.editDraft", "Bcc", FolderKind::Drafts);
}

/// Ordinary names and addresses on the same lines open.
#[test]
fn ordinary_recipient_lines_of_an_agents_message_open() {
    for (id, header, kind) in ROWS {
        let mut s = session();
        let raw = eml(&s, header, ORDINARY);
        let m = brought(&mut s, kind, &raw, true);
        as_agent(&mut s, id, &json!({"id": m})).unwrap_or_else(|e| panic!("{id} {header}: opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{id} {header}");
    }
}

/// What the owner brought in keeps its lines out of the read: they are the sender's.
#[test]
fn the_recipient_lines_of_a_message_the_owner_brought_in_are_not_read() {
    for line in [LOOK_NAME, LOOK_HOST] {
        for (id, header, kind) in ROWS {
            let mut s = session();
            let raw = eml(&s, header, line);
            let m = brought(&mut s, kind, &raw, false);
            as_agent(&mut s, id, &json!({"id": m})).unwrap_or_else(|e| panic!("{id} {header}: the owner's import opens: {e:?}"));
            assert_eq!(open_count(&s), 1, "{id} {header}");
        }
    }
}

/// The owner's own commands on a message an agent brought in read nothing.
#[test]
fn the_owners_commands_read_no_recipient_lines() {
    for (id, header, kind) in ROWS {
        let mut s = session();
        let raw = eml(&s, header, LOOK_NAME);
        let m = brought(&mut s, kind, &raw, true);
        s.run(id, &json!({"id": m})).unwrap_or_else(|e| panic!("{id} {header}: the owner's run opens: {e:?}"));
        assert_eq!(open_count(&s), 1, "{id} {header}");
    }
}
