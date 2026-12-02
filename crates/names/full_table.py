#!/usr/bin/env python3
# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Full UTS #39 refusal data, derived OFFLINE from ICU 78.3 / Unicode 17.0.

Usage: python3 crates/names/full_table.py <output-directory> [summary.json]
No downloads, no handwritten confusable-letter list.

It runs only against ICU 78.3 with Unicode 17.0 loaded from /usr/lib/libicui18n.so.78.3 and
/usr/lib/libicuuc.so.78.3, and only when ICU's serialized confusable data has the pinned SHA-256
below: on any other ICU version, Unicode version or data it stops with an assertion (fails closed)
rather than make other tables. On a host whose ICU 78.3 lives elsewhere, change the two paths
only; the version and data pins still decide. uspoof_getSkeletonUTF8 is
queried for EVERY Unicode scalar, not just a script range or the cleaning table.
Skeletons are Unicode Security Mechanisms data (Unicode License v3); ICU data
and algorithms: Unicode License v3. ICU version, Unicode version and serialized
uspoof data SHA-256 are pinned. Different host data fails closed.

A foreign alphanumeric is a look-alike toward S if its full skeleton can be
spelled using skeletons of letters/numbers of S (or ASCII digits), plus combining
marks. Canonical marks do not hide a base letter. Same-script letters are NOT
flagged; compatibility styles are separate as in draws.rs. Common Nd digits
count as Latin, matching draws.rs. This classifies refusal only, never cleaning.
Whole-string NFD for E-2 is supplied separately (Hangul cannot anchor E-2).

Two more refusal-only sets, both from the same skeletons, each a class (round twelve):
- NEUTRAL: every letter (Alphabetic, not a mark) that is no letter of a real alphabet in the
  ordinary sense. A letter is GENUINE only when it is drawn as a letter of a real alphabet: its
  skeleton is the skeleton of some letter (Lu, Ll, Lt, Lo) of a script of its own (not Common or
  Inherited), and it is itself such a letter (Lu, Ll, Lt, Lo with a letter in its skeleton) or a
  look-alike row above; never when its skeleton holds no letter or digit (U+02D0 `:`, U+02C6 `^`,
  the Lisu tone letters, Katakana NO `/`) and never a joiner. Every other letter is NEUTRAL:
  modifier letters (Lm: U+A71D `!`, U+02CD `_`, U+FF70 `-`, U+A67F, U+02BF), number and symbol
  letters (Nl, So) drawn as no letter, and script-less letters (U+3006). U+30FC (drawn as U+4E00)
  and U+3007 (drawn as O) stay genuine. They neither make a word of look-alikes genuine nor count
  as a script's letter in it.
- LATIN_MIXERS: letters of the scripts mailcraft_names::mixed_script lets stand beside Latin in one
  token (Han, Hiragana, Katakana, Bopomofo, Hangul) or of no script (Common, Inherited), not a
  style of their own, not NEUTRAL and not a joiner, that are look-alikes toward Latin by the rule
  above AND whose skeleton reads as ASCII letters or digits (U+3007 reads `O`), each with that
  reading. One directly beside a Latin letter is refused (U+3007 then K), and so is a Latin letter
  written as that reading for the owner's letter beside his script (U+4E8C U+3007 -> U+4E8C O).
  Letters whose skeleton reads as no ASCII letter (U+30FC, U+4E00, U+3161 read U+30FC) are
  ordinary letters.
