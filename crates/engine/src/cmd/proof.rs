// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Spelling and grammar while writing (#954): the checks, Review › Spelling & Grammar's walk, and
//! the settings that say what is checked and where the words come from.
//!
//! Spelling is checked here, on this computer, against every dictionary the owner turned on at
//! once: a word is right if any of them knows it, so an English word in a French sentence is not a
//! mistake and neither is the other way round ([`mailcraft_model::proof::Speller`]). Grammar is
//! the host's (a LanguageTool server, asked by the window or the CLI with `mailcraft_net`); what
//! these commands do with it is take its places in, check that they still fit the text, and walk
//! the owner through them.
//!
//! Nothing here writes to the mailbox, and nothing here opens a connection: `proof.check` and
//! `proof.suggest` change nothing at all, and a correction is one step of the message's own undo
//! ([`mailcraft_model::rich::RichBody::replace_range`]).
//!
//! Message text is data: it is not logged, and no answer of these commands carries anything of a
//! message that was not asked for (the places found, their words and what could stand in them).

use mailcraft_model::proof::{Diagnostic, Kind, Language, ProofSettings, Span};

use serde_json::{Value, json};

use super::bad;
use super::format::state;
use crate::proof::{Editor, Proofing, is_sound};
use crate::{CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("proof.check", "Check Spelling", "Review › Proofing", check)
            .pure()
            .params(PARAMS)
            .when_writing(needs_doc),
        CommandSpec::new("proof.suggest", "Suggestions", "Review › Proofing", suggest).pure().params(SUGGEST).when_writing(needs_doc),
        CommandSpec::new("proof.status", "Spelling & Grammar Settings", "Review › Proofing", status).pure(),
        CommandSpec::new("proof.set", "Spelling & Grammar Settings", "Review › Proofing", set).pure().params(SET),
        CommandSpec::new("proof.addWord", "Add to Dictionary", "Review › Proofing", add_word)
            .pure()
            .params(r#"{"word": string} — the owner's own word, kept in their settings; answers the settings as they are now"#),
        CommandSpec::new("proof.removeWord", "Remove from Dictionary", "Review › Proofing", remove_word)
            .pure()
            .params(r#"{"word": string} — a word of the owner's own out of the personal dictionary again"#),
        CommandSpec::new("proof.ignoreRule", "Ignore Grammar Rule", "Review › Proofing", ignore_rule)
            .pure()
            .params(r#"{"rule": string} — a LanguageTool rule id kept quiet from now on; answers the settings"#),
        CommandSpec::new("proof.forgetRules", "Check Every Rule Again", "Review › Proofing", forget_rules).pure(),
        CommandSpec::new("review.spelling", "Spelling & Grammar", "Review › Proofing", review)
            .key("F7")
            .pure()
            .params(REVIEW)
            .when_writing(needs_doc),
        CommandSpec::new("proof.change", "Change", "Review › Proofing", change)
            .params(PARAMS_CHANGE)
            .when_writing(needs_doc),
        CommandSpec::new("proof.ignore", "Ignore Once", "Review › Proofing", ignore_once)
            .pure()
            .params(r#"{"rule"?: string} — leaves the place on screen alone this time; with a rule, that grammar rule is left alone for the rest of the walk too"#)
            .when_writing(needs_doc),
        CommandSpec::new("proof.close", "Close Spelling & Grammar", "Review › Proofing", close).pure(),
    ]
}

const PARAMS: &str = r#"{"text"?: string, "from"?: number, "to"?: number} — checks text, or the body (default: its selection when nonempty); from/to count Unicode characters in the supplied text or body, diagnostics count bytes relative to the returned checked text; answers {"diagnostics": [...], "text": checked text, "from": character start, "to": character end, "languages": [...], "loaded": bool, "note"?: why no dictionary}"#;

const SUGGEST: &str =
    r#"{"word": string, "limit"?: number (1–8, default 5)} — suggestions from every enabled dictionary; answers {"suggestions": [...]}"#;

const PARAMS_CHANGE: &str = r#"{"text"?: string, "from"?: number, "to"?: number, "expectedText"?: string, "composeId"?: number, "signature"?: bool, "signatureId"?: number, "mailboxOpening"?: number, "expectedSettings"?: ProofSettings} — one undo step; named character ranges require the current mailboxOpening, complete expectedSettings snapshot, complete checked expectedText and the editor they were checked in: a draft's composeId, or signature:true with the signatureId of the open signature editor (never a composeId); without a range changes the current review place; stale corrections are refused"#;

const SET: &str = r##"{"checkSpelling"?: bool, "checkGrammar"?: bool, "asYouType"?: bool, "managedServer"?: bool (check grammar with the host's own installed local server; the grammarUrl already set is kept as it is), "languages"?: ["en-CA","fr-CA",…], "grammarUrl"?: string (http:// or https:// on loopback only), "dictionaryDir"?: string (a folder, "" for the usual places)} — grammar is local-only; legacy allowRemote:true is refused; answers the settings as they are now"##;

const REVIEW: &str = r#"{"grammar"?: [{"start": byte, "end": byte, "kind": "grammar"|"style", "message"?: string, "suggestions"?: [string], "rule"?: string, "language"?: string}], "spelling"?: [same shape, kind:"spelling"], "expectedText"?: string, "composeId"?: number, "signature"?: bool, "signatureId"?: number, "again"?: bool, "mailboxOpening"?: number, "expectedSettings"?: ProofSettings} — supplied spelling skips synchronous dictionary work; either supplied spelling or grammar requires current mailboxOpening, complete expectedSettings, and the complete expectedText and editor identity (a draft's composeId, or signature:true with the open signature editor's signatureId); again starts a new walk; answers {"done", "position", "total", "at"?, "text"}"#;

/// Enabled only for prose, never an authored-HTML signature's hidden stand-in.
fn needs_doc(s: &Session) -> Option<&'static str> {
    if s.signature_edit.as_ref().is_some_and(|e| e.signature.html().is_some()) {
        Some("This signature is authored HTML. Choose Rich text in File › Signatures only if you want to convert it before proofreading.")
    } else {
        super::format::needs_doc(s)
    }
}

fn known_keys(v: &Value, allowed: &[&str]) -> Result<(), crate::CmdError> {
    if v.is_null() {
        return Ok(());
    }
    let object = v.as_object().ok_or_else(|| bad("the parameters are an object"))?;
    if object.keys().any(|key| key != "compose" && !allowed.contains(&key.as_str())) {
        return Err(bad("unknown proofreading parameter"));
    }
    Ok(())
}

/// End of editable prose, before an authored signature displayed outside the rich-text editor.
fn prose_end(s: &Session) -> usize {
    prose_end_in(s, s.compose.as_ref())
}

/// [`prose_end`] in the editor a correction resolves to: the signature being edited, else
/// `compose` (the draft a call names, which `Session::run` puts in front before the command).
fn prose_end_in(s: &Session, compose: Option<&crate::Compose>) -> usize {
    let length = match (&s.signature_edit, compose) {
        (Some(edit), _) => edit.body.text().len(),
        (None, Some(c)) => c.body.text().len(),
        (None, None) => 0,
    };
    if s.signature_edit.is_none() {
        compose.filter(|c| c.signature_html_shown().is_some()).and_then(|c| c.body.text().signature_start()).map_or(length, |at| at.saturating_sub(1))
    } else {
        length
    }
}

/// The characters `from..to` (in characters) of `text`.
fn chars_between(text: &str, from: usize, to: usize) -> String {
    text.chars().skip(from).take(to.saturating_sub(from)).collect()
}

/// What proofing checks while this editor is in front: the open draft's own language choice, or
/// the owner's global settings while a signature is being edited (a signature has none of its own).
fn document_settings(s: &Session) -> ProofSettings {
    settings_in(s, s.compose_id())
}

/// [`document_settings`] for the editor a correction resolves to (`compose`: the draft it names).
fn settings_in(s: &Session, compose: Option<u64>) -> ProofSettings {
    match (s.signature_edit.is_some(), compose) {
        (false, Some(id)) => s.proof_settings_for(id),
        _ => s.prefs.proof.clone(),
    }
}

/// The characters `span` covers, in a text whose positions are characters.
fn char_range(text: &str, span: Span) -> Option<(usize, usize)> {
    if !span.fits(text) {
        return None;
    }
    let start = text.get(..span.start)?.chars().count();
    let end = text.get(..span.end)?.chars().count();
    (start < end).then_some((start, end))
}

fn check(s: &mut Session, v: &Value) -> CmdResult {
    let (body, _) = s.doc().ok_or_else(|| bad("no message is being written"))?;
    let supplied = v.get("text").map(|value| value.as_str().ok_or_else(|| bad("`text` is a string"))).transpose()?;
    let whole = supplied.map(str::to_string).unwrap_or_else(|| body.plain());
    let len = whole.chars().count();
    let from = super::format::position(v, "from")?;
    let to = super::format::position(v, "to")?;
    let selection = body.selection();
    let (from, to) = if from.is_none() && to.is_none() && supplied.is_none() && !selection.is_empty() {
        (selection.start(), selection.end())
    } else {
        (from.unwrap_or(0), to.unwrap_or(len))
    };
    if from > len || to > len {
        return Err(bad("the checked range is outside the text (positions count characters)"));
    }
    let (from, to) = (from.min(to), from.max(to));
    let text = chars_between(&whole, from, to);
    let settings = document_settings(s);
    let diagnostics = if settings.check_spelling { s.proof.check(&settings, &text) } else { Vec::new() };
    let note = s.proof.note.clone();
    let loaded = !s.proof.words(&settings).is_empty();
    let languages: Vec<&str> = s.proof.words(&settings).languages().iter().map(|l| l.code()).collect();
    Ok(json!({
        "diagnostics": diagnostics,
        "text": text,
        "from": from,
        "to": to,
        "languages": languages,
        "loaded": loaded,
        "note": note,
    }))
}

fn suggest(s: &mut Session, v: &Value) -> CmdResult {
    let word = p::req_str(v, "word")?;
    let limit = p::u64(v, "limit").and_then(|n| usize::try_from(n).ok()).unwrap_or(5).clamp(1, 8);
    let settings = document_settings(s);
    Ok(json!({ "suggestions": s.proof.suggest(&settings, word, limit) }))
}

/// The settings as they are, and whether a dictionary was read.
fn settings_state(s: &Session) -> Value {
    let settings = s.prefs.proof.clone();
    let cached = s.proof.cached_words(&settings);
    let loaded = cached.is_some_and(|words| !words.is_empty());
    let note = cached.and(s.proof.note.as_ref());
    let languages: Vec<&str> = cached.map(|words| words.languages().iter().map(|l| l.code()).collect()).unwrap_or_default();
    json!({
        "settings": settings,
        "loaded": loaded,
        "read": languages,
        "note": note,
        "grammarAllowed": settings.grammar_allowed(),
    })
}

fn status(s: &mut Session, _: &Value) -> CmdResult {
    Ok(settings_state(s))
}

/// The dispatcher's classification is also enforced at the settings mutation boundary.
fn settings_permission(s: &Session, command: &str) -> Result<(), crate::CmdError> {
    let class = crate::agent::Class::Settings;
    if s.agent.as_ref().is_some_and(|allow| !allow.contains(&class)) {
        return Err(bad(crate::agent::needs_owner(command, class, false, "change proofreading settings")));
    }
    Ok(())
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    settings_permission(s, "proof.set")?;
    known_keys(v, &["checkSpelling", "checkGrammar", "asYouType", "managedServer", "allowRemote", "languages", "grammarUrl", "dictionaryDir"])?;
    let mut settings = s.prefs.proof.clone();
    if let Some(b) = p::opt_bool(v, "checkSpelling")? {
        settings.check_spelling = b;
    }
    if let Some(b) = p::opt_bool(v, "checkGrammar")? {
        settings.check_grammar = b;
    }
    if let Some(b) = p::opt_bool(v, "asYouType")? {
        settings.as_you_type = b;
    }
    if let Some(b) = p::opt_bool(v, "managedServer")? {
        // Which server to use, as a setting of its own: the address the owner typed stays as it
        // is, so turning this off again finds the same manual address. Nothing is asked of any
        // server here and no dictionary is read.
        settings.managed_server = b;
    }
    if let Some(b) = p::opt_bool(v, "allowRemote")? {
        if b {
            return Err(bad("grammar checking supports only a server on this computer"));
        }
        settings.check_grammar = settings.check_grammar && mailcraft_model::proof::address_allowed(&settings.grammar_url, false);
    }
    settings.allow_remote = false;
    if let Some(values) = v.get("languages") {
        let list = values.as_array().ok_or_else(|| bad("`languages` is a list of language codes"))?;
        if list.len() > crate::composing::MAX_PROOF_LANGUAGE_CODES {
            return Err(bad("`languages` has too many codes"));
        }
        let mut languages: Vec<Language> = Vec::new();
        for value in list {
            let code = value.as_str().ok_or_else(|| bad("`languages` is a list of language codes"))?;
            let lang = Language::parse(code).ok_or_else(|| bad(format!("`{code}` is no language proofing knows")))?;
            if !languages.contains(&lang) {
                languages.push(lang);
            }
        }
        if languages.is_empty() {
            return Err(bad("`languages` names at least one language"));
        }
        settings.languages = languages;
    }
    if let Some(value) = v.get("grammarUrl") {
        let url = value.as_str().ok_or_else(|| bad("`grammarUrl` is a string"))?;
        let url = url.trim();
        if !url.is_empty() && !mailcraft_model::proof::address_allowed(url, settings.allow_remote) {
            return Err(bad("the grammar server's address must be http:// or https:// on this computer (loopback only)"));
        }
        if !url.is_empty() && url.len() > 2_000 {
            return Err(bad("the grammar server's address is too long"));
        }
        settings.grammar_url = url.to_string();
    }
    if let Some(value) = v.get("dictionaryDir") {
        let dir = value.as_str().ok_or_else(|| bad("`dictionaryDir` is a string"))?;
        if dir.len() > 1_024 {
            return Err(bad("`dictionaryDir` is too long"));
        }
        if dir.contains('\0') {
            return Err(bad("`dictionaryDir` names a folder that cannot be used"));
        }
        // A folder is a filesystem path, not prose: every byte the owner typed or picked is kept,
        // spaces at either end included. Only an exact empty string means the usual places.
        settings.dictionary_dir = dir.to_string();
        // Another folder: the dictionaries are read again at the next check.
    }
    s.prefs.proof = settings;
    // A change of languages or folder makes what was read (and the note about it) describe the
    // old settings; it is dropped here at once, and the next check reads the new ones. No file is
    // read on the frame that saves the settings.
    let now = s.prefs.proof.clone();
    s.proof.forget_stale_cache(&now);
    Ok(settings_state(s))
}

fn add_word(s: &mut Session, v: &Value) -> CmdResult {
    settings_permission(s, "proof.addWord")?;
    let word = p::req_str(v, "word")?.to_string();
    let mut settings = s.prefs.proof.clone();
    let added = settings.add_word(&word);
    s.prefs.proof = settings;
    let mut answer = settings_state(s);
    if let Some(map) = answer.as_object_mut() {
        map.insert("added".into(), json!(added));
    }
    Ok(answer)
}

fn remove_word(s: &mut Session, v: &Value) -> CmdResult {
    settings_permission(s, "proof.removeWord")?;
    let word = p::req_str(v, "word")?.to_string();
    let mut settings = s.prefs.proof.clone();
    let removed = settings.remove_word(&word);
    s.prefs.proof = settings;
    let mut answer = settings_state(s);
    if let Some(map) = answer.as_object_mut() {
        map.insert("removed".into(), json!(removed));
    }
    Ok(answer)
}

fn ignore_rule(s: &mut Session, v: &Value) -> CmdResult {
    settings_permission(s, "proof.ignoreRule")?;
    let rule = p::req_str(v, "rule")?.trim().to_string();
    if rule.is_empty() || rule.len() > 64 {
        return Err(bad("`rule` is a grammar rule's id"));
    }
    let mut settings = s.prefs.proof.clone();
    if !settings.ignored_rules.contains(&rule) && settings.ignored_rules.len() < 500 {
        settings.ignored_rules.push(rule);
    }
    s.prefs.proof = settings;
    Ok(settings_state(s))
}

fn forget_rules(s: &mut Session, _: &Value) -> CmdResult {
    settings_permission(s, "proof.forgetRules")?;
    s.prefs.proof.ignored_rules.clear();
    Ok(settings_state(s))
}

/// The body as it is, with what has been found in it.
fn review(s: &mut Session, v: &Value) -> CmdResult {
    if ["language", "includeSubject", "customWords", "ignore"].iter().any(|key| v.get(key).is_some()) {
        return super::writing_tools::spelling(s, v);
    }
    let mut answer = review_proof(s, v)?;
    if let Ok(bundled) = super::writing_tools::spelling(s, &json!({}))
        && let (Some(answer), Some(bundled)) = (answer.as_object_mut(), bundled.as_object())
    {
        answer.extend(bundled.clone());
    }
    Ok(answer)
}

fn review_proof(s: &mut Session, v: &Value) -> CmdResult {
    bind_document(s);
    let (body, _) = s.doc().ok_or_else(|| bad("no message is being written"))?;
    let text = body.plain();
    if v.get("spelling").is_some() || v.get("grammar").is_some() {
        checked_editor(s, v, &text)?;
        for key in ["spelling", "grammar"] {
            if v.get(key).is_some_and(|a| !a.is_array()) {
                return Err(bad("supplied diagnostics are lists of checked places"));
            }
        }
    }
    let settings = document_settings(s);
    let again = p::opt_bool(v, "again")?.unwrap_or(false) || s.proof.current_walk(&text).is_none();
    if !again {
        // The walk goes on where it was: no dictionary is read again and nothing is searched for.
        return Ok(walk_state(s, &text));
    }
    let mut found: Vec<Diagnostic> = if !settings.check_spelling {
        Vec::new()
    } else if v.get("spelling").is_some() {
        supplied_places(v, "spelling", &text)
    } else {
        s.proof.check(&settings, &text)
    };
    if settings.check_grammar || v.get("spelling").is_none() {
        found
            .extend(supplied_places(v, "grammar", &text).into_iter().filter(|d| d.rule.as_ref().is_none_or(|r| !settings.ignored_rules.contains(r))));
    }
    let reach = prose_end(s);
    found.retain(|d| char_range(&text, d.span).is_some_and(|(_, end)| end <= reach));
    found.truncate(mailcraft_model::proof::MAX_DIAGNOSTICS);
    s.proof.start(&text, found);
    Ok(walk_state(s, &text))
}

/// The grammar places the host brought back, taken only where they still fit the text.
fn supplied_places(v: &Value, key: &str, text: &str) -> Vec<Diagnostic> {
    let Some(list) = v.get(key).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<Diagnostic> = Vec::new();
    for item in list.iter().take(mailcraft_model::proof::MAX_DIAGNOSTICS) {
        let Some(start) = p::u64(item, "start").and_then(|n| usize::try_from(n).ok()) else { continue };
        let Some(end) = p::u64(item, "end").and_then(|n| usize::try_from(n).ok()) else { continue };
        let Some(span) = Span::of(text, start, end) else { continue };
        // Only genuine omission gets the legacy grammar default. Explicit null and other
        // malformed values are not an omitted enum and must not become offered findings.
        let kind = match (key, item.get("kind")) {
            ("spelling", Some(Value::String(kind))) if kind == "spelling" => Kind::Spelling,
            ("spelling", _) => continue,
            (_, Some(Value::String(kind))) if kind == "style" => Kind::Style,
            (_, Some(Value::String(kind))) if kind == "grammar" => Kind::Grammar,
            (_, None) => Kind::Grammar,
            _ => continue,
        };
        let source = if key == "spelling" { mailcraft_model::proof::Source::Local } else { mailcraft_model::proof::Source::Server };
        let mut d = Diagnostic::new(span, kind, source);
        if let Some(message) = p::str(item, "message") {
            d = d.saying(message);
        }
        if let Some(suggestions) = item.get("suggestions").and_then(Value::as_array) {
            d = d.suggesting(suggestions.iter().filter_map(Value::as_str).map(str::to_string));
        }
        d.rule = p::str(item, "rule").filter(|rule| rule.len() <= 64 && rule.chars().all(|c| c.is_ascii_graphic())).map(str::to_string);
        d.language = p::str(item, "language").and_then(Language::parse);
        if is_sound(&d, text) {
            out.push(d);
        }
    }
    out
}

/// What Review › Spelling & Grammar shows: the place on screen, where it is, and the body it was
/// found in (so that the window can compare it with the body as it is now).
fn walk_state(s: &mut Session, text: &str) -> Value {
    bind_document(s);
    let Some(walk) = s.proof.current_walk(text) else {
        return json!({ "done": true, "position": 0, "total": 0 });
    };
    let total = walk.items.len();
    let at = walk.current().map(|d| {
        json!({
            "start": d.span.start,
            "end": d.span.end,
            "kind": d.kind,
            "word": text.get(d.span.start..d.span.end),
            "message": d.message,
            "suggestions": d.suggestions,
            "rule": d.rule,
            "language": d.language.map(|l| l.code()),
        })
    });
    json!({
        "done": at.is_none() || walk.at >= total,
        "position": walk.at.min(total),
        "total": total,
        "at": at,
        "rules": walk.items.iter().filter_map(|d| d.rule.clone()).collect::<Vec<String>>(),
        "text": walk.text,
        "left": walk.left(),
    })
}

/// The exact effect a correction resolves to. Private text is never formatted for Debug or
/// approval descriptions; only the keyed binding and the actual edit consume `with`.
pub(crate) struct Correction {
    pub(crate) editor: Editor,
    /// The checked text the range counts in (characters): what the words an agent puts in are
    /// cleaned against ([`agent_words`]), and what the owner's own question reads.
    pub(crate) text: String,
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) with: String,
    pub(crate) review: Option<(u64, usize)>,
}

/// Resolve the command's actual routed editor, range and effective replacement without changing
/// cached state or doing I/O. Mutation, approval binding and its bounded description share this
/// reader. Session::run routes `compose` before dispatch; this also reads that route in advance.
pub(crate) fn resolve_correction(s: &Session, v: &Value) -> Result<Correction, crate::CmdError> {
    let compose = match p::id_strict(v, "compose")? {
        Some(id) => Some(s.composing_by_id(id).ok_or_else(|| bad("the named message is no longer being written"))?),
        None => s.compose.as_ref(),
    };
    let compose_id = compose.map(|c| c.id);
    let (body, editor) = if let Some(edit) = &s.signature_edit {
        if edit.signature.html().is_some() {
            return Err(bad(
                "This signature is authored HTML. Choose Rich text in File › Signatures only if you want to convert it before proofreading.",
            ));
        }
        (&edit.body, Editor::Signature(edit.generation))
    } else {
        let compose = compose.ok_or_else(|| bad("no message is being written"))?;
        (&compose.body, Editor::Compose(compose.id))
    };
    let (settings, reach) = (settings_in(s, compose_id), prose_end_in(s, compose));
    p::opt_bool(v, "signature")?;
    for key in ["from", "to"] {
        if v.get(key).is_some() && p::u64(v, key).is_none() {
            return Err(bad("correction positions are character counts"));
        }
    }
    let text = body.plain();
    if let Some(expected) = v.get("expectedText") {
        let expected = expected.as_str().ok_or_else(|| bad("`expectedText` is the checked body's text"))?;
        if expected != text {
            return Err(bad("the message changed after this correction was offered"));
        }
    }
    if v.get("composeId").is_some() {
        let compose = p::u64(v, "composeId").ok_or_else(|| bad("`composeId` is the checked draft's id"))?;
        if compose_id != Some(compose) || s.signature_edit.is_some() {
            return Err(bad("this correction belongs to a different editor"));
        }
    }
    if s.signature_edit.is_some() {
        // A correction offered for a signature names this editor instance: with the flag and its
        // id, and never with a draft's id (refused above). One that names it not at all — a walk's
        // place, bound to this editor by `bind_document` — is this editor's own.
        if v.get("signatureId").is_some() || p::opt_bool(v, "signature")? == Some(true) {
            checked_signature(s, v)?;
        }
    } else if v.get("signatureId").is_some() {
        return Err(bad("`signatureId` names a signature editor, and none is open"));
    }
    // The place named by `from` and `to` (a right click's, a script's), else the one the walk is at.
    let named = match (super::format::position(v, "from")?, super::format::position(v, "to")?) {
        (Some(from), Some(to)) => Some((from, to)),
        (None, None) => None,
        _ => return Err(bad("a correction names both `from` and `to`, or neither")),
    };
    if named.is_some()
        || ["expectedText", "expectedSettings", "mailboxOpening", "composeId", "signature", "signatureId"].iter().any(|key| v.get(*key).is_some())
    {
        checked_editor_in(s, v, &text, compose_id, &settings)?;
    }
    let (from, to, with, review) = match named {
        Some((from, to)) => {
            let (from, to) = if from <= to { (from, to) } else { (to, from) };
            let with = p::str(v, "text").map(str::to_string).ok_or_else(|| bad("`text` (string) is required with `from` and `to`"))?;
            let len = text.chars().count();
            if from >= to || to > len {
                return Err(bad("`from` and `to` are not a stretch of the message (in characters)"));
            }
            (from, to, with, None)
        }
        None => {
            let Some((walk, identity)) = s.proof.bound_walk(&text, s.openings(), editor, &settings) else {
                return Err(bad("Review › Spelling & Grammar was not started, or the message has changed since"));
            };
            let Some(place) = walk.current() else {
                return Err(bad("there is nothing to change"));
            };
            let with = match p::str(v, "text") {
                Some(t) => t.to_string(),
                None => place.suggestions.first().cloned().ok_or_else(|| bad("this one has no suggestion: put the right words in `text`"))?,
            };
            let (from, to) = char_range(&text, place.span).ok_or_else(|| bad("that place is no longer in the message"))?;
            (from, to, with, Some((identity, walk.at)))
        }
    };
    if to > reach {
        return Err(bad("This is an authored HTML signature. Choose Edit as text only if you want to convert it before proofreading."));
    }
    Ok(Correction { editor, text, from, to, with, review })
}

/// The words an agent's correction writes in place of the characters `from..to` of `text`: its
/// `with` cleaned by the allowlist of what draws ([`mailcraft_names::correction_text`]) and put in
/// NFC ([`mailcraft_model::proof::nfc`]), then its look-alike letters of another script replaced
/// with the letters of the script the owner's words there are written in
/// ([`mailcraft_names::look_alikes_cleaned`], read against the editor's line as it stands). The
/// owner's question shows exactly this, and the command writes exactly this, so they can't differ.
/// `None` when words that had something leave nothing.
pub(crate) fn agent_words(text: &str, from: usize, to: usize, with: &str) -> Option<String> {
    agent_text(text, from, to, with).map(|(words, _)| words)
}

/// Whether [`agent_words`] replaced a look-alike letter (what the owner's question and the agent's
/// answer say in a line of their own).
pub(crate) fn look_alikes_replaced(text: &str, from: usize, to: usize, with: &str) -> bool {
    agent_text(text, from, to, with).is_some_and(|(_, replaced)| replaced)
}

/// [`agent_words`], and whether a look-alike letter was replaced.
fn agent_text(text: &str, from: usize, to: usize, with: &str) -> Option<(String, bool)> {
    let old = chars_between(text, from, to);
    let mut words = mailcraft_model::proof::nfc(&mailcraft_names::correction_text(with, &old));
    let mut replaced = false;
    if let Some((head, tail)) = crate::agent::line_round(text, from, to) {
        let old = mailcraft_model::proof::nfc(&old);
        // A replaced letter can meet a mark of its own, which NFC then composes: cleaned until
        // clean (each turn replaces at least one letter, and the second finds nothing as a rule).
        for _ in 0..4 {
            let Some(cleaner) = mailcraft_names::look_alikes_cleaned(head, &old, tail, &words) else { break };
            words = mailcraft_model::proof::nfc(&cleaner);
            replaced = true;
        }
    }
    (!words.is_empty() || with.is_empty()).then_some((words, replaced))
}

fn change(s: &mut Session, v: &Value) -> CmdResult {
    settings_permission(s, "proof.change")?;
    bind_document(s);
    let Correction { editor, text, from, to, with: sent, review } = resolve_correction(s, v)?;
    // An agent's words are written cleaned, as its question showed them to the owner; the owner's
    // own window writes what it sends.
    // An agent's words go through the reading checks of the owner's question (one function, the
    // owner's decisions 13 and 16: every check but the question's display limit), so a direct route
    // writes nothing the question would refuse; the owner's own window writes what it sends.
    let reading = match s.agent {
        Some(_) => Some(crate::agent::reading_checks(&text, from, to, &sent, crate::agent::Route::Direct).map_err(bad)?),
        None => None,
    };
    // The edit lands in the editor the correction was worked out for, or nowhere: that is the one
    // the gate and the approval read (a draft a call names is put in front by `Session::run`).
    if current_editor(s) != Some(editor) {
        return Err(bad("this correction belongs to a different editor"));
    }
    let (with, look_alikes) = match reading {
        Some(crate::agent::Reading::Writes { new, look_alikes }) => (new, look_alikes),
        // A harmless no-op on a direct route does nothing: nothing is written, the walk stays.
        Some(crate::agent::Reading::Unchanged { look_alikes }) => return Ok(unchanged(s, &text, look_alikes)),
        None => (sent.clone(), false),
    };
    let d = s.doc_mut().ok_or_else(|| bad("no message is being written"))?;
    d.body.replace_range(from, to, &with).map_err(|e| bad(e.to_string()))?;
    *d.dirty = true;
    // The message has changed, so the places found in it no longer belong to it: the walk starts
    // again, at the first place after the correction.
    let after = body_now(s);
    if review.is_none() {
        // Inline edits are followed by the host's debounced checks, never by file I/O or a
        // document-wide suggestion pass on the frame handling a click.
        s.proof.close();
    } else {
        let settings = document_settings(s);
        let mut found = if settings.check_spelling { s.proof.check(&settings, &after) } else { Vec::new() };
        let moved = from.saturating_add(with.chars().count());
        found.retain(|d| char_range(&after, d.span).is_some_and(|(a, _)| a >= moved));
        s.proof.start(&after, found);
    }
    let mut answer = walk_state(s, &after);
    if let Some(map) = answer.as_object_mut() {
        // The owner's window is told what it wrote; an agent only whether its words were cleaned,
        // never its own text as if it were what was written, nor what is left of it (sec L4).
        if s.agent.is_some() {
            map.insert("cleaned".into(), json!(with != sent));
            // And when its look-alike letters were replaced, in the words the owner reads.
            if look_alikes {
                map.insert("lookAlikesReplaced".into(), json!(true));
                map.insert("notice".into(), json!(crate::agent::look_alikes_notice().in_lang(mailcraft_i18n::Lang::English)));
            }
        } else {
            map.insert("changed".into(), json!(sent));
        }
        map.insert("state".into(), state(s));
        map.insert("grammarPending".into(), json!(true));
    }
    Ok(answer)
}

/// The answer to an agent's correction that would change nothing (the owner's decision 13): done,
/// nothing written, the text and the walk as they were; whether its look-alike letters were
/// replaced, in the words the owner reads.
fn unchanged(s: &mut Session, text: &str, look_alikes: bool) -> Value {
    let mut answer = walk_state(s, text);
    if let Some(map) = answer.as_object_mut() {
        map.insert("unchanged".into(), json!(true));
        if look_alikes {
            map.insert("lookAlikesReplaced".into(), json!(true));
            map.insert("notice".into(), json!(crate::agent::look_alikes_notice().in_lang(mailcraft_i18n::Lang::English)));
        }
        map.insert("state".into(), state(s));
    }
    answer
}

/// Prove that host results and named actions belong to this complete text and editor.
fn checked_editor(s: &Session, v: &Value, text: &str) -> Result<(), crate::CmdError> {
    checked_editor_in(s, v, text, s.compose_id(), &document_settings(s))
}

fn checked_editor_in(s: &Session, v: &Value, text: &str, compose: Option<u64>, settings: &ProofSettings) -> Result<(), crate::CmdError> {
    if p::u64(v, "mailboxOpening") != Some(s.openings()) {
        return Err(bad("the checked `mailboxOpening` is required and must still be open"));
    }
    let raw = v.get("expectedSettings").ok_or_else(|| bad("the checked `expectedSettings` snapshot is required"))?;
    const FIELDS: &[&str] =
        &["checkSpelling", "checkGrammar", "asYouType", "languages", "personal", "ignoredRules", "grammarUrl", "managedServer", "allowRemote"];
    let object = raw.as_object().ok_or_else(|| bad("`expectedSettings` is the complete checked settings"))?;
    if FIELDS.iter().any(|key| !object.contains_key(*key)) || object.keys().any(|key| !FIELDS.contains(&key.as_str()) && key != "dictionaryDir") {
        return Err(bad("`expectedSettings` is the complete checked settings"));
    }
    let expected: ProofSettings = serde_json::from_value(raw.clone()).map_err(|_| bad("`expectedSettings` is the complete checked settings"))?;
    if &expected != settings {
        return Err(bad("proofreading settings changed after this correction was offered"));
    }
    let expected = v.get("expectedText").and_then(Value::as_str).ok_or_else(|| bad("the complete checked `expectedText` is required"))?;
    if expected != text {
        return Err(bad("the message changed after it was checked"));
    }
    if s.signature_edit.is_some() {
        checked_signature(s, v)
    } else if p::u64(v, "composeId") != compose || compose.is_none() || p::opt_bool(v, "signature")? == Some(true) {
        Err(bad("the checked draft's `composeId` is required"))
    } else if v.get("signatureId").is_some() {
        Err(bad("`signatureId` names a signature editor, and none is open"))
    } else {
        Ok(())
    }
}

/// A signature's correction belongs to the editor instance it was checked in: the flag, and the
/// identity of the open editor — never a draft's id, and never its words alone.
fn checked_signature(s: &Session, v: &Value) -> Result<(), crate::CmdError> {
    if p::opt_bool(v, "signature")? != Some(true) {
        return Err(bad("a signature correction requires `signature`: true"));
    }
    if v.get("composeId").is_some() {
        return Err(bad("a signature correction carries `signatureId`, never a draft's `composeId`"));
    }
    let id = p::u64(v, "signatureId").ok_or_else(|| bad("a signature correction requires the `signatureId` of the open signature editor"))?;
    if s.signature_id() != Some(id) {
        return Err(bad("this correction belongs to a different signature editor"));
    }
    Ok(())
}

/// The body's text as it is now.
fn body_now(s: &Session) -> String {
    s.doc().map(|(b, _)| b.plain()).unwrap_or_default()
}

fn ignore_once(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("rule").is_some_and(|r| !r.is_string()) {
        return Err(bad("`rule` is a grammar rule id"));
    }
    if p::str(v, "rule").is_some_and(|rule| !rule.is_empty()) {
        settings_permission(s, "proof.ignore")?;
    }
    bind_document(s);
    let text = body_now(s);
    if let Some(rule) = p::str(v, "rule").filter(|r| !r.is_empty() && r.chars().count() <= 64) {
        let mut settings = s.prefs.proof.clone();
        if !settings.ignored_rules.iter().any(|r| r == rule) && settings.ignored_rules.len() < 500 {
            settings.ignored_rules.push(rule.to_string());
        }
        s.prefs.proof = settings;
    }
    s.proof.ignore(&text);
    Ok(walk_state(s, &text))
}

fn close(s: &mut Session, _: &Value) -> CmdResult {
    s.proof.close();
    Ok(json!({ "done": true }))
}

/// A review's ownership is independent of its text, so two identical drafts stay distinct; and a
/// signature is owned by the editor instance it was opened as, not by the words it holds.
fn bind_document(s: &mut Session) {
    s.proof.bind_opening(s.openings());
    let settings = document_settings(s);
    s.proof.bind_settings(&settings);
    let editor = current_editor(s);
    s.proof.bind_document(editor);
}

/// The editor in front, which the editing commands change ([`Session::doc_mut`]): the signature
/// being edited, else the message being written.
fn current_editor(s: &Session) -> Option<Editor> {
    match (s.signature_id(), s.compose_id()) {
        (Some(id), _) => Some(Editor::Signature(id)),
        (None, Some(id)) => Some(Editor::Compose(id)),
        (None, None) => None,
    }
}

/// Proofing's state for the window: whether a walk is open.
pub fn walking(proofing: &Proofing) -> bool {
    proofing.walk.is_some()
}

/// The settings, for a caller that has a session but no proofing state of its own.
pub fn settings_of(s: &Session) -> ProofSettings {
    s.prefs.proof.clone()
}
