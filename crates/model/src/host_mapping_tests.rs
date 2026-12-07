// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A host name as it is mapped before it is looked up. All names are synthetic.

use crate::host_mapping::mapped_host;

#[test]
fn a_plain_host_is_left_as_it_is() {
    for host in ["example.org", "xn--mnchen-3ya.de", "m\u{fc}nchen.de", "\u{65e5}\u{672c}\u{8a9e}.jp", "[2001:db8::1]", "", "a-b.example"] {
        assert_eq!(mapped_host(host), host);
    }
}

#[test]
fn hyphens_and_letters_of_another_width_or_style_become_the_plain_ones() {
    assert_eq!(mapped_host("xn\u{ff0d}\u{ff0d}paypa-vmc.com"), "xn--paypa-vmc.com");
    assert_eq!(mapped_host("xn\u{fe63}\u{fe63}paypa-vmc.com"), "xn--paypa-vmc.com");
    assert_eq!(mapped_host("\u{ff58}\u{ff4e}--paypa-vmc.com"), "xn--paypa-vmc.com");
    assert_eq!(mapped_host("\u{1d431}\u{1d427}--paypa-vmc.com"), "xn--paypa-vmc.com");
}

#[test]
fn every_dot_a_browser_reads_as_one_becomes_a_dot() {
    for dot in ['\u{3002}', '\u{ff0e}', '\u{ff61}', '\u{2024}', '\u{fe52}'] {
        assert_eq!(mapped_host(&format!("secure{dot}example.org")), "secure.example.org", "U+{:04X}", u32::from(dot));
    }
}

#[test]
fn characters_a_browser_leaves_out_are_left_out() {
    for c in [
        '\u{ad}',
        '\u{34f}',
        '\u{180b}',
        '\u{180c}',
        '\u{180d}',
        '\u{180f}',
        '\u{200b}',
        '\u{2060}',
        '\u{2064}',
        '\u{fe00}',
        '\u{fe0f}',
        '\u{feff}',
        '\u{1bca0}',
        '\u{1bca3}',
        '\u{1d173}',
        '\u{1d17a}',
        '\u{e0100}',
        '\u{e01ef}',
    ] {
        assert_eq!(mapped_host(&format!("x{c}n-{c}-paypa-vmc.com")), "xn--paypa-vmc.com", "U+{:04X}", u32::from(c));
    }
}

#[test]
fn a_joiner_a_browser_keeps_is_kept() {
    // U+200C and U+200D are part of names in some scripts; a host that holds one is another host.
    assert_eq!(mapped_host("x\u{200d}n--paypa-vmc.com"), "x\u{200d}n--paypa-vmc.com");
    assert_eq!(mapped_host("x\u{200c}n--paypa-vmc.com"), "x\u{200c}n--paypa-vmc.com");
}

#[test]
fn a_letter_and_its_mark_are_composed_across_a_character_left_out() {
    assert_eq!(mapped_host("ma\u{ad}\u{308}rz.example"), "m\u{e4}rz.example");
}
