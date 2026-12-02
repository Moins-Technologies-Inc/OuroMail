// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_engine::{Session, sample};
use mailcraft_model::proof::Language;
use mailcraft_model::sync::{DraftBody, DraftState};
use mailcraft_model::{FolderKind, Id, Message, Queued};
use serde_json::{Value, json};
fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}
fn writing() -> (Session, Id) {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    let a=run(&mut s,"account.add",json!({"email":"test@proof.example","incoming":{"host":"imap.proof.example"},"outgoing":{"host":"smtp.proof.example","port":587,"security":"starttls"}}))["id"].as_u64().unwrap();
    run(&mut s, "sync.waitBeforeSending", json!({"seconds":0}));
    run(&mut s, "mail.new", json!({"account":a,"to":"other@proof.example","subject":"Synthetic","body":"the document"}));
    run(&mut s, "compose.set", json!({"proofLanguages":["fr-CA","en-US"]}));
    (s, a)
}
fn present(m: &Message) {
    assert_eq!(m.proof_languages, Some(vec![Language::FrCa, Language::EnUs]));
}
fn absent(m: &Message) {
    assert!(m.proof_languages.is_none());
    assert!(m.draft_signature.is_none());
}
#[test]
fn proof_local_metadata_never_enters_any_server_handoff() {
    let (mut s, a) = writing();
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    present(s.mailbox.message(draft).unwrap());
    let local = s.mailbox.message(draft).unwrap().clone();
    let before = DraftState::of(&local);
    let body = DraftBody::of(&local);
    let stripped = local.clone().for_server();
    absent(&stripped);
    assert_eq!(DraftState::of(&stripped), before);
    assert_eq!(DraftBody::of(&stripped), body);
    let written = mailcraft_engine::io::write_mailbox(&s.mailbox).unwrap();
    let back = mailcraft_engine::io::read_mailbox(&written).unwrap();
    present(back.message(draft).unwrap());
    // A synthetic queued draft really reaches the placement builder; ordinary draft moves do not.
    s.mailbox.queued.push(Queued::PlaceMessage { account: a, message: draft, marker: "proof-fixture".into(), copy: true, from: None });
    let request = mailcraft_engine::cmd::account::sync_request(&s, a).unwrap();
    assert_eq!(request.places.len(), 1, "non-vacuous queued draft placement");
    absent(&request.places[0].message);
    assert!(!serde_json::to_string(&request).unwrap().contains("proofLanguages"));
    let response = run(&mut s, "sync.request", json!({"account":a}));
    assert_eq!(response["places"].as_array().unwrap().len(), 1);
    assert!(!response.to_string().contains("proofLanguages"));
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    present(s.mailbox.message(id).unwrap());
    let request = mailcraft_engine::cmd::account::sync_request(&s, a).unwrap();
    assert_eq!(request.outbox.len(), 1);
    absent(&request.outbox[0]);
}
#[test]
fn proof_local_metadata_survives_unsend_and_clears_on_sent() {
    let (mut s, a) = writing();
    run(&mut s, "sync.waitBeforeSending", json!({"seconds":10}));
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    present(s.mailbox.message(id).unwrap());
    run(&mut s, "compose.undoSend", json!({}));
    assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::FrCa, Language::EnUs]));
    run(&mut s, "sync.waitBeforeSending", json!({"seconds":0}));
    let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
    present(s.mailbox.message(id).unwrap());
    run(&mut s, "sync.apply", json!({"result":{"account":a,"sent":[id]}}));
    let m = s.mailbox.message(id).unwrap();
    assert_eq!(Some(m.folder), s.mailbox.folder_of_kind(a, FolderKind::Sent));
    absent(m);
}
#[test]
fn internet_message_writers_ignore_local_metadata_but_local_json_keeps_it() {
    let m: Message = serde_json::from_value(json!({"draft":true,"proofLanguages":["fr-CA"],"subject":"Synthetic","body":{"text":"hello"}})).unwrap();
    let mut plain = m.clone();
    plain.proof_languages = None;
    let opts = mailcraft_mime_model::WriteOptions::default();
    assert_eq!(mailcraft_mime_model::write(&m, &opts), mailcraft_mime_model::write(&plain, &opts));
    assert_eq!(mailcraft_mime_model::write_placed(&m, &opts, "fixture"), mailcraft_mime_model::write_placed(&plain, &opts, "fixture"));
    assert_eq!(mailcraft_mime_model::write_mbox(&[&m], &opts), mailcraft_mime_model::write_mbox(&[&plain], &opts));
    assert!(serde_json::to_string(&m).unwrap().contains("proofLanguages"));
}
#[test]
fn malformed_or_unknown_saved_metadata_is_lenient_none() {
    for v in [json!(["xx-XX"]), json!("en-CA"), json!([false]), json!({}), Value::Null] {
        let m: Message = serde_json::from_value(json!({"proofLanguages":v})).unwrap();
        assert!(m.proof_languages.is_none());
    }
}