Round thirteen (the owner's decision 12: "narrow to look-alikes of everyday Latin letters"). The
full relation above is still derived from every scalar, because NEUTRAL and LATIN_MIXERS are classes
of it; it is no longer written out (the word tables of rounds 10 to 12 are gone, nothing reads them).
One table is written instead, READS: every scalar (other than ASCII) that UTS #39 reads as ASCII or
as U+30FC, with its skeleton and flags:
- EVERYDAY (1): a look-alike of everyday Latin letters. A letter (Alphabetic, not a mark), not
  NEUTRAL, not a joiner, of a script other than Latin and Inherited (Common included) or a styled
  letter (full-width, mathematical, letterlike, Roman numeral forms), whose skeleton is ASCII with an
  ASCII letter or digit, each character optionally followed by combining marks, and starts with no
  mark (`р` `p`, `Ꭴ` `O'`, `ґ` `r'`): such a letter reads as ASCII text with a letter. This holds every
  letter of SEC-12's minimum list (53 Cyrillic, 34 Greek, U+3007, the styled and Common letters)
  and gives `мир`, `Москва`, `Ελλάδα`, `Київ` a letter outside it. Digits are included because
  that list holds Cyrillic letters read as digits (U+0417 `3`, U+0431 `6`); letters read as more
  than one ASCII character are included because it holds U+042B `bl` and U+042E `lO`.
- ASCII (2): a word letter (as for EVERYDAY, any script) or a mark whose whole skeleton is ASCII
  characters, or U+30FC only (U+01C0 `l`, U+0131 `i`, U+A7F7 and U+30FC `ー`): the characters that
  may not stand beside cleaned letters unless they are letters of the owner's non-Latin script.
- DASH (4): a letter whose skeleton is U+30FC only (U+30FC, U+4E00, U+3161, U+1173, U+A7F7).
- NEUTRAL_READING (8): a NEUTRAL letter whose skeleton is ASCII letters or digits (the Roman
  numerals, U+216B `Xll`), refused in a line that holds a Latin letter as round eleven did.
And MIRRORS: for each script (not Common, not Latin) with EVERYDAY letters, the ASCII letters its
EVERYDAY letters read as one by one (skeleton exactly one ASCII letter): the other side of the same
pairs. In a line of the owner's with letters of that script and no Latin letter, a Latin word made
only of them reads as that script (`cop` among Cyrillic words) and is refused.
Round fourteen (CORE13-RENEW-SEC F3), DRAWN_AS: every scalar other than U+0027, U+002D and U+005F
whose skeleton is one of those three (the backtick, the modifier letters, the saltillo, the
typographic quotation marks, the Unicode hyphens and the minus sign, the dashed low lines), and every
mark whose skeleton is that of U+0313 COMBINING COMMA ABOVE (drawn as a raised apostrophe), each with
the ASCII character it is drawn as: a swap of the owner's character for one of them reads the same.
Round fifteen: less U+05D9 and the Arabic marks U+0619, U+064F, U+08F3 (a letter and vowel marks),
plus U+A78B and U+02BF (drawn as apostrophes, no apostrophe skeleton): DRAWN_AS_OUT, DRAWN_AS_IN.
"""
import collections
import ctypes
import glob
import hashlib
import json
import sys
from pathlib import Path
sys.dont_write_bytecode = True
lib18 = '/usr/lib/libicui18n.so.78.3'
libuc = '/usr/lib/libicuuc.so.78.3'
I, C = ctypes.CDLL(lib18), ctypes.CDLL(libuc)
f = lambda lib, name: getattr(lib, name + '_78')
iv = (ctypes.c_uint8 * 4)(); f(C,'u_getVersion')(iv)
uv = (ctypes.c_uint8 * 4)(); f(C,'u_getUnicodeVersion')(uv)
assert list(iv) == [78,3,0,0] and list(uv) == [17,0,0,0], (list(iv),list(uv))
e=ctypes.c_int(0)
op=f(I,'uspoof_open'); op.restype=ctypes.c_void_p
sc=op(ctypes.byref(e)); assert sc and e.value <= 0
sk=f(I,'uspoof_getSkeletonUTF8'); sk.argtypes=[ctypes.c_void_p,ctypes.c_uint32,ctypes.c_char_p,ctypes.c_int32,ctypes.c_char_p,ctypes.c_int32,ctypes.POINTER(ctypes.c_int)]
ser=f(I,'uspoof_serialize'); ser.argtypes=[ctypes.c_void_p,ctypes.c_void_p,ctypes.c_int32,ctypes.POINTER(ctypes.c_int)]
err=ctypes.c_int(0); n=ser(sc,None,0,ctypes.byref(err)); assert n>0 and err.value==15
buf=ctypes.create_string_buffer(n); err=ctypes.c_int(0); assert ser(sc,buf,n,ctypes.byref(err))==n and err.value<=0
SERIAL_SHA=hashlib.sha256(buf.raw).hexdigest()
# Set after the first pinned-host derivation; the same script regenerates all bytes.
PIN_SERIAL_SHA = '1eba8dde07af15a82bf551ec9c06846fa1270ba47de383390329eaca548abdc9'
assert PIN_SERIAL_SHA in ('PIN_ME', SERIAL_SHA), (SERIAL_SHA, PIN_SERIAL_SHA)
gs=f(C,'uscript_getScript'); gs.argtypes=[ctypes.c_int32,ctypes.POINTER(ctypes.c_int)]
gn=f(C,'uscript_getName'); gn.restype=ctypes.c_char_p; gn.argtypes=[ctypes.c_int]
ct=f(C,'u_charType'); ct.argtypes=[ctypes.c_int32]; ct.restype=ctypes.c_int8
alpha=f(C,'u_hasBinaryProperty'); alpha.argtypes=[ctypes.c_int32,ctypes.c_int]; alpha.restype=ctypes.c_int8
nd_i=f(C,'unorm2_getNFDInstance'); nd_i.restype=ctypes.c_void_p; nd_i.argtypes=[ctypes.POINTER(ctypes.c_int)]
nd=nd_i(ctypes.byref(e)); assert nd and e.value<=0
nz=f(C,'unorm2_normalize'); nz.argtypes=[ctypes.c_void_p,ctypes.c_char_p,ctypes.c_int32,ctypes.c_char_p,ctypes.c_int32,ctypes.POINTER(ctypes.c_int)]
CATS='Cn Lu Ll Lt Lm Lo Mn Me Mc Nd Nl No Zs Zl Zp Cc Cf Co Cs Pd Ps Pe Pc Po Sm Sc Sk So Pi Pf'.split()

def skeleton(s):
    raw=s.encode(); out=ctypes.create_string_buffer(len(raw)*20+64); err=ctypes.c_int(0)
    n=sk(sc,0,raw,len(raw),out,len(out),ctypes.byref(err)); assert err.value<=0
    return out.raw[:n].decode()

def NFD(s):
    raw=s.encode('utf-16-le'); out=ctypes.create_string_buffer(len(raw)*6+64); err=ctypes.c_int(0)
    n=nz(nd,raw,len(raw)//2,out,len(out)//2,ctypes.byref(err)); assert err.value<=0
    return out.raw[:n*2].decode('utf-16-le')

def script(cp):
    err=ctypes.c_int(0); s=gn(gs(cp,ctypes.byref(err))).decode(); assert err.value<=0
    return s

S={}; SC={}; CAT={}; mapped=[]; nfd={}
for cp in range(0x110000):
    if 0xD800<=cp<0xE000: continue
    c=chr(cp); skel=skeleton(c); nf=NFD(c)
    if skel!=nf: mapped.append((cp,skel))
    cat=CATS[ct(cp)]
    if cat not in ('Cn','Co','Cs'):
        S[cp]=skel; SC[cp]=script(cp); CAT[cp]=cat
        # L/C/G and mark NFD suffice for E-2, whose anchors are ONLY L/C/G.
        if nf!=c and (SC[cp] in ('Latin','Cyrillic','Greek','Inherited') or cat[0]=='M'):
            nfd[cp]=nf
marks={chr(cp) for cp in S if CAT[cp][0]=='M'}
# Targets include every real Unicode script. Common/Inherited are not scripts to anchor.
pieces=collections.defaultdict(set)
for cp in S:
    if SC[cp] not in ('Common','Inherited','Unknown') and CAT[cp][0] in 'LN': pieces[SC[cp]].add(S[cp])
digits={S[cp] for cp in range(0x30,0x3A)}
STYLED=[(0xFF21,0xFF3A),(0xFF41,0xFF5A),(0x1D400,0x1D7FF),(0x2100,0x214F),(0x2150,0x218F)]
styled=lambda cp:any(a<=cp<=b for a,b in STYLED)
# The classifier deliberately works on whole letters incl. canonical accents;
# marks in a skeleton are allowed, but at least one base must be matched.
def spells(s, ps, maximum):
    ok=[False]*(len(s)+1); real=[False]*(len(s)+1); ok[0]=True
    for i in range(len(s)):
        if not ok[i]: continue
        if s[i] in marks:
            ok[i+1]=True; real[i+1]|=real[i]
        for size in range(1,min(maximum,len(s)-i)+1):
            if s[i:i+size] in ps: ok[i+size]=True; real[i+size]=True
    return ok[-1] and real[-1]

names=sorted(pieces); assert len(names)<=192
sets={n:pieces[n]|digits for n in names}; maxima={n:max(map(len,v)) for n,v in sets.items()}
words={}; byscript={}
for i,name in enumerate(names):
    count=0
    for cp in S:
        if not alpha(cp,0) or CAT[cp][0]=='M': continue
        if SC[cp]==name and not styled(cp): continue
        if spells(S[cp],sets[name],maxima[name]):
            words[cp]=words.get(cp,0)|(1<<i); count+=1
    byscript[name]=count
# Every non-ASCII skeleton match for -, ', _ (including canonical variants).
# Compatibility underscore forms and the connector underties found by SEC9
# are refusal-only additions: not cleaning mappings.
# Letters whose skeleton holds no letter or digit: drawn like punctuation or a symbol (round eleven).
drawn=sorted(cp for cp in S if alpha(cp,0) and CAT[cp][0]!='M' and not any(CATS[ct(ord(x))][0] in 'LN' for x in S[cp]))
joins=sorted({cp for cp in S if cp not in (0x2D,0x27,0x5F) and S[cp] in ('-',"'",'_') and (CAT[cp][0] in 'PS' or SC[cp] in ('Common','Inherited'))} | {0xFF3F,0x203F,0x2040,0x2054,0xFE33,0xFE34,0xFE4D,0xFE4E,0xFE4F})
# U+2013 is a range sign; U+2019 is an ordinary typographic apostrophe.
# Those two are allowed ONLY without a cleaning notice and without a foreign
# look-alike word: they are still in the full refusal list below.
# Letters round eight lets mix with Latin (UTS #39 highly restrictive sets, and no script)
# that are Latin look-alikes here: the cause SEC's F3 (U+3007) found, every letter of it.
# Round twelve: a letter is genuine only when drawn as a letter of a real alphabet (its skeleton is
# that of a Lu, Ll, Lt or Lo letter of a script of its own) and it is such a letter with a letter in
# its skeleton or a look-alike row; never drawn like punctuation, never a joiner. Every other
# letter is neutral.
drawn_as=sorted([(cp,S[cp]) for cp in S if cp not in (0x27,0x2D,0x5F) and S[cp] in ("'",'-','_')]+[(cp,"'") for cp in S if CAT[cp][0]=='M' and S[cp]==S[0x313]])
# Round fifteen (CORE14-RENEW-SEC F3, CORE14-RENEW-CORR F2), reviewed corrections to the apostrophe
# class. Out: a letter and vowel marks UTS #39 skeletons as an apostrophe (U+05D9 HEBREW LETTER YOD;
# the Arabic U+0619, U+064F, U+08F3), which are letters and marks, not apostrophes. In: U+A78B LATIN
# CAPITAL LETTER SALTILLO (drawn as a straight apostrophe) and U+02BF MODIFIER LETTER LEFT HALF RING
# (drawn as `‘`), which UTS #39 reads as no apostrophe.
DRAWN_AS_OUT,DRAWN_AS_IN=(0x5D9,0x619,0x64F,0x8F3),((0x2BF,"'"),(0xA78B,"'"))
assert all(cp in dict(drawn_as) for cp in DRAWN_AS_OUT) and not any(cp in dict(drawn_as) for cp,_ in DRAWN_AS_IN),'the class corrections no longer apply'
drawn_as=sorted([x for x in drawn_as if x[0] not in DRAWN_AS_OUT]+list(DRAWN_AS_IN))
ds=set(drawn); js=set(joins)
real=set(S[x] for x in S if CAT[x] in ('Lu','Ll','Lt','Lo') and SC[x] not in ('Common','Inherited'))
def genuine(cp):
    if cp in ds or cp in js or S[cp] not in real: return False
    return cp in words or (CAT[cp] in ('Lu','Ll','Lt','Lo') and any(CATS[ct(ord(x))][0]=='L' for x in S[cp]))
neutral=sorted(cp for cp in S if alpha(cp,0) and CAT[cp][0]!='M' and not genuine(cp))
latin_bit=names.index('Latin'); ns=set(neutral)
ascii_reading=lambda s:s!='' and all(x.isascii() and x.isalnum() for x in s)
mixers=sorted((cp,S[cp]) for cp,mask in words.items() if mask>>latin_bit&1 and SC[cp] in ('Han','Hiragana','Katakana','Bopomofo','Hangul','Common','Inherited') and not styled(cp) and cp not in ns and cp not in js and ascii_reading(S[cp]))
def bases(sk): return [x for x in sk if x not in marks]
def alnum_reading(sk):
    b=bases(sk); return bool(b) and sk[0] not in marks and all(x.isascii() and x.isalnum() for x in b)
def ascii_text_reading(sk):
    b=bases(sk); return bool(b) and sk[0] not in marks and all(x.isascii() for x in b) and any(x.isalnum() for x in b)
reads_ascii=lambda sk: sk!='' and (all(x.isascii() for x in sk) or set(sk)=={'\u30fc'})
word_letter=lambda cp: alpha(cp,0) and CAT[cp][0]!='M' and cp not in ns and cp not in js
everyday=[cp for cp in S if cp>=0x80 and word_letter(cp) and SC[cp]!='Inherited' and (SC[cp]!='Latin' or styled(cp)) and ascii_text_reading(S[cp])]
ascii_like=[cp for cp in S if cp>=0x80 and (word_letter(cp) or CAT[cp][0]=='M') and reads_ascii(S[cp])]
dashes=[cp for cp in S if alpha(cp,0) and CAT[cp][0]!='M' and set(S[cp])=={'\u30fc'}]
neutral_reading=[cp for cp in neutral if alnum_reading(S[cp])]
mirror=collections.defaultdict(set)
for cp in everyday:
    if SC[cp] not in ('Common','Latin') and len(S[cp])==1 and S[cp].isascii() and S[cp].isalpha(): mirror[SC[cp]].add(S[cp])
mirrors=sorted((k,''.join(sorted(v))) for k,v in mirror.items())
reads={}
for flag,cps in ((1,everyday),(2,ascii_like),(4,dashes),(8,neutral_reading)):
    for cp in cps: reads[cp]=(S[cp],reads.get(cp,(None,0))[1]|flag)
summary={'icu':'78.3','unicode':'17.0.0','scalar_queries':0x110000-0x800,'serialized_bytes':n,'serialized_sha256':SERIAL_SHA,'nonidentity_skeletons':len(mapped),'word_rows':len(words),'script_count':len(names),'word_script_pairs':sum(byscript.values()),'by_script':byscript,'nfd_rows':len(nfd),'joiners':[f'U+{cp:04X}' for cp in joins],'neutral_letters':len(neutral),'drawn_like_punctuation':len(drawn),'neutral_by_category':dict(sorted(collections.Counter(CAT[cp] for cp in neutral).items())),'neutral_by_script':dict(sorted(collections.Counter(SC[cp] for cp in neutral).items())),'latin_mixers':[f'U+{cp:04X} {r}' for cp,r in mixers],'reads_rows':len(reads),'everyday':len(everyday),'everyday_by_script':dict(sorted(collections.Counter(SC[cp] for cp in everyday).items())),'ascii_like':len(ascii_like),'dashes':[f'U+{cp:04X}' for cp in sorted(dashes)],'neutral_reading':[f'U+{cp:04X} {S[cp]}' for cp in sorted(neutral_reading)],'mirrors':dict(mirrors),'drawn_as':{f'U+{cp:04X}':r for cp,r in drawn_as}}
print(json.dumps(summary,ensure_ascii=False),file=sys.stderr)
out=Path(sys.argv[1]); out.mkdir(parents=True,exist_ok=True)
header='''// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full refusal data from Unicode Security Mechanisms (UTS #39; Unicode License v3).
//! ICU 78.3 / Unicode 17.0, all 1,112,064 scalars; made by crates/names/full_table.py.
//! Refusal ONLY. This is not the conservative cleaning table. Never edited by hand.
'''
escape=lambda s:'"'+''.join('\\u{'+format(ord(c),'x')+'}' for c in s)+'"'
# Round thirteen: the word rows are derived (above) for NEUTRAL and LATIN_MIXERS only, and no
# longer written; READS (look-alikes of everyday Latin letters and the letters read as ASCII) replaces them.
rs=sorted(reads.items())
ls=[header,'/// Every non-ASCII scalar UTS #39 reads as ASCII or as U+30FC: its skeleton and flags (EVERYDAY 1, ASCII 2, DASH 4, NEUTRAL_READING 8; see full_table.py).','#[rustfmt::skip]',f'pub(crate) static READS: [(u32, &str, u8); {len(rs)}] = [']
for i in range(0,len(rs),4): ls.append('    '+' '.join(f'(0x{cp:X}, {escape(r)}, {fl}),' for cp,(r,fl) in rs[i:i+4]))
ls.append('];'); assert len(ls)<800,len(ls)
(out/'confusables_reads.rs').write_text('\n'.join(ls)+'\n')
ls=[header,'#[path = "confusables_reads.rs"]','mod confusables_reads;','pub(crate) use confusables_reads::READS;','/// For each script with look-alikes of everyday Latin letters, the ASCII letters they read as one by one.','#[rustfmt::skip]',f'pub(crate) const MIRRORS: [(&str, &str); {len(mirrors)}] = [']
for k,v in mirrors: ls.append(f'    ({json.dumps(k)}, {json.dumps(v)}),')
ls.append('];')
ls.extend(['/// Non-ASCII look-alike joiners.','#[rustfmt::skip]',f'pub(crate) const JOINERS: [u32; {len(joins)}] = ['])
for i in range(0,len(joins),12):ls.append('    '+', '.join(f'0x{x:X}' for x in joins[i:i+12])+',')
ls.extend(['];','/// Letters that are no letter of a real alphabet in the ordinary sense (neutral: modifier, number and symbol letters, letters drawn like punctuation, script-less letters).','#[rustfmt::skip]',f'pub(crate) const NEUTRAL: [u32; {len(neutral)}] = ['])
for i in range(0,len(neutral),12):ls.append('    '+', '.join(f'0x{x:X}' for x in neutral[i:i+12])+',')
ls.extend(['];','/// Latin look-alikes among the letters round eight lets mix with Latin (Han, kana, Bopomofo, Hangul, Common) that read as ASCII, with that reading.','#[rustfmt::skip]',f'pub(crate) const LATIN_MIXERS: [(u32, &str); {len(mixers)}] = ['])
for i in range(0,len(mixers),6):ls.append('    '+' '.join(f'(0x{x:X}, {json.dumps(r)}),' for x,r in mixers[i:i+6]))
ls.extend(['];','/// Every character UTS #39 reads as an apostrophe, a hyphen or an underscore other than those three, and the marks it reads as U+0313, with that character.','#[rustfmt::skip]',f'pub(crate) const DRAWN_AS: [(u32, char); {len(drawn_as)}] = ['])
for i in range(0,len(drawn_as),8):ls.append('    '+' '.join("(0x%X, '%s')," % (x,'\\\'' if r=="'" else r) for x,r in drawn_as[i:i+8]))
ls.extend(['];','/// Canonical decompositions of letters in the three possible E-2 anchor scripts and marks.','#[rustfmt::skip]',f'pub(crate) static NFD: [(u32, &str); {len(nfd)}] = ['])
rs=sorted(nfd.items())
for i in range(0,len(rs),4): ls.append('    '+' '.join(f'(0x{cp:X}, {escape(s)}),' for cp,s in rs[i:i+4]))
ls.append('];'); assert len(ls)<800,len(ls)
(out/'confusables_data.rs').write_text('\n'.join(ls)+'\n')
# Outside-source evidence is optional; generated Rust bytes never depend on a destination path.
if len(sys.argv)>2:Path(sys.argv[2]).write_text(json.dumps(summary,indent=1,ensure_ascii=False)+'\n')
