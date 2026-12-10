// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Provenance regression checks for the HTML signature compatibility rules
//! ([`mailcraft_html::compat::Rule`]): every rule in [`Rule::ALL`] is documented in
//! `docs/signature-compat-rules.md`, `NOTICE` attributes `caniemail` under its MIT license, and
//! `crates/html` carries no unexplained `"rulebook"` references.

#![cfg(not(target_arch = "wasm32"))]

use std::fs;
use std::path::{Path, PathBuf};

use mailcraft_html::compat::Rule;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_compat_rule_is_documented_with_provenance() {
    let path = repo_root().join("docs/signature-compat-rules.md");
    let doc = fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    assert_eq!(Rule::ALL.len(), 24, "expected 24 compatibility rules");
    for rule in Rule::ALL {
        let token = format!("`{}`", rule.id());
        assert!(doc.contains(&token), "docs/signature-compat-rules.md is missing rule id {token}");
    }
    assert!(doc.contains("## Revision history"), "docs/signature-compat-rules.md must carry a Revision history table");
    assert!(doc.contains("caniemail"), "docs/signature-compat-rules.md must attribute caniemail");
    assert!(doc.contains("MIT"), "docs/signature-compat-rules.md must state caniemail MIT licensing");
}

#[test]
fn notice_attributes_caniemail_under_mit() {
    let path = repo_root().join("NOTICE");
    let notice = fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    assert!(notice.contains("caniemail"), "NOTICE must mention caniemail");
    assert!(notice.contains("Copyright (c) 2019 Rémi Parmentier"), "NOTICE must carry caniemail copyright line");
    assert!(notice.contains("https://github.com/hteumeuleu/caniemail"), "NOTICE must link to the caniemail repository");
    assert!(notice.contains("MIT License"), "NOTICE must state the MIT License for caniemail");
}

#[test]
fn compat_crate_has_no_rulebook_references() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in ["src/compat.rs", "tests/compat_rules.rs"] {
        let path = manifest_dir.join(rel);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        assert!(!text.to_ascii_lowercase().contains("rulebook"), "{rel} still contains an unexplained \"rulebook\" reference");
    }
}
