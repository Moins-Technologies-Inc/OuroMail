// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
#[test]
fn range_uses_characters_keeps_first_style_and_undoes_in_one_step() {
    let mut body = RichBody::from_plain("😀 café documet end");
    body.select(7, 14).unwrap();
    body.toggle_bold().unwrap();
    body.set_link(Some("https://proof.example")).unwrap();
    let before = body.clone();
    body.replace_range(7, 14, "document").unwrap();
    assert_eq!(body.plain(), "😀 café document end");
    assert_eq!(body.selection(), Selection::caret(15));
    let style = body.text().style_at(8);
    assert!(style.bold);
    assert_eq!(style.link.as_deref(), Some("https://proof.example"));
    assert!(body.undo());
    assert_eq!(body.text(), before.text());
    assert_eq!(body.selection(), before.selection());
    assert!(body.redo());
    assert_eq!(body.plain(), "😀 café document end");
}
#[test]
fn invalid_range_is_atomic_and_never_panics() {
    let mut body = RichBody::from_plain("😀 café");
    for (from, to) in [(8, 9), (usize::MAX, usize::MAX), (4, 2), (0, usize::MAX)] {
        let before = body.clone();
        assert!(body.replace_range(from, to, "x").is_err());
        assert_eq!(body, before);
    }
    let before = body.clone();
    body.replace_range(3, 3, "x").unwrap();
    assert_eq!(body, before);
}
