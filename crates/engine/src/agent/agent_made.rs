// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, owner decision 1: every message an agent's command brings in from what the agent
//! hands over (`file.import`, its `opened` form too, `file.importFolderTree`, `file.importPst`,
//! and the whole mailbox `file.open` opens) is the agent's ([`Message::agent_made`]). Wherever
//! such a message opens for an agent's command (a draft opened again, a reply or forward of it,
//! Resend, Attach Item), the message itself is read: its recipient lines (From, Reply-To, To, Cc,
//! Bcc, as an agent's `mail.new` reads its own), its Subject, its text and its link addresses,
//! each against nothing as `compose.set` reads them in an empty message, with none of the
//! exclusions G2 keeps for the owner's own mail (a draft opened again, the quoted original and its
//! mark, the `RE:`/`FW:` Subject). Its link addresses are every one a quote of it can carry,
//! whatever their length (round 7), and what a message made again takes of the two pieces around
//! a quote mark in it is read as that message takes it (round 8, [`super::reopened_piece`]). It
//! is read from the message, not from what the program wrote around it (an opening line, header
//! lines in the interface language), so the words of the program are never what refuses it.
//!
//! The mark is only on what was brought in (round 3, decision 2). A message written from one (a
//! reply, a forward, a message sent again, a draft of these saved, by the owner or by an agent) is
//! not marked: what the owner typed in it keeps the exclusions of any draft of the owner's. It
//! keeps the numbers of the agent's messages it was made from instead
//! ([`Message::agent_sources`], through any message made from them in between), and whenever it
//! opens for an agent's command each of those messages is read whole again, so the quoted original
//! stays read whoever wrote around it. What an agent itself writes in such a message is read as it
//! is written, as in any message (`compose.set`'s gate and the resulting-line check), so an
//! agent's own reply is let off nothing by not being marked. When one of those messages is no
//! longer there to read (deleted for good, or its number says nothing), the message made from it
//! is read whole itself: it errs toward reading. Read so, the lines the program itself wrote above
//! the quoted original are left out, as the reply or forward declared them, and what they copied
//! in from the original is read on its own ([`super::quote_header`]). Only a draft an agent
//! brought in, saved again, stays marked: it is that draft still.
//!
//! The owner's drafts, quotes and signature stay excluded: what the owner brings in or writes is
//! never marked, and the mark is no header, so no message file can set it.

use std::collections::HashSet;
use std::sync::Arc;

use mailcraft_model::draft_signature::DraftSignature;
use mailcraft_model::{Address, Id, Mailbox, Message};

use super::check_setter_text;
use super::line_field::line_field_refusal;
use super::link_addresses::{link_address_refusal, paragraph_links};
use super::quote_header::{copied_refusal, declared, without};
use super::reopened_piece;
use super::resulting_lines::{clean_alt, paragraphs_words};
use crate::{Compose, Session};

/// The commands that bring in messages from what they are handed (`data`, `entries`; an agent
/// names no file on disk). A command that adds a message of its own making (a draft saved, an
/// answer to an invitation) or of a server's (a download, a server search's result) is not one.
const BRINGS_IN: &[&str] = &["file.import", "file.importFolderTree", "file.importPst", "file.open"];

/// Marks what the agent's command `id` brought in as the agent's: the messages `after` holds
/// under numbers `before` didn't (an import), or every message of the mailbox it opened
/// (`file.open`, whatever numbers its messages have). [`Session::run`](crate::Session::run) calls
/// it after each agent's command that succeeded, a command run inside another's included, before
/// the step to undo is kept, so Undo and Redo bring the marked messages back.
pub(crate) fn mark_agent_messages(id: &str, before: &Mailbox, after: &mut Mailbox) {
    if !BRINGS_IN.contains(&id) {
        return;
    }
    let whole = id == "file.open";
    let brought: Vec<Id> =
        after.messages.values().filter(|m| !m.agent_made && (whole || !before.messages.contains_key(&m.id))).map(|m| m.id).collect();
    for id in brought {
        if let Ok(m) = after.message_mut(id) {
            m.agent_made = true;
        }
    }
}

/// The messages `c` was made from: the one it was made again from (a draft opened again, a
/// message sent opened to send again), the draft it continues, the one it answers or forwards
/// and the others it forwards with it.
fn origins(c: &Compose) -> impl Iterator<Item = Id> + '_ {
    c.reopened_from.into_iter().chain(c.draft).chain(c.source).chain(c.also.iter().copied())
}

/// The agent's messages behind the message `m`: itself when an agent's command brought it in,
/// else those it was made from.
fn behind(m: &Message) -> Vec<Id> {
    if m.agent_made { vec![m.id] } else { m.agent_sources.clone() }
}

