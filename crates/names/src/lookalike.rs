// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Look-alike letters in an agent's new words, replaced with the letters of the script the owner's
//! own words there are written in ([`look_alikes_cleaned`]). The table ([`table::LOOK_ALIKES`],
//! made by crates/names/lookalike_table.py) is strict: a hand-audited list of Cyrillic, Greek,
//! Coptic, Armenian, Cherokee and Lisu letters drawn like an ASCII letter of the same case, and
//! the compatibility forms of the ASCII letters and digits. A letter that is not in it is never
//! replaced, and what is left mixed is for the script rule to refuse ([`crate::mixed_script`]).

use crate::draws::{LATIN_SCRIPT, digit_family, is_address, mixed_script, script, style};
use crate::lookalike_refusal::{canonical, identity};

#[path = "lookalike_table.rs"]
mod table;
use table::LOOK_ALIKES;

/// The kinds of a row of [`LOOK_ALIKES`].
const COMPATIBILITY: u8 = 0;
const CYRILLIC: u8 = 1;
const GREEK: u8 = 2;

/// The script of the owner's own words that an agent's look-alikes are replaced toward.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Latin,
    Cyrillic,
    Greek,
}

impl Anchor {
    /// The script's number in the names crate's tables.
    fn script(self) -> Option<u8> {
        match self {
            Anchor::Latin => Some(LATIN_SCRIPT),
            Anchor::Cyrillic => script('\u{430}'),
            Anchor::Greek => script('\u{3b1}'),
        }
    }

    fn of(script: u8) -> Option<Anchor> {
        [Anchor::Latin, Anchor::Cyrillic, Anchor::Greek].into_iter().find(|a| a.script() == Some(script))
    }
}

/// The row of `c`: the ASCII letter or digit it is drawn like, and its kind.
fn row(c: char) -> Option<(u8, u8)> {
    let n = u32::from(c);
    LOOK_ALIKES.binary_search_by(|&(at, _, _)| at.cmp(&n)).ok().and_then(|i| LOOK_ALIKES.get(i)).map(|&(_, ascii, kind)| (ascii, kind))
}

/// The ASCII letter or digit `c` is drawn like, when it is a look-alike of one: a letter of
/// another script in the same case (Cyrillic `а` for `a`, Greek `Α` for `A`), or a compatibility
/// form of it (full-width `Ａ`, mathematical `𝐀`, a Roman numeral `ⅼ`, a full-width, outlined,
/// segmented or mathematical digit). `None` for every other character, ASCII included.
///
/// ```
/// assert_eq!(mailcraft_names::look_alike('\u{430}'), Some('a'));
/// assert_eq!(mailcraft_names::look_alike('\u{3b1}'), None, "alpha is not drawn like a");
/// assert_eq!(mailcraft_names::look_alike('a'), None);
/// ```
pub fn look_alike(c: char) -> Option<char> {
    row(c).map(|(ascii, _)| char::from(ascii))
}

/// The letter of the script `anchor` that `c` is drawn like: toward Latin, its ASCII letter or
/// digit (`letters_only`: never a compatibility form); toward Cyrillic or Greek, the one letter of
/// that script listed for the ASCII letter `c` is, or is listed for.
fn toward(c: char, anchor: Anchor, letters_only: bool) -> Option<char> {
    let want = match anchor {
        Anchor::Latin => return row(c).filter(|&(_, kind)| !letters_only || kind != COMPATIBILITY).map(|(ascii, _)| char::from(ascii)),
        Anchor::Cyrillic => CYRILLIC,
        Anchor::Greek => GREEK,
    };
    let ascii = if c.is_ascii_alphabetic() {
        u8::try_from(u32::from(c)).ok()?
    } else {
        row(c).filter(|&(_, kind)| kind == CYRILLIC || kind == GREEK).map(|(ascii, _)| ascii)?
    };
    LOOK_ALIKES.iter().find(|&&(_, a, kind)| a == ascii && kind == want).and_then(|&(at, _, _)| char::from_u32(at))
}

