// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Glyph raster for `glyph_twins.py` (round fifteen, CORE14-RENEW-SEC F1): draws letters through
//! MailCraft's own text path (egui/epaint 0.37: its font fallback, skrifa outlines, epaint's
//! rasteriser and hinting) with the fonts the app installs (`theme::font_definitions()`), and
//! writes each glyph's coverage as read from the font atlas.
//!
//! Not compiled with the crate: `glyph_twins.py` copies it to `crates/ui-egui/examples/` for one
//! run and removes it. Usage: `glyph_raster <code points file> <output.jsonl>`; the input holds one
//! hexadecimal code point per line; the ASCII letters and digits and U+0378 (unassigned: the
//! fallback box) are always added. Every family egui is given, at 13 and 14 points, at 1 and 2
//! pixels per point. One JSON line per family, scale, size and code point: the coverage bytes
//! (hexadecimal, row by row), the size, the offset of the bitmap from the pen on the baseline, and
//! the advance.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, missing_docs)]
use std::io::Write;

use egui::{Color32, FontFamily, FontId};
use epaint::text::{Fonts, TextOptions};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let input = std::fs::read_to_string(&args[1]).expect("read the code points");
    let mut cps: Vec<u32> = input.lines().filter_map(|l| u32::from_str_radix(l.trim(), 16).ok()).collect();
    cps.extend((0x30..0x3A).chain(0x41..0x5B).chain(0x61..0x7B));
    cps.push(0x378);
    cps.sort_unstable();
    cps.dedup();
    let defs = mailcraft_ui_egui::theme::font_definitions();
    let options = TextOptions { max_texture_side: 8192, ..TextOptions::default() };
    let mut fonts = Fonts::new(options, defs.clone());
    let mut families: Vec<(String, FontFamily)> = defs.families.keys().map(|k| (format!("{k:?}"), k.clone())).collect();
    families.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2]).expect("create the output"));
    let chains: Vec<String> = families.iter().map(|(n, f)| format!("{n}={}", defs.families[f].join(","))).collect();
    writeln!(out, "{}", serde_json::json!({"families": chains, "code_points": cps.len()})).expect("write");
    for (name, family) in &families {
        for ppp in [1.0f32, 2.0] {
            for size in [13.0f32, 14.0] {
                for &cp in &cps {
                    let Some(ch) = char::from_u32(cp) else { continue };
                    let galley = fonts.with_pixels_per_point(ppp).layout_no_wrap(ch.to_string(), FontId::new(size, family.clone()), Color32::WHITE);
                    let Some(row) = galley.rows.first() else { continue };
                    let Some(g) = row.glyphs.first() else { continue };
                    let uv = g.uv_rect;
                    let (x0, y0, x1, y1) = (uv.min[0] as usize, uv.min[1] as usize, uv.max[0] as usize, uv.max[1] as usize);
                    let img = fonts.texture_atlas().image();
                    let w = img.size[0];
                    let mut hex = String::with_capacity((x1 - x0) * (y1 - y0) * 2);
                    for y in y0..y1 {
                        for x in x0..x1 {
                            hex.push_str(&format!("{:02x}", img.pixels[y * w + x].a()));
                        }
                    }
                    let line = serde_json::json!({"fam": name, "ppp": ppp, "size": size, "cp": cp, "w": x1 - x0, "h": y1 - y0,
                        "ox": (uv.offset.x * ppp).round(), "oy": (uv.offset.y * ppp).round(), "adv": (g.advance_width * ppp * 4.0).round() / 4.0, "a": hex});
                    writeln!(out, "{line}").expect("write");
                    if fonts.font_atlas_fill_ratio() > 0.7 {
                        fonts.begin_pass(options, Default::default());
                    }
                }
            }
        }
    }
}
