# HTML signature compatibility rules

> **Last reviewed:** 2026-12-09 · **Last updated:** 2026-12-09 · **Change:** major

This document records the clean-room provenance, exact detection scope, auto-fix behaviour, and
public reference sources for all 24 rules in `crates/html/src/compat.rs` (`Rule::ALL`).

## Clean-room provenance

- **Original implementation and identifiers:** All 24 rule identifiers (`OL-*` and `MC-*`), the Rust
  checker and auto-fix logic in `crates/html/src/compat.rs`, and the user-facing titles and
  explanations in `crates/ui-egui/src/compat.rs` are original MailCraft/OuroMail work licensed under
  MIT OR Apache-2.0. The `OL-*` prefix denotes rules targeting classic Outlook for Windows (the
  Microsoft Word HTML/CSS rendering engine) and common mail-client stripping behaviour; the `MC-*`
  prefix denotes MailCraft's own authored-HTML writer safety limits. Neither prefix is derived from
  any vendor specification or external linter rule set.
- **Public compatibility references:** The email-client support facts behind the 22 `OL-*` rules are
  cross-checked against the MIT-licensed [`caniemail`](https://github.com/hteumeuleu/caniemail)
  dataset (Copyright (c) 2019 Rémi Parmentier; see `NOTICE`), Microsoft's public
  [Word 2007 HTML and CSS Rendering Capabilities](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12))
  documentation, and public W3C, WHATWG, and IETF specifications. No third-party data file or prose
  is bundled or copied into the repository.
- **Internal writer limits:** The 2 `MC-*` rules mirror MailCraft's own HTML writer guards in
  `crates/html/src/authored.rs` and `crates/html/src/quote.rs` (`risky_style`), ensuring that the
  signature editor flags style constructs that the writer would refuse or strip on send.

## Rule reference (`Rule::ALL`)

The table below follows `Rule::ALL` order (22 `OL-*` rules in identifier order, then 2 `MC-*` rules).
`Error` findings block saving a signature; `Warning` findings are advisory.

