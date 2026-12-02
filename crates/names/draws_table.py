#!/usr/bin/env python3
# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Makes crates/names/src/draws_table.rs, the tables of `mailcraft_names::draws`:

    python3 crates/names/draws_table.py > crates/names/src/draws_table.rs

It runs only on Python 3.14 (whose unicodedata is Unicode 16.0.0) and Perl 5.44 (whose Unicode::UCD
is 17.0.0): it checks both versions and stops on any other, because another version makes other
tables; to move, change PY_UCD and PERL_UCD and review the test totals.

The data is the Unicode Character Database (Unicode License v3): General_Category, Bidi_Class,
canonical decompositions and digit values of Unicode 16.0.0 from Python's `unicodedata` (Python
3.14), and Script, Emoji and Soft_Dotted of Unicode 17.0.0 from Perl's `Unicode::UCD` (Perl
5.44), both of which ship that data. The versions are checked; to move to another version,
change them here and look at what `cargo test -p mailcraft-engine --test proof_clean` says.
Default_Ignorable_Code_Point is written out below from DerivedCoreProperties.txt (unchanged
from 16.0.0 to 17.0.0). Writes Rust to stdout and a summary, with the review list of blank and
invisible names, to stderr."""
import subprocess
import sys
import unicodedata

PY_UCD, PERL_UCD = '16.0.0', '17.0.0'
assert unicodedata.unidata_version == PY_UCD, unicodedata.unidata_version

# Default_Ignorable_Code_Point, DerivedCoreProperties.txt.
DI = [(0x00AD, 0x00AD), (0x034F, 0x034F), (0x061C, 0x061C), (0x115F, 0x1160), (0x17B4, 0x17B5), (0x180B, 0x180F), (0x200B, 0x200F), (0x202A, 0x202E),
      (0x2060, 0x206F), (0x3164, 0x3164), (0xFE00, 0xFE0F), (0xFEFF, 0xFEFF), (0xFFA0, 0xFFA0), (0xFFF0, 0xFFF8), (0x1BCA0, 0x1BCA3), (0x1D173, 0x1D17A),
      (0xE0000, 0xE0FFF)]
# Symbols and letters that draw a blank or stand in for something that isn't text (keep in step
# with `BLANK_OR_PLACEHOLDER` in draws.rs).
BLANK = {0xFFFC: 'OBJECT REPLACEMENT CHARACTER', 0xFFFD: 'REPLACEMENT CHARACTER', 0x2800: 'BRAILLE PATTERN BLANK',
         0x1D159: 'MUSICAL SYMBOL NULL NOTEHEAD', 0x16FE4: 'KHITAN SMALL SCRIPT FILLER', 0x13441: 'EGYPTIAN HIEROGLYPH FULL BLANK',
         0x13442: 'EGYPTIAN HIEROGLYPH HALF BLANK',
         # From the review list below: fillers whose job is to take up room; whether a font gives
         # them ink varies, so they go (same pixels or none: never kept).
         0x303F: 'IDEOGRAPHIC HALF FILL SPACE', 0xA8F9: 'DEVANAGARI GAP FILLER', 0x10AF6: 'MANICHAEAN PUNCTUATION LINE FILLER',
         0x1144E: 'NEWA GAP FILLER', 0x11945: 'DIVES AKURU GAP FILLER', 0x11C44: 'BHAIKSUKI GAP FILLER-1', 0x11C45: 'BHAIKSUKI GAP FILLER-2',
         0x11F48: 'KAWI PUNCTUATION SPACE FILLER', 0x1DA7F: 'SIGNWRITING LOCATION-WALLPLANE SPACE', 0x1DA80: 'SIGNWRITING LOCATION-FLOORPLANE SPACE'}
for c, n in BLANK.items():
    assert unicodedata.name(chr(c)) == n, (hex(c), unicodedata.name(chr(c), '?'))

PERL = r'''
use Unicode::UCD qw(prop_invmap prop_invlist);
print "V\t", Unicode::UCD::UnicodeVersion(), "\n";
my ($l, $m) = prop_invmap("Script");
for my $i (0 .. $#$l) { print "S\t$$l[$i]\t$$m[$i]\n"; }
for my $p ("Emoji", "Emoji_Presentation", "Soft_Dotted") { my @l = prop_invlist($p); print "$p\t@l\n"; }
'''
out = subprocess.run(['perl', '-e', PERL], capture_output=True, text=True, check=True).stdout.splitlines()
assert out[0] == f'V\t{PERL_UCD}', out[0]
script_starts = [(int(a), b) for t, a, b in (l.split('\t') for l in out if l.startswith('S\t'))]


def inv(name):
    line = next(l for l in out if l.startswith(name + '\t'))
    v = [int(x) for x in line.split('\t')[1].split()]
    return [(v[i], (v[i + 1] if i + 1 < len(v) else 0x110000) - 1) for i in range(0, len(v), 2)]


EMOJI_ALL, EMOJI_PRES, SOFT_DOTTED = inv('Emoji'), inv('Emoji_Presentation'), inv('Soft_Dotted')
# The characters U+FE0F may follow in the words a correction replaces: Emoji but not
# Emoji_Presentation (a symbol drawn as text unless the selector asks for colour), less the digits,
# `#` and `*` (keycap bases, drawn as themselves).
_pres = set(c for a, b in EMOJI_PRES for c in range(a, b + 1))
_style = sorted(c for a, b in EMOJI_ALL for c in range(a, b + 1) if c not in _pres and not (0x30 <= c <= 0x39 or c in (0x23, 0x2A)))
EMOJI = []
for c in _style:
    if EMOJI and EMOJI[-1][1] == c - 1:
        EMOJI[-1] = (EMOJI[-1][0], c)
    else:
        EMOJI.append((c, c))
script = [None] * 0x110000
for i, (a, name) in enumerate(script_starts):
    b = script_starts[i + 1][0] if i + 1 < len(script_starts) else 0x110000
    for c in range(a, b):
        script[c] = name


def di(c):
    return any(a <= c <= b for a, b in DI)


def kind(c):
    """B: a base that draws; M: a mark; None: not kept."""
    if 0xD800 <= c <= 0xDFFF or di(c) or c in BLANK:
        return None
    g = unicodedata.category(chr(c))
    return 'B' if g[0] in 'LNPS' else 'M' if g[0] == 'M' else None


def ranges(f, lo=0, hi=0x110000):
    out, last = [], None
    for c in range(lo, hi):
        v = f(c)
        if v is None:
            last = None
            continue
        if out and last == v and out[-1][1] == c - 1:
            out[-1][1] = c
        else:
            out.append([c, c, v])
        last = v
    return out


KEPT = [kind(c) for c in range(0x110000)]
draws = ranges(lambda c: KEPT[c])
# Bidi_Class: 0 L, 1 EN, 2 R, 3 AL, 4 AN, 5 any class the rules don't judge (B, S, BN and the
# embedding, override and isolate controls); the neutral classes (ES, ET, CS, NSM, ON, WS, and none
# for an unassigned code point) aren't listed.
DIR = {'L': 0, 'EN': 1, 'R': 2, 'AL': 3, 'AN': 4, 'B': 5, 'S': 5, 'BN': 5, 'LRE': 5, 'LRO': 5, 'RLE': 5, 'RLO': 5, 'PDF': 5, 'LRI': 5, 'RLI': 5, 'FSI': 5,
       'PDI': 5}
NEUTRAL = {'ES', 'ET', 'CS', 'NSM', 'ON', 'WS', ''}
bidi = [unicodedata.bidirectional(chr(c)) if not 0xD800 <= c <= 0xDFFF else '' for c in range(0x110000)]
assert all(b in DIR or b in NEUTRAL for b in bidi)
direction = ranges(lambda c: DIR.get(bidi[c]))
kept_other = [hex(c) for c in range(0x110000) if KEPT[c] and DIR.get(bidi[c]) == 5]
assert not kept_other, kept_other[:10]
# Script of the kept characters, Common, Inherited and Unknown left out.
ASIDE = {'Common', 'Inherited', 'Unknown'}
names = sorted({script[c] for c in range(0x110000) if KEPT[c] and script[c] not in ASIDE})
sid = {n: i for i, n in enumerate(names)}
scripts = ranges(lambda c: sid[script[c]] if KEPT[c] and script[c] not in ASIDE else None)
# Zeros of the kept decimal digits (the digit `c` is of the family `c - value`).
zeros = sorted({c - unicodedata.digit(chr(c)) for c in range(0x110000) if KEPT[c] and unicodedata.category(chr(c)) == 'Nd'})
for z in zeros:
    assert all(unicodedata.digit(chr(z + i), None) == i for i in range(10)), hex(z)


def nfd(c):
    return unicodedata.normalize('NFD', chr(c))


# A mark whose canonical decomposition is another mark (or begins with one): the mark it stands
# for, so that U+0341 and U+0301 count as the same.
canon = [(c, ord(nfd(c)[0])) for c in range(0x110000) if KEPT[c] == 'M' and nfd(c) != chr(c) and KEPT[ord(nfd(c)[0])] == 'M']
# The marks a precomposed character already carries (its canonical decomposition, as the marks
# stand for themselves).
carries = sorted({(c, ord(m)) for c in range(0x110000) if KEPT[c] == 'B' and len(nfd(c)) > 1 for m in nfd(c)[1:] if KEPT[ord(m)] == 'M'})
# Review list: kept characters whose name says they draw a blank or nothing.
WORDS = ('BLANK', 'FILLER', 'NULL', 'INVISIBLE', 'SPACE', 'EMPTY', 'VOID', 'ZERO WIDTH', 'NOTHING')
review = [(hex(c), unicodedata.name(chr(c), '?')) for c in range(0x110000) if KEPT[c] and any(w in unicodedata.name(chr(c), '') for w in WORDS)
          and 'MATHEMATICAL MONOSPACE' not in unicodedata.name(chr(c), '')]


def table(name, doc, rows, ty, fmt):
    lines = [f'/// {d}' for d in doc] + ['#[rustfmt::skip]', f'pub(crate) const {name}: [{ty}; {len(rows)}] = [']
    line = '   '
    for r in rows:
        item = ' ' + fmt(r) + ','
        if len(line) + len(item) > 148:
            lines.append(line)
            line = '   '
        line += item
    lines.append(line)
    lines.append('];')
    return '\n'.join(lines)


print(f'''// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tables of what draws (`super`), restated from the Unicode Character Database (Unicode
//! License v3): General_Category, Bidi_Class, canonical decompositions and digit values of
//! Unicode {PY_UCD}; Script, Emoji and Soft_Dotted of Unicode {PERL_UCD}. Made by
//! `python3 crates/names/draws_table.py > crates/names/src/draws_table.rs` (Python 3.14 and Perl 5.44,
//! whose Unicode data these are; the generator stops on others); not edited by hand.
''')
print(table('DRAWS', ['What draws: every code point of general category L, N, P or S (a base) or M (a mark), less the', 'default-ignorable code points and the blank or placeholder characters. `(first, last, is_mark)`.'],
            draws, '(u32, u32, bool)', lambda r: f'(0x{r[0]:X}, 0x{r[1]:X}, {"true" if r[2] == "M" else "false"})'))
print(table('DIRECTION', ['Bidi_Class: 0 L, 1 EN, 2 R, 3 AL, 4 AN, 5 a class no rule here judges (B, S, BN, the embedding,', 'override and isolate controls). Neutral classes are not listed.'],
            direction, '(u32, u32, u8)', lambda r: f'(0x{r[0]:X}, 0x{r[1]:X}, {r[2]})'))
print(table('SCRIPT_NAMES', ['The scripts of [`SCRIPTS`], by number (Unicode\'s long names).'], names, '&str', lambda n: f'"{n}"'))
for n in ['Latin', 'Han', 'Hiragana', 'Katakana', 'Bopomofo', 'Hangul', 'Myanmar', 'Hebrew', 'Devanagari']:
    print(f'pub(crate) const {n.upper()}: u8 = {sid[n]};')
print(table('SCRIPTS', ['Script of the characters that draw, Common and Inherited left out: `(first, last, script)`.'], scripts, '(u32, u32, u8)',
            lambda r: f'(0x{r[0]:X}, 0x{r[1]:X}, {r[2]})'))
print(table('DIGIT_ZEROS', ['The zero of each run of ten decimal digits that draw.'], zeros, 'u32', lambda z: f'0x{z:X}'))
print(table('EMOJI', ['Emoji but not Emoji_Presentation, less the digits, `#` and `*`: the symbols U+FE0F may follow in the', 'words a correction replaces (`first, last`).'], EMOJI, '(u32, u32)', lambda r: f'(0x{r[0]:X}, 0x{r[1]:X})'))
print(table('SOFT_DOTTED', ['Soft_Dotted: letters whose dot goes when an accent sits over them (`first, last`).'], SOFT_DOTTED, '(u32, u32)',
            lambda r: f'(0x{r[0]:X}, 0x{r[1]:X})'))
print(table('MARK_CANON', ['A mark whose canonical decomposition begins with another mark, and that mark: `(mark, as)`.'], canon, '(u32, u32)',
            lambda r: f'(0x{r[0]:X}, 0x{r[1]:X})'))
print(table('CARRIES', ['A precomposed character and a mark it already carries: `(character, mark)`, sorted.'], carries, '(u32, u32)',
            lambda r: f'(0x{r[0]:X}, 0x{r[1]:X})'))
print(f'draws {len(draws)} ranges, bases {KEPT.count("B")}, marks {KEPT.count("M")}; direction {len(direction)}; scripts {len(scripts)} over {len(names)}; '
      f'zeros {len(zeros)}; emoji {len(EMOJI)}; soft dotted {len(SOFT_DOTTED)}; canon {len(canon)}; carries {len(carries)}', file=sys.stderr)
print('review (kept, named as blank or invisible):', review, file=sys.stderr)
