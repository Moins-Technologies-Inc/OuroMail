// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! F3: the link addresses in a message's text. An address an agent's command adds to a message
//! being written (pasted HTML with `href`, `compose.link`, a link in a pasted table, or any
//! writer added later) is read as `signature.set` reads a signature's new addresses
//! (`setter_reading_refusal`, SEC-F5): on its own, as `compose.set` reads a line written into an
//! empty message ([`super::check_setter_text`] against nothing), after its host is read for how it
//! is written ([`super::link_hosts`], S7).
//!
//! A link is the owner's on the words it is on (S5): each link is taken with the text it is on,
//! and one the message holds after the command on text it wasn't on before (a link moved, two
//! swapped, a copy, a new one) is read, while the owner's links left on their own words are not.

use std::collections::HashMap;

use mailcraft_model::rich::{CellText, Paragraph, PastedTable};

use super::check_setter_text;

/// Every link in `p` with the text it is on: the runs side by side that carry one address are one
/// link, and so are the characters side by side in one line of a pasted table's cell that do.
pub(super) fn paragraph_link_pairs(p: &Paragraph) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    let mut open: Option<(&str, String)> = None;
    for run in &p.runs {
        add(&mut out, &mut open, run.style.link.as_deref(), &run.text);
        if let Some(table) = run.table.as_deref() {
            cell_links(table, &mut out);
        }
    }
    out.extend(open);
    out
}

/// `text` carrying `link` (or none) joins the link being read, or ends it and starts another.
fn add<'a>(out: &mut Vec<(&'a str, String)>, open: &mut Option<(&'a str, String)>, link: Option<&'a str>, text: &str) {
    if let (Some((at, words)), Some(url)) = (open.as_mut(), link)
        && *at == url
    {
        words.push_str(text);
        return;
    }
    out.extend(open.take());
    *open = link.map(|url| (url, text.to_string()));
}

/// The links in the cells of `table`, each with its text.
fn cell_links<'t>(table: &'t PastedTable, out: &mut Vec<(&'t str, String)>) {
    for row in table.rows() {
        for cell in row {
            for line in &cell.lines {
                let mut open = None;
                for CellText { text, style } in line {
                    add(out, &mut open, style.link.as_deref(), text);
                }
                out.extend(open);
            }
        }
    }
}

/// Every link address in `p` (those of its runs and of the cells of a table pasted in it, `tel:`
/// and other links the plain text leaves out included).
pub(super) fn paragraph_links(p: &Paragraph) -> Vec<&str> {
    paragraph_link_pairs(p).into_iter().map(|(url, _)| url).collect()
}

/// Why the link address `url` is refused for the agent's command `id`: its host is written to
/// read otherwise than it goes ([`super::link_hosts`]), or `compose.set` would refuse it on a line
/// of its own.
pub(super) fn link_address_refusal(id: &str, url: &str) -> Option<String> {
    super::link_hosts::host_refusal(id, url).or_else(|| check_setter_text(id, "", url))
}

/// Why the links `after` holds that `before` doesn't are refused, for the agent's command `id`:
/// the first whose address is refused on its own ([`link_address_refusal`]). A link counts as
/// added each time `after` holds it on its text more often than `before` did, so that a link put
/// on other words (moved, swapped, copied) is read like any new one, while the links a command
/// leaves on their words are not.
pub(super) fn added_link_refusal<'a>(
    id: &str,
    before: impl IntoIterator<Item = (&'a str, String)>,
    after: impl IntoIterator<Item = (&'a str, String)>,
) -> Option<String> {
    let mut held: HashMap<(&str, String), usize> = HashMap::new();
    for link in before {
        let n = held.entry(link).or_default();
        *n = n.saturating_add(1);
    }
    after.into_iter().find_map(|link| match held.get_mut(&link) {
        Some(n) if *n > 0 => {
            *n = n.saturating_sub(1);
            None
        }
        _ => link_address_refusal(id, link.0),
    })
}
