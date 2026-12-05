// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the native bounded proofreading service (#954), kept out of the source file as the
//! repository requires.
//!
//! Two kinds of host stand in the service's place. The synthetic ones make coalescing,
//! cancellation, spawn failure and shutdown deterministic: a gate holds a call inside a worker,
//! so the test knows exactly which request is active and which is waiting. The real ones
//! ([`LocalSpelling`], [`LocalGrammar`]) are exercised too: the spelling host against tiny
//! dictionaries each test writes into its own scratch folder (invented words, never a dictionary
//! installed on this computer), and the grammar host against an in-process stand-in server on a
//! loopback port the test itself opened. No test reaches a real LanguageTool, starts Java, or
//! reads the owner's dictionaries or profile; every settings value names its own scratch folder,
//! so the usual dictionary places are never searched.
//!
//! The texts here are data, never instructions.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mailcraft_model::proof::{Diagnostic, Kind, Language, MAX_WORD, ProofSettings, Source, Span};
use mailcraft_net::languagetool::LanguageToolError;
use mailcraft_ui_egui::proof_service::{
    Cancellation, Failure, GrammarReply, GrammarRequest, ProofService, SpellingReply, SpellingRequest, SuggestionReply, SuggestionRequest,
};

use crate::proof_native::{Config, GrammarHost, LocalGrammar, LocalSpelling, STOP_WAIT, Service, SpellingHost, failure_of};

/// How long a reply may take when nothing is meant to hold it up.
const SOON: Duration = Duration::from_secs(5);

/// Long enough for a dictionary read on a loaded machine, short enough to fail a stuck worker.
const REAL_WORK: Duration = Duration::from_secs(60);

/// The address the synthetic grammar hosts are handed. They never connect anywhere; the real
/// grammar host is only ever given the address of a [`FakeServer`] the test opened.
const STUB_URL: &str = "http://127.0.0.1:9";

/// The sentence the stand-in grammar server answers about.
const FRENCH: &str = "Les document sont important.";

// ---------------------------------------------------------------------------------------------
// Deterministic helpers.
// ---------------------------------------------------------------------------------------------

/// A one-shot gate: a host call waits on it until the test opens it.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    ready: Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut open = self.open.lock().expect("gate");
        while !*open {
            open = self.ready.wait(open).expect("gate wait");
        }
    }

    fn open(&self) {
        *self.open.lock().expect("gate") = true;
        self.ready.notify_all();
    }
}

/// Calls entered, with a wait that gives up rather than hanging a test run.
#[derive(Default)]
struct Entered {
    count: Mutex<usize>,
    ready: Condvar,
}

impl Entered {
    fn bump(&self) {
        *self.count.lock().expect("entered") += 1;
        self.ready.notify_all();
    }

    fn wait_for(&self, want: usize) {
        let mut count = self.count.lock().expect("entered");
        let deadline = Instant::now() + Duration::from_secs(10);
        while *count < want {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("a worker call did not start in ten seconds");
            }
            let (guard, _) = self.ready.wait_timeout(count, left).expect("entered wait");
            count = guard;
        }
    }
}

fn never_cancelled() -> Cancellation {
    Arc::new(AtomicBool::new(false))
}

fn cancelled() -> Cancellation {
    Arc::new(AtomicBool::new(true))
}

fn wake() -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(|| {})
}

fn counted_wake() -> (Arc<AtomicUsize>, Arc<dyn Fn() + Send + Sync>) {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    (
        count,
        Arc::new(move || {
            seen.fetch_add(1, Ordering::Relaxed);
        }),
    )
}

/// Settings for the synthetic hosts, which never read a file. The folder is still named (and
/// does not exist), so that nothing could search the usual dictionary places even by mistake.
fn settings(languages: &[Language]) -> ProofSettings {
    ProofSettings {
        languages: languages.to_vec(),
        dictionary_dir: "/nonexistent/mailcraft-proof-native-test".to_string(),
        ..ProofSettings::default()
    }
}

fn with_dir(languages: &[Language], dir: &Path) -> ProofSettings {
    ProofSettings { languages: languages.to_vec(), dictionary_dir: dir.to_string_lossy().into_owned(), ..ProofSettings::default() }
}

fn spell_request(text: &str, settings: ProofSettings) -> SpellingRequest {
    SpellingRequest { text: text.to_string(), settings, cancelled: never_cancelled() }
}

fn suggest_request(word: &str, settings: ProofSettings) -> SuggestionRequest {
    SuggestionRequest { word: word.to_string(), settings, limit: 8, cancelled: never_cancelled() }
}

fn grammar_request(text: &str) -> GrammarRequest {
    GrammarRequest {
        url: STUB_URL.to_string(),
        text: text.to_string(),
        languages: vec![Language::EnCa],
        ignored_rules: Vec::new(),
        cancelled: never_cancelled(),
    }
}

fn reply<T>(rx: &Receiver<T>, within: Duration) -> T {
    rx.recv_timeout(within).expect("a reply before the deadline")
}

fn a_place(text: &str) -> Diagnostic {
    let span = Span::of(text, 0, 1).expect("a span of the first character");
    Diagnostic::new(span, Kind::Spelling, Source::Local)
}

/// The words a reply flagged, in order.
fn flagged<'a>(text: &'a str, found: &SpellingReply) -> Vec<&'a str> {
    found.diagnostics.iter().filter_map(|d| text.get(d.span.start..d.span.end)).collect()
}

// ---------------------------------------------------------------------------------------------
// Synthetic hosts.
// ---------------------------------------------------------------------------------------------

/// Holds every scan until the gate opens, and records what it was asked, in order.
struct BlockingSpelling {
    gate: Arc<Gate>,
    entered: Arc<Entered>,
    log: Mutex<Vec<String>>,
}

impl BlockingSpelling {
    fn new(gate: Arc<Gate>, entered: Arc<Entered>) -> BlockingSpelling {
        BlockingSpelling { gate, entered, log: Mutex::new(Vec::new()) }
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().expect("log").clone()
    }
}

impl SpellingHost for BlockingSpelling {
    fn scan(&self, _settings: &ProofSettings, text: &str, _cancelled: &dyn Fn() -> bool) -> SpellingReply {
        self.log.lock().expect("log").push(format!("scan:{text}"));
        self.entered.bump();
        self.gate.wait();
        SpellingReply::default()
    }

    fn suggest(&self, _settings: &ProofSettings, word: &str, _limit: usize) -> SuggestionReply {
        self.log.lock().expect("log").push(format!("suggest:{word}"));
        self.entered.bump();
        SuggestionReply { suggestions: vec!["alpha".to_string()], error: None }
    }
}

/// Answers at once, and counts what it was asked.
#[derive(Default)]
struct StubSpelling {
    scans: AtomicUsize,
    suggests: AtomicUsize,
}

impl SpellingHost for StubSpelling {
    fn scan(&self, _settings: &ProofSettings, text: &str, _cancelled: &dyn Fn() -> bool) -> SpellingReply {
        self.scans.fetch_add(1, Ordering::Relaxed);
        if text.contains("spell-fail") {
            return SpellingReply { error: Some(Failure::Failed), ..SpellingReply::default() };
        }
        if text.contains("mistkae") {
            return SpellingReply { diagnostics: vec![a_place(text)], note: Some("stub".to_string()), error: None };
        }
        SpellingReply::default()
    }

    fn suggest(&self, _settings: &ProofSettings, word: &str, _limit: usize) -> SuggestionReply {
        self.suggests.fetch_add(1, Ordering::Relaxed);
        if word == "fail" {
            return SuggestionReply { error: Some(Failure::Failed), ..SuggestionReply::default() };
        }
        SuggestionReply { suggestions: vec!["suggestion".to_string()], error: None }
    }
}

/// Records the name of the thread each call ran on.
#[derive(Default)]
struct ThreadSpelling {
    threads: Mutex<Vec<String>>,
}

impl ThreadSpelling {
    fn note(&self) {
        let name = thread::current().name().unwrap_or("<unnamed>").to_string();
        self.threads.lock().expect("threads").push(name);
    }
}

impl SpellingHost for ThreadSpelling {
    fn scan(&self, _settings: &ProofSettings, _text: &str, _cancelled: &dyn Fn() -> bool) -> SpellingReply {
        self.note();
        SpellingReply::default()
    }

    fn suggest(&self, _settings: &ProofSettings, _word: &str, _limit: usize) -> SuggestionReply {
        self.note();
        SuggestionReply::default()
    }
}

