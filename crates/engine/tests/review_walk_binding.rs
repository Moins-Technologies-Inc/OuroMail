// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use mailcraft_engine::{
    Session,
    agent::{self, Class, bind::Shown},
    sample,
};
use serde_json::json;
#[test]
fn pending_signature_correction_must_pin_the_walk_place_and_suggestion() {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.dictionary_dir = "/nonexistent/reviewer-fixture".into();
    s.run("mail.new", &json!({"subject":"Review"})).unwrap();
    s.run("compose.set", &json!({"body":"bad word"})).unwrap();
    if let Some(c) = s.compose.as_mut() {
        c.owner_changed = false;
    }
    let cid = s.compose_id().unwrap();
    let input = json!({"again":true,"grammar":[
      {"start":0,"end":3,"kind":"grammar","suggestions":["good"]},
      {"start":4,"end":8,"kind":"grammar","suggestions":["term"]}],
      "expectedText":s.doc().unwrap().0.plain(),"expectedSettings":s.proof_settings_for(cid),
      "mailboxOpening":s.openings(),"composeId":cid});
    let start = s.run("review.spelling", &input).unwrap();
    assert_eq!(start["total"], 2);
    assert_eq!(start["at"]["word"], "bad");
    let params = json!({});
    let what = agent::describe(&s, "proof.change", &params);
    let shown = Shown::new(&s, "proof.change", &params, &what).unwrap();
    assert!(shown.check(&s, "proof.change", &params).is_ok(), "unchanged positive control");
    s.agent = Some(vec![]);
    let later = s.run("proof.ignore", &json!({})).unwrap();
    assert_eq!(later["at"]["word"], "word");
    let still_valid = shown.check(&s, "proof.change", &params).is_ok();
    println!("old_approval_still_valid={still_valid}; old_description={what}");
    // Demonstrate the effect, without claiming any UI grant was actually answered.
    s.agent = Some(vec![Class::Settings]);
    s.run("proof.change", &params).unwrap();
    println!("actual_body={}", s.doc().unwrap().0.plain());
    assert_eq!(s.doc().unwrap().0.plain(), "bad term");
    assert!(!still_valid, "pending signature approval must retract after its implicit review target changes");
}