/// The script a character counts as here: its style or script as [`mixed_script`] reads them, a
/// Common-script decimal digit as Latin; `None` for punctuation, symbols and marks.
fn counts_as(c: char) -> Option<u8> {
    style(c).or_else(|| script(c)).or_else(|| digit_family(c).map(|_| LATIN_SCRIPT))
}

/// Whether `c`, in the agent's words, is not of the owner's script there: a letter or digit of
/// another script or style, or (beside Latin) a Common-script digit that is not ASCII's.
fn foreign(c: char, anchor: Anchor) -> bool {
    match counts_as(c) {
        None => false,
        Some(s) if Some(s) != anchor.script() => true,
        Some(_) => anchor == Anchor::Latin && style(c).is_none() && script(c).is_none() && digit_family(c).is_some_and(|zero| zero != 0x30),
    }
}

/// The whitespace-separated tokens of `paragraph` that the bytes `a..b` touch or adjoin, as one
/// stretch, and the byte it starts at (the engine's script rule reads the same stretch).
fn touched(paragraph: &str, a: usize, b: usize) -> Option<(usize, &str)> {
    let start = paragraph.get(..a)?.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i.saturating_add(c.len_utf8()));
    let end = paragraph.get(b..)?.find(char::is_whitespace).map_or(paragraph.len(), |i| b.saturating_add(i));
    paragraph.get(start..end).map(|span| (start, span))
}

/// The one script of the owner's tokens that the bytes `a..b` of `before` touch: the inner `None`
/// when they hold letters or digits of more than one script or style (a number and a Greek unit,
/// Latin beside Han), when they hold none, or when the script is not Latin, Cyrillic or Greek.
/// The outer `None` when one of those tokens mixes scripts already ([`mixed_script`]): nothing is
/// cleaned beside such a token.
fn owners_script(before: &str, a: usize, b: usize) -> Option<Option<Anchor>> {
    let (_, span) = touched(before, a, b)?;
    let mut found: Option<u8> = None;
    let mut one = true;
    for token in span.split(char::is_whitespace).filter(|t| !t.is_empty()) {
        if mixed_script(token) {
            return None;
        }
        for s in token.chars().filter_map(counts_as) {
            one = one && found.is_none_or(|f| f == s);
            found = Some(s);
        }
    }
    Some(found.filter(|_| one).and_then(Anchor::of))
}

/// The one script (Latin, Cyrillic or Greek) of the letters and digits of `word`, one of the
/// owner's own words.
fn word_script(word: &str) -> Option<Anchor> {
    let mut scripts = word.chars().filter_map(counts_as);
    let first = scripts.next()?;
    scripts.all(|s| s == first).then(|| Anchor::of(first)).flatten()
}

/// Punctuation that parts a token into stretches of its own outside an address: a look-alike is
/// replaced only in a stretch that also holds a letter or digit of the owner's script.
fn parts(c: char) -> bool {
    matches!(c, '(' | ')' | '[' | ']' | '/' | ',' | ':')
}

/// The plain joiner a look-alike of it stands for: the Unicode hyphens for `-`, the prime, the
/// reversed quotation mark and the full-width apostrophe for `'`, the full-width low line for `_`.
fn joiner(c: char) -> Option<char> {
    match c {
        '\u{2010}' | '\u{2011}' => Some('-'),
        '\u{2032}' | '\u{201b}' | '\u{ff07}' => Some('\''),
        '\u{ff3f}' => Some('_'),
        _ => None,
    }
}

/// Only an owner's existing authority separator, email marker, or dotted host licences
/// address-wide cleaning. The broad `is_address` backstop deliberately stays unchanged.
fn real_address(token: &str) -> bool {
    token.contains("://")
        || token.contains('@')
        || token.char_indices().any(|(i, c)| {
            if c != '.' {
                return false;
            }
            let before = token.get(..i).and_then(|s| s.chars().next_back());
            let after = token.get(i.saturating_add(c.len_utf8())..).and_then(|s| s.chars().next());
            before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(char::is_alphanumeric)
                && (before.is_some_and(char::is_alphabetic) || after.is_some_and(char::is_alphabetic))
        })
}