/// Holds a scan at the gate, then asks the service's cancellation callback once, as a fast scan
/// does between its tokens, and keeps what it was told.
struct TokenSpelling {
    gate: Arc<Gate>,
    entered: Arc<Entered>,
    told: Mutex<Vec<bool>>,
}

impl SpellingHost for TokenSpelling {
    fn scan(&self, _settings: &ProofSettings, _text: &str, cancelled: &dyn Fn() -> bool) -> SpellingReply {
        self.told.lock().expect("told").push(cancelled());
        self.entered.bump();
        self.gate.wait();
        let stop = cancelled();
        self.told.lock().expect("told").push(stop);
        SpellingReply::default()
    }

    fn suggest(&self, _settings: &ProofSettings, _word: &str, _limit: usize) -> SuggestionReply {
        SuggestionReply::default()
    }
}

/// Holds every check until the gate opens, counting how many run at once.
struct BlockingGrammar {
    gate: Arc<Gate>,
    entered: Arc<Entered>,
    running: AtomicUsize,
    most: AtomicUsize,
    checks: AtomicUsize,
}

impl BlockingGrammar {
    fn new(gate: Arc<Gate>, entered: Arc<Entered>) -> BlockingGrammar {
        BlockingGrammar { gate, entered, running: AtomicUsize::new(0), most: AtomicUsize::new(0), checks: AtomicUsize::new(0) }
    }

    fn most_at_once(&self) -> usize {
        self.most.load(Ordering::Relaxed)
    }

    fn checks(&self) -> usize {
        self.checks.load(Ordering::Relaxed)
    }
}

impl GrammarHost for BlockingGrammar {
    fn check(&self, _url: &str, _text: &str, _languages: &[Language], _ignored: &[String], _patience: Duration) -> GrammarReply {
        self.checks.fetch_add(1, Ordering::Relaxed);
        let now = self.running.fetch_add(1, Ordering::Relaxed) + 1;
        self.most.fetch_max(now, Ordering::Relaxed);
        self.entered.bump();
        self.gate.wait();
        self.running.fetch_sub(1, Ordering::Relaxed);
        GrammarReply { checked_segments: 1, ..GrammarReply::default() }
    }
}

/// Answers at once, with a chosen failure or a partial outcome, so pass-through can be seen.
#[derive(Default)]
struct StubGrammar {
    checks: AtomicUsize,
}

impl GrammarHost for StubGrammar {
    fn check(&self, _url: &str, text: &str, _languages: &[Language], _ignored: &[String], _patience: Duration) -> GrammarReply {
        self.checks.fetch_add(1, Ordering::Relaxed);
        match text {
            "slow" => GrammarReply { error: Some(Failure::TooSlow), ..GrammarReply::default() },
            "garbled" => GrammarReply { error: Some(Failure::Garbled), ..GrammarReply::default() },
            "partial" => GrammarReply { checked_segments: 3, skipped_segments: 2, partial: true, ..GrammarReply::default() },
            _ => GrammarReply { diagnostics: vec![a_place(text)], checked_segments: 1, ..GrammarReply::default() },
        }
    }
}

/// Holds a call until the gate opens, then fails: the answer a called-off request must not get.
struct FailingGateGrammar {
    gate: Arc<Gate>,
    entered: Arc<Entered>,
}

impl GrammarHost for FailingGateGrammar {
    fn check(&self, _url: &str, _text: &str, _languages: &[Language], _ignored: &[String], _patience: Duration) -> GrammarReply {
        self.entered.bump();
        self.gate.wait();
        GrammarReply { error: Some(Failure::TooSlow), ..GrammarReply::default() }
    }
}

/// The spelling form of [`FailingGateGrammar`].
struct FailingGateSpelling {
    gate: Arc<Gate>,
    entered: Arc<Entered>,
}

impl SpellingHost for FailingGateSpelling {
    fn scan(&self, _settings: &ProofSettings, _text: &str, _cancelled: &dyn Fn() -> bool) -> SpellingReply {
        self.entered.bump();
        self.gate.wait();
        SpellingReply { error: Some(Failure::Failed), ..SpellingReply::default() }
    }

    fn suggest(&self, _settings: &ProofSettings, _word: &str, _limit: usize) -> SuggestionReply {
        SuggestionReply::default()
    }
}

// ---------------------------------------------------------------------------------------------
// Spawn fakes.
// ---------------------------------------------------------------------------------------------

