#!/usr/bin/env python3
# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Makes crates/names/src/lookalike_table.rs, the table of `mailcraft_names::lookalike`:

    python3 crates/names/lookalike_table.py > crates/names/src/lookalike_table.rs

It runs only on Python 3.14 (whose unicodedata is Unicode 16.0.0), like draws_table.py: it checks
the version and stops on any other, because another version makes another table.

Two kinds of rows, each `(code point, the ASCII letter or digit it is drawn like, kind)`:

- Kinds 1 (Cyrillic), 2 (Greek) and 3 (Coptic, Armenian, Cherokee, Lisu): the PAIRS below, a
  hand-audited list of letters drawn like an ASCII letter of the same case. Nothing is derived for
  them: a letter that is not in PAIRS is not a look-alike here, however alike a font draws it
  (α, σ, γ, β, ν, ρ, υ, г, ш, Ь, м, и, т and the like stay out). Kinds 1 and 2 are read both ways
  (an ASCII letter has at most one look-alike of each); kind 3 only toward ASCII.
- Kind 0, compatibility forms: every character of the blocks `mailcraft_names::mixed_script`
  counts as a style of its own (full-width letters, Mathematical Alphanumeric Symbols, the letters
  of Letterlike Symbols, the Roman numerals of Number Forms) and every Common-script decimal digit
  other than ASCII's (full-width, outlined, segmented, mathematical), whose compatibility
  decomposition (NFKC, Unicode 16.0.0, from Python's `unicodedata`; Unicode License v3) is exactly
  one ASCII letter of the same case or one ASCII digit. Canonical singletons (the Kelvin sign) are
  left out: NFC already writes their letter.

Writes Rust to stdout and a summary, with every pair by name, to stderr."""
import sys
import unicodedata

PY_UCD = '16.0.0'
assert unicodedata.unidata_version == PY_UCD, unicodedata.unidata_version

CYRILLIC, GREEK, OTHER, COMPAT = 1, 2, 3, 0
# (code point, ASCII, kind): the letter and the ASCII letter are one shape, in the same case.
PAIRS = [
    (0x0410, 'A', CYRILLIC), (0x0412, 'B', CYRILLIC), (0x0421, 'C', CYRILLIC), (0x0415, 'E', CYRILLIC), (0x041D, 'H', CYRILLIC),
    (0x0406, 'I', CYRILLIC), (0x0408, 'J', CYRILLIC), (0x041A, 'K', CYRILLIC), (0x041C, 'M', CYRILLIC), (0x041E, 'O', CYRILLIC),
    (0x0420, 'P', CYRILLIC), (0x0405, 'S', CYRILLIC), (0x0422, 'T', CYRILLIC), (0x0425, 'X', CYRILLIC), (0x0423, 'Y', CYRILLIC),
    (0x0430, 'a', CYRILLIC), (0x0441, 'c', CYRILLIC), (0x0435, 'e', CYRILLIC), (0x0456, 'i', CYRILLIC), (0x0458, 'j', CYRILLIC),
    (0x04CF, 'l', CYRILLIC), (0x043E, 'o', CYRILLIC), (0x0440, 'p', CYRILLIC), (0x0455, 's', CYRILLIC), (0x0445, 'x', CYRILLIC),
    (0x0443, 'y', CYRILLIC),
    (0x0391, 'A', GREEK), (0x0392, 'B', GREEK), (0x0395, 'E', GREEK), (0x0397, 'H', GREEK), (0x0399, 'I', GREEK), (0x039A, 'K', GREEK),
    (0x039C, 'M', GREEK), (0x039D, 'N', GREEK), (0x039F, 'O', GREEK), (0x03A1, 'P', GREEK), (0x03A4, 'T', GREEK), (0x03A7, 'X', GREEK),
    (0x03A5, 'Y', GREEK), (0x0396, 'Z', GREEK), (0x03BF, 'o', GREEK), (0x03F2, 'c', GREEK), (0x03F3, 'j', GREEK),
    (0x2C9E, 'O', OTHER), (0x0555, 'O', OTHER), (0x13AA, 'A', OTHER), (0xA4D0, 'B', OTHER),
]
SCRIPT_WORD = {CYRILLIC: ('CYRILLIC',), GREEK: ('GREEK',), OTHER: ('COPTIC', 'ARMENIAN', 'CHEROKEE', 'LISU')}
# The blocks of `style()` in draws.rs, and the Common-script decimal digits outside ASCII.
STYLED = [(0xFF21, 0xFF3A), (0xFF41, 0xFF5A), (0x1D400, 0x1D7FF), (0x2100, 0x214F), (0x2150, 0x218F)]
DIGITS = [(0xFF10, 0xFF19), (0x1CCF0, 0x1CCF9), (0x1FBF0, 0x1FBF9)]

rows = {}
for cp, ascii_, kind in PAIRS:
    name, cat = unicodedata.name(chr(cp)), unicodedata.category(chr(cp))
    assert name.split()[0] in SCRIPT_WORD[kind], (hex(cp), name)
    assert (cat == 'Lu' and ascii_.isupper()) or (cat == 'Ll' and ascii_.islower()) or (kind == OTHER and cat == 'Lo' and ascii_.isupper()), (hex(cp), cat)
    assert unicodedata.normalize('NFC', chr(cp)) == chr(cp) and cp not in rows, hex(cp)
    rows[cp] = (ascii_, kind)
for kind in (CYRILLIC, GREEK):
    back = [a for a, k in rows.values() if k == kind]
    assert len(back) == len(set(back)), 'an ASCII letter with two look-alikes of one script'

for first, last in STYLED + DIGITS:
    for cp in range(first, last + 1):
        c = chr(cp)
        cat = unicodedata.category(c)
        if cat not in ('Lu', 'Ll', 'Nl', 'Nd') or not unicodedata.decomposition(c).startswith('<'):
            continue
        to = unicodedata.normalize('NFKC', c)
        if len(to) != 1 or not (to.isascii() and to.isalnum()):
            continue
        small = 'SMALL' in unicodedata.name(c)
        same_case = {'Lu': to.isupper(), 'Ll': to.islower(), 'Nd': to.isdigit(), 'Nl': to.islower() if small else to.isupper()}[cat]
        if not same_case:
            continue
        assert cp not in rows, hex(cp)
        rows[cp] = (to, COMPAT)

table = sorted((cp, a, k) for cp, (a, k) in rows.items())
lines = ['/// A character and the ASCII letter or digit it is drawn like: `(character, ASCII, kind)`, sorted. Kind 1: a',
         '/// Cyrillic letter, 2: a Greek letter (both read both ways), 3: a Coptic, Armenian, Cherokee or Lisu letter,',
         '/// 0: a compatibility form (full-width, mathematical, letterlike, a Roman numeral, a Common-script digit).',
         '#[rustfmt::skip]', f'pub(crate) const LOOK_ALIKES: [(u32, u8, u8); {len(table)}] = [']
line = '   '
for cp, a, k in table:
    item = f" (0x{cp:X}, b'{a}', {k}),"
    if len(line) + len(item) > 148:
        lines.append(line)
        line = '   '
    line += item
lines.append(line)
lines.append('];')

print(f'''// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The table of look-alike letters (`super`): a hand-audited list of Cyrillic, Greek, Coptic,
//! Armenian, Cherokee and Lisu letters drawn like an ASCII letter of the same case, and the
//! compatibility forms of the ASCII letters and digits, restated from the Unicode Character
//! Database (Unicode License v3): compatibility decompositions and General_Category of Unicode
//! {PY_UCD}. Made by `python3 crates/names/lookalike_table.py > crates/names/src/lookalike_table.rs`
//! (Python 3.14, whose Unicode data this is; the generator stops on others); not edited by hand.
''')
print('\n'.join(lines))
count = {k: sum(1 for _, _, kk in table if kk == k) for k in (COMPAT, CYRILLIC, GREEK, OTHER)}
print(f'look-alikes {len(table)}: cyrillic {count[CYRILLIC]}, greek {count[GREEK]}, other scripts {count[OTHER]}, compatibility forms {count[COMPAT]}',
      file=sys.stderr)
for cp, a, k in table:
    if k != COMPAT:
        print(f'  U+{cp:04X} {unicodedata.name(chr(cp))} -> {a}', file=sys.stderr)
