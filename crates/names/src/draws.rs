// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What draws: an allowlist of the characters that show something of their own, for words an
//! agent asks to write (`correction_text`) and for words shown as they are (`draws_as_written`),
//! and what the gate's rule on the paragraph as it will stand (invariant R, in the engine) reads of
//! a character: its Bidi_Class (`bidi_class`), its script, and whether a word or address mixes
//! scripts (`mixed_script`).
//!
//! A character is kept only when it is positively known to draw: a letter, a number, a punctuation
//! mark or a symbol (general category L, N, P or S in Unicode 16.0.0, [`table::DRAWS`]), or a
//! combining mark (M) on such a character: at most [`MAX_MARKS`] on one (more in the scripts whose
//! ordinary words stack more, [`max_marks`]), never a mark the character already carries (the same
//! mark again, a mark its precomposed form already holds, a second dot over a soft-dotted letter).
//! Everything else goes: the control characters (Cc), the format characters ([`crate::is_format`],
//! Cf), every other default-ignorable code point ([`crate::is_ignorable`], the variation selectors
//! and the joiners: `Default_Ignorable_Code_Point`, Unicode 16.0.0 and 17.0.0 alike), surrogates
//! (which a `char` can't be), private-use characters (Co), noncharacters and code points not
//! assigned in Unicode 16.0.0 (Cn), and the symbols and letters that draw a blank or stand for
//! something else ([`BLANK_OR_PLACEHOLDER`]). A character assigned only in a later version of
//! Unicode than the table's goes too, until the table is made again (crates/names/draws_table.py).
//!
//! White space of every kind (`char::is_whitespace`: spaces, tabs, line and paragraph breaks and
//! separators) becomes one plain space, and a run of them one space.

use std::cmp::Ordering;

use crate::{is_format, is_ignorable, is_joiner, is_selector};

#[path = "draws_table.rs"]
mod table;
use table::{
    BOPOMOFO, CARRIES, DEVANAGARI, DIGIT_ZEROS, DIRECTION, DRAWS, EMOJI, HAN, HANGUL, HEBREW, HIRAGANA, KATAKANA, LATIN, MARK_CANON, MYANMAR,
    SCRIPT_NAMES, SCRIPTS, SOFT_DOTTED,
};

/// The most combining marks kept on one character in most scripts: the second accent of a
/// Vietnamese vowel, a virama and a vowel sign. Never more for Latin, Greek or Cyrillic.
pub const MAX_MARKS: usize = 2;

/// Symbols and letters that draw a blank or stand in for something that isn't text (the same list
/// as the generator's `BLANK`, which leaves them out of [`table::DRAWS`]).
const BLANK_OR_PLACEHOLDER: [char; 17] = [
    '\u{fffc}',
    '\u{fffd}',
    '\u{2800}',
    '\u{1d159}',
    '\u{16fe4}',
    '\u{13441}',
    '\u{13442}',
    '\u{303f}',
    '\u{a8f9}',
    '\u{10af6}',
    '\u{1144e}',
    '\u{11945}',
    '\u{11c44}',
    '\u{11c45}',
    '\u{11f48}',
    '\u{1da7f}',
    '\u{1da80}',
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Draws on its own.
    Base,
    /// A combining mark: draws on the character before it.
    Mark,
    /// White space of any kind.
    Space,
    /// Draws nothing that can be shown as it is written.
    Gone,
}