fn spawn_real(name: &str, body: Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<thread::JoinHandle<()>> {
    thread::Builder::new().name(name.to_string()).spawn(body)
}

fn spawn_fail_spelling(name: &str, body: Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<thread::JoinHandle<()>> {
    if name.contains("spelling") { Err(std::io::Error::other("no thread for the test")) } else { spawn_real(name, body) }
}

fn spawn_fail_grammar(name: &str, body: Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<thread::JoinHandle<()>> {
    if name.contains("grammar") { Err(std::io::Error::other("no thread for the test")) } else { spawn_real(name, body) }
}

fn spawn_fail_everything(_name: &str, _body: Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<thread::JoinHandle<()>> {
    Err(std::io::Error::other("no thread for the test"))
}

/// Threads made through [`spawn_counted`]; only one test uses it, so the count is its own.
static SPAWNED: AtomicUsize = AtomicUsize::new(0);

fn spawn_counted(name: &str, body: Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<thread::JoinHandle<()>> {
    SPAWNED.fetch_add(1, Ordering::SeqCst);
    spawn_real(name, body)
}

// ---------------------------------------------------------------------------------------------
// Synthetic dictionaries, written by each test into a scratch folder removed when it ends.
// ---------------------------------------------------------------------------------------------

static SCRATCHES: AtomicUsize = AtomicUsize::new(0);

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let unique = format!("mailcraft-proof-native-{tag}-{}-{}", std::process::id(), SCRATCHES.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&path).expect("a scratch folder");
        Scratch { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `<code>.aff` and `<code>.dic`, the dictionary's word count first, as Hunspell does.
    fn write(&self, code: &str, aff: &str, words: &[&str]) {
        let mut dic = format!("{}\n", words.len());
        for word in words {
            dic.push_str(word);
            dic.push('\n');
        }
        std::fs::write(self.path.join(format!("{code}.aff")), aff).expect("write an affix file");
        std::fs::write(self.path.join(format!("{code}.dic")), dic).expect("write a dictionary");
    }

    fn write_all_four(&self) {
        for (code, words) in [("en_CA", EN_CA), ("en_US", EN_US), ("fr_CA", FR_CA), ("fr_FR", FR_FR)] {
            self.write(code, AFFIXES, words);
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// One suffix rule (`S` adds an `s`), so that a word only the affix file makes proves the affix
/// file was read with its dictionary.
const AFFIXES: &str = "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n";

/// Invented dictionaries, one per variant. Each has words of its own (the Canadian `colour`, the
/// American `color`, the Canadian French `courriel`, the French `mél`) besides the ones they share.
const EN_CA: &[&str] = &["colour/S", "centre/S", "neighbour/S", "mistake/S", "the", "of", "in", "is", "a", "this", "has", "it", "my", "and", "with"];
const EN_US: &[&str] = &["color/S", "center/S", "neighbor/S", "mistake/S", "the", "of", "in", "is", "a", "this", "has", "it", "my", "and", "with"];
const FR_CA: &[&str] =
    &["courriel/S", "magasiner", "aujourd'hui", "Montréal", "Québec", "français", "l'", "homme", "est", "à", "bonjour", "et", "le"];
const FR_FR: &[&str] = &["mél", "boulot", "aujourd'hui", "Paris", "français", "l'", "homme", "est", "à", "bonjour", "et", "le"];

/// The word only each variant's dictionary has.
const OWN_WORD: [(Language, &str); 4] =
    [(Language::EnCa, "colour"), (Language::EnUs, "color"), (Language::FrCa, "courriel"), (Language::FrFr, "mél")];

// ---------------------------------------------------------------------------------------------
// An in-process grammar server on a loopback port the test opened.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Answer {
    /// A LanguageTool 6.6-shaped answer for `text`, with one grammar match over its first
    /// `length` bytes.
    Match { text: &'static str, length: usize },
    /// `500 Internal Server Error`.
    Fails,
    /// The connection is closed with no answer at all.
    HangsUp,
}

struct FakeServer {
    port: u16,
    connections: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl FakeServer {
    fn start(answer: Answer) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        listener.set_nonblocking(true).expect("a non-blocking listener");
        let port = listener.local_addr().expect("an address").port();
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let (connections, requests, stop) = (Arc::clone(&connections), Arc::clone(&requests), Arc::clone(&stop));
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            connections.fetch_add(1, Ordering::SeqCst);
                            serve(stream, answer, &requests);
                        }
                        Err(_) => thread::sleep(Duration::from_millis(5)),
                    }
                }
            })
        };
        FakeServer { port, connections, requests, stop, handle: Some(handle) }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("requests").clone()
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(stream: TcpStream, answer: Answer, requests: &Mutex<Vec<String>>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut out = stream.try_clone().expect("a second handle");
    let mut reader = BufReader::new(stream);
    let (mut request, mut length) = (String::new(), 0usize);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        request.push_str(&line);
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0u8; length.min(1 << 20)];
    let _ = reader.read_exact(&mut body);
    request.push_str(&String::from_utf8_lossy(&body));
    requests.lock().expect("requests").push(request);
    let (status, body) = match answer {
        Answer::HangsUp => return,
        Answer::Fails => ("500 Internal Server Error", String::from("{}")),
        Answer::Match { text, length } => ("200 OK", language_tool_answer(text, length)),
    };
    let head =
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(body.as_bytes());
    let _ = out.flush();
}

/// A `POST /v2/check` answer as LanguageTool 6.6 writes it, with one grammar match.
fn language_tool_answer(text: &str, length: usize) -> String {
    let matched = format!(
        r#"{{"message":"Agreement","shortMessage":"","replacements":[{{"value":"documents"}}],"offset":0,"length":{length},"context":{{"text":"{text}","offset":0,"length":{length}}},"sentence":"{text}","type":{{"typeName":"Other"}},"rule":{{"id":"FR_ACCORD","description":"A rule","issueType":"grammar","category":{{"id":"GRAMMAR","name":"Grammar"}}}},"ignoreForIncompleteSentence":false,"contextForSureMatch":0}}"#
    );
    format!(
        r#"{{"software":{{"name":"LanguageTool","version":"6.6","buildDate":"2025-03-27 20:50:25 +0100","apiVersion":1,"premium":false,"premiumHint":"","status":""}},"warnings":{{"incompleteResults":false}},"language":{{"name":"French (Canada)","code":"fr-CA","detectedLanguage":{{"name":"French (Canada)","code":"fr","confidence":0.99,"source":"ngram"}}}},"matches":[{matched}]}}"#
    )
}

// ---------------------------------------------------------------------------------------------
// Coalescing: one active and one newest pending, per kind.
// ---------------------------------------------------------------------------------------------

#[test]
fn newest_pending_scan_wins_and_the_replaced_one_is_cancelled() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let first = service.spelling(spell_request("first", settings(&[Language::EnCa])));
    entered.wait_for(1);

    let replaced = service.spelling(spell_request("second", settings(&[Language::EnCa])));
    let newest = service.spelling(spell_request("third", settings(&[Language::EnCa])));

    // The replaced request is answered at once, and not with a clean empty success.
    assert_eq!(reply(&replaced, SOON).error, Some(Failure::Cancelled));

    gate.open();
    assert_eq!(reply(&first, SOON).error, None);
    assert_eq!(reply(&newest, SOON).error, None);

    // The worker ran the active scan and the newest waiting one; the middle one never started.
    assert_eq!(host.log(), vec!["scan:first".to_string(), "scan:third".to_string()]);
}

#[test]
fn a_burst_of_scans_keeps_one_waiting_and_answers_every_other_cancelled() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let first = service.spelling(spell_request("first", settings(&[Language::EnCa])));
    entered.wait_for(1);
    let burst: Vec<_> = (0..50).map(|n| service.spelling(spell_request(&format!("burst-{n}"), settings(&[Language::EnCa])))).collect();
    let (last, older) = burst.split_last().expect("a burst");
    // Every request but the newest is answered at once, before the worker is free: the waiting
    // slot holds one request, whatever the burst.
    for rx in older {
        assert_eq!(reply(rx, SOON).error, Some(Failure::Cancelled));
    }
    assert!(last.try_recv().is_err(), "the newest request waits for the worker");
    gate.open();
    assert_eq!(reply(&first, SOON).error, None);
    assert_eq!(reply(last, SOON).error, None);
    assert_eq!(host.log(), vec!["scan:first".to_string(), "scan:burst-49".to_string()]);
}

#[test]
fn a_burst_of_scans_does_not_delay_the_suggestion() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let scans = service.spelling(spell_request("first", settings(&[Language::EnCa])));
    entered.wait_for(1);
    // The owner asks for a suggestion, then keeps typing: each new scan is newer than the
    // suggestion. If newer work always went first, steady typing would push the suggestion back
    // for ever, so the one-word answer the owner asked for must not lose to a scan that the next
    // keystroke would replace anyway.
    let suggestion = service.suggest(suggest_request("word", settings(&[Language::EnCa])));
    let waiting_scan = service.spelling(spell_request("second", settings(&[Language::EnCa])));

    gate.open();
    assert_eq!(reply(&scans, SOON).error, None);
    let got = reply(&suggestion, SOON);
    assert_eq!(got.error, None);
    assert_eq!(got.suggestions, vec!["alpha".to_string()]);
    assert_eq!(reply(&waiting_scan, SOON).error, None);

    assert_eq!(
        host.log(),
        vec!["scan:first".to_string(), "suggest:word".to_string(), "scan:second".to_string()],
        "a newer scan ran before the suggestion the owner asked for"
    );
}

#[test]
fn grammar_keeps_one_active_and_one_pending_and_runs_them_one_at_a_time() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingGrammar::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_grammar(host.clone()));

    let first = service.grammar(grammar_request("one"));
    entered.wait_for(1);
    let mut replaced = Vec::new();
    for text in ["two", "three", "four"] {
        replaced.push(service.grammar(grammar_request(text)));
    }
    let newest = service.grammar(grammar_request("five"));

    for rx in &replaced {
        assert_eq!(reply(rx, SOON).error, Some(Failure::Cancelled));
    }

    gate.open();
    assert_eq!(reply(&first, SOON).error, None);
    assert_eq!(reply(&newest, SOON).error, None);

    // Every check that ran, ran alone: the worker is one thread and one active request.
    assert_eq!(host.most_at_once(), 1);
    assert_eq!(host.checks(), 2, "only the active and the newest waiting check should run");
}

#[test]
fn a_replaced_suggestion_is_cancelled_and_the_newest_one_runs() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let scan = service.spelling(spell_request("first", settings(&[Language::EnCa])));
    entered.wait_for(1);
    let old = service.suggest(suggest_request("older", settings(&[Language::EnCa])));
    let newest = service.suggest(suggest_request("newer", settings(&[Language::EnCa])));

    assert_eq!(reply(&old, SOON).error, Some(Failure::Cancelled));
    gate.open();
    assert_eq!(reply(&scan, SOON).error, None);
    let got = reply(&newest, SOON);
    assert_eq!(got.error, None);
    assert_eq!(got.suggestions, vec!["alpha".to_string()]);

    assert_eq!(host.log(), vec!["scan:first".to_string(), "suggest:newer".to_string()]);
}

#[test]
fn a_grammar_request_with_no_language_is_refused_without_a_request() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingGrammar::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_grammar(host.clone()));

    let mut request = grammar_request("one");
    request.languages = Vec::new();
    assert_eq!(reply(&service.grammar(request), SOON).error, Some(Failure::Refused));
    assert_eq!(host.checks(), 0, "no check can be asked for with no language to ask in");
}

// ---------------------------------------------------------------------------------------------
// Threads: two workers, made once, and every request runs on one of them.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_service_makes_two_threads_and_no_thread_per_request() {
    let service = Service::start(
        Config::testing(wake())
            .with_spelling(Arc::new(StubSpelling::default()))
            .with_grammar(Arc::new(StubGrammar::default()))
            .with_spawn(spawn_counted),
    );
    assert_eq!(SPAWNED.load(Ordering::SeqCst), 2, "one spelling worker and one grammar worker");
    for n in 0..40 {
        let text = format!("text {n}");
        assert_eq!(reply(&service.spelling(spell_request(&text, settings(&[Language::EnCa]))), SOON).error, None);
        assert_eq!(reply(&service.suggest(suggest_request("word", settings(&[Language::EnCa]))), SOON).error, None);
        assert_eq!(reply(&service.grammar(grammar_request(&text)), SOON).error, None);
    }
    assert_eq!(SPAWNED.load(Ordering::SeqCst), 2, "a request never makes a thread");
}

