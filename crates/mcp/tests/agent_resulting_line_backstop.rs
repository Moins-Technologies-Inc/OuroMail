// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! N1 (owner option A′) over MCP: an agent's look-alike typed into a message being written with
//! `compose.select` + `compose.type` is refused as `compose.set` refuses the same text, with no
//! grant and with every grant, in `compose.set`'s own words (named for `compose.type`), and the
//! body stays as it was; an ordinary correction still runs.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::{
    Session,
    agent::{self, Verdict},
    sample,
};
use mailcraft_mcp::{Backend, Class, Headless};
use serde_json::json;

const PRIOR: &str = "Invoice from paypal.com";
const ATTACK: &str = "Invoice from paypa\u{0261}.com";

fn session(body: &str) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.set", &json!({"subject": "Subject", "body": body})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    s
}

fn body(h: &Headless) -> String {
    h.session.compose.as_ref().map(|c| c.body.plain()).unwrap_or_default()
}

#[test]
fn a_look_alike_typed_over_mcp_is_refused() {
    let l = PRIOR.find("l.com").unwrap();
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        let mut h = Headless::new(session(PRIOR), allow.clone());
        let compose = h.session.compose.clone();
        // What `compose.set` says of the same text, named for the step that writes it.
        let expected = match agent::check(&h.session, "compose.set", &json!({"body": ATTACK}), &[]) {
            Verdict::Refuse(why) => why.replace("`compose.set`", "`compose.type`"),
            other => panic!("compose.set refuses the same text (control), got {other:?}"),
        };
        h.call("command", json!({"command": "compose.select", "params": {"from": l, "to": l + 1}})).unwrap();
        let r = h.call("command", json!({"command": "compose.type", "params": {"text": "\u{0261}"}}));
        let why = r.expect_err("refused over MCP");
        assert!(why.contains("`compose.type`"), "allow {}: names the command: {why}", allow.len());
        assert!(why.contains(&expected), "allow {}: compose.set's words: {why}\nexpected: {expected}", allow.len());
        assert_eq!(body(&h), PRIOR, "allow {}: the body is as it was", allow.len());
        assert_eq!(h.session.compose.as_ref().map(|c| c.body.plain()), compose.as_ref().map(|c| c.body.plain()));
    }
}

#[test]
fn an_ordinary_correction_over_mcp_still_runs() {
    for allow in [Vec::new(), Class::ALL.to_vec()] {
        let mut h = Headless::new(session("Lunch tomorow at noon"), allow.clone());
        h.call("command", json!({"command": "compose.select", "params": {"from": 11, "to": 11}})).unwrap();
        h.call("command", json!({"command": "compose.type", "params": {"text": "r"}})).unwrap();
        assert_eq!(body(&h), "Lunch tomorrow at noon", "allow {}", allow.len());
    }
}
