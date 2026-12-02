// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dots and at signs of an address: `.` and `@` and every character NFKC or UTS #46 maps to
//! one of them (ICU 78.3, Unicode 17.0). Made by crates/names/separators.py. Never edited by hand.
/// Each dot, one per line.
#[rustfmt::skip]
pub(crate) const DOTS: &[u32] = &[
    0x2E, // . NFKC, UTS46
    0x2024, // ․ NFKC
    0x3002, // 。 UTS46
    0xFE52, // ﹒ NFKC
    0xFF0E, // ． NFKC, UTS46
    0xFF61, // ｡ UTS46
];
/// Each at sign, one per line.
#[rustfmt::skip]
pub(crate) const ATS: &[u32] = &[
    0x40, // @ NFKC, UTS46
    0xFE6B, // ﹫ NFKC, UTS46
    0xFF20, // ＠ NFKC, UTS46
];