#[test]
fn scans_and_suggestions_run_on_the_spelling_worker_never_on_the_callers_thread() {
    let host = Arc::new(ThreadSpelling::default());
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));
    let _ = reply(&service.spelling(spell_request("one", settings(&[Language::EnCa]))), SOON);
    let _ = reply(&service.suggest(suggest_request("one", settings(&[Language::EnCa]))), SOON);
    assert_eq!(*host.threads.lock().expect("threads"), vec!["mailcraft-proof-spelling".to_string(), "mailcraft-proof-spelling".to_string()]);
}

// ---------------------------------------------------------------------------------------------
// Cancellation and replacement.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_request_called_off_before_it_starts_never_reaches_the_host() {
    let host = Arc::new(StubSpelling::default());
    let grammar = Arc::new(StubGrammar::default());
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()).with_grammar(grammar.clone()));

    let scan = service.spelling(SpellingRequest { text: "anything".to_string(), settings: settings(&[Language::EnCa]), cancelled: cancelled() });
    assert_eq!(reply(&scan, SOON).error, Some(Failure::Cancelled));

    let suggest =
        service.suggest(SuggestionRequest { word: "anything".to_string(), settings: settings(&[Language::EnCa]), limit: 8, cancelled: cancelled() });
    assert_eq!(reply(&suggest, SOON).error, Some(Failure::Cancelled));

    let mut request = grammar_request("one");
    request.cancelled = cancelled();
    let check = service.grammar(request);
    assert_eq!(reply(&check, SOON).error, Some(Failure::Cancelled));

    assert_eq!(host.scans.load(Ordering::Relaxed), 0);
    assert_eq!(host.suggests.load(Ordering::Relaxed), 0);
    assert_eq!(grammar.checks.load(Ordering::Relaxed), 0);
}

#[test]
fn a_scan_called_off_while_it_runs_is_cancelled_not_answered_cleanly() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let flag = never_cancelled();
    let request = SpellingRequest { text: "one".to_string(), settings: settings(&[Language::EnCa]), cancelled: Arc::clone(&flag) };
    let rx = service.spelling(request);
    entered.wait_for(1);

    // The owner moved on while the scan was inside the host.
    flag.store(true, Ordering::Relaxed);
    gate.open();

    let got = reply(&rx, SOON);
    assert_eq!(got.error, Some(Failure::Cancelled));
    assert!(got.diagnostics.is_empty());
}

#[test]
fn the_host_is_told_between_tokens_that_the_scan_was_called_off() {
    // A fast scan asks between its tokens whether to go on; the service's answer must follow the
    // request's own flag, so that a long draft is let go of at the next word, not at its end.
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(TokenSpelling { gate: Arc::clone(&gate), entered: Arc::clone(&entered), told: Mutex::new(Vec::new()) });
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let flag = never_cancelled();
    let rx = service.spelling(SpellingRequest { text: "one two".to_string(), settings: settings(&[Language::EnCa]), cancelled: Arc::clone(&flag) });
    entered.wait_for(1);
    flag.store(true, Ordering::Relaxed);
    gate.open();
    assert_eq!(reply(&rx, SOON).error, Some(Failure::Cancelled));
    assert_eq!(*host.told.lock().expect("told"), vec![false, true], "the callback must report the flag as it is now");
}

#[test]
fn a_real_scan_called_off_between_tokens_stops_and_says_cancelled() {
    // The real host with the real reader: a draft long enough that the scan is still running
    // when the flag is set from another thread. Whatever the timing, the answer is Cancelled or
    // complete, never a partly worked-out list given as a clean one.
    let scratch = Scratch::new("tokens");
    scratch.write_all_four();
    let proofing = with_dir(&[Language::EnCa], scratch.path());
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));
    // Read the dictionary first, so that the timed scan is the words alone.
    assert_eq!(reply(&service.spelling(spell_request("colour", proofing.clone())), REAL_WORK).error, None);

    let text = "colur ".repeat(15_000);
    let flag = never_cancelled();
    let rx = service.spelling(SpellingRequest { text: text.clone(), settings: proofing, cancelled: Arc::clone(&flag) });
    flag.store(true, Ordering::Relaxed);
    let got = reply(&rx, REAL_WORK);
    match got.error {
        Some(Failure::Cancelled) => assert!(got.diagnostics.is_empty()),
        None => assert_eq!(got.diagnostics.len(), 4_000, "a complete answer is a whole one"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_grammar_check_called_off_while_it_runs_is_cancelled_and_its_answer_dropped() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingGrammar::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_grammar(host.clone()));

    let flag = never_cancelled();
    let mut request = grammar_request("one");
    request.cancelled = Arc::clone(&flag);
    let rx = service.grammar(request);
    entered.wait_for(1);

    flag.store(true, Ordering::Relaxed);
    gate.open();

    let got = reply(&rx, SOON);
    assert_eq!(got.error, Some(Failure::Cancelled));
    assert!(got.diagnostics.is_empty(), "a dropped check must not deliver its diagnostics");
}

#[test]
fn a_called_off_request_answers_cancelled_even_when_its_host_failed() {
    // The flag is read once more before the reply is sent, so a failure that arrived after the
    // caller moved on is not delivered as the answer to a request nobody wants.
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let grammar_host = Arc::new(FailingGateGrammar { gate: Arc::clone(&gate), entered: Arc::clone(&entered) });
    let service = Service::start(Config::testing(wake()).with_grammar(grammar_host));

    let flag = never_cancelled();
    let mut request = grammar_request("one");
    request.cancelled = Arc::clone(&flag);
    let rx = service.grammar(request);
    entered.wait_for(1);
    flag.store(true, Ordering::Relaxed);
    gate.open();
    assert_eq!(reply(&rx, SOON).error, Some(Failure::Cancelled));

    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let spelling_host = Arc::new(FailingGateSpelling { gate: Arc::clone(&gate), entered: Arc::clone(&entered) });
    let service = Service::start(Config::testing(wake()).with_spelling(spelling_host));

    let flag = never_cancelled();
    let rx = service.spelling(SpellingRequest { text: "one".to_string(), settings: settings(&[Language::EnCa]), cancelled: Arc::clone(&flag) });
    entered.wait_for(1);
    flag.store(true, Ordering::Relaxed);
    gate.open();
    assert_eq!(reply(&rx, SOON).error, Some(Failure::Cancelled));
}

// ---------------------------------------------------------------------------------------------
// The real spelling host: lazy reading on the worker, one cache, honest absence.
// ---------------------------------------------------------------------------------------------

#[test]
fn spelling_scan_keeps_no_suggestions_and_suggestions_reuse_the_cached_dictionary() {
    let scratch = Scratch::new("cache");
    scratch.write("en_CA", AFFIXES, EN_CA);
    let proofing = with_dir(&[Language::EnCa], scratch.path());

    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));

    let text = "This has a mistkae in it.";
    let found = reply(&service.spelling(spell_request(text, proofing.clone())), REAL_WORK);
    assert_eq!(found.error, None);
    assert_eq!(flagged(text, &found), vec!["mistkae"]);
    assert!(found.diagnostics.iter().all(|d| d.suggestions.is_empty()), "a scan must keep places only; suggestions are asked for one word at a time");

    // The dictionary files are gone, and the service still answers: the cache is shared by the
    // scans and the suggestions, and neither rereads a file.
    for name in ["en_CA.dic", "en_CA.aff"] {
        std::fs::remove_file(scratch.path().join(name)).expect("remove the fixture");
    }

    let got = reply(&service.suggest(suggest_request("mistkae", proofing.clone())), REAL_WORK);
    assert_eq!(got.error, None);
    assert!(got.suggestions.iter().any(|s| s == "mistake"), "expected 'mistake' among {:?}", got.suggestions);

    let again = reply(&service.spelling(spell_request(text, proofing)), REAL_WORK);
    assert_eq!(flagged(text, &again), vec!["mistkae"], "the cached dictionary is still used");
}