#[test]
fn graph_exchange_jmap_requests_and_property_dtos_keep_metadata_local() {
    use mailcraft_model::sync::{SendDone, SendOutcome, ServerDraft, ServerMessage};
    use mailcraft_model::{Account, AccountKind, JmapServer, Mailbox};
    let mut s = Session::at(Mailbox::with_local_account("", ""), 1_750_000_000, 0);
    let graph = run(&mut s, "account.add", json!({"email":"test@graph.example","kind":"microsoft"}))["id"].as_u64().unwrap();
    let ews = run(&mut s, "account.add", json!({"email":"test@ews.example","kind":"exchange","ews":{"url":"https://ews.example/EWS/Exchange.asmx"}}))
        ["id"]
        .as_u64()
        .unwrap();
    let jmap = s.mailbox.add_account(Account {
        email: "test@jmap.example".into(),
        kind: AccountKind::Jmap,
        jmap: Some(JmapServer { session: "https://jmap.example/.well-known/jmap".into(), bearer: true }),
        ..Default::default()
    });
    run(&mut s, "sync.waitBeforeSending", json!({"seconds":0}));
    for (label, account) in [("graph", graph), ("ews", ews), ("jmap", jmap)] {
        run(&mut s, "mail.new", json!({"account":account,"to":"other@proof.example","subject":"Synthetic","body":"hello"}));
        run(&mut s, "compose.set", json!({"proofLanguages":["fr-CA","en-US"]}));
        let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
        // Exercise the common property DTO with an explicit synthetic pending server draft.
        s.mailbox.message_mut(draft).unwrap().server_draft.get_or_insert_with(|| ServerDraft {
            marker: format!("fixture-{label}"),
            pending: true,
            ..Default::default()
        });
        let m = s.mailbox.message(draft).unwrap();
        present(m);
        let dto = mailcraft_engine::cmd::graph_drafts::draft_up(m).unwrap();
        assert!(!serde_json::to_string(&dto).unwrap().contains("proofLanguages"));
        let mut stripped = m.clone();
        stripped.proof_languages = None;
        assert_eq!(mailcraft_engine::cmd::graph_drafts::draft_up(&stripped), Some(dto));
        let folder = s.mailbox.message(draft).unwrap().folder;
        s.mailbox.folder_mut(folder).unwrap().server =
            Some(mailcraft_model::ServerFolder { id: format!("fixture-folder-{label}"), ..Default::default() });
        s.mailbox.queued.push(Queued::PlaceMessage { account, message: draft, marker: format!("fixture-{label}"), copy: true, from: None });
        let (places, count) = mailcraft_engine::cmd::graph_place::place_changes(&s, account, 10);
        assert_eq!(count, 1, "{label}: non-vacuous placement");
        assert_eq!(places.len(), 1);
        assert!(!serde_json::to_string(&places).unwrap().contains("proofLanguages"));
        let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
        present(s.mailbox.message(id).unwrap());
        let sends = mailcraft_engine::cmd::graph_send::sends(&s, account);
        assert_eq!(sends.len(), 1, "{label}: non-vacuous sends");
        if let Some(m) = &sends[0].mime {
            absent(m);
        }
        assert!(!serde_json::to_string(&sends).unwrap().contains("proofLanguages"));
        // The sent-as-server-draft branch changes fields directly rather than Mailbox::move_message.
        {
            let m = s.mailbox.message_mut(id).unwrap();
            m.server = Some(ServerMessage { id: "fixture-server-id".into(), ..Default::default() });
            m.server_draft = Some(ServerDraft { marker: "fixture-marker".into(), ..Default::default() });
        }
        let lang = s.interface_language;
        mailcraft_engine::cmd::graph_send::send_done_at(
            &mut s.mailbox,
            account,
            &SendDone { message: id, outcome: SendOutcome::Sent, ..Default::default() },
            lang,
            &mut vec![],
            Some(1_750_000_000),
        );
        if let Some(m) = s.mailbox.message(id) {
            absent(m);
        }
    }
}
#[test]
fn held_failed_cancelled_and_moved_lifecycles_keep_only_recoverable_languages() {
    for how in ["hold", "cancel", "move", "delete", "copy"] {
        let (mut s, a) = writing();
        let id = run(&mut s, "compose.sendLater", json!({"at":1_750_003_600}))["id"].as_u64().unwrap();
        present(s.mailbox.message(id).unwrap());
        match how {
            "hold" => {
                run(&mut s, "sync.apply", json!({"result":{"account":a,"errors":["Synthetic failure"]}}));
                present(s.mailbox.message(id).unwrap());
            }
            "cancel" => {
                run(&mut s, "mail.cancelSend", json!({"id":id}));
                present(s.mailbox.message(id).unwrap());
                run(&mut s, "mail.editDraft", json!({"id":id}));
                assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::FrCa, Language::EnUs]));
            }
            _ => {
                let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
                let command = match how {
                    "move" => "mail.move",
                    "copy" => "mail.copy",
                    _ => "mail.delete",
                };
                run(&mut s, command, json!({"ids":[id],"folder":inbox}));
                if how == "copy" {
                    for m in s.mailbox.messages_in(inbox) {
                        absent(m);
                    }
                } else {
                    absent(s.mailbox.message(id).unwrap());
                }
            }
        }
    }
}
#[test]
fn explicit_exports_clipboard_and_forward_attachment_do_not_export_language_choice() {
    let (mut s, _) = writing();
    let id = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    let folder = s.mailbox.message(id).unwrap().folder;
    for (command, params) in [("file.exportMessage", json!({"id":id})), ("file.exportFolder", json!({"id":folder}))] {
        let result = run(&mut s, command, params);
        let bytes = mailcraft_engine::cmd::base64_decode(result["data"].as_str().unwrap()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("proofLanguages"));
    }
    run(&mut s, "compose.select", json!({"from":0,"to":12}));
    let clipboard = run(&mut s, "edit.copy", json!({}));
    assert!(!clipboard.to_string().contains("proofLanguages"));
    run(&mut s, "mail.forwardAsAttachment", json!({"ids":[id]}));
    let files = &s.compose.as_ref().unwrap().attachments;
    assert_eq!(files.len(), 1);
    assert!(!String::from_utf8_lossy(&files[0].data).contains("proofLanguages"));
}