/// One mixed token of the paragraph as it would stand (`token`, starting at the byte `at`; the
/// agent's words are its bytes `a..b`, the characters `out` from `first` on): every letter or
/// digit of the agent's that is not of the owner's script is replaced with its look-alike in that
/// script, or none is. Whether any was.
fn clean_token(
    token: &str,
    at: usize,
    (a, b): (usize, usize),
    (anchor, address): (Anchor, bool),
    old: &[char],
    out: &mut [char],
    offsets: &[usize],
) -> bool {
    // Only the owner can licence address-wide cleaning, never punctuation the agent adds.
    if is_address(token) && !address {
        return false;
    }
    let inside = |p: usize| a <= p && p < b;
    // The stretch each character is in, and whether that stretch holds the owner's script.
    let mut stretch = 0usize;
    let mut held = vec![false];
    let mut places: Vec<(usize, char, usize)> = Vec::new();
    for (i, c) in token.char_indices() {
        let p = at.saturating_add(i);
        if !address && parts(c) {
            stretch = stretch.saturating_add(1);
            held.push(false);
        }
        if !(inside(p) && foreign(c, anchor))
            && counts_as(c).is_some_and(|s| Some(s) == anchor.script())
            && let Some(slot) = held.get_mut(stretch)
        {
            *slot = true;
        }
        places.push((p, c, stretch));
    }
    let mut folds: Vec<(usize, char)> = Vec::new();
    for &(p, c, stretch) in &places {
        if !(inside(p) && foreign(c, anchor)) {
            continue;
        }
        let anchored = address || held.get(stretch).copied().unwrap_or(false);
        let index = offsets.binary_search(&p.saturating_sub(a)).ok();
        let (Some(to), Some(index)) = (toward(c, anchor, false).filter(|_| anchored), index) else { return false };
        folds.push((index, to));
    }
    for &(index, to) in &folds {
        if let Some(slot) = out.get_mut(index) {
            *slot = to;
        }
    }
    // A look-alike of a joiner that came with the letters, where the owner's words have the plain one.
    if !folds.is_empty() && old.len() == out.len() {
        for &(p, _, _) in places.iter().filter(|&&(p, _, _)| inside(p)) {
            if let Ok(index) = offsets.binary_search(&p.saturating_sub(a))
                && let (Some(slot), Some(&was)) = (out.get_mut(index), old.get(index))
                && joiner(*slot) == Some(was)
            {
                *slot = was;
            }
        }
    }
    !folds.is_empty()
}

/// Whether `new`, a whole word of the agent's, is `old`, the owner's word at the same place,
/// written with look-alike letters of another script: every character the same or the look-alike
/// of the owner's (a joiner's look-alike too), and at least one letter a look-alike.
fn same_word(old: &str, new: &str, anchor: Anchor) -> bool {
    let mut letters = false;
    let old_nfd = canonical(old);
    let new_nfd = canonical(new);
    let mut olds = old_nfd.chars();
    let mut news = new_nfd.chars();
    loop {
        match (olds.next(), news.next()) {
            (None, None) => return letters,
            (Some(o), Some(n)) if identity(o) == identity(n) || joiner(n) == Some(o) => {}
            (Some(o), Some(n)) if toward(n, anchor, true).is_some_and(|t| identity(t) == identity(o)) => letters = true,
            _ => return false,
        }
    }
}