fn find<T: Copy>(rows: &[(u32, u32, T)], c: char) -> Option<T> {
    let n = u32::from(c);
    let found = rows.binary_search_by(|&(first, last, _)| {
        if last < n {
            Ordering::Less
        } else if first > n {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    found.ok().and_then(|i| rows.get(i)).map(|&(_, _, v)| v)
}

fn within(rows: &[(u32, u32)], c: char) -> bool {
    let n = u32::from(c);
    rows.binary_search_by(|&(first, last)| {
        if last < n {
            Ordering::Less
        } else if first > n {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    })
    .is_ok()
}

fn kind(c: char) -> Kind {
    if c.is_whitespace() {
        return Kind::Space;
    }
    if c.is_control() || is_format(c) || is_ignorable(c) || is_selector(c) || is_joiner(c) || BLANK_OR_PLACEHOLDER.contains(&c) {
        return Kind::Gone;
    }
    match find(&DRAWS, c) {
        Some(true) => Kind::Mark,
        Some(false) => Kind::Base,
        None => Kind::Gone,
    }
}

/// The script of a character that draws, by number (Common, Inherited and anything not kept:
/// `None`).
pub(crate) fn script(c: char) -> Option<u8> {
    find(&SCRIPTS, c)
}

/// Latin's number among the scripts ([`script`]).
pub(crate) const LATIN_SCRIPT: u8 = LATIN;

/// The script of a character that draws (Unicode's long name, `Latin`), when it is not Common or
/// Inherited.
pub fn script_name(c: char) -> Option<&'static str> {
    script(c).and_then(|i| SCRIPT_NAMES.get(usize::from(i))).copied()
}

/// The most marks kept on `base`: [`MAX_MARKS`], and more only for the scripts whose ordinary
/// words stack more on one letter: Myanmar 4 (`မြို့`, city: medial ra, two vowel signs and the
/// dot below on one consonant), Hebrew 3 (pointed `שָּׁ`: dagesh, shin dot and a vowel) and
/// Devanagari 3 (`ज़ों`: nukta, a vowel sign and anusvara).
pub fn max_marks(base: char) -> usize {
    match script(base) {
        Some(MYANMAR) => 4,
        Some(HEBREW) | Some(DEVANAGARI) => 3,
        _ => MAX_MARKS,
    }
}

/// The mark `m` stands for (U+0341 is U+0301).
fn canonical(m: char) -> u32 {
    let n = u32::from(m);
    MARK_CANON.binary_search_by(|&(mark, _)| mark.cmp(&n)).ok().and_then(|i| MARK_CANON.get(i)).map_or(n, |&(_, to)| to)
}

/// The marks on one character so far, to tell a mark it already carries.
struct OnBase {
    base: char,
    marks: [u32; 4],
    count: usize,
}

impl OnBase {
    fn new(base: char) -> Self {
        OnBase { base, marks: [0; 4], count: 0 }
    }

    /// Whether `m` may go on the character: under its cap, and not a mark it already carries (the
    /// same mark again, one its precomposed form holds, a dot over a soft-dotted letter).
    fn takes(&self, m: char) -> bool {
        let n = canonical(m);
        let carried = CARRIES.binary_search(&(u32::from(self.base), n)).is_ok();
        let dotted = n == 0x307 && within(&SOFT_DOTTED, self.base);
        self.count < max_marks(self.base) && !carried && !dotted && !self.marks.iter().take(self.count).any(|&k| k == n)
    }

    fn add(&mut self, m: char) {
        if let Some(slot) = self.marks.get_mut(self.count) {
            *slot = canonical(m);
            self.count = self.count.saturating_add(1);
        }
    }
}

/// Whether `c` is on the allowlist: it draws on its own or, as a combining mark, on the character
/// before it.
pub fn draws(c: char) -> bool {
    matches!(kind(c), Kind::Base | Kind::Mark)
}

/// The words an agent asks to put in place of `replaced`, as they will be written: only what is
/// on the allowlist (see the module's notes), combining marks only on a character kept before
/// them and only those it takes ([`max_marks`], none it already carries), every run of white
/// space one plain space, and a space at either end only where `replaced` has white space at that
/// end too (words that are one space alone, only where it has white space at both).
///
/// So the words never begin or end with a space the words they replace didn't have there: a
/// space is never added beside the text around them, and two words of it are never joined or
/// parted other than as the words themselves say inside. Cleaning what is clean changes nothing
/// (`correction_text(correction_text(t, r), r) == correction_text(t, r)`), it reads `text` once,
/// and it never panics. It doesn't normalise: the engine puts the result in NFC.
pub fn correction_text(text: &str, replaced: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // The character written last and its marks; `None` when there is none for a mark to sit on.
    let mut on: Option<OnBase> = None;
    // White space waits for the next character that draws: one space, only between two.
    let mut space = false;
    for c in text.chars() {
        match kind(c) {
            Kind::Base => {
                if std::mem::take(&mut space) {
                    out.push(' ');
                }
                out.push(c);
                on = Some(OnBase::new(c));
            }
            Kind::Mark => {
                if let Some(base) = on.as_mut()
                    && base.takes(c)
                {
                    out.push(c);
                    base.add(c);
                }
            }
            Kind::Space => {
                space = true;
                on = None;
            }
            Kind::Gone => {}
        }
    }
    let lead = replaced.starts_with(char::is_whitespace);
    let trail = replaced.ends_with(char::is_whitespace);
    if out.is_empty() {
        return if space && lead && trail { " ".to_string() } else { String::new() };
    }
    if space && trail {
        out.push(' ');
    }
    if !lead && let Some(rest) = out.strip_prefix(' ') {
        return rest.to_string();
    }
    out
}

/// Whether `text` shows exactly as it is written: every character is on the allowlist, every
/// combining mark sits on a character before it that takes it (as [`correction_text`] keeps
/// them), and the only white space is the plain space (any number of them: no other space, no
/// tab, no line or paragraph break). Words that are so are shown as they are; words that aren't
/// would hide something of what they are.
pub fn draws_as_written(text: &str) -> bool {
    written(text, false)
}

/// [`draws_as_written`] for words already in the text that a correction would replace, where one
/// more thing is shown as it is: U+FE0F VARIATION SELECTOR-16 right after a symbol that is drawn as
/// text unless the selector asks for colour (`Emoji` and not `Emoji_Presentation`, Unicode 17.0.0,
/// less the digits, `#` and `*`), such as ☎️, ✔️ or ❤️, which draws as the symbol it follows.
/// Nothing else that draws nothing is: not after a digit, a letter, or an emoji already drawn in
/// colour.
pub fn draws_as_written_with_emoji_style(text: &str) -> bool {
    written(text, true)
}

fn written(text: &str, emoji_style: bool) -> bool {
    let mut on: Option<OnBase> = None;
    let mut last: Option<char> = None;
    for c in text.chars() {
        let previous = last.replace(c);
        if emoji_style && c == '\u{fe0f}' && previous.is_some_and(|p| within(&EMOJI, p)) {
            continue;
        }
        match kind(c) {
            Kind::Base => on = Some(OnBase::new(c)),
            Kind::Mark => match on.as_mut() {
                Some(base) if base.takes(c) => base.add(c),
                _ => return false,
            },
            Kind::Space if c == ' ' => on = None,
            Kind::Space | Kind::Gone => return false,
        }
    }
    true
}

/// Which way a character runs (its Bidi_Class, Unicode 16.0.0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// L, EN: Latin letters and European digits.
    LeftToRight,
    /// R, AL, AN: Hebrew and Arabic letters and punctuation, Arabic digits.
    RightToLeft,
    /// ES, ET, CS, NSM, ON, WS: takes the direction of the text round it.
    Neutral,
    /// B, S, BN and the embedding, override and isolate controls: no character that draws is
    /// such.
    Other,
}

/// The direction of `c` ([`Direction`]).
pub fn direction(c: char) -> Direction {
    match find(&DIRECTION, c) {
        Some(0 | 1) => Direction::LeftToRight,
        Some(2..=4) => Direction::RightToLeft,
        Some(_) => Direction::Other,
        None => Direction::Neutral,
    }
}

/// A character's Bidi_Class (Unicode 16.0.0), as finely as the direction rules judge it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BidiClass {
    /// L: a left-to-right letter.
    L,
    /// EN: a European digit.
    EN,
    /// R: a right-to-left letter (Hebrew and the like).
    R,
    /// AL: an Arabic letter.
    AL,
    /// AN: an Arabic digit.
    AN,
    /// ES, ET, CS, NSM, ON, WS: no direction of its own.
    Neutral,
    /// B, S, BN and the embedding, override and isolate controls.
    Other,
}

/// The Bidi_Class of `c` ([`BidiClass`]).
pub fn bidi_class(c: char) -> BidiClass {
    match find(&DIRECTION, c) {
        Some(0) => BidiClass::L,
        Some(1) => BidiClass::EN,
        Some(2) => BidiClass::R,
        Some(3) => BidiClass::AL,
        Some(4) => BidiClass::AN,
        Some(_) => BidiClass::Other,
        None => BidiClass::Neutral,
    }
}

/// Whether `c` is a combining mark that draws (on the character before it).
pub fn is_mark(c: char) -> bool {
    kind(c) == Kind::Mark
}

/// A script for the look-alike check beyond Unicode's: letters and digits drawn in another style
/// of a script (full-width, mathematical, letterlike, the Roman numerals) count as a script of
/// their own, so that they don't pass among the plain letters they look like.
pub(crate) fn style(c: char) -> Option<u8> {
    match u32::from(c) {
        0xFF21..=0xFF3A | 0xFF41..=0xFF5A => Some(200),
        0x1D400..=0x1D7FF => Some(201),
        0x2100..=0x214F if c.is_alphabetic() => Some(202),
        0x2150..=0x218F if c.is_alphanumeric() => Some(203),
        _ => None,
    }
}

/// The run of ten decimal digits `c` is one of (its zero), when it is a digit that draws.
pub(crate) fn digit_family(c: char) -> Option<u32> {
    let n = u32::from(c);
    let i = DIGIT_ZEROS.partition_point(|&z| z <= n);
    i.checked_sub(1).and_then(|j| DIGIT_ZEROS.get(j)).copied().filter(|&z| n <= z.saturating_add(9))
}

/// Whether `unit`, a whole whitespace-separated token of a paragraph as it stands (the gate passes
/// every whitespace-separated token of the paragraph a correction would leave, and of the one it
/// changes: invariant R, never the words put in alone), mixes scripts: its letters, marks and
/// digits come from more than one script (Unicode's Script, 17.0.0; Common and Inherited aside;
/// Common-script decimal digits — ASCII, full-width, segmented, outlined and any other Common
/// `GC=Nd` run — count as Latin when the token holds a letter; full-width, mathematical and
/// letterlike letters and the Roman numerals of Number Forms each a script of their own), or its
/// digits from more than one run of ten. Not mixed: the sets Unicode Technical Standard #39 counts
/// as highly restrictive (Latin with Han and Hiragana and Katakana, with Han and Bopomofo, with
/// Han and Hangul). One exception, which no Latin letter looks like: a standalone token (after
/// trimming outer sentence/bracket punctuation) that is, whole, a number in ASCII digits (with an
/// optional decimal `.` flanked by ASCII digits) followed by Ω (U+03A9) or π (U+03C0), with at
/// most one SI prefix letter (`k`, `M`, `G`, `T`, `m`, `n`, `p`, `f`) between, or by μ (U+03BC)
/// and one unit letter (`m`, `s`, `g`, `l`, `L`, `A`, `V`, `W`, `F`, `H`, `C`, `J`, `K`): `10Ω`,
/// `4.7kΩ`, `2π`, `5μm`, `10Ω.`, `(5μm)`; or two such joined by one en dash or one hyphen-minus, a
/// range (`10Ω–20Ω`, `10–20Ω`, `10-20Ω`); or a quantity, one slash and a unit letter or bare
/// ASCII number, a ratio (`5μm/s`, `2π/3`). A range ends in a quantity; a ratio begins with one.
/// Never a letter inside another word (`D639π9`, `831μo`), never μ alone (`62μ`), never attached
/// via hyphen/underscore (`foo-10Ω`, `5μm-thick`) or inside an address ([`is_address`]). The micro
/// sign µ (U+00B5) is Common.
pub fn mixed_script(unit: &str) -> bool {
    let chars: Vec<char> = unit.chars().collect();
    let address = is_address(unit);
    if !address && number_and_unit(&chars) {
        return false;
    }
    let has_letter = chars.iter().any(|c| c.is_alphabetic());
    let mut scripts: Vec<u8> = Vec::new();
    let mut digits: Option<u32> = None;
    for &c in &chars {
        let family = digit_family(c);
        if let Some(f) = family {
            if digits.is_some_and(|d| d != f) {
                return true;
            }
            digits = Some(f);
        }
        let s = style(c).or_else(|| script(c)).or_else(|| (family.is_some() && has_letter).then_some(LATIN));
        if let Some(s) = s
            && !scripts.contains(&s)
        {
            scripts.push(s);
        }
    }
    let within_set = |set: &[u8]| scripts.iter().all(|s| set.contains(s));
    scripts.len() > 1 && !within_set(&[LATIN, HAN, HIRAGANA, KATAKANA]) && !within_set(&[LATIN, HAN, BOPOMOFO]) && !within_set(&[LATIN, HAN, HANGUL])
}

/// Outer opening bracket or quotation punctuation allowed around a standalone Greek unit token.
fn is_unit_open(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '"' | '\'' | '\u{2018}' | '\u{2019}' | '\u{201c}' | '\u{201d}' | '\u{00ab}')
}