| Rule ID | `Rule` variant | Severity | What it detects | Auto-fix | Verified public sources |
|---|---|---|---|---|---|
| `OL-BG-001` | `BackgroundImage` | Warning | CSS `background-image` (non-`none`, non-gradient) or `background` shorthand containing `url(...)`. | None | [caniemail: `css-background-image`](https://www.caniemail.com/features/css-background-image/), [caniemail: `css-background`](https://www.caniemail.com/features/css-background/), [Microsoft Word 2007 HTML/CSS](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12)) |
| `OL-BG-004` | `Gradient` | Warning | CSS gradient functions (`linear-gradient`, `radial-gradient`, `conic-gradient`, and `repeating-*` variants) in `background` or `background-image`. | None | [caniemail: `css-linear-gradient`](https://www.caniemail.com/features/css-linear-gradient/), [caniemail: `css-radial-gradient`](https://www.caniemail.com/features/css-radial-gradient/), [caniemail: `css-conic-gradient`](https://www.caniemail.com/features/css-conic-gradient/), [W3C CSS Images 3](https://www.w3.org/TR/css-images-3/#gradients) |
| `OL-BOX-007` | `RoundedCorners` | Warning | Non-zero `border-radius` or corner-specific `border-*-radius` declarations. | None | [caniemail: `css-border-radius`](https://www.caniemail.com/features/css-border-radius/), [Microsoft Word 2007 HTML/CSS](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12)) |
| `OL-BOX-008` | `BoxShadow` | Warning | `box-shadow` declarations other than `none`. | None | [caniemail: `css-box-shadow`](https://www.caniemail.com/features/css-box-shadow/), [Microsoft Word 2007 HTML/CSS](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12)) |
| `OL-COL-002` | `SpaceSeparatedColour` | Error | Space-separated `rgb()`, `rgba()`, `hsl()`, or `hsla()` colour syntax (CSS Color 4). | Yes (for 3-integer `rgb(...)`: converts to comma-separated) | [caniemail: `css-rgb`](https://www.caniemail.com/features/css-rgb/), [caniemail: `css-rgba`](https://www.caniemail.com/features/css-rgba/), [W3C CSS Color 4](https://www.w3.org/TR/css-color-4/#rgb-functions) |
| `OL-DEC-003` | `CssVariable` | Error | CSS custom property definitions (`--name:`) and `var()` references in `style` attributes or `<style>` rules. | Yes (for `var()` in inline `style` with a single unambiguous plain definition <= `MAX_FIX_BYTES`; none for definitions) | [caniemail: `css-variables`](https://www.caniemail.com/features/css-variables/), [W3C CSS Variables 1](https://www.w3.org/TR/css-variables-1/) |
| `OL-EL-002` | `FormControl` | Error | `<form>`, `<input>`, `<button>`, `<select>`, and `<textarea>` elements. | Yes for `<input>` and closed `<button>`, `<select>`, `<textarea>` (removes element); none for `<form>` | [caniemail: `html-form`](https://www.caniemail.com/features/html-form/), [caniemail: `html-input-text`](https://www.caniemail.com/features/html-input-text/), [caniemail: `html-button-submit`](https://www.caniemail.com/features/html-button-submit/), [caniemail: `html-select`](https://www.caniemail.com/features/html-select/), [caniemail: `html-textarea`](https://www.caniemail.com/features/html-textarea/), [Microsoft Word 2007 HTML/CSS](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12)) |
| `OL-EL-003` | `EmbeddedContent` | Error | `<iframe>`, `<object>`, and `<embed>` elements. | Yes for `<embed>` and closed `<iframe>`/`<object>` (removes element) | [caniemail: `html-object`](https://www.caniemail.com/features/html-object/), [Microsoft Word 2007 HTML/CSS](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12)), [WHATWG HTML](https://html.spec.whatwg.org/multipage/iframe-embed-object.html) |
| `OL-EL-004` | `MediaPlayer` | Error | `<video>` and `<audio>` elements. | Yes when end tag is present (removes element) | [caniemail: `html-video`](https://www.caniemail.com/features/html-video/), [caniemail: `html-audio`](https://www.caniemail.com/features/html-audio/), [WHATWG HTML](https://html.spec.whatwg.org/multipage/media.html) |
| `OL-FNT-002` | `NoGenericFontFamily` | Warning | `font-family` list not ending in `serif`, `sans-serif`, or `monospace` (ignoring CSS-wide keywords). | None | [caniemail: `css-at-font-face`](https://www.caniemail.com/features/css-at-font-face/), [W3C CSS Fonts 4](https://www.w3.org/TR/css-fonts-4/#generic-font-families), [Microsoft Word 2007 HTML/CSS](https://learn.microsoft.com/en-us/previous-versions/office/developer/office-2007/aa338201(v=office.12)) |
| `OL-IMG-001` | `SvgImage` | Error | `<img>` whose `src` has an `.svg` path extension or `data:image/svg+xml` MIME type. | None | [caniemail: `image-svg`](https://www.caniemail.com/features/image-svg/), [caniemail: `html-svg`](https://www.caniemail.com/features/html-svg/) |
| `OL-IMG-003` | `UnsupportedImageFormat` | Error | `<img>` whose `src` has a `.webp`, `.avif`, `.heic`, or `.heif` path extension or matching `data:image/...` MIME type. | None | [caniemail: `image-webp`](https://www.caniemail.com/features/image-webp/), [caniemail: `image-avif`](https://www.caniemail.com/features/image-avif/), [caniemail: `image-heif`](https://www.caniemail.com/features/image-heif/) |
| `OL-IMG-004` | `DataUriImage` | Error | `<img>` whose `src` uses the `data:` URI scheme (any media type). | None | [caniemail: `image-base64`](https://www.caniemail.com/features/image-base64/), [RFC 2397](https://datatracker.ietf.org/doc/html/rfc2397) |
| `OL-IMG-005` | `CssOnlyImageSize` | Error | `<img>` sized by inline CSS `width` or `height` without the matching HTML `width`/`height` attribute. | Yes (when every CSS size is a whole number of pixels: inserts missing HTML `width`/`height` attributes) | [caniemail: `css-width`](https://www.caniemail.com/features/css-width/), [caniemail: `css-height`](https://www.caniemail.com/features/css-height/), [caniemail: `html-width`](https://www.caniemail.com/features/html-width/), [caniemail: `html-height`](https://www.caniemail.com/features/html-height/) |
| `OL-LAY-001` | `Flexbox` | Warning | `display: flex` or `display: inline-flex`. | None | [caniemail: `css-display-flex`](https://www.caniemail.com/features/css-display-flex/) |
| `OL-LAY-002` | `Grid` | Warning | `display: grid` or `display: inline-grid`. | None | [caniemail: `css-display-grid`](https://www.caniemail.com/features/css-display-grid/) |
| `OL-LAY-003` | `Float` | Warning | `float` declaration other than `none`. | None | [caniemail: `css-float`](https://www.caniemail.com/features/css-float/) |
| `OL-LAY-004` | `Positioned` | Warning | `position: absolute`, `position: fixed`, or `position: relative`. | None | [caniemail: `css-position`](https://www.caniemail.com/features/css-position/) |
| `OL-LAY-005` | `MinMaxWidth` | Warning | `max-width` or `min-width` (other than `none`) on anything other than a `<table>` element or table-only selector. | None | [caniemail: `css-max-width`](https://www.caniemail.com/features/css-max-width/), [caniemail: `css-min-width`](https://www.caniemail.com/features/css-min-width/) |
| `OL-SEL-003` | `GeneratedContent` | Error | `<style>` rule targeting `::before` or `::after` that sets `content`. | None | [caniemail: `css-pseudo-element-before`](https://www.caniemail.com/features/css-pseudo-element-before/), [caniemail: `css-pseudo-element-after`](https://www.caniemail.com/features/css-pseudo-element-after/), [W3C CSS Pseudo-Elements 4](https://www.w3.org/TR/css-pseudo-4/#generated-content) |
| `OL-UNIT-001` | `RemUnit` | Warning | CSS length using the `rem` unit. | None | [caniemail: `css-unit-rem`](https://www.caniemail.com/features/css-unit-rem/), [W3C CSS Values 4](https://www.w3.org/TR/css-values-4/#rem) |
| `OL-UNIT-002` | `ViewportUnit` | Warning | CSS length using `vw`, `vh`, `vmin`, or `vmax`. | None | [caniemail: `css-unit-vw`](https://www.caniemail.com/features/css-unit-vw/), [caniemail: `css-unit-vh`](https://www.caniemail.com/features/css-unit-vh/), [caniemail: `css-unit-vmin`](https://www.caniemail.com/features/css-unit-vmin/), [caniemail: `css-unit-vmax`](https://www.caniemail.com/features/css-unit-vmax/), [W3C CSS Values 4](https://www.w3.org/TR/css-values-4/#viewport-relative-lengths) |
| `MC-CSS-001` | `StylesheetNotSendable` | Error | `<style>` sheet refused by MailCraft's authored-signature writer (non-`@media` at-rules such as `@import`, `url(`, unscopable selectors, escapes, comments in selectors/preludes, risky style constructs, or size/nesting caps). | None | Internal MailCraft contract: `crates/html/src/authored.rs` (`authored_fragment_with_rebound_cids`, `guard`) |
| `MC-CSS-002` | `StyleNotSendable` | Error | Inline `style` attribute dropped whole by MailCraft's HTML writer because it contains a construct that could fetch or execute content (`url(`, `image(`, `image-set(`, `expression(`, `@import`, `behavior`, `-moz-binding`, `javascript:`, `vbscript:`). | None | Internal MailCraft contract: `crates/html/src/quote.rs` (`risky_style`, `RISKY_STYLE`), called by `crates/html/src/authored.rs` and `crates/html/src/compat.rs` |

## Upstream alignment notes

- **`OL-IMG-004` (`DataUriImage`) and upstream MailCraft PR #2516:** `OL-IMG-004` currently reports
  `data:` URI images as `Severity::Error` so authors attach signature pictures as `cid:` parts
  instead. Upstream MailCraft PR #2516 converts `data:` pictures to `cid:` parts automatically;
  when submitting the split compatibility-checker PRs upstream, reconcile `OL-IMG-004` against PR
  #2516 (for example, downgrading, removing, or scoping it to unconvertible `data:` payloads once
  automatic `cid:` conversion is present).
- **Rule identifier stability:** The `OL-*` and `MC-*` identifiers remain stable in OuroMail
  (`Rule::id` is pinned by tests in `crates/html/tests/compat.rs`, `crates/html/tests/compat_rules.rs`,
  and `crates/html/tests/compat_provenance.rs`). Because user-facing prose is resolved by `Rule` enum
  variant in `crates/ui-egui/src/compat.rs` rather than hard-coded in strings, renaming prefixes (for
  instance to plain `MC-*` identifiers) for upstream MailCraft requires changing only `Rule::id` and
  its rule-ID tests if upstream maintainers prefer that convention.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-09 | major | First version: clean-room provenance, 24-rule reference table (`OL-*` and `MC-*`), verified `caniemail`/spec citations, and upstream PR #2516 alignment notes (OuroMail #8) |
