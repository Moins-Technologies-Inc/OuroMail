// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The proofing port joined into OuroMail: the twelve proofing commands are registered and run
//! through the registry, and a draft's own proofing languages (local data, CONTRACT §5) stay on
//! this computer along the paths that are new here: a category rename that reaches the mail and
//! events only the server has (#851), Send Again on a draft moved into the Outbox (#1747), and
//! Undo/Redo of the draft's deletion.
//!
//! Synthetic mailboxes and `.example` addresses only; nothing is sent anywhere: every "server" is a
//! request this test reads, or a result it hands back.

use mailcraft_engine::{Session, sample};
use mailcraft_model::proof::Language;
use mailcraft_model::remote::{CategoriesDownload, CategoriesUploaded, CategoryOutcome, CategoryResult};
use mailcraft_model::{Category, FolderKind, Id, Mailbox, Message, Rgb};
use serde_json::{Value, json};

const NOW: i64 = 1_750_000_000;

/// The twelve command ids the proofing port registers (CONTRACT §4).
const PROOF_COMMANDS: [&str; 12] = [
    "proof.check",
    "proof.suggest",
    "proof.status",
    "proof.set",
    "proof.addWord",
    "proof.removeWord",
    "proof.ignoreRule",
    "proof.forgetRules",
    "review.spelling",
    "proof.change",
    "proof.ignore",
    "proof.close",
];

/// The languages every draft here chose for itself.
const CHOSEN: [&str; 2] = ["fr-CA", "en-US"];

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn present(m: &Message) {
    assert_eq!(m.proof_languages, Some(vec![Language::FrCa, Language::EnUs]), "the draft keeps its own languages");
}

fn absent(m: &Message) {
    assert!(m.proof_languages.is_none(), "a copy that leaves, or mail that was sent, has no proofing languages");
}

/// Nothing of the local proofing choice is in what a host is handed.
fn carries_none(what: &str, v: &Value) {
    let text = v.to_string();
    assert!(!text.contains("proofLanguages") && !text.contains("proof_languages"), "{what}: {text}");
    for code in CHOSEN {
        assert!(!text.contains(code), "{what} carries the language {code}: {text}");
    }
}

#[test]
fn the_twelve_proofing_commands_are_registered_and_described() {
    let registry = mailcraft_engine::cmd::registry();
    let described = registry.describe().to_string();
    for id in PROOF_COMMANDS {
        assert!(registry.get(id).is_some(), "{id} is not registered");
        assert!(described.contains(&format!("\"{id}\"")), "{id} is not in the command list agents read");
    }
    // Each runs through the registry on the sample mailbox without parameters: an answer or a
    // refusal in words, and never a panic (Session::run's guard would turn one into an error, so
    // the refusal is checked to be one of the command's own).
    for id in PROOF_COMMANDS {
        let mut s = Session::at(sample::mailbox(NOW, 0), NOW, 0);
        if let Err(e) = s.run(id, &json!({})) {
            let said = e.to_string();
            assert!(!said.to_ascii_lowercase().contains("panic"), "{id}: {said}");
        }
    }
    let mut s = Session::at(sample::mailbox(NOW, 0), NOW, 0);
    let status = run(&mut s, "proof.status", json!({}));
    assert!(status.is_object(), "{status}");
}