/// Outer closing bracket, quotation or sentence punctuation allowed around a standalone Greek unit token.
fn is_unit_close(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '"' | '\'' | '\u{2018}' | '\u{2019}' | '\u{201c}' | '\u{201d}' | '\u{00bb}' | '.' | ',' | ';' | ':' | '!' | '?')
}

/// Whether the token is, whole (after trimming outer sentence/bracket punctuation), a pure number
/// and Greek unit ([`quantity`]), or a range or a ratio of such ([`range_or_ratio`]):
/// [`mixed_script`]'s one exception. Never matches tokens containing `@`, `=`, leading or internal
/// `:`, letter-adjacent `.`, or attached words/hyphens/underscores (`foo-10Ω`, `data:text/plain,10Ω`).
fn number_and_unit(chars: &[char]) -> bool {
    let start = chars.iter().take_while(|&&c| is_unit_open(c)).count();
    let end_trim = chars.iter().rev().take_while(|&&c| is_unit_close(c)).count();
    let Some(end) = chars.len().checked_sub(end_trim) else { return false };
    let Some(core) = chars.get(start..end) else { return false };
    quantity(core) || range_or_ratio(core)
}

/// A number and its Greek unit, and nothing else: ASCII digits (with an optional decimal `.`
/// flanked by ASCII digits), then Ω or π with at most one SI prefix letter before it, or μ and one
/// unit letter.
fn quantity(core: &[char]) -> bool {
    let lead = core.iter().take_while(|c| c.is_ascii_digit()).count();
    if lead == 0 {
        return false;
    }
    let after_lead = core.get(lead..).unwrap_or(&[]);
    let rest = if after_lead.first() == Some(&'.') {
        let after_dot = after_lead.get(1..).unwrap_or(&[]);
        let frac = after_dot.iter().take_while(|c| c.is_ascii_digit()).count();
        if frac == 0 {
            return false;
        }
        after_dot.get(frac..).unwrap_or(&[])
    } else {
        after_lead
    };
    matches!(
        rest,
        ['\u{3a9}' | '\u{3c0}']
            | ['k' | 'M' | 'G' | 'T' | 'm' | 'n' | 'p' | 'f', '\u{3a9}' | '\u{3c0}']
            | ['\u{3bc}', 'm' | 's' | 'g' | 'l' | 'L' | 'A' | 'V' | 'W' | 'F' | 'H' | 'C' | 'J' | 'K']
    )
}

