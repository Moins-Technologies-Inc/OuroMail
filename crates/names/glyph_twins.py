#!/usr/bin/env python3
# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Glyph twins: the generated supplement to the look-alikes of everyday Latin letters (round
fourteen, CORE13-RENEW-SEC F1). Refusal ONLY; never a cleaning mapping.

Usage, three steps (round fifteen), after full_table.py (it reads the generated
src/confusables_reads.rs and src/confusables_data.rs to leave out what UTS #39 already covers):
  1. python3 crates/names/glyph_twins.py --shortlist <shortlist.txt>
  2. copy crates/names/glyph_raster.rs to crates/ui-egui/examples/glyph_raster.rs, run
     `cargo run --release --locked --offline -p mailcraft-ui-egui --example glyph_raster --
     <shortlist.txt> <raster.jsonl>`, and remove the copy (it is no part of any crate);
  3. python3 crates/names/glyph_twins.py <output-directory> [evidence.json] --raster <raster.jsonl>
     --raster17 <raster17.jsonl>
Round seventeen adds, between steps 1 and 3: python3 crates/names/glyph_twins.py --shortlist17
<shortlist17.txt>, and step 2 run once more on it (its output is <raster17.jsonl>).
Writes <output-directory>/glyph_twins.rs; the evidence (every candidate with its rendering numbers)
goes to evidence.json when named.

UTS #39 gives some letters no ASCII skeleton although fonts draw them exactly like an ASCII letter
(U+051A CYRILLIC CAPITAL QA is drawn as Q, U+053C ARMENIAN CAPITAL LIWN as L). This script finds
them by drawing, in the fonts MailCraft itself draws text in:
- Candidates: every letter (Alphabetic, General_Category L*, not NEUTRAL, not a joiner, no row in
  READS) of a script other than Latin, Common, Inherited and Unknown (ICU 78.3 / Unicode 17.0).
- Fonts: the window's font chains as `crates/ui-egui/src/theme.rs` builds them on a free desktop
  with no system interface font (Inter first, then egui's own faces, Source Sans 3, JetBrains Mono,
  then the system fallback faces of FALLBACK_FACES, the first found of each group), the monospace
  chain, and the chain of each message font this host has a face for (Arial, Courier New and
  Verdana: Liberation Sans, Liberation Mono, DejaVu Sans). Every face is pinned by path and
  SHA-256 below, and the drawing library by version: any other bytes stop the script (fails closed).
- Drawing: PIL (FreeType, basic layout, no shaping) at 16, 24, 48, 96 and 128 pixels, ink above
  half intensity, each glyph moved so that its ink starts at the same column, on the same baseline.
- The measure is the symmetric Hausdorff distance between the two inks: the smallest d such that
  every ink pixel of each lies within d pixels (a square of side 2d+1) of an ink pixel of the other.
  A mark the other lacks (the dot in U+A668, the tick of U+048F) or a different stroke (U+043F `п`
  against `n`) is several pixels away and grows with the size; a twin stays within one pixel.
- A candidate is a twin of an ASCII letter or digit r when, in some chain, the face that draws it
  (the first face of the chain with a glyph for it) draws it within TOLERANCE(size) = max(1,
  size // 64) pixels of r at EVERY size (one pixel up to 96 pixels, two at 128: under 1.6 % of the
  size): either r as that same face draws it (the face designed the two alike), or r as the chain
  draws it (side by side in the window). Its reading is the r with the smallest largest distance
  relative to TOLERANCE (ties: the lowest code point). Near twins (within NEAR pixels at 48 pixels)
  are listed in the evidence, not in the table: they are the owner's to decide.

Round fifteen (CORE14-RENEW-SEC F1): twins at the size the owner reads. The rule above admits only
letters of the same design; a letter that differs from an ASCII letter by a detail visible only at
large sizes reads the same at 13 and 14 points, the size of the question window and of message
text. So a second criterion, drawn by MailCraft's own text path rather than PIL:
- Shortlist (step 1, PIL, generous): every candidate whose grey ink at SHORTLIST_SIZE pixels, in a
  chain above, is within SHORTLIST_L1 of an ASCII letter or digit (same face or as the chain draws
  it; ink boxes alike), and every letter of FORCED.
- Raster (step 2): crates/names/glyph_raster.rs draws the shortlist, the ASCII letters and digits
  and U+0378 (the fallback box) through egui/epaint 0.37 (skrifa outlines, epaint's rasteriser and
  hinting) with the fonts `theme::font_definitions()` installs, in every family the app gives egui
  (the window's Proportional with Inter first, its medium, semibold and bold, Monospace, and the
  message fonts' families), at 13 and 14 points, 1 and 2 pixels per point, from the font atlas.
- Measure (step 3): the local difference of the two glyphs, the largest mean over any 3 by 3
  pixels of their grey difference |a - b| (0: the same; 1: full ink against none), the ink's left
  edges aligned (the letter moved by up to one pixel either way, the least taken), on egui's own
  baseline; a glyph drawn as the fallback box is left out, and ink boxes more than 2 pixels apart
  in top or bottom or 3 in width count as 1. A letter is a reading-size twin of the ASCII character
  r when, in one family, it is within READING_PEAK of r as that family draws r at BOTH 13 and 14
  points at 1 pixel per point (100 %). The grey L1 distance (sum of |a - b| over sum of max(a, b))
  is recorded and decides nothing: it scores a letter that differs in one place (the missing bar of
  `Λ` against `A`, the flat top of `п` against `n`) as close as a twin. READING_PEAK is calibrated,
  and checked here (the script stops otherwise): U+053C `Լ`, already a twin, passes, and the letters
  Inter draws visibly differently (U+043F `п`, U+03B4 `δ`, U+0432 `в` of `суп`, `δύο`, `вопрос`) are
  farther than it from every ASCII letter and digit in every family; it is the middle of that gap.
  The numbers at 200 % are evidence only. Han, Hangul, Bopomofo and kana are left out (judged by the
  rules for those scripts beside Latin letters and in addresses) and listed.
- glyph_twins.rs gets READING_SIZE_TWINS beside GLYPH_TWINS, one row per line; whether they are read
  is the single constant ADOPT_READING_SIZE_TWINS in lookalike_refusal.rs (the owner's choice).

Round seventeen (CORE16-RENEW-SEC F3 and F6, the owner's questions Q-F and Q-G): the same reading-size
measure, on two more sets of candidates, each against what it may be read as:
- Latin: every letter (Alphabetic, General_Category L*, not NEUTRAL, not a joiner) of the Latin
  script outside ASCII, whatever UTS #39 reads it as (`ɡ` reads `g` there, and the look-alike rules
  judge no Latin letter), against the ASCII letters and digits. Calibrated by CORE16-RENEW-SEC's
  eight letters egui draws exactly like an ASCII letter (`Ɩ ɡ ᴄ ᴏ ᴠ ᴡ ᴢ ꜱ`: each must pass) and by
  ordinary accented letters (`é ñ ł ø ß`: each must not).
- CJK: every letter of the scripts the address rule reads (Han, Hangul, Bopomofo, Hiragana,
  Katakana) and `ー`/`ｰ`, against the ASCII letters, digits and punctuation. The CJK table also holds
  every such letter whose UTS #39 skeleton (ICU 78.3 uspoof) is printable ASCII (`〇` reads `O`, `ノ`
  `/`) and the nine letters CORE16-RENEW-SEC names as drawn like ASCII or punctuation at a seam
  (CJK17_NAMED: `丨 一 ー 工 口 ロ ニ 卜 乂`; `丨` is its own skeleton and 0.26 from `|` on the raster,
  so neither measure would admit it). Each row's comment says which of the three put it there.
- Round eighteen (CORE17-RENEW-SEC F2, F3): all 1,212 Latin candidates go directly to the egui
  raster with no PIL shortlist (adds U+024C Ɍ, U+023D Ƚ); Kangxi Radicals (2F00..=2FD5), CJK
  Radicals Supplement (2E80..=2EFF) and CJK Strokes (31C0..=31E3) enter cjk17 and derive their
  twins systematically via UTS #39 skeleton / NFKC against the CJK twin set; Common/Inherited
  So/Sm/Po > 0x7F enter sym18 and emit SYMBOL_READING_TWINS (egui <= 0.17 vs ASCII alnum, or
  UTS #39 skeleton in l/I/1/|/│ or NFKC '|'), refused inside addresses only.
"""
import ctypes
import glob
import hashlib
import json
import os
import re
import sys
import unicodedata
from pathlib import Path

sys.dont_write_bytecode = True
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont, ImageStat, features  # noqa: E402
import PIL  # noqa: E402

ARGS = sys.argv[1:]


def option(name):
    """The value after `name` in the arguments, taken out of them, or None."""
    if name not in ARGS:
        return None
    i = ARGS.index(name)
    value = Path(ARGS[i + 1])
    del ARGS[i:i + 2]
    return value


SHORTLIST, RASTER = option('--shortlist'), option('--raster')
SHORTLIST17, RASTER17 = option('--shortlist17'), option('--raster17')
assert SHORTLIST or SHORTLIST17 or (RASTER and RASTER17 and ARGS), __doc__

SIZES = (16, 24, 48, 96, 128)
NEAR = 3
# Round fifteen: the reading-size criterion (see above).
SHORTLIST_SIZE, SHORTLIST_L1 = 14, 0.35
READING_SIZES = (13.0, 14.0)
READING_PEAK = 0.17
READING_NEAR = 0.25
CALIBRATION_IN = {0x53C: 'L'}
CALIBRATION_OUT = (0x43F, 0x3B4, 0x432)
# CORE14-RENEW-SEC F1's letters, its words' letters and the round-fourteen near twins are always measured.
FORCED = (0x3B4, 0x432, 0x43F, 0x48E, 0x48F, 0x53C, 0xE17, 0xE18, 0xE19, 0xE1A, 0xE21, 0xE23, 0xE25, 0xE2A, 0x10BD, 0x10CD, 0x10EB, 0x10EE,
          0x10FD, 0x1CAB, 0x1CAE, 0x1CBD, 0x2D16, 0x2D2D, 0x10300, 0x10303, 0x10313, 0x3163, 0x4E28)
CJK_SCRIPTS = ('Han', 'Hangul', 'Bopomofo', 'Hiragana', 'Katakana')


def tolerance(size):
    return max(1, size // 64)


assert PIL.__version__ == '13.0.0' and features.version('freetype2') == '2.15.0', (PIL.__version__, features.version('freetype2'))
ROOT = Path(__file__).resolve().parents[2]
CARGO = Path(os.environ.get('CARGO_HOME') or Path.home() / '.cargo')
EGUI = sorted(glob.glob(str(CARGO / 'registry/src/*/epaint_default_fonts-0.37.0/fonts')))
assert EGUI, 'epaint_default_fonts 0.37.0 not in the cargo registry'
EGUI = Path(EGUI[0])
# name: (path, sha256), every face a chain below names.
FACES = {
    'Inter': (ROOT / 'assets/fonts/Inter-Regular.ttf', '40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82'),
    'SourceSans': (ROOT / 'assets/fonts/SourceSans3-Regular.ttf', '4644c81b86ec9caaa76b634889968ed3c4f4f52f054855933acc7c2b21e53b0f'),
    'Mono': (ROOT / 'assets/fonts/JetBrainsMono-Regular.ttf', 'e6fd0d7e91550b3ed2b735d4312474362c4716edc4fc0577a0f61ed782d5aed1'),
    'Ubuntu-Light': (EGUI / 'Ubuntu-Light.ttf', '80307b8da7649aa4ee4d484b232140e3ce1ec0ca093073d3c53c8f5a5ced7a70'),
    'egui-icons': (EGUI / 'egui-icons.ttf', '122806555c73df7cef55aa1d945289ae27fbc4dbbd31abbb4204ee0cda829cc8'),
    'NotoEmoji-Regular': (EGUI / 'NotoEmoji-Regular.ttf', '415dc6290378574135b64c808dc640c1df7531973290c4970c51fdeb849cb0c5'),
    'emoji-icon-font': (EGUI / 'emoji-icon-font.ttf', 'f426bec371f484646d002717e2c555a95cd5145e635d83a48bbef83f3abf18ca'),
    'Hack': (EGUI / 'Hack-Regular.ttf', '15f55cc0c85a2988d2b4b3a8cdb5d77fdfbaf319e1bb5309d725db9818fb7125'),
    'NotoSansCJK': (Path('/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc'), 'b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a'),
    'NotoSansHebrew': (Path('/usr/share/fonts/noto/NotoSansHebrew-Regular.ttf'), 'cdefaf8efd47045f6820928eba84db5bed7557539328952b5f828315485e02ee'),
    'NotoSansArabic': (Path('/usr/share/fonts/noto/NotoSansArabic-Regular.ttf'), 'bdff3e5659d67e67def05b33f749683b9376ae819d65d3dd62ac4640b3aaef48'),
    'NotoSansThai': (Path('/usr/share/fonts/noto/NotoSansThai-Regular.ttf'), '61cf814eec46b294d6ea4401ac295d0cecd5207bd2331dcc5a15e7301d30ee44'),
    'NotoSansDevanagari': (Path('/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf'), '4e3c66638958c3e2ab5d37f47a8deb89fffeb7be9985c665a519bbc7ba762313'),
    'NotoSansGeorgian': (Path('/usr/share/fonts/noto/NotoSansGeorgian-Regular.ttf'), 'd3e33254b09e7bb2c5cf0f17e554b80462056c5a107097f258d495168c3a9346'),
    'DejaVuSans': (Path('/usr/share/fonts/TTF/DejaVuSans.ttf'), '6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c'),
    'LiberationSans': (Path('/usr/share/fonts/liberation/LiberationSans-Regular.ttf'), 'baccc64becc3eb7d104b7c84d99f5314a0a1f896e2b3ea6c2f22fc08d2003bee'),
    'LiberationMono': (Path('/usr/share/fonts/liberation/LiberationMono-Regular.ttf'), '47ed5b5fcfe6b3c9228937b05de9c769f5fa55b777d539af0f65172f0a24c90b'),
}
FALLBACKS = ['NotoSansCJK', 'NotoSansHebrew', 'NotoSansArabic', 'NotoSansThai', 'NotoSansDevanagari', 'NotoSansGeorgian', 'DejaVuSans']
EGUI_PROPORTIONAL = ['Ubuntu-Light', 'egui-icons', 'NotoEmoji-Regular', 'emoji-icon-font']
PROPORTIONAL = ['Inter'] + EGUI_PROPORTIONAL + ['SourceSans', 'Mono']
CHAINS = {
    'window': PROPORTIONAL + FALLBACKS,
    'monospace': ['Mono', 'Hack', 'Ubuntu-Light', 'egui-icons', 'NotoEmoji-Regular', 'emoji-icon-font'] + FALLBACKS,
    'message Arial': ['LiberationSans'] + PROPORTIONAL + FALLBACKS,
    'message Courier New': ['LiberationMono', 'Mono'] + PROPORTIONAL + FALLBACKS,
    'message Verdana': ['DejaVuSans'] + PROPORTIONAL + FALLBACKS[:-1],
}
for name, (path, want) in FACES.items():
    got = hashlib.sha256(path.read_bytes()).hexdigest()
    assert got == want, (name, str(path), got)

# ICU 78.3 / Unicode 17.0, as full_table.py.
C = ctypes.CDLL('/usr/lib/libicuuc.so.78.3')
icu = lambda name: getattr(C, name + '_78')
uv = (ctypes.c_uint8 * 4)()
icu('u_getUnicodeVersion')(uv)
assert list(uv) == [17, 0, 0, 0], list(uv)
gs = icu('uscript_getScript'); gs.argtypes = [ctypes.c_int32, ctypes.POINTER(ctypes.c_int)]
gn = icu('uscript_getName'); gn.restype = ctypes.c_char_p; gn.argtypes = [ctypes.c_int]
ct = icu('u_charType'); ct.argtypes = [ctypes.c_int32]; ct.restype = ctypes.c_int8
alpha = icu('u_hasBinaryProperty'); alpha.argtypes = [ctypes.c_int32, ctypes.c_int]; alpha.restype = ctypes.c_int8
CATS = 'Cn Lu Ll Lt Lm Lo Mn Me Mc Nd Nl No Zs Zl Zp Cc Cf Co Cs Pd Ps Pe Pc Po Sm Sc Sk So Pi Pf'.split()


def script(cp):
    err = ctypes.c_int(0)
    return gn(gs(cp, ctypes.byref(err))).decode()


# FreeType for what each face has a glyph for (its Unicode character map).
FT = ctypes.CDLL('libfreetype.so.6')
FT.FT_New_Face.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_long, ctypes.POINTER(ctypes.c_void_p)]
FT.FT_Get_Char_Index.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
FT.FT_Get_Char_Index.restype = ctypes.c_uint
ftlib = ctypes.c_void_p()
assert FT.FT_Init_FreeType(ctypes.byref(ftlib)) == 0
ftfaces = {}
for name, (path, _) in FACES.items():
    face = ctypes.c_void_p()
    assert FT.FT_New_Face(ftlib, str(path).encode(), 0, ctypes.byref(face)) == 0, name
    ftfaces[name] = face


def has(face, ch):
    return FT.FT_Get_Char_Index(ftfaces[face], ord(ch)) != 0


src = ROOT / 'crates/names/src'
reads = {int(cp, 16) for cp in re.findall(r'\(0x([0-9A-F]+), "', (src / 'confusables_reads.rs').read_text())}
data = (src / 'confusables_data.rs').read_text()


def table(name):
    body = data[data.index(f'pub(crate) const {name}'):]
    body = body[body.index('= [') + 3:body.index('];')]
    return {int(x, 16) for x in re.findall(r'0x([0-9A-F]+)', body)}


neutral, joiners = table('NEUTRAL'), table('JOINERS')
assert len(neutral) == 814 and len(reads) == 1667, (len(neutral), len(reads))
candidates = []
for cp in range(0x80, 0x110000):
    if 0xD800 <= cp < 0xE000:
        continue
    cat = CATS[ct(cp)]
    if cat[0] != 'L' or not alpha(cp, 0) or cp in reads or cp in neutral or cp in joiners:
        continue
    if script(cp) in ('Latin', 'Common', 'Inherited', 'Unknown'):
        continue
    candidates.append(cp)
REFS = [chr(c) for c in range(0x30, 0x3A)] + [chr(c) for c in range(0x41, 0x5B)] + [chr(c) for c in range(0x61, 0x7B)]
# Round seventeen's candidates (see the docstring).
PUNCT = [chr(c) for c in range(0x21, 0x7F) if not chr(c).isalnum()]
latin17 = [cp for cp in range(0x80, 0x110000) if not 0xD800 <= cp < 0xE000 and CATS[ct(cp)][0] == 'L' and alpha(cp, 0)
           and cp not in neutral and cp not in joiners and script(cp) == 'Latin']
CJK_RADICAL_RANGES = (range(0x2E80, 0x2F00), range(0x2F00, 0x2FD6), range(0x31C0, 0x31E4))
cjk18_radicals = [cp for rng in CJK_RADICAL_RANGES for cp in rng if CATS[ct(cp)] != 'Cn']
cjk17_alpha = [cp for cp in range(0x80, 0x110000) if not 0xD800 <= cp < 0xE000 and CATS[ct(cp)][0] == 'L' and alpha(cp, 0)
               and script(cp) in CJK_SCRIPTS] + [0x30FC, 0xFF70]
cjk17 = sorted(set(cjk17_alpha + cjk18_radicals))
sym18 = [cp for cp in range(0x80, 0x110000) if not 0xD800 <= cp < 0xE000 and not 0x31C0 <= cp <= 0x31E3
         and CATS[ct(cp)] in ('So', 'Sm', 'Po') and script(cp) in ('Common', 'Inherited')]
LATIN17_IN = (0x196, 0x23D, 0x24C, 0x261, 0x1D04, 0x1D0F, 0x1D20, 0x1D21, 0x1D22, 0xA731)
LATIN17_OUT = (0xE9, 0xF1, 0x142, 0xF8, 0xDF, 0x1D0D)
CJK17_OUT = (0x4EAC, 0x90FD)
CJK17_NAMED = (0x4E28, 0x4E00, 0x30FC, 0x5DE5, 0x53E3, 0x30ED, 0x30CB, 0x535C, 0x4E42)
SYM18_VERT_SKELS = ('l', 'I', '1', '|', '\u2502')

fonts, cache = {}, {}
LUT = [255 if v > 127 else 0 for v in range(256)]


def render(face, ch, size):
    key = (face, ch, size)
    if key in cache:
        return cache[key]
    if (face, size) not in fonts:
        fonts[(face, size)] = ImageFont.truetype(str(FACES[face][0]), size, index=0, layout_engine=ImageFont.Layout.BASIC)
    w, h, x0, base = size * 3, size * 2, size // 2, size * 7 // 5
    img = Image.new('L', (w, h), 0)
    ImageDraw.Draw(img).text((x0, base), ch, font=fonts[(face, size)], fill=255, anchor='ls')
    img = img.point(LUT).convert('1')
    bb = img.getbbox()
    if not bb:
        cache[key] = (None, None)
        return cache[key]
    out = Image.new('1', (w, h), 0)
    out.paste(img.crop((bb[0], 0, w, h)), (x0, 0))
    cache[key] = (out, (bb[2] - bb[0], bb[1], bb[3]))
    return cache[key]


def iou(a, b):
    inter = ImageChops.logical_and(a, b).histogram()[-1]
    union = ImageChops.logical_or(a, b).histogram()[-1]
    return inter / union if union else 0.0


def close(g1, g2):
    (w1, t1, b1), (w2, t2, b2) = g1, g2
    return abs(w1 - w2) <= max(3, 0.2 * max(w1, w2)) and abs(t1 - t2) <= 4 and abs(b1 - b2) <= 4


def within(a, b, d):
    """Whether every ink pixel of `a` lies within `d` pixels of an ink pixel of `b`."""
    grown = b if d == 0 else b.convert('L').filter(ImageFilter.MaxFilter(2 * d + 1)).convert('1')
    return ImageChops.logical_and(a, ImageChops.invert(grown)).getbbox() is None


def hausdorff(a, b, most):
    """The symmetric Hausdorff distance of two inks in pixels, or `most` + 1 when it is larger."""
    return next((d for d in range(most + 1) if within(a, b, d) and within(b, a, d)), most + 1)


def compare(fc, ch, fr, r):
    """The Hausdorff distance at each size of `ch` drawn in `fc` and `r` drawn in `fr` (and the IoU at
    48 pixels), or None when they differ already in size, or by more than NEAR pixels, at 48."""
    a, ga = render(fc, ch, 48)
    b, gb = render(fr, r, 48)
    if a is None or b is None or not close(ga, gb) or iou(a, b) < 0.5:
        return None
    first = hausdorff(a, b, NEAR)
    if first > NEAR:
        return None
    out = {'iou48': round(iou(a, b), 4), 'distance': {48: first}}
    for size in SIZES:
        if size != 48:
            x, _ = render(fc, ch, size)
            y, _ = render(fr, r, size)
            out['distance'][size] = hausdorff(x, y, 3 * tolerance(size)) if x is not None and y is not None else 99
    return out


grey_cache = {}


def grey(face, ch, size):
    """`ch` drawn in `face` at `size` pixels in grey, its ink's left edge at column 0, and its ink box
    (width, top, bottom), or None for no ink."""
    key = (face, ch, size)
    if key not in grey_cache:
        if (face, size) not in fonts:
            fonts[(face, size)] = ImageFont.truetype(str(FACES[face][0]), size, index=0, layout_engine=ImageFont.Layout.BASIC)
        w, h, x0, base = size * 3, size * 2, size // 2, size * 7 // 5
        img = Image.new('L', (w, h), 0)
        ImageDraw.Draw(img).text((x0, base), ch, font=fonts[(face, size)], fill=255, anchor='ls')
        bb = img.getbbox()
        if not bb:
            grey_cache[key] = None
        else:
            out = Image.new('L', (w, h), 0)
            out.paste(img.crop((bb[0], 0, w, h)), (0, 0))
            grey_cache[key] = (out, (bb[2] - bb[0], bb[1], bb[3]))
    return grey_cache[key]


def l1(a, b):
    """The grey L1 distance of two images: the sum of |a - b| over the sum of max(a, b)."""
    most = ImageStat.Stat(ImageChops.lighter(a, b)).sum[0]
    return ImageStat.Stat(ImageChops.difference(a, b)).sum[0] / most if most else 1.0


def alike_boxes(g1, g2):
    (w1, t1, b1), (w2, t2, b2) = g1, g2
    return abs(w1 - w2) <= max(3, 0.4 * max(w1, w2)) and abs(t1 - t2) <= 3 and abs(b1 - b2) <= 3


if SHORTLIST:
    keep = set(FORCED)
    for chain, faces in CHAINS.items():
        draws = lambda ch, faces=faces: next((f for f in faces if has(f, ch)), None)
        drawn_refs = [(r, draws(r)) for r in REFS]
        for cp in candidates:
            if cp in keep:
                continue
            ch = chr(cp)
            fc = draws(ch)
            a = grey(fc, ch, SHORTLIST_SIZE) if fc else None
            if a is None:
                continue
            for r, fr in drawn_refs:
                for face in {fr, fc if has(fc, r) else None} - {None}:
                    b = grey(face, r, SHORTLIST_SIZE)
                    if b is not None and alike_boxes(a[1], b[1]) and l1(a[0], b[0]) <= SHORTLIST_L1:
                        keep.add(cp)
                        break
                if cp in keep:
                    break
    SHORTLIST.write_text(''.join(f'{cp:X}\n' for cp in sorted(keep)))
    print(json.dumps({'shortlist': len(keep), 'candidates': len(candidates)}), file=sys.stderr)
    sys.exit(0)

I18N = ctypes.CDLL('/usr/lib/libicui18n.so.78.3')
spoof_open = getattr(I18N, 'uspoof_open_78')
spoof_open.restype, spoof_open.argtypes = ctypes.c_void_p, [ctypes.POINTER(ctypes.c_int)]
spoof_err = ctypes.c_int(0)
SPOOF = spoof_open(ctypes.byref(spoof_err))
assert spoof_err.value <= 0 and SPOOF, spoof_err.value
skeleton_of = getattr(I18N, 'uspoof_getSkeleton_78')
skeleton_of.restype = ctypes.c_int32
skeleton_of.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_int32, ctypes.c_void_p, ctypes.c_int32, ctypes.POINTER(ctypes.c_int)]


def skeleton(cp):
    b = chr(cp).encode('utf-16-le')
    src, out, e = ctypes.create_string_buffer(b, len(b) + 2), ctypes.create_string_buffer(256), ctypes.c_int(0)
    n = skeleton_of(SPOOF, 0, src, len(b) // 2, out, 128, ctypes.byref(e))
    assert e.value <= 0, (hex(cp), e.value)
    return out.raw[:2 * n].decode('utf-16-le', 'surrogatepass')


assert skeleton(0x3007) == 'O' and skeleton(0x30CE) == '/' and skeleton(0x4E28) == '\u4e28', 'ICU skeletons moved'

if SHORTLIST17:
    # Round 18 (SEC F3): ALL 1,212 latin17 letters + ALL 365 Kangxi/Radical/Stroke + vertical-bar sym18
    # go straight to egui/epaint 0.37 with no PIL Regular-only shortlist.
    keep = set(latin17) | set(cjk18_radicals) | set(CJK17_OUT + CJK17_NAMED)
    for cp in sym18:
        if unicodedata.normalize('NFKC', chr(cp)) == '|' or skeleton(cp) in SYM18_VERT_SKELS:
            keep.add(cp)
    for chain, faces in CHAINS.items():
        draws = lambda ch, faces=faces: next((f for f in faces if has(f, ch)), None)
        for cps, refs in ((cjk17_alpha, REFS + PUNCT), (sym18, REFS)):
            drawn_refs = [(r, draws(r)) for r in refs]
            for cp in cps:
                if cp in keep:
                    continue
                ch = chr(cp)
                fc = draws(ch)
                a = grey(fc, ch, SHORTLIST_SIZE) if fc else None
                if a is None:
                    continue
                for r, fr in drawn_refs:
                    for face in {fr, fc if has(fc, r) else None} - {None}:
                        b = grey(face, r, SHORTLIST_SIZE)
                        if b is not None and alike_boxes(a[1], b[1]) and l1(a[0], b[0]) <= SHORTLIST_L1:
                            keep.add(cp)
                            break
                    if cp in keep:
                        break
    SHORTLIST17.write_text(''.join(f'{cp:X}\n' for cp in sorted(keep)) + ''.join(f'{ord(r):X}\n' for r in PUNCT))
    print(json.dumps({'shortlist17': len(keep), 'latin17': len(latin17), 'cjk17': len(cjk17), 'sym18': len(sym18)}), file=sys.stderr)
    sys.exit(0)

evidence = {}
for chain, faces in CHAINS.items():
    draws = lambda ch: next((f for f in faces if has(f, ch)), None)
    ref_face = {r: draws(r) for r in REFS}
    for cp in candidates:
        ch = chr(cp)
        fc = draws(ch)
        if fc is None:
            continue
        for r in REFS:
            for method, fr in (('same face', fc if has(fc, r) else None), ('as drawn', ref_face[r])):
                if fr is None or (method == 'as drawn' and fr == fc):
                    continue
                got = compare(fc, ch, fr, r)
                if got is None:
                    continue
                evidence.setdefault(cp, []).append({'chain': chain, 'face': fc, 'ascii': r, 'ascii_face': fr, 'method': method, 'iou': got})
twins, near = {}, {}
for cp, rows in sorted(evidence.items()):
    best = {}
    for row in rows:
        worst = max(d / tolerance(s) for s, d in row['iou']['distance'].items())
        best[row['ascii']] = min(best.get(row['ascii'], 99.0), worst)
    top = min(best.values())
    reading = min(r for r, v in best.items() if v == top)
    entry = {'char': chr(cp), 'script': script(cp), 'category': CATS[ct(cp)], 'reading': reading, 'worst_distance_per_tolerance': round(top, 3), 'rows': rows}
    (twins if top <= 1.0 else near)[cp] = entry
# The rules for Han, Hangul, Bopomofo and kana beside Latin letters (lookalike_refusal.rs) count on
# no twin of those scripts: stop rather than make a table they don't judge.
assert not [cp for cp in twins if script(cp) in CJK_SCRIPTS], 'a twin of a CJK script'

# Round fifteen: the reading-size twins, measured on egui's own drawing (the raster, step 2).
raster_lines = RASTER.read_text().splitlines()
raster_head = json.loads(raster_lines[0])
G = {}
for line in raster_lines[1:]:
    row = json.loads(line)
    G[(row['fam'], row['ppp'], row['size'], row['cp'])] = row
listed = sorted({k[3] for k in G} - {0x378} - {ord(r) for r in REFS})
assert listed and all(cp in set(candidates) for cp in listed), 'the raster holds letters that are no candidates'
FAMILIES = sorted({k[0] for k in G})
image_cache = {}


def egui_glyph(fam, ppp, size, cp, dx=0):
    """The glyph egui draws for `cp` in `fam`, on a canvas: its ink's left edge at column 2 + dx and
    egui's baseline at row 2 * size * ppp; None when it draws nothing or the fallback box."""
    key = (fam, ppp, size, cp, dx)
    if key not in image_cache:
        row, box = G.get(key[:4]), G.get((fam, ppp, size, 0x378))
        img = None
        if row and row['w'] and row['h'] and not (box and box['a'] == row['a'] and box['w'] == row['w']):
            ink = Image.frombytes('L', (row['w'], row['h']), bytes.fromhex(row['a']))
            bb = ink.getbbox()
            if bb:
                img = Image.new('L', (int(4 * size * ppp), int(3 * size * ppp)), 0)
                img.paste(ink.crop((bb[0], 0, row['w'], row['h'])), (2 + dx, int(2 * size * ppp + row['oy'])))
        image_cache[key] = img
    return image_cache[key]


def local_peak(a, b):
    """The largest mean over 3 by 3 pixels of the grey difference of two images, from 0 to 1."""
    return ImageChops.difference(a, b).filter(ImageFilter.BoxBlur(1)).getextrema()[1] / 255


def boxes_apart(a, b):
    (l1_, t1, r1, b1), (l2, t2, r2, b2) = a.getbbox(), b.getbbox()
    return abs(t1 - t2) > 2 or abs(b1 - b2) > 2 or abs((r1 - l1_) - (r2 - l2)) > 3


def measure(fam, ppp, size, cp, r):
    """[local peak, L1] of `cp` against `r` in `fam` (the least over the letter's shifts), or None."""
    b = egui_glyph(fam, ppp, size, ord(r))
    shifts = [egui_glyph(fam, ppp, size, cp, dx) for dx in (-1, 0, 1)]
    if b is None or None in shifts:
        return None
    if boxes_apart(shifts[1], b):
        return [1.0, round(l1(shifts[1], b), 4)]
    return min([round(local_peak(a, b), 4), round(l1(a, b), 4)] for a in shifts)


reading_size = {}
for cp in listed:
    rows = []
    for fam in FAMILIES:
        for r in REFS:
            at_100 = [measure(fam, 1.0, size, cp, r) for size in READING_SIZES]
            if None in at_100:
                continue
            rows.append({'family': fam, 'ascii': r, 'worst_at_100': max(x[0] for x in at_100), 'at_100': at_100})
    if rows:
        rows.sort(key=lambda x: (x['worst_at_100'], x['ascii'], x['family']))
        best = rows[0]
        at_200 = [measure(best['family'], 2.0, size, cp, best['ascii']) for size in READING_SIZES]
        reading_size[cp] = {'char': chr(cp), 'script': script(cp), 'category': CATS[ct(cp)], 'reading': best['ascii'], 'family': best['family'],
                            'worst_at_100': best['worst_at_100'], 'peak_l1_at_100': best['at_100'], 'peak_l1_at_200_evidence': at_200,
                            'closest': [{k: x[k] for k in ('family', 'ascii', 'worst_at_100')} for x in rows[:3]]}
assert all(reading_size[cp]['worst_at_100'] <= READING_PEAK and reading_size[cp]['reading'] == r for cp, r in CALIBRATION_IN.items()), 'calibration: an admitted letter fails'
assert all(cp in reading_size and reading_size[cp]['worst_at_100'] > READING_PEAK for cp in CALIBRATION_OUT), 'calibration: a distinct letter passes'
reading_twins = {cp: e for cp, e in reading_size.items() if e['worst_at_100'] <= READING_PEAK and script(cp) not in CJK_SCRIPTS and cp not in twins}
reading_cjk = {cp: e for cp, e in reading_size.items() if e['worst_at_100'] <= READING_PEAK and script(cp) in CJK_SCRIPTS}
reading_near = {cp: e for cp, e in reading_size.items() if READING_PEAK < e['worst_at_100'] <= READING_NEAR}

# Round seventeen: the Latin-script and CJK candidates on their own raster (the same measure).
raster17_lines = RASTER17.read_text().splitlines()
raster17_head = json.loads(raster17_lines[0])
G = {}
for line in raster17_lines[1:]:
    row = json.loads(line)
    G[(row['fam'], row['ppp'], row['size'], row['cp'])] = row
image_cache = {}
FAMILIES = sorted({k[0] for k in G})
listed17 = sorted({k[3] for k in G} - {0x378} - {ord(r) for r in REFS + PUNCT})
latin17_set, cjk17_set, sym18_set = set(latin17), set(cjk17), set(sym18)
assert listed17 and all(cp in latin17_set or cp in cjk17_set or cp in sym18_set for cp in listed17), 'raster17 holds unknown candidates'
assert latin17_set.issubset(set(listed17)), 'raster17 must cover all 1,212 latin17 letters directly'
size17 = {}
for cp in listed17:
    rows = []
    refs = REFS if (cp in latin17_set or cp in sym18_set) else REFS + PUNCT
    for fam in FAMILIES:
        for r in refs:
            at_100 = [measure(fam, 1.0, size, cp, r) for size in READING_SIZES]
            if None in at_100:
                continue
            rows.append({'family': fam, 'ascii': r, 'worst_at_100': max(x[0] for x in at_100), 'at_100': at_100})
    if rows:
        rows.sort(key=lambda x: (x['worst_at_100'], x['ascii'], x['family']))
        best = rows[0]
        size17[cp] = {'char': chr(cp), 'script': script(cp), 'category': CATS[ct(cp)], 'reading': best['ascii'], 'family': best['family'],
                      'worst_at_100': best['worst_at_100'], 'peak_l1_at_100': best['at_100'],
                      'closest': [{k: x[k] for k in ('family', 'ascii', 'worst_at_100')} for x in rows[:3]]}
latin_twins17 = {cp: e for cp, e in size17.items() if cp in latin17_set and e['worst_at_100'] <= READING_PEAK}
cjk_twins17 = {cp: dict(e, why=f'raster {e["worst_at_100"]}') for cp, e in size17.items() if cp in cjk17_set and e['worst_at_100'] <= READING_PEAK}
for cp in cjk17:
    s = skeleton(cp)
    if cp not in cjk_twins17 and s and all(0x21 <= ord(x) < 0x7F for x in s):
        cjk_twins17[cp] = {'char': chr(cp), 'script': script(cp), 'reading': s, 'why': 'UTS #39 skeleton'}
for cp in CJK17_NAMED:
    if cp not in cjk_twins17:
        e = size17.get(cp)
        cjk_twins17[cp] = {'char': chr(cp), 'script': script(cp), 'reading': e['reading'] if e else '?',
                           'why': f'named by CORE16-RENEW-SEC, raster {e["worst_at_100"] if e else None}'}
# Round 18 (SEC F2): systematically derive Kangxi/Radical/Stroke twins whose NFKC or UTS #39 skeleton
# maps to an existing CJK twin (plus U+3007/U+FF70).
base_cjk_twins = set(cjk_twins17) | {0x3007, 0xFF70}
for cp in cjk18_radicals:
    if cp in cjk_twins17:
        continue
    nk = unicodedata.normalize('NFKC', chr(cp))
    sk = skeleton(cp)
    via = None
    if len(nk) == 1 and ord(nk) in base_cjk_twins:
        via = (ord(nk), f'NFKC -> U+{ord(nk):04X}')
    elif len(sk) == 1 and ord(sk) in base_cjk_twins:
        via = (ord(sk), f'UTS #39 skeleton -> U+{ord(sk):04X}')
    if via:
        ref_cp, why = via
        e = size17.get(cp)
        rd = cjk_twins17[ref_cp]['reading'] if ref_cp in cjk_twins17 else (e['reading'] if e else '?')
        cjk_twins17[cp] = {'char': chr(cp), 'script': script(cp), 'reading': rd, 'why': why}
# Round 18 (SEC F2): Common/Inherited So/Sm/Po symbols at <= 0.17 vs ASCII alnum (U+2223 ∣),
# or vertical-bar / l-I-1-| skeletons / NFKC '|' (U+2502 │, U+FF5C ｜, etc.).
sym_twins18 = {cp: dict(e, why=f'raster {e["family"]} {e["worst_at_100"]}') for cp, e in size17.items()
               if cp in sym18_set and e['worst_at_100'] <= READING_PEAK}
for cp in sym18:
    if cp in sym_twins18:
        continue
    nk, sk = unicodedata.normalize('NFKC', chr(cp)), skeleton(cp)
    if nk == '|' or sk in SYM18_VERT_SKELS:
        sym_twins18[cp] = {'char': chr(cp), 'script': script(cp), 'reading': '|' if (nk == '|' or sk == '\u2502') else sk,
                           'why': 'NFKC |' if nk == '|' else f'UTS #39 skeleton {sk!r}'}
assert 0x2223 in sym_twins18 and size17[0x2223]['worst_at_100'] <= READING_PEAK, 'calibration18: U+2223 must pass raster'
assert all(cp in latin_twins17 for cp in LATIN17_IN), ('calibration17: a pixel twin fails', [hex(cp) for cp in LATIN17_IN if cp not in latin_twins17])
assert all(cp in size17 and cp not in latin_twins17 for cp in LATIN17_OUT), 'calibration17: an ordinary accented letter or ᴍ passes'
assert all(cp in size17 and cp not in cjk_twins17 for cp in CJK17_OUT), 'calibration17: an ordinary CJK letter passes'
out = Path(ARGS[0])
out.mkdir(parents=True, exist_ok=True)
lines = [
    '// SPDX-FileCopyrightText: MailCraft contributors',
    '// SPDX-License-Identifier: MIT OR Apache-2.0',
    '//! Glyph twins: letters UTS #39 reads as no ASCII that the fonts MailCraft draws them in draw like',
    f'//! an ASCII letter or digit (within max(1, size / 64) pixels at {", ".join(map(str, SIZES))} pixels; pinned fonts),',
    f'//! and, round fifteen, letters egui draws within a local grey difference of {READING_PEAK} of one at 13 and 14 points.',
    '//! Made by crates/names/glyph_twins.py. Refusal ONLY. Never edited by hand.',
    '/// Each glyph twin and the ASCII letter or digit it is drawn as (one per line).',
    '#[rustfmt::skip]',
    'pub(crate) const GLYPH_TWINS: &[(u32, &str)] = &[',
]
for cp, e in sorted(twins.items()):
    lines.append(f'    (0x{cp:X}, {json.dumps(e["reading"])}), // {e["char"]} {e["script"]}')
lines.append('];')
lines += [
    '/// Each reading-size twin (egui draws it like the ASCII letter or digit at 13 and 14 points) and that',
    '/// character, one per line; read only while `ADOPT_READING_SIZE_TWINS` holds (lookalike_refusal.rs).',
    '#[rustfmt::skip]',
    'pub(crate) const READING_SIZE_TWINS: &[(u32, &str)] = &[',
]
for cp, e in sorted(reading_twins.items()):
    lines.append(f'    (0x{cp:X}, {json.dumps(e["reading"])}), // {e["char"]} {e["script"]}, {e["family"]} {e["worst_at_100"]}')
lines.append('];')
lines += [
    '/// Round seventeen: each Latin-script letter egui draws like an ASCII letter or digit at 13 and 14 points,',
    '/// and that character, one per line; read only while `REFUSE_LATIN_TWINS_IN_ADDRESSES` holds, inside an',
    '/// address (lookalike_refusal.rs, the owner\'s question Q-F).',
    '#[rustfmt::skip]',
    'pub(crate) const LATIN_READING_TWINS: &[(u32, &str)] = &[',
]
for cp, e in sorted(latin_twins17.items()):
    lines.append(f'    (0x{cp:X}, {json.dumps(e["reading"])}), // {e["char"]} {e["script"]}, {e["family"]} {e["worst_at_100"]}')
lines.append('];')
lines += [
    '/// Round seventeen: each CJK letter egui draws like an ASCII letter, digit or punctuation mark at 13 and',
    '/// 14 points, and that character, one per line; read only while `REFUSE_CJK_TWINS_AT_ADDRESS` holds, for',
    '/// the letter put against an address\'s Latin letter (lookalike_refusal.rs, the owner\'s question Q-G).',
    '#[rustfmt::skip]',
    'pub(crate) const CJK_READING_TWINS: &[(u32, &str)] = &[',
]
for cp, e in sorted(cjk_twins17.items()):
    lines.append(f'    (0x{cp:X}, {json.dumps(e["reading"])}), // {e["char"]} {e["script"]}, {e["why"]}')
lines.append('];')
lines += [
    '/// Round eighteen (CORE17-RENEW-SEC F2): Common/Inherited So/Sm/Po symbols egui draws like an ASCII',
    '/// letter or digit at 13 and 14 points (U+2223 ∣ at 0.1176) or whose UTS #39 skeleton / NFKC is a',
    '/// vertical bar or `l`/`I`/`1`; refused inside addresses only (lookalike_refusal.rs).',
    '#[rustfmt::skip]',
    'pub(crate) const SYMBOL_READING_TWINS: &[(u32, &str)] = &[',
]
for cp, e in sorted(sym_twins18.items()):
    lines.append(f'    (0x{cp:X}, {json.dumps(e["reading"])}), // {e["char"]} {e["script"]}, {e["why"]}')
lines.append('];')
assert len(lines) < 800, len(lines)
(out / 'glyph_twins.rs').write_text('\n'.join(lines) + '\n')
summary = {
    'tolerance': {s: tolerance(s) for s in SIZES}, 'near_pixels_at_48': NEAR, 'measure': 'symmetric Hausdorff distance of the inks', 'sizes': list(SIZES), 'pil': PIL.__version__, 'freetype': features.version('freetype2'), 'icu_unicode': '17.0',
    'faces': {k: {'path': str(p).replace(str(EGUI), '$CARGO_HOME/registry/src/*/epaint_default_fonts-0.37.0/fonts').replace(str(ROOT) + '/', ''), 'sha256': h} for k, (p, h) in FACES.items()},
    'chains': CHAINS, 'candidates': len(candidates), 'twins': len(twins),
    'twin_list': {f'U+{cp:04X}': f'{e["char"]} {e["script"]} -> {e["reading"]} ({e["worst_distance_per_tolerance"]})' for cp, e in sorted(twins.items())},
    'near_count': len(near),
    'near_list': {f'U+{cp:04X}': f'{e["char"]} {e["script"]} -> {e["reading"]} ({e["worst_distance_per_tolerance"]})' for cp, e in sorted(near.items())},
}
describe = lambda d: {f'U+{cp:04X}': f'{e["char"]} {e["script"]} -> {e["reading"]} ({e["family"]} {e["worst_at_100"]})' for cp, e in sorted(d.items())}
summary['reading_size'] = {
    'measure': 'local peak: max over 3x3 pixels of the mean grey |a-b| (0..1), left ink edges aligned (letter shifted -1..1, least taken), egui baseline, fallback box left out; L1 recorded only',
    'rasteriser': 'egui/epaint 0.37 (crates/names/glyph_raster.rs)', 'sizes_points': list(READING_SIZES), 'deciding_pixels_per_point': 1.0, 'threshold': READING_PEAK, 'near_threshold': READING_NEAR,
    'shortlist': {'size': SHORTLIST_SIZE, 'l1': SHORTLIST_L1, 'letters': len(listed)}, 'raster_sha256': hashlib.sha256(RASTER.read_bytes()).hexdigest(),
    'raster_families': raster_head['families'], 'calibration': {f'U+{cp:04X}': reading_size.get(cp) and {k: reading_size[cp][k] for k in ('char', 'reading', 'family', 'worst_at_100', 'peak_l1_at_100')} for cp in [*CALIBRATION_IN, *CALIBRATION_OUT]},
    'twins': len(reading_twins), 'twin_list': describe(reading_twins), 'cjk_left_out': describe(reading_cjk), 'near_count': len(reading_near), 'near_list': describe(reading_near)}
summary['round17'] = {
    'raster17_sha256': hashlib.sha256(RASTER17.read_bytes()).hexdigest(), 'raster17_families': raster17_head['families'],
    'latin_candidates': len(latin17), 'cjk_candidates': len(cjk17), 'measured': len(size17), 'threshold': READING_PEAK,
    'latin_twins': len(latin_twins17), 'latin_twin_list': describe(latin_twins17),
    'cjk_twins': len(cjk_twins17), 'cjk_twin_list': {f'U+{cp:04X}': f'{e["char"]} {e["script"]} -> {e["reading"]} ({e["why"]})' for cp, e in sorted(cjk_twins17.items())},
    'latin_near_list': describe({cp: e for cp, e in size17.items() if cp in latin17_set and READING_PEAK < e['worst_at_100'] <= READING_NEAR}),
    'cjk_near_list': describe({cp: e for cp, e in size17.items() if cp in cjk17_set and READING_PEAK < e['worst_at_100'] <= READING_NEAR}),
    'sym_candidates': len(sym18), 'sym_twins': len(sym_twins18),
    'sym_twin_list': {f'U+{cp:04X}': f'{e["char"]} {e["script"]} -> {e["reading"]} ({e["why"]})' for cp, e in sorted(sym_twins18.items())},
    'calibration': {f'U+{cp:04X}': size17.get(cp) and {k: size17[cp][k] for k in ('char', 'reading', 'family', 'worst_at_100')} for cp in LATIN17_IN + LATIN17_OUT + CJK17_OUT + (0x2223,)}}
print(json.dumps({k: summary[k] for k in ('candidates', 'twins', 'twin_list', 'near_count')}, ensure_ascii=False), file=sys.stderr)
print(json.dumps({k: summary['reading_size'][k] for k in ('threshold', 'twins', 'twin_list', 'cjk_left_out', 'near_count', 'calibration')}, ensure_ascii=False), file=sys.stderr)
print(json.dumps({k: summary['round17'][k] for k in ('latin_twins', 'latin_twin_list', 'cjk_twins', 'cjk_twin_list')}, ensure_ascii=False), file=sys.stderr)
if len(ARGS) > 1:
    summary['twins_evidence'] = {f'U+{cp:04X}': e for cp, e in sorted(twins.items())}
    summary['near_evidence'] = {f'U+{cp:04X}': e for cp, e in sorted(near.items())}
    summary['reading_size_evidence'] = {f'U+{cp:04X}': e for cp, e in sorted(reading_size.items())}
    summary['round17_evidence'] = {f'U+{cp:04X}': e for cp, e in sorted(size17.items())}
    Path(ARGS[1]).write_text(json.dumps(summary, indent=1, ensure_ascii=False) + '\n')