/// A Microsoft account whose server lists "Holiday", lets the list be changed, and holds a saved
/// draft that chose its own proofing languages.
fn microsoft_with_a_draft() -> (Session, Id, Id) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    s.mailbox.categories.clear();
    let a = run(&mut s, "account.add", json!({"email": "a@example.org", "kind": "microsoft"}))["id"].as_u64().expect("an account");
    let green = Rgb(0x2E, 0x8B, 0x57);
    let download = CategoriesDownload {
        account: a,
        email: "a@example.org".into(),
        categories: vec![Category { name: "Holiday".into(), color: green }],
        complete: true,
    };
    run(&mut s, "sync.applyCategories", json!({"download": download}));
    run(&mut s, "sync.categoryWrites", json!({"account": a, "allowed": true}));
    run(&mut s, "mail.new", json!({"account": a, "to": "other@proof.example", "subject": "Synthetic", "body": "the document"}));
    run(&mut s, "compose.set", json!({"proofLanguages": CHOSEN}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().expect("a saved draft");
    run(&mut s, "compose.close", json!({}));
    present(s.mailbox.message(draft).expect("the draft"));
    (s, a, draft)
}

/// A category rename reaches the server's own mail and events through requests of ids and names
/// (`crates/net/src/graph/recategorize.rs`, `crates/model/src/category_sweep.rs`): a draft's local
/// proofing languages are in none of them, while the mailbox file keeps them.
#[test]
fn a_category_rename_sweep_carries_names_only_while_a_draft_keeps_its_languages() {
    let (mut s, a, draft) = microsoft_with_a_draft();
    run(&mut s, "category.rename", json!({"account": a, "from": "Holiday", "to": "Holiday 2026"}));
    // The server takes the new name first (the categories' job), then the sweep is asked for.
    let upload = run(&mut s, "sync.categoryChanges", json!({"account": a}));
    carries_none("the categories' job", &upload);
    let sent: Vec<mailcraft_model::remote::CategoryChange> = serde_json::from_value(upload["changes"].clone()).expect("changes");
    assert!(!sent.is_empty(), "the categories' job has the new name to create");
    let outcomes = sent
        .iter()
        .map(|c| CategoryOutcome {
            kind: c.kind,
            name: c.name.clone(),
            color: c.color,
            result: CategoryResult::Done,
            error: String::new(),
            found: false,
        })
        .collect();
    let result = CategoriesUploaded { account: a, email: "a@example.org".into(), outcomes, ..Default::default() };
    run(&mut s, "sync.applyCategoryChanges", json!({"result": result}));

    let mail = run(&mut s, "sync.graphRequest", json!({"account": a}));
    assert!(mail["rename"].is_object(), "the mail run is asked for the sweep (non-vacuous): {mail}");
    carries_none("the Graph mail run", &mail);
    let events = run(&mut s, "sync.eventChanges", json!({"account": a}));
    assert!(events["rename"].is_object(), "the calendar job is asked for the sweep (non-vacuous): {events}");
    carries_none("the calendar job", &events);
    carries_none("the waiting sweeps", &serde_json::to_value(&s.mailbox.category_sweeps).expect("sweeps"));
    let sync = run(&mut s, "sync.request", json!({"account": a}));
    carries_none("sync.request", &sync);

    // Local data stays local: the mailbox file keeps the draft's choice.
    let written = mailcraft_engine::io::write_mailbox(&s.mailbox).expect("the mailbox file");
    let back = mailcraft_engine::io::read_mailbox(&written).expect("read back");
    present(back.message(draft).expect("the draft in the file"));
}

/// An IMAP account's draft that chose its languages, saved, closed and moved into the Outbox.
fn imap_draft_in_outbox() -> (Session, Id, Id) {
    let mut s = Session::at(sample::mailbox(NOW, 0), NOW, 0);
    let a = run(
        &mut s,
        "account.add",
        json!({"email": "test@proof.example", "incoming": {"host": "imap.proof.example"}, "outgoing": {"host": "smtp.proof.example", "port": 587, "security": "starttls"}}),
    )["id"]
        .as_u64()
        .expect("an account");
    run(&mut s, "sync.waitBeforeSending", json!({"seconds": 0}));
    run(&mut s, "mail.new", json!({"account": a, "to": "other@proof.example", "subject": "Plans", "body": "the document"}));
    run(&mut s, "compose.set", json!({"proofLanguages": CHOSEN}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().expect("a saved draft");
    run(&mut s, "compose.close", json!({}));
    let outbox = s.mailbox.folder_of_kind(a, FolderKind::Outbox).expect("an Outbox");
    run(&mut s, "mail.move", json!({"ids": [draft], "folder": outbox}));
    (s, a, draft)
}

/// #1747: a draft moved into the Outbox is still a draft and keeps its languages; Send Again
/// refuses it and changes nothing; opened, it brings its languages back into the editor; sent with
/// Send, the copy that leaves has none, and neither has the message filed in Sent Items.
#[test]
fn send_again_leaves_a_drafts_languages_with_the_draft_and_the_sent_copy_has_none() {
    let (mut s, a, draft) = imap_draft_in_outbox();
    let m = s.mailbox.message(draft).expect("the draft");
    assert!(m.draft);
    assert_eq!(m.held, mailcraft_model::DRAFT_MOVED_INTO_OUTBOX);
    present(m);
    let refused = s.run("mail.sendAgain", &json!({"id": draft})).expect_err("Send Again refuses a draft").to_string();
    assert!(refused.contains("draft: open it and send it"), "{refused}");
    present(s.mailbox.message(draft).expect("the draft"));
    let request = mailcraft_engine::cmd::account::sync_request(&s, a).expect("a request");
    assert!(request.outbox.iter().all(|m| m.id != draft), "a draft in the Outbox does not go by itself");
    carries_none("sync.request with the draft in the Outbox", &run(&mut s, "sync.request", json!({"account": a})));

    run(&mut s, "mail.editDraft", json!({"id": draft}));
    let chosen = s.compose.as_ref().and_then(|c| c.proof_languages.clone());
    assert_eq!(chosen, Some(vec![Language::FrCa, Language::EnUs]), "the editor has the draft's own languages again");
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().expect("sent");
    present(s.mailbox.message(id).expect("the local Outbox copy, recoverable until it is sent"));
    let request = mailcraft_engine::cmd::account::sync_request(&s, a).expect("a request");
    assert_eq!(request.outbox.len(), 1, "non-vacuous: the message goes");
    absent(&request.outbox[0]);
    carries_none("sync.request with the message to send", &run(&mut s, "sync.request", json!({"account": a})));
    run(&mut s, "sync.apply", json!({"result": {"account": a, "sent": [id]}}));
    let m = s.mailbox.message(id).expect("filed");
    assert_eq!(Some(m.folder), s.mailbox.folder_of_kind(a, FolderKind::Sent));
    absent(m);
}

/// Deleting a draft and undoing it brings the draft back with its own languages; redo deletes it
/// again, and a second undo still has them.
#[test]
fn undo_and_redo_of_a_drafts_deletion_keep_its_languages() {
    let (mut s, a, draft) = microsoft_with_a_draft();
    let drafts = s.mailbox.folder_of_kind(a, FolderKind::Drafts).expect("Drafts");
    assert_eq!(s.mailbox.message(draft).map(|m| m.folder), Some(drafts));
    run(&mut s, "mail.delete", json!({"ids": [draft]}));
    run(&mut s, "edit.undo", json!({}));
    let m = s.mailbox.message(draft).expect("back");
    assert_eq!(m.folder, drafts, "undo puts the draft back");
    present(m);
    run(&mut s, "edit.redo", json!({}));
    assert_ne!(s.mailbox.message(draft).map(|m| m.folder), Some(drafts), "redo deletes it again");
    run(&mut s, "edit.undo", json!({}));
    present(s.mailbox.message(draft).expect("back again"));
}