/// A range or a ratio of numbers with Greek units, and nothing else: the token holds exactly one
/// of `–` (U+2013), `-` and `/`; with a dash, a [`quantity`] on each side of it (`10Ω–20Ω`,
/// `4.7kΩ-5.6kΩ`); with the slash, a [`quantity`] before it and exactly one unit letter after it
/// (`5μm/s`, `10Ω/m`). Round ten also permits a bare ASCII number before a range sign
/// (`10–20Ω`, `10-20Ω`) or after a ratio slash (`2π/3`), never the reverse. No third part or other sign.
fn range_or_ratio(core: &[char]) -> bool {
    let mut signs = core.iter().enumerate().filter(|&(_, &c)| matches!(c, '\u{2013}' | '-' | '/'));
    let (Some((at, &sign)), None) = (signs.next(), signs.next()) else { return false };
    let (Some(left), Some(right)) = (core.get(..at), core.get(at.saturating_add(1)..)) else { return false };
    let unit_letter = matches!(right, ['m' | 's' | 'g' | 'l' | 'L' | 'A' | 'V' | 'W' | 'F' | 'H' | 'C' | 'J' | 'K']);
    if sign == '/' { quantity(left) && (unit_letter || bare_number(right)) } else { (quantity(left) || bare_number(left)) && quantity(right) }
}