fn server_draft_fixture() -> (mailcraft_model::Mailbox, Id, mailcraft_engine::cmd::graph_down::ServerIndex, Id) {
    use mailcraft_model::sync::{GraphMessage, MessagePage, ServerMessage};
    use mailcraft_model::{AccountKind, Mailbox, ServerFolder};
    let mut mb = Mailbox::with_local_account("owner@proof.example", "Synthetic");
    let account = mb.accounts[0].id;
    mb.accounts[0].kind = AccountKind::Microsoft;
    for (kind, id) in [(FolderKind::Drafts, "FD"), (FolderKind::Sent, "FS")] {
        let folder = mb.folder_of_kind(account, kind).unwrap();
        mb.folder_mut(folder).unwrap().server = Some(ServerFolder { id: id.into(), ..Default::default() });
    }
    let page = MessagePage {
        folder: "FD".into(),
        messages: vec![GraphMessage {
            server: ServerMessage { id: "draft-fixture".into(), folder: "FD".into(), change_key: "CK1".into(), ..Default::default() },
            draft: Some(true),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut index = mailcraft_engine::cmd::graph_down::ServerIndex::default();
    mailcraft_engine::cmd::graph_down::take_page(&mut mb, &mut index, account, &page, &mut Default::default());
    let id = mb.messages.values().find(|m| m.account == account).unwrap().id;
    mb.message_mut(id).unwrap().proof_languages = Some(vec![Language::FrCa, Language::EnUs]);
    (mb, account, index, id)
}
#[test]
fn server_draft_refresh_and_conflict_preserve_the_local_choice() {
    use mailcraft_engine::cmd::graph_down::{take_fetched, take_page};
    use mailcraft_model::sync::{GraphMessage, MessagePage, ServerMessage};
    let (mut mb, account, mut index, id) = server_draft_fixture();
    let mime = b"From: owner@proof.example\r\nSubject: Synthetic\r\n\r\nhello\r\n";
    assert!(take_fetched(&mut mb, &mut index, account, "draft-fixture", mime));
    present(mb.message(id).unwrap());
    for (key, pending) in [("CK2", false), ("CK3", true)] {
        mb.message_mut(id).unwrap().server_draft.as_mut().unwrap().pending = pending;
        let page = MessagePage {
            folder: "FD".into(),
            messages: vec![GraphMessage {
                server: ServerMessage { id: "draft-fixture".into(), folder: "FD".into(), change_key: key.into(), ..Default::default() },
                draft: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        };
        take_page(&mut mb, &mut index, account, &page, &mut Default::default());
        present(mb.message(id).unwrap());
    }
    assert_eq!(mb.messages.values().filter(|m| m.account == account).count(), 2, "the conflict really kept both versions");
}
#[test]
fn a_draft_sent_elsewhere_releases_local_languages_when_delta_marks_it_sent() {
    use mailcraft_model::sync::{GraphMessage, MessagePage, ServerMessage};
    let (mut mb, account, mut index, id) = server_draft_fixture();
    present(mb.message(id).unwrap());
    let page = MessagePage {
        folder: "FS".into(),
        messages: vec![GraphMessage {
            server: ServerMessage { id: "draft-fixture".into(), folder: "FS".into(), change_key: "CK2".into(), ..Default::default() },
            draft: Some(false),
            ..Default::default()
        }],
        ..Default::default()
    };
    mailcraft_engine::cmd::graph_down::take_page(&mut mb, &mut index, account, &page, &mut Default::default());
    let m = mb.message(id).unwrap();
    assert!(!m.draft);
    absent(m);
}
#[test]
fn actual_held_send_results_preserve_a_recoverable_language_choice() {
    use mailcraft_model::sync::{SendDone, SendOutcome};
    for lost in [false, true] {
        let (mut s, account) = writing();
        let id = run(&mut s, "compose.send", json!({}))["id"].as_u64().unwrap();
        let lang = s.interface_language;
        mailcraft_engine::cmd::graph_send::send_done_at(
            &mut s.mailbox,
            account,
            &SendDone { message: id, outcome: SendOutcome::Held { lost, why: "Synthetic failure".into() }, ..Default::default() },
            lang,
            &mut vec![],
            Some(1_750_000_000),
        );
        let m = s.mailbox.message(id).unwrap();
        assert!(!m.held.is_empty());
        present(m);
        run(&mut s, "mail.sendAgain", json!({"id":id}));
        present(s.mailbox.message(id).unwrap());
        run(&mut s, "mail.editDraft", json!({"id":id}));
        assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::FrCa, Language::EnUs]));
    }
}
