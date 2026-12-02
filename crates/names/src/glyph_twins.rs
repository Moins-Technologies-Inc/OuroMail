// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Glyph twins: letters UTS #39 reads as no ASCII that the fonts MailCraft draws them in draw like
//! an ASCII letter or digit (within max(1, size / 64) pixels at 16, 24, 48, 96, 128 pixels; pinned fonts),
//! and, round fifteen, letters egui draws within a local grey difference of 0.17 of one at 13 and 14 points.
//! Made by crates/names/glyph_twins.py. Refusal ONLY. Never edited by hand.
/// Each glyph twin and the ASCII letter or digit it is drawn as (one per line).
#[rustfmt::skip]
pub(crate) const GLYPH_TWINS: &[(u32, &str)] = &[
    (0x3C7, "x"), // χ Greek
    (0x51A, "Q"), // Ԛ Cyrillic
    (0x53C, "L"), // Լ Armenian
    (0x2D4A, "I"), // ⵊ Tifinagh
];
/// Each reading-size twin (egui draws it like the ASCII letter or digit at 13 and 14 points) and that
/// character, one per line; read only while `ADOPT_READING_SIZE_TWINS` holds (lookalike_refusal.rs).
#[rustfmt::skip]
pub(crate) const READING_SIZE_TWINS: &[(u32, &str)] = &[
    (0xE17, "n"), // ท Thai, Proportional 0.1647
    (0xE19, "u"), // น Thai, Proportional 0.1333
];
/// Round seventeen: each Latin-script letter egui draws like an ASCII letter or digit at 13 and 14 points,
/// and that character, one per line; read only while `REFUSE_LATIN_TWINS_IN_ADDRESSES` holds, inside an
/// address (lookalike_refusal.rs, the owner's question Q-F).
#[rustfmt::skip]
pub(crate) const LATIN_READING_TWINS: &[(u32, &str)] = &[
    (0x185, "b"), // ƅ Latin, Name("font-courier new") 0.1255
    (0x196, "I"), // Ɩ Latin, Name("font-arial-bold") 0.0
    (0x197, "I"), // Ɨ Latin, Name("font-verdana") 0.1412
    (0x198, "K"), // Ƙ Latin, Proportional 0.1686
    (0x19A, "I"), // ƚ Latin, Name("font-arial-bold") 0.1451
    (0x1BC, "5"), // Ƽ Latin, Name("medium") 0.1529
    (0x1C0, "I"), // ǀ Latin, Proportional 0.0549
    (0x23D, "L"), // Ƚ Latin, Name("font-verdana") 0.1412
    (0x248, "J"), // Ɉ Latin, Name("font-verdana") 0.1412
    (0x249, "j"), // ɉ Latin, Name("font-verdana") 0.1569
    (0x24C, "R"), // Ɍ Latin, Name("font-verdana-bold") 0.1176
    (0x24D, "r"), // ɍ Latin, Name("font-verdana") 0.1647
    (0x261, "g"), // ɡ Latin, Name("bold") 0.0
    (0x268, "i"), // ɨ Latin, Name("font-verdana") 0.1608
    (0x27E, "r"), // ɾ Latin, Name("medium") 0.1686
    (0x1D04, "c"), // ᴄ Latin, Name("font-arial") 0.0
    (0x1D0F, "o"), // ᴏ Latin, Name("font-arial") 0.0
    (0x1D20, "v"), // ᴠ Latin, Name("font-arial") 0.0
    (0x1D21, "w"), // ᴡ Latin, Name("font-arial") 0.0
    (0x1D22, "z"), // ᴢ Latin, Name("font-arial") 0.0
    (0x1D74, "s"), // ᵴ Latin, Name("font-courier new") 0.1569
    (0x1E0D, "d"), // ḍ Latin, Name("font-arial") 0.1647
    (0x1E32, "K"), // Ḳ Latin, Name("font-arial") 0.1608
    (0x1E33, "k"), // ḳ Latin, Name("font-arial") 0.1569
    (0x1E37, "l"), // ḷ Latin, Name("font-arial") 0.1569
    (0x1E5B, "r"), // ṛ Latin, Name("font-arial") 0.1647
    (0x1E62, "S"), // Ṣ Latin, Name("font-arial") 0.1647
    (0x1E7E, "V"), // Ṿ Latin, Name("font-arial") 0.1608
    (0x1EA0, "A"), // Ạ Latin, Name("font-arial") 0.1686
    (0x1EC9, "i"), // ỉ Latin, Name("font-arial-bold") 0.1255
    (0x1ECB, "i"), // ị Latin, Name("font-arial") 0.1569
    (0x1EE5, "u"), // ụ Latin, Name("font-arial") 0.1569
    (0x1EF4, "Y"), // Ỵ Latin, Name("font-arial") 0.1647
    (0x212A, "K"), // K Latin, Name("bold") 0.0
    (0x2C61, "I"), // ⱡ Latin, Name("font-arial-bold") 0.149
    (0xA731, "s"), // ꜱ Latin, Name("font-verdana") 0.0
];
/// Round seventeen: each CJK letter egui draws like an ASCII letter, digit or punctuation mark at 13 and
/// 14 points, and that character, one per line; read only while `REFUSE_CJK_TWINS_AT_ADDRESS` holds, for
/// the letter put against an address's Latin letter (lookalike_refusal.rs, the owner's question Q-G).
#[rustfmt::skip]
pub(crate) const CJK_READING_TWINS: &[(u32, &str)] = &[
    (0x2F00, "!"), // ⼀ Han, NFKC -> U+4E00
    (0x2F01, "|"), // ⼁ Han, NFKC -> U+4E28
    (0x2F02, "\\"), // ⼂ Han, UTS #39 skeleton
    (0x2F03, "/"), // ⼃ Han, UTS #39 skeleton
    (0x2F18, "F"), // ⼘ Han, NFKC -> U+535C
    (0x2F1D, "C"), // ⼝ Han, NFKC -> U+53E3
    (0x2F1E, "C"), // ⼞ Han, UTS #39 skeleton -> U+53E3
    (0x2F2F, "%"), // ⼯ Han, NFKC -> U+5DE5
    (0x30CB, "U"), // ニ Katakana, named by CORE16-RENEW-SEC, raster 0.6118
    (0x30CE, "/"), // ノ Katakana, UTS #39 skeleton
    (0x30ED, "E"), // ロ Katakana, named by CORE16-RENEW-SEC, raster 0.6118
    (0x30FC, "~"), // ー Common, named by CORE16-RENEW-SEC, raster 0.7176
    (0x31D0, "~"), // ㇐ Common, UTS #39 skeleton -> U+30FC
    (0x31D1, "|"), // ㇑ Common, UTS #39 skeleton -> U+4E28
    (0x31D3, "/"), // ㇓ Common, UTS #39 skeleton
    (0x31D4, "\\"), // ㇔ Common, UTS #39 skeleton
    (0x4E00, "!"), // 一 Han, named by CORE16-RENEW-SEC, raster 1.0
    (0x4E28, "|"), // 丨 Han, named by CORE16-RENEW-SEC, raster 0.2627
    (0x4E36, "\\"), // 丶 Han, UTS #39 skeleton
    (0x4E3F, "/"), // 丿 Han, UTS #39 skeleton
    (0x4E42, "V"), // 乂 Han, named by CORE16-RENEW-SEC, raster 0.6196
    (0x535C, "F"), // 卜 Han, named by CORE16-RENEW-SEC, raster 0.4941
    (0x53E3, "C"), // 口 Han, named by CORE16-RENEW-SEC, raster 0.6275
    (0x5DE5, "%"), // 工 Han, named by CORE16-RENEW-SEC, raster 0.7333
];
/// Round eighteen (CORE17-RENEW-SEC F2): Common/Inherited So/Sm/Po symbols egui draws like an ASCII
/// letter or digit at 13 and 14 points (U+2223 ∣ at 0.1176) or whose UTS #39 skeleton / NFKC is a
/// vertical bar or `l`/`I`/`1`; refused inside addresses only (lookalike_refusal.rs).
#[rustfmt::skip]
pub(crate) const SYMBOL_READING_TWINS: &[(u32, &str)] = &[
    (0x2223, "I"), // ∣ Common, raster Name("font-arial") 0.1176
    (0x23FD, "l"), // ⏽ Common, UTS #39 skeleton 'l'
    (0x2502, "|"), // │ Common, UTS #39 skeleton '│'
    (0x2503, "|"), // ┃ Common, UTS #39 skeleton '│'
    (0xFF5C, "|"), // ｜ Common, NFKC |
    (0xFFE8, "l"), // ￨ Common, UTS #39 skeleton 'l'
    (0x1CCDE, "l"), // 𜳞 Common, UTS #39 skeleton 'l'
];