/// The permitted bare side: ASCII digits, with at most one decimal point flanked by digits.
fn bare_number(core: &[char]) -> bool {
    let lead = core.iter().take_while(|c| c.is_ascii_digit()).count();
    if lead == 0 {
        return false;
    }
    let rest = core.get(lead..).unwrap_or(&[]);
    rest.is_empty() || (rest.first() == Some(&'.') && rest.len() > 1 && rest.get(1..).is_some_and(|s| s.iter().all(char::is_ascii_digit)))
}

#[path = "separators.rs"]
mod separators;

/// Whether `c` is a dot of an address: `.` or a character NFKC or UTS #46 maps to it (ICU 78.3,
/// generated by `separators.py`: `。`, `．`, `｡`, `﹒`, `․`; round seventeen, CORE16-RENEW-SEC F2).
pub(crate) fn address_dot(c: char) -> bool {
    separators::DOTS.binary_search(&u32::from(c)).is_ok()
}

/// Whether `c` is an at sign of an address: `@` or a character NFKC or UTS #46 maps to it (`＠`, `﹫`).
pub(crate) fn address_at(c: char) -> bool {
    separators::ATS.binary_search(&u32::from(c)).is_ok()
}

/// Whether `token`, a run of a paragraph without white space, is an address (an e-mail or web
/// address, a domain, or a URI with an RFC 3986 scheme): it holds `://`, a URI scheme prefix
/// (`ALPHA *(ALPHA / DIGIT / "+" / "-" / ".") ":"` of length >= 2, optionally after `=`) followed
/// by a non-space character, `@`, or a `.` with a letter or digit on both sides and a letter on at
/// least one (`example.org`, `www.5µs.example`, `http://127.0.0.1/pay`, `http://localhost/pay`,
/// `https://[::1]/a`, `data:text/plain,pay`, `href=mailto:pay`; not `4.7kΩ`, not `end.`, not
/// `12:30`, not `tel:`). The full stops UTS #46 maps to `.` in a host name (U+3002 `。`, U+FF0E `．`,
/// U+FF61 `｡`, U+FE52 `﹒`) and the other characters NFKC maps to `.` (U+2024 `․`;
/// generated, round seventeen, CORE16-RENEW-SEC F2) count as `.` and the full-width and small `＠`/`﹫` as `@` (round fifteen,
/// CORE14-RENEW-SEC F2: `paypaㅣ。com`, `www。app丨e。com`). Used to refuse, and to withhold cleaning
/// the owner did not licence; never to licence it.
///
/// ```
/// use mailcraft_names::is_address;
/// assert!(is_address("example.org") && is_address("paypa\u{3163}\u{3002}com") && is_address("bill\u{ff20}example"));
/// assert!(!is_address("end.") && !is_address("\u{6771}\u{4eac}\u{3002}") && !is_address("4.7k\u{3a9}"));
/// // Round seventeen: every dot NFKC or UTS #46 maps to `.` (`separators.py`), U+2024 among them.
/// assert!(is_address("paypa\u{4e28}\u{2024}com"));
/// ```
pub fn is_address(token: &str) -> bool {
    if has_uri_scheme(token) {
        return true;
    }
    let letter_like = |c: char| c.is_alphabetic() || crate::lookalike_refusal::cjk_radical_or_stroke(c) || crate::lookalike_refusal::symbol_twin(c);
    let label = |c: char| c.is_alphanumeric() || letter_like(c);
    let chars: Vec<char> = token.chars().collect();
    chars.iter().enumerate().any(|(i, &c)| {
        let before = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
        let after = chars.get(i.saturating_add(1)).copied();
        address_at(c)
            || (address_dot(c)
                && before.is_some_and(label)
                && after.is_some_and(label)
                && (before.is_some_and(letter_like) || after.is_some_and(letter_like)))
    })
}