/// An agent's words `new` for the owner's words `old` (which stand between `head` and `tail` in
/// their paragraph), with look-alike letters replaced by the letters of the owner's script there;
/// `None` when nothing is replaced. Only the agent's words are changed, and only toward a script
/// (Latin, Cyrillic or Greek) of the owner's own words there; when a token of the owner's that the
/// words touch mixes scripts already, nothing is.
///
/// Two steps. First, when the owner's tokens the words touch are all of one script (not two: a
/// number and its Greek unit, Latin beside Han): in a token that would mix scripts
/// ([`mixed_script`]), every letter or digit of the agent's that is not of that script is replaced
/// with its look-alike in it (the table is strict: same shape, same case; a compatibility form
/// counts toward Latin), or, when one has none, none is. Outside an address ([`is_address`]) a
/// look-alike is replaced only in a stretch between `(`, `)`, `[`, `]`, `/`, `,` and `:` that also
/// holds a letter or digit of the owner's script, so a foreign word set apart by brackets or a
/// slash is never rewritten. A look-alike of `-`, `'` or `_` that came with replaced letters
/// becomes the plain one where the owner's words have it at the same place. Then, word for word
/// (the agent's words and the owner's having as many): a word of the agent's that is the owner's
/// word at the same place, written in look-alike letters of another script than that word's own
/// (never a compatibility form), becomes the owner's word.
///
/// It doesn't normalise and it judges nothing: the engine puts the result in NFC and runs every
/// rule on it afterwards.
///
/// ```
/// use mailcraft_names::look_alikes_cleaned;
/// // A typing mistake put right with a Cyrillic `а` in it.
/// assert_eq!(look_alikes_cleaned("see ", "exmple", ".org now", "ex\u{430}mple").as_deref(), Some("example"));
/// // The owner's word in Cyrillic look-alikes is the owner's word.
/// assert_eq!(look_alikes_cleaned("please ", "pay", " me", "\u{440}\u{430}\u{443}").as_deref(), Some("pay"));
/// // A real Cyrillic word is left alone.
/// assert_eq!(look_alikes_cleaned("a ", "word", " b", "\u{441}\u{43e}\u{440}"), None);
/// ```
pub fn look_alikes_cleaned(head: &str, old: &str, tail: &str, new: &str) -> Option<String> {
    let before = format!("{head}{old}{tail}");
    let anchor = owners_script(&before, head.len(), head.len().saturating_add(old.len()))?;
    let after = format!("{head}{new}{tail}");
    let (a, b) = (head.len(), head.len().saturating_add(new.len()));
    let old_span = touched(&before, head.len(), head.len().saturating_add(old.len())).map(|(_, s)| s).unwrap_or("");
    let owners_tokens: Vec<&str> = old_span.split_whitespace().collect();
    let new_span = touched(&after, a, b).map(|(_, s)| s).unwrap_or("");
    let new_count = new_span.split_whitespace().count();
    let olds: Vec<char> = old.chars().collect();
    let offsets: Vec<usize> = new.char_indices().map(|(i, _)| i).collect();
    let mut out: Vec<char> = new.chars().collect();
    let mut replaced = false;
    if let (Some(anchor), Some((start, span))) = (anchor, touched(&after, a, b)) {
        let mut at = start;
        let mut token_index = 0usize;
        for piece in span.split_inclusive(char::is_whitespace) {
            let token = piece.trim_end_matches(char::is_whitespace);
            let licensed = owners_tokens.len() == new_count && owners_tokens.get(token_index).is_some_and(|t| real_address(t));
            if !token.is_empty() && mixed_script(token) && clean_token(token, at, (a, b), (anchor, licensed), &olds, &mut out, &offsets) {
                replaced = true;
            }
            if !token.is_empty() {
                token_index = token_index.saturating_add(1);
            }
            at = at.saturating_add(piece.len());
        }
    }
    let cleaned: String = out.into_iter().collect();
    if owners_tokens.iter().any(|t| is_address(t) && !real_address(t)) {
        return replaced.then_some(cleaned);
    }
    let theirs: Vec<&str> = cleaned.split(' ').collect();
    let owners: Vec<&str> = old.split(' ').collect();
    if theirs.len() != owners.len() {
        return replaced.then_some(cleaned);
    }
    let words: Vec<&str> = owners
        .iter()
        .zip(&theirs)
        .map(|(&owner, &their)| {
            if owner != their && word_script(owner).is_some_and(|script| same_word(owner, their, script)) {
                replaced = true;
                owner
            } else {
                their
            }
        })
        .collect();
    replaced.then(|| words.join(" "))
}