#[test]
fn dictionaries_are_read_on_the_first_request_not_when_the_service_is_made() {
    // The folder is empty when the service is made, as the production factory makes it; the
    // dictionary arrives afterwards and is found by the first scan, so nothing was read before.
    let scratch = Scratch::new("lazy");
    let service = crate::proof_native::service(wake());
    scratch.write("en_CA", AFFIXES, EN_CA);
    let text = "my neighbours colur";
    let got = reply(&service.spelling(spell_request(text, with_dir(&[Language::EnCa], scratch.path()))), REAL_WORK);
    assert_eq!(got.error, None);
    assert_eq!(flagged(text, &got), vec!["colur"], "`neighbours` is made by the affix file, so it was read too");
    assert_eq!(got.note, None);
}

#[test]
fn missing_dictionary_is_said_and_never_a_clean_answer() {
    let scratch = Scratch::new("missing");
    let proofing = with_dir(&[Language::EnCa], scratch.path());
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));

    let scan = reply(&service.spelling(spell_request("This has a mistkae in it.", proofing.clone())), REAL_WORK);
    assert_eq!(scan.error, None, "no dictionary is a stated condition of the scan, said in its note");
    assert!(scan.diagnostics.is_empty(), "nothing can be checked without a dictionary");
    let note = scan.note.expect("a note about the missing dictionary");
    assert!(note.to_lowercase().contains("dictionary"), "the note must say what is missing: {note}");

    // A suggestion has no note to say it in: no dictionary is Unavailable, not an empty list.
    let suggestion = reply(&service.suggest(suggest_request("mistkae", proofing)), REAL_WORK);
    assert_eq!(suggestion.error, Some(Failure::Unavailable));
    assert!(suggestion.suggestions.is_empty(), "no dictionary, no suggestion from nowhere");
}

#[test]
fn a_corrupt_dictionary_is_treated_as_missing_and_never_panics() {
    let scratch = Scratch::new("corrupt");
    // Not UTF-8 at all: the dictionary reader refuses it, and the host must say so rather than
    // read a word list out of nothing.
    std::fs::write(scratch.path().join("en_CA.dic"), [0xff, 0xfe, 0x00, 0x01]).expect("write a corrupt dictionary");
    std::fs::write(scratch.path().join("en_CA.aff"), b"").expect("write an empty affix file");
    let proofing = with_dir(&[Language::EnCa], scratch.path());
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));

    let got = reply(&service.spelling(spell_request("This has a mistkae in it.", proofing)), REAL_WORK);
    assert_eq!(got.error, None);
    assert!(got.diagnostics.is_empty());
    assert!(got.note.is_some(), "the owner is told there is no usable dictionary");

    // A file that is a dictionary in name only, with no stem at all, is no dictionary either.
    let scratch = Scratch::new("corrupt-empty");
    std::fs::write(scratch.path().join("en_CA.dic"), b"0\n").expect("write an empty dictionary");
    std::fs::write(scratch.path().join("en_CA.aff"), b"").expect("write an empty affix file");
    let got = reply(&service.spelling(spell_request("Another mistkae.", with_dir(&[Language::EnCa], scratch.path()))), REAL_WORK);
    assert_eq!(got.error, None);
    assert!(got.diagnostics.is_empty());
    assert!(got.note.is_some());
}

#[test]
fn a_long_text_is_checked_in_part_and_says_so() {
    let scratch = Scratch::new("long");
    scratch.write("en_CA", AFFIXES, EN_CA);
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));
    // 120,000 characters: past the 100,000 a scan reads.
    let text = format!("colur {}", "a ".repeat(60_000));
    let got = reply(&service.spelling(spell_request(&text, with_dir(&[Language::EnCa], scratch.path()))), REAL_WORK);
    assert_eq!(got.error, None);
    assert_eq!(flagged(&text, &got), vec!["colur"]);
    let note = got.note.expect("a note that only part was checked");
    assert!(note.contains("100,000"), "{note}");
}

#[test]
fn a_suggestion_for_a_word_too_long_to_be_one_is_too_long_and_never_asked() {
    let host = Arc::new(StubSpelling::default());
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));
    let long = "a".repeat(MAX_WORD + 1);
    let got = reply(&service.suggest(suggest_request(&long, settings(&[Language::EnCa]))), SOON);
    assert_eq!(got.error, Some(Failure::TooLong));
    assert!(got.suggestions.is_empty());
    assert_eq!(host.suggests.load(Ordering::Relaxed), 0, "no dictionary is searched for a word no scan would look at");
    // The last length that is a word is still asked about.
    let longest = "a".repeat(MAX_WORD);
    assert_eq!(reply(&service.suggest(suggest_request(&longest, settings(&[Language::EnCa]))), SOON).error, None);
    assert_eq!(host.suggests.load(Ordering::Relaxed), 1);
}

// ---------------------------------------------------------------------------------------------
// Languages: four variants, each on its own, and the union that accepts what any accepts.
// ---------------------------------------------------------------------------------------------

#[test]
fn all_four_dictionary_variants_are_independent_and_union_is_accept_any() {
    let scratch = Scratch::new("four");
    scratch.write_all_four();
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));
    let text = "colour color courriel mél";

    // Each variant on its own accepts its own word and flags the three that are not its own.
    for (language, own) in OWN_WORD {
        let got = reply(&service.spelling(spell_request(text, with_dir(&[language], scratch.path()))), REAL_WORK);
        assert_eq!(got.error, None, "{language:?}");
        assert_eq!(got.note, None, "{language:?}: its own dictionary is there, no stand-in is said");
        let expected: Vec<&str> = OWN_WORD.iter().map(|(_, word)| *word).filter(|word| *word != own).collect();
        assert_eq!(flagged(text, &got), expected, "{language:?}");

        // A suggestion comes from that variant's dictionary alone.
        let suggestion = reply(&service.suggest(suggest_request(&format!("{own}x"), with_dir(&[language], scratch.path()))), REAL_WORK);
        assert_eq!(suggestion.error, None, "{language:?}");
        assert!(suggestion.suggestions.iter().any(|s| s == own), "{language:?}: {:?}", suggestion.suggestions);
    }

    // All four at once: a word is right when any of them says so.
    let all = with_dir(&Language::ALL, scratch.path());
    let got = reply(&service.spelling(spell_request(text, all.clone())), REAL_WORK);
    assert_eq!(got.error, None);
    assert!(got.diagnostics.is_empty(), "{:?}", flagged(text, &got));
    let wrong = "colour colur courriel";
    assert_eq!(flagged(wrong, &reply(&service.spelling(spell_request(wrong, all.clone())), REAL_WORK)), vec!["colur"]);
    let suggestion = reply(&service.suggest(suggest_request("colur", all)), REAL_WORK);
    assert_eq!(suggestion.error, None);
    for word in ["colour", "color"] {
        assert!(suggestion.suggestions.iter().any(|s| s == word), "{word} from the union: {:?}", suggestion.suggestions);
    }

    // Two of them, in either order, are the same union.
    for pair in [[Language::EnUs, Language::FrFr], [Language::FrFr, Language::EnUs]] {
        let got = reply(&service.spelling(spell_request(text, with_dir(&pair, scratch.path()))), REAL_WORK);
        assert_eq!(flagged(text, &got), vec!["colour", "courriel"], "{pair:?}");
    }
}

#[test]
fn canadian_spellings_french_accents_apostrophes_and_composed_forms_are_words() {
    let scratch = Scratch::new("canadian");
    scratch.write_all_four();
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));
    let both = with_dir(&[Language::EnCa, Language::FrCa], scratch.path());

    // Canadian English, with a form only the affix file makes, and Canadian French with its
    // accents, both apostrophes and a decomposed accent (e + U+0301), which is the same word.
    let text = "The colours of the centre, my neighbour, Montréal, Montre\u{301}al, aujourd'hui, aujourd’hui, l'homme, l’homme, français, Québec.";
    let got = reply(&service.spelling(spell_request(text, both.clone())), REAL_WORK);
    assert_eq!(got.error, None);
    assert_eq!(got.note, None);
    assert!(got.diagnostics.is_empty(), "{:?}", flagged(text, &got));

    // Mixing the two languages in one sentence is not itself a mistake; a missing accent and an
    // American spelling (not in these two dictionaries) are.
    let text = "Bonjour, my neighbour est à Montréal et le courriel is in quebec with the color.";
    let got = reply(&service.spelling(spell_request(text, both)), REAL_WORK);
    assert_eq!(flagged(text, &got), vec!["quebec", "color"]);
}