/// Whether `token` holds a URI authority separator (`://`) or an RFC 3986 scheme prefix
/// (`ALPHA *(ALPHA / DIGIT / "+" / "-" / ".") ":"` of length >= 2, optionally preceded by `=`)
/// followed by non-whitespace text. The scheme is looked for at the start of the token, after its
/// last `=`, and after a first `=` that comes before any `:` (an attribute's name): an `=` further
/// in, in a query, a parameter or base64 padding, hides no scheme (`mailto:alice?subject=hi`,
/// `href=data:text/plain;charset=utf-8,pay`).
fn has_uri_scheme(token: &str) -> bool {
    if token.contains("://") {
        return true;
    }
    let after_last = token.rsplit_once('=').map_or(token, |(_, rhs)| rhs);
    let after_name = token.split_once('=').filter(|(name, _)| !name.contains(':')).map_or(token, |(_, rhs)| rhs);
    scheme_starts(token) || scheme_starts(after_last) || scheme_starts(after_name)
}

/// Whether `candidate`, after any punctuation before it, starts with an RFC 3986 scheme and its
/// `:`, with something after.
fn scheme_starts(candidate: &str) -> bool {
    let trimmed = candidate.trim_start_matches(|c: char| !c.is_alphanumeric());
    let Some((scheme, rest)) = trimmed.split_once(':') else { return false };
    !rest.is_empty()
        && !rest.starts_with(char::is_whitespace)
        && scheme.len() >= 2
        && scheme.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}
