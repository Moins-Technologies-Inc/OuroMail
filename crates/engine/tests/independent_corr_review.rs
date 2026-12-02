// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_engine::{Session, sample};
use mailcraft_model::proof::{Dictionary, Language, MAX_ANSWER, MAX_DIAGNOSTICS, ProofSettings, Speller, parse_answer};
use mailcraft_model::rich::{Paragraph, RichText, Run, Style};
use mailcraft_model::{FolderKind, Message, RichBody};
use serde_json::{Value, json};
use std::path::PathBuf;

const NOW: i64 = 1_750_000_000;
fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}
fn session() -> Session {
    let mut s = Session::at(sample::mailbox(NOW, 0), NOW, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/review-corr".into();
    s
}
fn new(s: &mut Session, text: &str) -> u64 {
    run(s, "mail.new", json!({"body":text}));
    s.compose_id().unwrap()
}
fn snapshot(s: &Session) -> Value {
    let mut v = json!({"expectedText":s.doc().unwrap().0.plain(),"mailboxOpening":s.openings(),"expectedSettings":s.signature_id().map_or_else(||s.proof_settings_for(s.compose_id().unwrap()), |_|s.prefs.proof.clone())});
    if let Some(id) = s.signature_id() {
        v["signature"] = json!(true);
        v["signatureId"] = json!(id);
    } else {
        v["composeId"] = json!(s.compose_id().unwrap());
    }
    v
}
fn named(s: &Session, a: usize, b: usize, text: &str) -> Value {
    let mut v = snapshot(s);
    v["from"] = json!(a);
    v["to"] = json!(b);
    v["text"] = json!(text);
    v
}
struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("corr-{}-{name}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn dic(&self, stem: &str, words: &str) {
        std::fs::write(self.0.join(format!("{stem}.dic")), words).unwrap();
        std::fs::write(self.0.join(format!("{stem}.aff")), "SET UTF-8\n").unwrap();
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn independent_four_language_subsets_are_actual_accept_any_union() {
    let dir = Dir::new("four");
    let rows = [
        ("en_CA", Language::EnCa, "maple"),
        ("fr_CA", Language::FrCa, "courriel"),
        ("en_US", Language::EnUs, "color"),
        ("fr_FR", Language::FrFr, "hexagone"),
    ];
    for (file, _, word) in rows {
        dir.dic(file, &format!("1\n{word}\n"));
    }
    for mask in 1u8..16 {
        let enabled: Vec<_> = rows.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, r)| r.1).collect();
        let settings = ProofSettings { languages: enabled.clone(), dictionary_dir: dir.0.to_str().unwrap().into(), ..Default::default() };
        let (words, note) = mailcraft_engine::proof::read_dictionaries(&settings);
        assert!(note.is_none());
        for (_, lang, word) in rows {
            assert_eq!(words.accept(word).is_some(), enabled.contains(&lang), "mask {mask} word {word}");
        }
    }
}
#[test]
fn missing_kin_corrupt_and_oversized_dictionaries_are_truthful() {
    let dir = Dir::new("fallback");
    dir.dic("en_US", "1\ncolor\n");
    let settings = ProofSettings { languages: vec![Language::EnCa], dictionary_dir: dir.0.to_str().unwrap().into(), ..Default::default() };
    let (words, note) = mailcraft_engine::proof::read_dictionaries(&settings);
    assert_eq!(words.languages(), vec![Language::EnUs]);
    assert!(note.unwrap().contains("English (Canada)"));
    assert!(words.is_word("color"));
    std::fs::write(dir.0.join("en_CA.dic"), [0xff, 0xfe]).unwrap();
    assert_eq!(mailcraft_engine::proof::read_dictionaries(&settings).0.languages(), vec![Language::EnUs]);
    std::fs::remove_file(dir.0.join("en_US.dic")).unwrap();
    let file = std::fs::File::create(dir.0.join("en_CA.dic")).unwrap();
    file.set_len(16 * 1024 * 1024 + 1).unwrap();
    let (words, note) = mailcraft_engine::proof::read_dictionaries(&settings);
    assert!(words.is_empty());
    assert!(words.check("unknown unknown").is_empty());
    assert!(note.is_some());
}
#[test]
fn passive_status_does_not_discover_new_files_or_refresh_removed_files() {
    let dir = Dir::new("passive");
    let mut s = session();
    run(&mut s, "proof.set", json!({"dictionaryDir":dir.0.to_str(),"languages":["en-CA"]}));
    new(&mut s, "maple");
    dir.dic("en_CA", "1\nmaple\n");
    for _ in 0..4 {
        assert_eq!(run(&mut s, "proof.status", json!({}))["loaded"], false);
        assert!(s.proof.read.is_empty());
    }
    assert_eq!(run(&mut s, "proof.check", json!({}))["loaded"], true);
    std::fs::remove_file(dir.0.join("en_CA.dic")).unwrap();
    assert_eq!(run(&mut s, "proof.status", json!({}))["loaded"], true);
}
#[test]
fn defaults_snapshot_but_personal_rules_and_switches_are_global_and_stale() {
    let mut s = session();
    run(&mut s, "proof.set", json!({"languages":["en-CA"]}));
    let a = new(&mut s, "same");
    let old = snapshot(&s);
    run(&mut s, "proof.set", json!({"languages":["fr-FR"]}));
    let b = new(&mut s, "same");
    assert_eq!(s.proof_settings_for(a).languages, vec![Language::EnCa]);
    assert_eq!(s.proof_settings_for(b).languages, vec![Language::FrFr]);
    run(&mut s, "proof.addWord", json!({"word":"CanaryWord"}));
    run(&mut s, "proof.ignoreRule", json!({"rule":"RULE"}));
    run(&mut s, "proof.set", json!({"asYouType":false,"checkGrammar":true}));
    for id in [a, b] {
        let p = s.proof_settings_for(id);
        assert_eq!(p.personal, vec!["CanaryWord"]);
        assert_eq!(p.ignored_rules, vec!["RULE"]);
        assert!(!p.as_you_type);
        assert!(p.check_grammar);
    }
    let mut stale = old;
    stale["compose"] = json!(a);
    stale["from"] = json!(0);
    stale["to"] = json!(4);
    stale["text"] = json!("new");
    assert!(s.run("proof.change", &stale).is_err());
}
#[test]
fn failed_settings_do_not_partially_change_any_fields() {
    let mut s = session();
    let before = s.prefs.clone();
    for bad in [
        json!({"managedServer":true,"checkSpelling":false,"dictionaryDir":false}),
        json!({"checkGrammar":true,"grammarUrl":"https://example.org"}),
        json!({"asYouType":false,"languages":["xx-XX"]}),
        json!({"asYouType":false,"languages":vec!["en-CA";33]}),
        json!({"checkGrammar":true,"unknown":true}),
    ] {
        assert!(s.run("proof.set", &bad).is_err());
        assert_eq!(s.prefs, before);
    }
}
#[test]
fn character_correction_keeps_paragraphs_picture_link_style_caret_and_undo() {
    let mut s = session();
    new(&mut s, "");
    let style = Style { bold: true, link: Some("https://example.org/review".into()), ..Default::default() };
    let rich = RichText::from_paragraphs(vec![
        Paragraph::new(
            vec![Run::new("😀 café ", Style::default()), Run::new("documet", style.clone()), Run::new(" tail", Style::default())],
            Default::default(),
        ),
        Paragraph::new(vec![Run::picture(42, Style::default()), Run::new(" second", Style::default())], Default::default()),
    ]);
    s.compose.as_mut().unwrap().body = RichBody::new(rich);
    let before = s.doc().unwrap().0.clone();
    let correction = named(&s, 7, 14, "document");
    run(&mut s, "proof.change", correction);
    let body = s.doc().unwrap().0;
    assert_eq!(body.plain(), "😀 café document tail\n\u{fffc} second");
    assert_eq!(body.text().style_at(8), style);
    assert_eq!(body.text().pictures(), vec![42]);
    assert_eq!(body.text().paragraphs().len(), 2);
    assert_eq!(body.selection().start(), 15);
    assert!(body.selection().is_empty());
    run(&mut s, "compose.undo", json!({}));
    assert_eq!(s.doc().unwrap().0.text(), before.text());
    assert_eq!(s.doc().unwrap().0.selection(), before.selection());
    assert!(!s.doc().unwrap().0.can_undo());
    run(&mut s, "compose.redo", json!({}));
    assert_eq!(s.doc().unwrap().0.plain(), "😀 café document tail\n\u{fffc} second");
}
#[test]
fn crlf_normalization_and_utf16_reader_offsets_do_not_double_convert() {
    let mut body = RichBody::from_plain("😀 café\r\ndocumet");
    assert_eq!(body.plain(), "😀 café\ndocumet");
    body.replace_range(7, 14, "document").unwrap();
    assert_eq!(body.plain(), "😀 café\ndocument");
    let text = "😀 café\r\ndocumet";
    let input = json!({"matches":[{"offset":9,"length":7,"replacements":[{"value":"document"}]}]});
    let ds = parse_answer(input.to_string().as_bytes(), text, Language::FrCa, &[]).unwrap();
    assert_eq!(ds.len(), 1);
    assert_eq!(text.get(ds[0].span.start..ds[0].span.end), Some("documet"));
}
#[test]
fn signature_generation_set_rename_reopen_invalidates_but_save_preserves() {
    let mut s = session();
    run(&mut s, "signature.set", json!({"name":"Corr","text":"documet"}));
    run(&mut s, "signature.open", json!({"name":"Corr"}));
    let id = s.signature_id();
    let old = named(&s, 0, 7, "document");
    run(&mut s, "signature.save", json!({}));
    assert_eq!(s.signature_id(), id);
    run(&mut s, "signature.set", json!({"name":"Corr","text":"documet"}));
    assert_ne!(s.signature_id(), id);
    assert!(s.run("proof.change", &old).is_err());
    let set = s.signature_id();
    let old = named(&s, 0, 7, "document");
    run(&mut s, "signature.rename", json!({"name":"Corr","to":"Renamed"}));
    assert_ne!(s.signature_id(), set);
    assert!(s.run("proof.change", &old).is_err());
    let id = s.signature_id();
    run(&mut s, "signature.close", json!({"discard":true}));
    run(&mut s, "signature.open", json!({"name":"Renamed"}));
    assert_ne!(s.signature_id(), id);
    let valid = named_clone(&s);
    run(&mut s, "proof.change", valid);
}
fn named_clone(s: &Session) -> Value {
    named(s, 0, 7, "document")
}
#[test]
fn mailbox_opening_discards_walk_and_rejects_cached_named_result() {
    let mut s = session();
    new(&mut s, "documet");
    let mut review = snapshot(&s);
    review["spelling"] = json!([{"start":0,"end":7,"kind":"spelling","suggestions":["document"]}]);
    assert_eq!(run(&mut s, "review.spelling", review)["at"]["word"], "documet");
    let old = named(&s, 0, 7, "document");
    run(&mut s, "file.new", json!({"sample":true}));
    assert!(s.proof.walk.is_none());
    new(&mut s, "documet");
    assert!(s.run("proof.change", &json!({})).is_err());
    assert!(s.run("proof.change", &old).is_err());
    let good = named(&s, 0, 7, "document");
    run(&mut s, "proof.change", good);
}
#[test]
fn local_disk_reopen_lenient_metadata_bounded_open_and_cancelled_send() {
    let dir = Dir::new("lifecycle");
    let mut s = session();
    let a=run(&mut s,"account.add",json!({"email":"owner@proof.example","incoming":{"host":"imap.proof.example"},"outgoing":{"host":"smtp.proof.example","port":587,"security":"starttls"}}))["id"].as_u64().unwrap();
    run(&mut s, "mail.new", json!({"account":a,"to":"recipient@proof.example","body":"documet"}));
    run(&mut s, "compose.set", json!({"proofLanguages":["fr-FR","en-US"]}));
    let draft = run(&mut s, "compose.saveDraft", json!({}))["draft"].as_u64().unwrap();
    run(&mut s, "compose.close", json!({}));
    let path = dir.0.join("roundtrip.mailcraft");
    std::fs::write(&path, mailcraft_engine::io::write_mailbox(&s.mailbox).unwrap()).unwrap();
    let mb = mailcraft_engine::io::read_mailbox(&std::fs::read(path).unwrap()).unwrap();
    let mut s = Session::at(mb, NOW, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/review-corr".into();
    run(&mut s, "mail.editDraft", json!({"id":draft}));
    assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::FrFr, Language::EnUs]));
    let id = run(&mut s, "compose.sendLater", json!({"at":NOW+3600}))["id"].as_u64().unwrap();
    assert!(s.mailbox.message(id).unwrap().proof_languages.is_some());
    run(&mut s, "mail.cancelSend", json!({"id":id}));
    run(&mut s, "mail.editDraft", json!({"id":id}));
    assert_eq!(s.compose.as_ref().unwrap().proof_languages, Some(vec![Language::FrFr, Language::EnUs]));
    for raw in [Value::Null, json!(["unknown"]), json!([1]), json!({"bad":true})] {
        let m: Message = serde_json::from_value(json!({"proofLanguages":raw})).unwrap();
        assert_eq!(m.proof_languages, None);
    }
}
#[test]
fn queued_move_undo_redo_and_account_removal_do_not_leave_sent_metadata() {
    let mut s = session();
    let a=run(&mut s,"account.add",json!({"email":"owner@proof.example","incoming":{"host":"imap.proof.example"},"outgoing":{"host":"smtp.proof.example","port":587,"security":"starttls"}}))["id"].as_u64().unwrap();
    run(&mut s, "mail.new", json!({"account":a,"to":"recipient@proof.example","body":"documet"}));
    run(&mut s, "compose.set", json!({"proofLanguages":["fr-FR"]}));
    let id = run(&mut s, "compose.sendLater", json!({"at":NOW+3600}))["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    run(&mut s, "mail.move", json!({"ids":[id],"folder":inbox}));
    assert!(s.mailbox.message(id).unwrap().proof_languages.is_none());
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.mailbox.message(id).unwrap().proof_languages, Some(vec![Language::FrFr]));
    run(&mut s, "edit.redo", json!({}));
    assert!(s.mailbox.message(id).unwrap().proof_languages.is_none());
    run(&mut s, "account.remove", json!({"id":a}));
    assert!(s.mailbox.message(id).is_none());
    assert!(s.mailbox.messages.values().all(|m| m.account != a));
}
#[test]
fn malformed_grammar_and_affix_inputs_are_bounded_without_panics() {
    let text = "😀 café\r\ndocumet";
    for raw in [
        b"null".to_vec(),
        b"[]".to_vec(),
        vec![b' '; MAX_ANSWER + 1],
        json!({"matches":[{"offset":i64::MAX,"length":i64::MAX}]}).to_string().into_bytes(),
        json!({"matches":[{"offset":1,"length":1}]}).to_string().into_bytes(),
    ] {
        let result = std::panic::catch_unwind(|| parse_answer(&raw, text, Language::EnCa, &[]));
        assert!(result.is_ok());
        if let Ok(Ok(found)) = result {
            assert!(found.len() <= MAX_DIAGNOSTICS);
            assert!(found.iter().all(|d| d.span.fits(text)));
        }
    }
    for flags in [
        "FLAG long\nPFX AB Y 1\nPFX AB 0 re .\n",
        "FLAG num\nSFX 2 Y 1\nSFX 2 0 s .\n",
        "PFX A Y 99999999999999999999999999\n",
        "SFX A Y 1\nSFX A 0 s [\n",
    ] {
        let read = std::panic::catch_unwind(|| Dictionary::from_hunspell(Language::EnCa, flags, "3\nword/A\ncafé/AB\nother/2\n"));
        assert!(read.is_ok());
        if let Ok(Ok(d)) = read {
            let mut sp = Speller::new();
            sp.put(d);
            assert!(sp.scan(text).iter().all(|d| d.span.fits(text)));
        }
    }
}