#[test]
fn a_missing_variant_is_stood_in_for_by_its_kin_and_the_note_says_so() {
    let scratch = Scratch::new("kin");
    scratch.write("en_US", AFFIXES, EN_US);
    scratch.write("fr_FR", AFFIXES, FR_FR);
    let service = Service::start(Config::testing(wake()).with_spelling(Arc::new(LocalSpelling::new())));

    let text = "my color is mél colur";
    let got = reply(&service.spelling(spell_request(text, with_dir(&[Language::EnCa, Language::FrCa], scratch.path()))), REAL_WORK);
    assert_eq!(got.error, None);
    assert_eq!(flagged(text, &got), vec!["colur"], "the kin dictionaries are read in the place of the missing ones");
    let note = got.note.expect("the stand-in is said");
    assert!(note.contains("English (Canada)") && note.contains("French (Canada)"), "{note}");

    // A variant with neither its own dictionary nor its kin's is said too, beside a language that
    // was read: the union is what was read, and the note names what was not.
    let scratch = Scratch::new("kin-none");
    scratch.write("en_CA", AFFIXES, EN_CA);
    let got = reply(&service.spelling(spell_request("colour", with_dir(&[Language::EnCa, Language::FrFr], scratch.path()))), REAL_WORK);
    assert_eq!(got.error, None);
    assert!(got.diagnostics.is_empty());
    assert!(got.note.expect("a note").contains("French (France)"));
}

// ---------------------------------------------------------------------------------------------
// Worker failures.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_spelling_worker_that_cannot_start_leaves_grammar_working() {
    let spelling = Arc::new(StubSpelling::default());
    let service = Service::start(
        Config::testing(wake()).with_spelling(spelling.clone()).with_grammar(Arc::new(StubGrammar::default())).with_spawn(spawn_fail_spelling),
    );

    assert_eq!(reply(&service.spelling(spell_request("one", settings(&[Language::EnCa]))), SOON).error, Some(Failure::Unavailable));
    assert_eq!(reply(&service.suggest(suggest_request("one", settings(&[Language::EnCa]))), SOON).error, Some(Failure::Unavailable));
    let grammar = reply(&service.grammar(grammar_request("one")), SOON);
    assert_eq!(grammar.error, None);
    assert_eq!(grammar.checked_segments, 1);
    assert_eq!(spelling.scans.load(Ordering::Relaxed), 0, "no worker, no host call");
}

#[test]
fn a_grammar_worker_that_cannot_start_leaves_spelling_working() {
    let host = Arc::new(StubSpelling::default());
    let service = Service::start(
        Config::testing(wake()).with_spelling(host.clone()).with_grammar(Arc::new(StubGrammar::default())).with_spawn(spawn_fail_grammar),
    );

    assert_eq!(reply(&service.grammar(grammar_request("one")), SOON).error, Some(Failure::Unavailable));
    let scan = reply(&service.spelling(spell_request("text with mistkae", settings(&[Language::EnCa]))), SOON);
    assert_eq!(scan.error, None);
    assert_eq!(scan.diagnostics.len(), 1);
}

#[test]
fn no_worker_at_all_answers_unavailable_everywhere() {
    let service = Service::start(
        Config::testing(wake())
            .with_spelling(Arc::new(StubSpelling::default()))
            .with_grammar(Arc::new(StubGrammar::default()))
            .with_spawn(spawn_fail_everything),
    );
    assert_eq!(reply(&service.spelling(spell_request("one", settings(&[Language::EnCa]))), SOON).error, Some(Failure::Unavailable));
    assert_eq!(reply(&service.grammar(grammar_request("one")), SOON).error, Some(Failure::Unavailable));
    assert_eq!(reply(&service.suggest(suggest_request("one", settings(&[Language::EnCa]))), SOON).error, Some(Failure::Unavailable));
    // Dropping a service without threads waits for nothing.
    let started = Instant::now();
    drop(service);
    assert!(started.elapsed() < Duration::from_millis(50));
}

// ---------------------------------------------------------------------------------------------
// Independent errors and pass-through.
// ---------------------------------------------------------------------------------------------

#[test]
fn spelling_and_grammar_failures_are_independent() {
    let service =
        Service::start(Config::testing(wake()).with_spelling(Arc::new(StubSpelling::default())).with_grammar(Arc::new(StubGrammar::default())));

    let bad_spelling = reply(&service.spelling(spell_request("spell-fail", settings(&[Language::EnCa]))), SOON);
    assert_eq!(bad_spelling.error, Some(Failure::Failed));
    let bad_grammar = reply(&service.grammar(grammar_request("slow")), SOON);
    assert_eq!(bad_grammar.error, Some(Failure::TooSlow));

    // Neither failure touches the other kind, and a later request is answered normally.
    assert_eq!(reply(&service.spelling(spell_request("fine", settings(&[Language::EnCa]))), SOON).error, None);
    assert_eq!(reply(&service.grammar(grammar_request("fine")), SOON).error, None);
    assert_eq!(reply(&service.grammar(grammar_request("garbled")), SOON).error, Some(Failure::Garbled));
}

#[test]
fn a_failing_grammar_server_never_erases_the_spelling_places() {
    // The real hosts together, as the window has them: a spelling scan and a grammar check of
    // the same draft, the grammar server failing. The spelling reply keeps its places.
    let scratch = Scratch::new("independent");
    scratch.write("en_CA", AFFIXES, EN_CA);
    let server = FakeServer::start(Answer::Fails);
    let service = Service::start(Config::testing(wake()));
    let text = "my colur is the centre";

    let mut check = grammar_request(text);
    check.url = server.url();
    let grammar = service.grammar(check);
    let spelling = service.spelling(spell_request(text, with_dir(&[Language::EnCa], scratch.path())));

    let grammar = reply(&grammar, REAL_WORK);
    assert_eq!(grammar.error, Some(Failure::Failed));
    assert!(grammar.diagnostics.is_empty());
    let spelling = reply(&spelling, REAL_WORK);
    assert_eq!(spelling.error, None);
    assert_eq!(flagged(text, &spelling), vec!["colur"]);
    assert_eq!(server.connections(), 1);
}

#[test]
fn a_partial_grammar_answer_is_passed_through_as_partial() {
    let service = Service::start(Config::testing(wake()).with_grammar(Arc::new(StubGrammar::default())));
    let got = reply(&service.grammar(grammar_request("partial")), SOON);
    assert_eq!(got.error, None);
    assert!(got.partial, "a partial look must never be reported as complete");
    assert_eq!(got.checked_segments, 3);
    assert_eq!(got.skipped_segments, 2);
}