/// The agent's messages `c` is made from as `mailbox` has them now: those behind each message it
/// was made from. [`Session::open_compose`](crate::Session::open_compose) keeps them with the
/// message being written from when it opens ([`Compose::agent_sources`]), so that one deleted
/// while it is written is still known when it is saved.
pub(crate) fn agent_sources_of(c: &Compose, mailbox: &Mailbox) -> Vec<Id> {
    mailcraft_model::agent_mark::normalized(origins(c).filter_map(|id| mailbox.message(id)).flat_map(behind))
}

/// What a message saved or sent from `c` keeps of the agent's messages it was made from
/// (`cmd::compose::build_as`): the mark itself only when it continues a draft an agent's command
/// brought in (it is that draft still); else the numbers of the agent's messages behind it, those
/// known when it opened and those `mailbox` has now.
pub(crate) fn made_from_agents(c: &Compose, mailbox: &Mailbox) -> (bool, Vec<Id>) {
    if c.draft.and_then(|draft| mailbox.message(draft)).is_some_and(|m| m.agent_made) {
        return (true, Vec::new());
    }
    (false, mailcraft_model::agent_mark::normalized(c.agent_sources.iter().copied().chain(agent_sources_of(c, mailbox))))
}

/// Why the message `c`, opened for the agent's command `id`, is refused for what the agent's
/// messages it was made from hold: the first of them (each once, its content read in by `load`,
/// which falls back to the mailbox before the command for one the command took away) whose
/// recipient lines, Subject, text or link addresses `compose.set` would refuse in an empty
/// message. One it was made from that `load` can't read in at all is refused too, not passed
/// over: whether it was an agent's can't be told, so it errs toward reading.
pub(super) fn agent_made_refusal(id: &str, load: &dyn Fn(Id) -> Option<Arc<Message>>, c: &Compose) -> Option<String> {
    let mut read: Vec<Id> = Vec::new();
    origins(c).find_map(|origin| match load(origin) {
        Some(m) => made_message_refusal(id, load, &m, &mut read),
        None => Some(format!(
            "`{id}` won't write this: a message it is made from can't be read, so what it would carry can't be told. Start from a message that is still in the mailbox"
        )),
    })
}

/// Why `m` is refused for the agent's command `id`: read whole when an agent's command brought it
/// in; when it was made from such messages, each of them read whole, and `m` itself read whole in
/// the place of one that is no longer there or is no agent's message (nothing made from an agent's
/// message opens unread). `read`: the messages read already, each read once.
fn made_message_refusal(id: &str, load: &dyn Fn(Id) -> Option<Arc<Message>>, m: &Message, read: &mut Vec<Id>) -> Option<String> {
    let mut once = |m: &Message| {
        if read.contains(&m.id) {
            return None;
        }
        read.push(m.id);
        message_refusal(id, m)
    };
    if m.agent_made {
        return once(m);
    }
    m.agent_sources.iter().find_map(|source| match load(*source).filter(|from| from.agent_made) {
        Some(from) => once(&from),
        None => once(m),
    })
}

/// Why an agent's Attach Item (`id`) of the message `item` is refused (security review N4): it
/// attaches the message whole, as Forward as Attachment does, so it is read as that reads it.
pub(crate) fn attached_item_refusal(s: &Session, id: &str, item: Id) -> Option<String> {
    let load = |m: Id| s.loaded_message(m).ok();
    let m = load(item)?;
    made_message_refusal(id, &load, &m, &mut Vec::new())
}

