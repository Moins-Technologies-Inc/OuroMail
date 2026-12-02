// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A paragraph laid out before egui made its font atlas anew is laid out again. A change of
//! theme changes how egui writes glyphs into the atlas (its text options differ between light and
//! dark), and egui then starts a new atlas at the next pass: a galley kept from before points at
//! places in the atlas that now hold other glyphs, and draws as fragments of other letters (seen
//! in a pop-out compose window turned light in its first frame). How full the atlas is need not
//! drop when that happens: what the rest of the window lays out before the body can fill the new
//! atlas as far as the old one.

use mailcraft_model::rich::{Paragraph, Run};

use super::*;

const TEXT: &str = "mispelt editors have verbose prose.";

fn key() -> LayoutKey {
    LayoutKey { width: 600, dark: false, scale: 1.0f32.to_bits(), plain: false, pictures: 0, families: 0 }
}

fn paragraphs() -> Vec<Paragraph> {
    vec![Paragraph { runs: vec![Run::plain(TEXT)], ..Default::default() }]
}

fn frame(ctx: &egui::Context, mut run: impl FnMut(&egui::Context)) {
    ctx.run_ui(egui::RawInput::default(), |ui| run(ui.ctx())).textures_delta.clear();
}

#[test]
fn a_paragraph_kept_from_before_a_new_font_atlas_is_laid_out_again() {
    let ctx = egui::Context::default();
    frame(&ctx, |_| {});
    let (t, text) = (Tokens::light(), paragraphs());
    let mut layout = Layout::default();
    frame(&ctx, |ctx| {
        layout.sync(ctx, &text, &[], key(), &t, 600.0);
    });
    assert_eq!(layout.laid, 1);
    let filled = ctx.fonts(|f| f.font_atlas_fill_ratio());
    let options = ctx.fonts(|f| *f.options());

    // The window turns light: at its next pass egui writes glyphs another way, in a new atlas.
    ctx.set_visuals(egui::Visuals::light());
    frame(&ctx, |ctx| {
        assert_ne!(ctx.fonts(|f| *f.options()), options, "the light theme writes glyphs another way");
        // The rest of the window, laid out first, fills the new atlas as far as the old one was.
        Layout::default().sync(ctx, &text, &[], key(), &t, 600.0);
        assert!(ctx.fonts(|f| f.font_atlas_fill_ratio()) >= filled);
        layout.sync(ctx, &text, &[], key(), &t, 600.0);
    });
    assert_eq!(layout.laid, 2, "the body's paragraph still points into the atlas egui let go of");

    // Nothing changed since: the paragraph is kept.
    frame(&ctx, |ctx| {
        layout.sync(ctx, &text, &[], key(), &t, 600.0);
    });
    assert_eq!(layout.laid, 2);
}