#[test]
fn adapter_errors_map_to_fixed_failures() {
    let cases = [
        (LanguageToolError::Refused, Failure::Refused),
        (LanguageToolError::Language, Failure::Refused),
        (LanguageToolError::UnitTextTooLong, Failure::TooLong),
        (LanguageToolError::TooLong, Failure::TooLong),
        (LanguageToolError::Unreachable, Failure::Unavailable),
        (LanguageToolError::Closed, Failure::Unavailable),
        (LanguageToolError::TooSlow, Failure::TooSlow),
        (LanguageToolError::Failed, Failure::Failed),
        (LanguageToolError::Garbled, Failure::Garbled),
    ];
    for (error, expected) in cases {
        assert_eq!(failure_of(error), expected, "{error:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// The real grammar host: the multilingual adapter, at this computer's address only.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_real_grammar_host_asks_the_loopback_server_and_passes_its_places_through() {
    let server = FakeServer::start(Answer::Match { text: FRENCH, length: 3 });
    let service = Service::start(Config::testing(wake()));
    let mut request = grammar_request(FRENCH);
    request.url = server.url();
    request.languages = vec![Language::FrCa, Language::EnCa];
    let got = reply(&service.grammar(request), REAL_WORK);
    assert_eq!(got.error, None);
    assert_eq!(got.checked_segments, 1);
    assert!(!got.partial);
    assert_eq!(got.diagnostics.len(), 1, "{got:?}");
    let place = got.diagnostics.first().expect("one place");
    assert_eq!((place.span.start, place.span.end), (0, 3));
    assert_eq!(place.source, Source::Server);
    assert_eq!(place.rule.as_deref(), Some("FR_ACCORD"));

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let request = requests.first().expect("one request");
    assert!(request.starts_with("POST /v2/check HTTP/1.1\r\n"), "{request}");
    assert!(request.contains("language=auto"), "{request}");
    for never in ["authorization:", "cookie:", "referer:", "apikey", "username"] {
        assert!(!request.to_ascii_lowercase().contains(never), "{never} in {request}");
    }
}

#[test]
fn an_address_not_on_this_computer_is_refused_before_anything_is_sent() {
    // Each address names the loopback server's own port, but in a form no check may be asked
    // with: the service refuses it before the adapter is called, and the server never hears
    // from it.
    let server = FakeServer::start(Answer::Match { text: FRENCH, length: 3 });
    let service = Service::start(Config::testing(wake()));
    let port = server.port;
    for url in [
        format!("http://user@127.0.0.1:{port}"),
        format!("https://localhost:{port}"),
        format!("http://127.0.0.1:{port}/?text=secret"),
        format!("http://127.0.0.1:{port}/#fragment"),
        format!("ftp://127.0.0.1:{port}"),
        "https://example.com".to_string(),
        "http://192.0.2.1:8081".to_string(),
        String::new(),
    ] {
        let mut request = grammar_request("SECRET text that must stay here");
        request.url = url.clone();
        let got = reply(&service.grammar(request), REAL_WORK);
        assert_eq!(got.error, Some(Failure::Refused), "{url}");
    }
    assert_eq!(server.connections(), 0, "the server received nothing");

    // And the service's own check comes before any host: a host that would have answered is
    // never asked.
    let host = Arc::new(StubGrammar::default());
    let service = Service::start(Config::testing(wake()).with_grammar(host.clone()));
    for url in ["https://example.com", "http://192.0.2.1:8081", "http://user@127.0.0.1:8081"] {
        let mut request = grammar_request("one");
        request.url = url.to_string();
        assert_eq!(reply(&service.grammar(request), SOON).error, Some(Failure::Refused), "{url}");
    }
    assert_eq!(host.checks.load(Ordering::Relaxed), 0);
}

#[test]
fn the_real_grammar_host_survives_a_server_that_hangs_up() {
    let server = FakeServer::start(Answer::HangsUp);
    let service = Service::start(Config::testing(wake()).with_patience(Duration::from_secs(2)));
    let mut request = grammar_request("one");
    request.url = server.url();
    let got = reply(&service.grammar(request), REAL_WORK);
    assert_eq!(got.error, Some(Failure::Unavailable));
    assert!(!got.partial);
    assert!(got.diagnostics.is_empty());
}

#[test]
fn the_real_grammar_host_says_nothing_for_blank_text() {
    let server = FakeServer::start(Answer::Match { text: FRENCH, length: 1 });
    let service = Service::start(Config::testing(wake()));
    let mut request = grammar_request("   \n\t ");
    request.url = server.url();
    let got = reply(&service.grammar(request), SOON);
    assert_eq!(got.error, None);
    assert_eq!(got.checked_segments, 0);
    assert!(!got.partial);
    assert_eq!(server.connections(), 0, "a blank draft is not sent anywhere");
}

#[test]
fn an_address_too_long_to_be_a_server_is_refused_without_a_request() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingGrammar::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_grammar(host.clone()));

    let mut request = grammar_request("one");
    request.url = format!("http://127.0.0.1/{}", "a".repeat(4_096));
    let got = reply(&service.grammar(request), SOON);
    assert_eq!(got.error, Some(Failure::Refused));
    assert_eq!(host.checks(), 0, "no host call for an address that cannot be one");
}

// ---------------------------------------------------------------------------------------------
// Channel failures: a caller that stopped listening is not a dead worker.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_dropped_receiver_does_not_close_the_worker() {
    let service =
        Service::start(Config::testing(wake()).with_spelling(Arc::new(StubSpelling::default())).with_grammar(Arc::new(StubGrammar::default())));

    drop(service.spelling(spell_request("first", settings(&[Language::EnCa]))));
    drop(service.grammar(grammar_request("first")));
    drop(service.suggest(suggest_request("first", settings(&[Language::EnCa]))));

    // Give the workers a moment to answer into the channels that are gone.
    thread::sleep(Duration::from_millis(50));

    assert_eq!(reply(&service.spelling(spell_request("second", settings(&[Language::EnCa]))), SOON).error, None);
    assert_eq!(reply(&service.grammar(grammar_request("second")), SOON).error, None);
    assert_eq!(reply(&service.suggest(suggest_request("second", settings(&[Language::EnCa]))), SOON).error, None);
}

#[test]
fn a_replaced_request_whose_caller_left_does_not_stop_the_worker() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let first = service.spelling(spell_request("first", settings(&[Language::EnCa])));
    entered.wait_for(1);
    let abandoned = service.spelling(spell_request("abandoned", settings(&[Language::EnCa])));
    drop(abandoned);
    // Replacing a request whose receiver is gone tries to answer into nothing: not an error, and
    // not a reason for the worker to stop.
    let newest = service.spelling(spell_request("newest", settings(&[Language::EnCa])));

    gate.open();
    assert_eq!(reply(&first, SOON).error, None);
    assert_eq!(reply(&newest, SOON).error, None);
    assert_eq!(host.log(), vec!["scan:first".to_string(), "scan:newest".to_string()]);
}

#[test]
fn a_panicking_wake_kills_neither_a_worker_nor_a_reply() {
    let panicking: Arc<dyn Fn() + Send + Sync> = Arc::new(|| panic!("the window's wake failed"));
    let service =
        Service::start(Config::testing(panicking).with_spelling(Arc::new(StubSpelling::default())).with_grammar(Arc::new(StubGrammar::default())));
    for _ in 0..3 {
        assert_eq!(reply(&service.spelling(spell_request("one", settings(&[Language::EnCa]))), SOON).error, None);
        assert_eq!(reply(&service.grammar(grammar_request("one")), SOON).error, None);
    }
}

// ---------------------------------------------------------------------------------------------
// Bounded shutdown: the window's thread is never held for an in-flight check.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_shutdown_wait_is_a_tenth_of_a_second() {
    assert_eq!(STOP_WAIT, Duration::from_millis(100));
}

/// Drops `service` on another thread and gives back how long it took, or fails the test (after
/// opening the gate, so that the run is not left hanging) when it took longer than `limit`.
fn timed_drop(service: Arc<Service>, gate: &Gate, limit: Duration) -> (Duration, thread::JoinHandle<()>) {
    let (done_tx, done_rx) = mpsc::channel();
    let dropper = thread::spawn(move || {
        let started = Instant::now();
        drop(service);
        let _ = done_tx.send(started.elapsed());
    });
    match done_rx.recv_timeout(limit) {
        Ok(elapsed) => (elapsed, dropper),
        Err(_) => {
            gate.open();
            let _ = dropper.join();
            panic!("dropping the service waited longer than {limit:?} for a call in flight");
        }
    }
}

#[test]
fn dropping_the_service_is_bounded_while_a_grammar_check_is_on_the_wire() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingGrammar::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_grammar(host.clone()).with_patience(Duration::from_secs(30)));

    let in_flight = service.grammar(grammar_request("one"));
    entered.wait_for(1);
    let waiting = service.grammar(grammar_request("two"));

    let (elapsed, dropper) = timed_drop(service, &gate, Duration::from_millis(500));
    assert!(elapsed >= STOP_WAIT, "the worker was given its {STOP_WAIT:?} to end: {elapsed:?}");

    // The check on the wire is allowed to finish; the waiting request is not left unanswered.
    gate.open();
    assert_eq!(reply(&in_flight, SOON).error, None);
    assert_eq!(reply(&waiting, SOON).error, Some(Failure::Unavailable));
    let _ = dropper.join();
}

#[test]
fn dropping_the_service_is_bounded_while_a_scan_runs_and_still_answers_the_waiting_one() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));

    let in_flight = service.spelling(spell_request("one", settings(&[Language::EnCa])));
    entered.wait_for(1);
    let waiting = service.spelling(spell_request("two", settings(&[Language::EnCa])));
    let waiting_suggestion = service.suggest(suggest_request("two", settings(&[Language::EnCa])));

    let (_, dropper) = timed_drop(service, &gate, Duration::from_millis(500));

    gate.open();
    assert_eq!(reply(&in_flight, SOON).error, None);
    assert_eq!(reply(&waiting, SOON).error, Some(Failure::Unavailable));
    assert_eq!(reply(&waiting_suggestion, SOON).error, Some(Failure::Unavailable));
    let _ = dropper.join();
}