/// `m`'s recipient lines (From, Reply-To, To, Cc, Bcc: they become the To, Cc and Bcc of a reply,
/// a Reply All, a draft opened again and Resend; each line as `mail.new` and `compose.set` read
/// theirs), then its Subject, then its text part (which a reply, a forward or Resend carries as it
/// is), then what the reading pane shows of it ([`Message::shown_text`], its HTML as text: the
/// part under a quote mark included), then the link addresses of its HTML, each against nothing:
/// those its text holds as a message being written would hold them, then every other one a quote
/// of it can carry (`mailcraft_html::quotable_links`: the original quoted under a reply or
/// forward keeps addresses of up to 64 KiB, and `mailto:` and `tel:` ones with white space in
/// them; a message's own text keeps none longer than 2,048 bytes and none with white space).
/// Last, of a message whose HTML holds the quote mark, what Open Draft and Resend take of the two
/// pieces around it ([`reopened_piece::carried`]): the text and the link addresses of each piece,
/// read on its own, since the whole message may hold them as no content at all.
/// Of a message written here (no agent's command brought it in), the header lines the program
/// declared above a quoted original are left out of the text part and of what is shown, where
/// they stand, and what they copied in from the original is read on its own first.
fn message_refusal(id: &str, m: &Message) -> Option<String> {
    let lines: [&[Address]; 5] = [std::slice::from_ref(&m.from), &m.reply_to, &m.to, &m.cc, &m.bcc];
    if let Some(why) = lines.iter().find_map(|line| line_field_refusal(id, "", &line.iter().map(Address::full).collect::<Vec<_>>().join("; "))) {
        return Some(why);
    }
    if let Some(why) = check_setter_text(id, "", &m.subject) {
        return Some(why);
    }
    let header = declared(m);
    // (The text part as it is and what is shown of the message, each read once.)
    let (text_part, shown_text) = (m.body.text.as_str(), m.shown_text());
    let (text, shown) = (without(header, text_part), without(header, &shown_text));
    let copied_read = text.is_some() || shown.is_some();
    if copied_read && let Some(why) = copied_refusal(id, header) {
        return Some(why);
    }
    if let Some(why) = check_setter_text(id, "", text.as_deref().unwrap_or(text_part)) {
        return Some(why);
    }
    if let Some(why) = check_setter_text(id, "", shown.as_deref().unwrap_or(&shown_text)) {
        return Some(why);
    }
    let html = m.body.html.as_deref();
    // Round 9 (R8-N2 / R8-C1): read whole-HTML links with the same draft reader (`safe_link`) that
    // `cmd::compose::reopened` uses, so non-web schemes (`intent`, `webcal`, `ftp`, etc.) are read.
    let rich = html.map(|h| mailcraft_mime_model::rich::from_html_with_pictures(h, &mut |_| None));
    let links: Vec<&str> = rich.iter().flat_map(|rich| rich.paragraphs().iter().flat_map(paragraph_links)).collect();
    if let Some(why) = links.iter().find_map(|url| link_address_refusal(id, url)) {
        return Some(why);
    }
    // (Each address once: those read above are not read again.)
    let carried = html.map(mailcraft_html::quotable_links).unwrap_or_default();
    let mut read: HashSet<&str> = links.into_iter().collect();
    if let Some(why) = carried.iter().filter(|url| read.insert(url.as_str())).find_map(|url| link_address_refusal(id, url)) {
        return Some(why);
    }
    // Round 9 (R8-N1): a saved HTML signature snapshot (`Message::draft_signature`) is spliced into
    // a reopened draft independently of its rendered fragment, so read its own paragraphs and HTML.
    if let Some(snapshot) = m.draft_signature.as_ref()
        && let Some(why) = draft_signature_refusal(id, snapshot)
    {
        return Some(why);
    }
    // Round 8: what a message made again (Open Draft, Resend) takes of the two pieces around the
    // quote mark, which the whole message may hold as no content at all: the text of each, the
    // declared header lines left out as above, then the link addresses not read yet.
    let pieces = html.and_then(reopened_piece::carried)?;
    for piece in &pieces.texts {
        let rest = without(header, piece);
        if rest.is_some()
            && !copied_read
            && let Some(why) = copied_refusal(id, header)
        {
            return Some(why);
        }
        if let Some(why) = check_setter_text(id, "", rest.as_deref().unwrap_or(piece)) {
            return Some(why);
        }
    }
    pieces.links.iter().filter(|url| read.insert(url.as_str())).find_map(|url| link_address_refusal(id, url))
}

/// What a draft's saved HTML signature snapshot ([`DraftSignature`]) carries into a reopened draft
/// (OuroMail #5, round 9, R8-N1): its own body paragraphs (text, pasted tables, picture
/// descriptions and link addresses of any `safe_link` scheme) and its raw HTML (text and link
/// addresses as `authored_signature_html` and the draft reader keep them).
fn draft_signature_refusal(id: &str, snapshot: &DraftSignature) -> Option<String> {
    let sig = snapshot.signature();
    let body_words = paragraphs_words(sig.body().paragraphs().iter(), &|pid| sig.picture(pid).and_then(|p| clean_alt(&p.alt)));
    if let Some(why) = check_setter_text(id, "", &body_words) {
        return Some(why);
    }
    if let Some(why) = sig.body().paragraphs().iter().flat_map(paragraph_links).find_map(|url| link_address_refusal(id, url)) {
        return Some(why);
    }
    let html = sig.html()?;
    let cleaned = mailcraft_html::quotable(html);
    if let Some(why) = check_setter_text(id, "", &mailcraft_html::quote_to_text(&cleaned)) {
        return Some(why);
    }
    let rich = mailcraft_mime_model::rich::from_html_with_pictures(html, &mut |_| None);
    let links: Vec<&str> = rich.paragraphs().iter().flat_map(paragraph_links).collect();
    if let Some(why) = links.iter().find_map(|url| link_address_refusal(id, url)) {
        return Some(why);
    }
    let carried = mailcraft_html::quotable_links(html);
    let mut seen: HashSet<&str> = links.into_iter().collect();
    carried.iter().filter(|url| seen.insert(url.as_str())).find_map(|url| link_address_refusal(id, url))
}
