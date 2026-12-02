#!/usr/bin/env python3
# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
"""The dots and at signs of an address (round seventeen, CORE16-RENEW-SEC F2), derived OFFLINE from
ICU 78.3 / Unicode 17.0 (the library full_table.py pins; any other version stops the script).

A character is a dot when NFKC maps it to `.` or UTS #46 (non-transitional, STD3 rules off, the
mapping the WHATWG host parser applies) maps it to `.` between two letters (`a<c>b` -> `a.b`); an at
sign likewise for `@`. U+2024 ONE DOT LEADER is a dot: NFKC folds it to `.` and it draws as a full
stop, so `paypa丨․com` is a host. The ASCII characters themselves are in each list.

Usage: python3 crates/names/separators.py <output-directory>
Writes <output-directory>/separators.rs (a sorted list of code points each). Refusal ONLY: the lists
decide what the agent-text rules read as an address, never what is cleaned.
"""
import ctypes
import json
import sys
from pathlib import Path

sys.dont_write_bytecode = True
assert len(sys.argv) == 2, __doc__
C = ctypes.CDLL('/usr/lib/libicuuc.so.78.3')
icu = lambda name: getattr(C, name + '_78')
uv = (ctypes.c_uint8 * 4)()
icu('u_getUnicodeVersion')(uv)
assert list(uv) == [17, 0, 0, 0], list(uv)

err = ctypes.c_int(0)
nfkc_i = icu('unorm2_getNFKCInstance')
nfkc_i.restype = ctypes.c_void_p
nfkc_i.argtypes = [ctypes.POINTER(ctypes.c_int)]
NFKC = nfkc_i(ctypes.byref(err))
assert err.value <= 0 and NFKC, err.value
norm = icu('unorm2_normalize')
norm.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int32, ctypes.c_void_p, ctypes.c_int32, ctypes.POINTER(ctypes.c_int)]
norm.restype = ctypes.c_int32


class Info(ctypes.Structure):
    _fields_ = [('size', ctypes.c_int16), ('transitional', ctypes.c_int8), ('b3', ctypes.c_int8), ('errors', ctypes.c_uint32),
                ('i2', ctypes.c_int32), ('i3', ctypes.c_int32)]


open_uts46 = icu('uidna_openUTS46')
open_uts46.restype = ctypes.c_void_p
open_uts46.argtypes = [ctypes.c_uint32, ctypes.POINTER(ctypes.c_int)]
UIDNA_NONTRANSITIONAL_TO_UNICODE = 0x20
IDNA = open_uts46(UIDNA_NONTRANSITIONAL_TO_UNICODE, ctypes.byref(err))
assert err.value <= 0 and IDNA, err.value
to_unicode = icu('uidna_nameToUnicode')
to_unicode.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int32, ctypes.c_void_p, ctypes.c_int32, ctypes.POINTER(Info), ctypes.POINTER(ctypes.c_int)]
to_unicode.restype = ctypes.c_int32


def utf16(s):
    b = s.encode('utf-16-le')
    return ctypes.create_string_buffer(b, len(b) + 2), len(b) // 2


def from16(buf, n):
    return bytes(buf.raw[:2 * n]).decode('utf-16-le', 'surrogatepass')


def nfkc(s):
    src, n = utf16(s)
    out = ctypes.create_string_buffer(256)
    e = ctypes.c_int(0)
    k = norm(NFKC, src, n, out, 128, ctypes.byref(e))
    return from16(out, k) if e.value <= 0 else None


def uts46(s):
    src, n = utf16(s)
    out = ctypes.create_string_buffer(512)
    info = Info(size=ctypes.sizeof(Info))
    e = ctypes.c_int(0)
    k = to_unicode(IDNA, src, n, out, 256, ctypes.byref(info), ctypes.byref(e))
    return from16(out, k) if e.value <= 0 else None


dots, ats, why = [], [], {}
for cp in range(0x110000):
    if 0xD800 <= cp < 0xE000:
        continue
    c = chr(cp)
    for target, into in (('.', dots), ('@', ats)):
        by = [name for name, got in (('NFKC', nfkc(c) == target), ('UTS46', uts46(f'a{c}b') == f'a{target}b')) if got]
        if by or c == target:
            into.append(cp)
            why[f'U+{cp:04X}'] = {'is': target, 'by': by or ['ASCII']}
assert 0x2E in dots and 0x2024 in dots and 0x3002 in dots and 0x40 in ats and 0xFF20 in ats, (dots, ats)
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
lines = [
    '// SPDX-FileCopyrightText: MailCraft contributors',
    '// SPDX-License-Identifier: MIT OR Apache-2.0',
    '//! The dots and at signs of an address: `.` and `@` and every character NFKC or UTS #46 maps to',
    '//! one of them (ICU 78.3, Unicode 17.0). Made by crates/names/separators.py. Never edited by hand.',
    '/// Each dot, one per line.',
    '#[rustfmt::skip]',
    'pub(crate) const DOTS: &[u32] = &[',
    *[f'    0x{cp:X}, // {chr(cp)} {", ".join(why[f"U+{cp:04X}"]["by"])}' for cp in dots],
    '];',
    '/// Each at sign, one per line.',
    '#[rustfmt::skip]',
    'pub(crate) const ATS: &[u32] = &[',
    *[f'    0x{cp:X}, // {chr(cp)} {", ".join(why[f"U+{cp:04X}"]["by"])}' for cp in ats],
    '];',
]
(out / 'separators.rs').write_text('\n'.join(lines) + '\n')
print(json.dumps({'dots': [f'U+{c:04X}' for c in dots], 'ats': [f'U+{c:04X}' for c in ats], 'why': why}, ensure_ascii=False))