#[test]
fn both_workers_share_one_shutdown_wait() {
    // Both workers are inside a call. The wait is one allowance for the whole service, not one
    // per worker: with a one-second allowance the drop ends after about one second, not two.
    let spelling_gate = Arc::new(Gate::default());
    let grammar_gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let spelling = Arc::new(BlockingSpelling::new(Arc::clone(&spelling_gate), Arc::clone(&entered)));
    let grammar = Arc::new(BlockingGrammar::new(Arc::clone(&grammar_gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(spelling).with_grammar(grammar).with_stop_wait(Duration::from_millis(1_000)));
    let scan = service.spelling(spell_request("one", settings(&[Language::EnCa])));
    let check = service.grammar(grammar_request("one"));
    entered.wait_for(2);

    let (elapsed, dropper) = timed_drop(service, &spelling_gate, Duration::from_secs(5));
    spelling_gate.open();
    grammar_gate.open();
    assert!(elapsed >= Duration::from_millis(1_000), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(1_800), "each worker was waited for in turn: {elapsed:?}");
    assert_eq!(reply(&scan, SOON).error, None);
    assert_eq!(reply(&check, SOON).error, None);
    let _ = dropper.join();
}

#[test]
fn a_finished_worker_is_reaped_at_once() {
    let service =
        Service::start(Config::testing(wake()).with_spelling(Arc::new(StubSpelling::default())).with_grammar(Arc::new(StubGrammar::default())));
    let _ = reply(&service.spelling(spell_request("one", settings(&[Language::EnCa]))), SOON);
    let started = Instant::now();
    drop(service);
    assert!(started.elapsed() < STOP_WAIT, "idle workers end as soon as they are told: {:?}", started.elapsed());
}

// ---------------------------------------------------------------------------------------------
// Nothing private in a log line.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_service_and_its_replies_keep_text_out_of_debug() {
    let gate = Arc::new(Gate::default());
    let entered = Arc::new(Entered::default());
    let host = Arc::new(BlockingSpelling::new(Arc::clone(&gate), Arc::clone(&entered)));
    let service = Service::start(Config::testing(wake()).with_spelling(host));

    // A scan inside the worker, and a scan and a suggestion waiting: the service is formatted
    // with the canaries in its slots.
    let secret_settings = ProofSettings {
        personal: vec!["SECRETPERSONAL".to_string()],
        ignored_rules: vec!["SECRET_RULE".to_string()],
        grammar_url: "http://127.0.0.1:1/SECRET-URL".to_string(),
        dictionary_dir: "/SECRET-DIRECTORY".to_string(),
        ..ProofSettings::default()
    };
    let active = service.spelling(spell_request("SECRET-ACTIVE", secret_settings.clone()));
    entered.wait_for(1);
    let waiting = service.spelling(spell_request("SECRET-WAITING", secret_settings.clone()));
    let waiting_suggestion = service.suggest(suggest_request("SECRETWORD", secret_settings.clone()));
    let shown = format!("{service:?}");
    assert!(shown.contains("ProofNativeService"), "{shown}");
    assert!(shown.contains("scan_waiting: true") && shown.contains("suggestion_waiting: true"), "{shown}");
    assert!(!shown.contains("SECRET"), "{shown}");
    gate.open();
    let _ = (reply(&active, SOON), reply(&waiting, SOON), reply(&waiting_suggestion, SOON));

    let spelling = SpellingRequest { text: "SECRET-BODY".to_string(), settings: secret_settings.clone(), cancelled: never_cancelled() };
    let suggestion = SuggestionRequest { word: "SECRETWORD".to_string(), settings: secret_settings, limit: 8, cancelled: never_cancelled() };
    let mut grammar = grammar_request("SECRET-GRAMMAR");
    grammar.url = "http://127.0.0.1/SECRET-URL".to_string();
    grammar.ignored_rules = vec!["SECRET-RULE".to_string()];

    let mut all = String::new();
    let _ = writeln!(all, "{spelling:?} {suggestion:?} {grammar:?}");
    assert!(!all.contains("SECRET"), "a request's Debug must hold counts only: {all}");

    let diagnostic = Diagnostic::new(Span::of("SECRET", 0, 6).expect("span"), Kind::Spelling, Source::Local)
        .saying("SECRET-MESSAGE")
        .suggesting(["SECRET-SUGGESTION".to_string()]);
    let spelling_reply = SpellingReply { diagnostics: vec![diagnostic.clone()], note: Some("SECRET-NOTE".to_string()), error: Some(Failure::Failed) };
    let grammar_reply = GrammarReply { diagnostics: vec![diagnostic], checked_segments: 1, skipped_segments: 2, partial: true, error: None };
    let suggestion_reply = SuggestionReply { suggestions: vec!["SECRET-SUGGESTION".to_string()], error: None };

    let mut replies = String::new();
    let _ = writeln!(replies, "{spelling_reply:?} {grammar_reply:?} {suggestion_reply:?}");
    assert!(!replies.contains("SECRET"), "a reply's Debug must hold counts only: {replies}");
}

#[test]
fn the_real_hosts_keep_dictionaries_and_words_out_of_debug() {
    // A dictionary read from a folder whose name is a canary, with words and personal words that
    // are canaries: the host and the service around it show none of it.
    let scratch = Scratch::new("SECRETFOLDER");
    scratch.write("en_CA", AFFIXES, &["secretdictionaryword", "colour"]);
    let host = Arc::new(LocalSpelling::new());
    let service = Service::start(Config::testing(wake()).with_spelling(host.clone()));
    let mut proofing = with_dir(&[Language::EnCa], scratch.path());
    proofing.personal = vec!["secretpersonalword".to_string()];
    let got = reply(&service.spelling(spell_request("secretdraftword colour", proofing)), REAL_WORK);
    assert_eq!(got.error, None);
    for shown in [format!("{host:?}"), format!("{service:?}"), format!("{:?}", LocalGrammar)] {
        assert!(!shown.to_lowercase().contains("secret"), "{shown}");
        assert!(!shown.contains(&*scratch.path().to_string_lossy()), "{shown}");
    }
}

#[test]
fn the_service_source_has_no_logger_and_no_printing() {
    // A cheap guard against a log line creeping in: the service logs nothing at all, so no text,
    // word, setting or address can reach a log through it.
    let source = include_str!("proof_native.rs");
    for never in ["log::", "println!", "eprintln!", "print!(", "eprint!(", "dbg!", "tracing::"] {
        assert!(!source.contains(never), "{never} in proof_native.rs");
    }
}

// ---------------------------------------------------------------------------------------------
// The real host built the production way.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_native_factory_answers_and_wakes_the_window() {
    let (wakes, wake) = counted_wake();
    let service = crate::proof_native::service(wake);
    let deadline = Instant::now() + SOON;
    let got = reply(&service.grammar(grammar_request("   ")), deadline.saturating_duration_since(Instant::now()));
    assert_eq!(got.error, None);
    while wakes.load(Ordering::Relaxed) == 0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(wakes.load(Ordering::Relaxed) >= 1, "the window is asked to look again after a reply");
}

#[test]
fn the_native_factory_scans_and_suggests_with_a_dictionary() {
    let scratch = Scratch::new("factory");
    scratch.write("en_CA", AFFIXES, EN_CA);
    // Exactly what the window gets: the module's own factory, its own worker, the engine's own
    // dictionary reader, no host or spawner replaced.
    let service = crate::proof_native::service(wake());
    let settings = with_dir(&[Language::EnCa], scratch.path());
    let text = "This has a mistkae in it.";
    let got = reply(&service.spelling(spell_request(text, settings.clone())), REAL_WORK);
    assert_eq!(got.error, None);
    assert_eq!(flagged(text, &got), vec!["mistkae"], "one misspelling in the sentence: {got:?}");
    assert!(got.diagnostics.iter().all(|d| d.suggestions.is_empty()), "a scan keeps places only");

    let suggestion = reply(&service.suggest(suggest_request("mistkae", settings)), REAL_WORK);
    assert_eq!(suggestion.error, None);
    assert!(suggestion.suggestions.iter().any(|s| s == "mistake"), "{:?}", suggestion.suggestions);
}

#[test]
fn local_grammar_is_a_grammar_host_and_reads_the_adapter() {
    // A compile-time and behavioural check that the production host is the multilingual adapter:
    // a remote address is refused by the adapter itself, not only by the service's own check.
    let host = LocalGrammar;
    let got = host.check("https://example.com", "text", &[Language::EnCa], &[], Duration::from_millis(100));
    assert_eq!(got.error, Some(Failure::Refused));
    let _: &dyn GrammarHost = &host;
    let _: &dyn SpellingHost = &LocalSpelling::new();
}
