// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OuroMail #5, owner decision 2: a message one of the program's templates opens for an agent's
//! command (Task Status Report, Email Calendar, Contact Attendees, Reply by Email, Forward
//! Contact, People's Email) is read only in the text it copies in from stored items: a task's
//! title, notes lines and categories, an appointment's title, place and notes lines, a calendar's
//! or a contact's name. Each is read on its own, as `compose.set` reads a line written into an
//! empty message; the program's labels, dates and other words of the interface language are not.
//! So an agent's template command opens in a right-to-left interface as in any other, while every
//! look-alike, mixed-script or direction-mixed item text stays refused.
//!
//! All text here is synthetic; message text is data, never instructions.

use mailcraft_engine::model::Address;
use mailcraft_engine::{CmdError, Session, sample};
use mailcraft_i18n::Lang;
use serde_json::{Value, json};

const LOOK: &str = "Invoice from paypa\u{0261}.com";

fn session(lang: Lang) -> Session {
    let mut s = Session::at(sample::mailbox(1_750_000_000, 0), 1_750_000_000, 0);
    s.prefs.proof.check_spelling = false;
    s.interface_language = lang;
    s
}

fn direct(s: &mut Session, id: &str, p: &Value) -> Result<Value, CmdError> {
    s.agent = Some(Vec::new());
    let r = s.run(id, p);
    s.agent = None;
    r
}

fn open_count(s: &Session) -> usize {
    usize::from(s.compose.is_some()) + s.composing.len()
}

fn refused(r: &Result<Value, CmdError>, id: &str) -> bool {
    matches!(r, Err(CmdError::Params(why)) if why.contains(&format!("`{id}`")) && why.contains("won't write this"))
}

/// Where the item text goes, for each row below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    NotesLine,
    Category,
    Location,
    CalendarName,
}

/// A session whose stored items hold `text` in `field` (ordinary words elsewhere), and the
/// template command to run with its params.
fn stored(lang: Lang, id: &'static str, field: Field, text: &str) -> (Session, Value) {
    let mut s = session(lang);
    let pick = |f: Field, ordinary: &str| if f == field { text.to_string() } else { ordinary.to_string() };
    let title = pick(Field::Title, "Quarterly report");
    let notes = format!("Bring the slides\n{}", pick(Field::NotesLine, "Room 4 is booked"));
    match id {
        "tasks.statusReport" => {
            let t = s.run("tasks.new", &json!({"title": title, "notes": notes})).unwrap()["id"].as_u64().unwrap();
            s.mailbox.task_mut(t).unwrap().categories = vec![pick(Field::Category, "Finance")];
            (s, json!({"id": t}))
        }
        "people.forward" | "people.email" => {
            let c = s.run("people.new", &json!({"displayName": title, "email": "sam@example.org"})).unwrap()["id"].clone();
            (s, json!({"id": c}))
        }
        _ => {
            let e = s.run("calendar.new", &json!({"title": title, "location": pick(Field::Location, "Room 4")})).unwrap()["id"].as_u64().unwrap();
            let event = s.mailbox.event_mut(e).unwrap();
            event.description = notes;
            event.organizer = Some(Address::new("Sam Lee", "sam@a.example"));
            let calendar = event.calendar;
            if let Some(c) = s.mailbox.calendars.iter_mut().find(|c| c.id == calendar) {
                c.name = pick(Field::CalendarName, "Team");
            }
            let p = if id == "calendar.email" { json!({"detail": "full", "calendar": calendar}) } else { json!({"id": e}) };
            (s, p)
        }
    }
}

const TEMPLATES: [&str; 6] =
    ["tasks.statusReport", "calendar.email", "calendar.contactAttendees", "calendar.respondEmail", "people.forward", "people.email"];

/// Ordinary titles open in every interface, a right-to-left one included: the program's own words
/// around them are not read (the correctness review found every Task Status Report and Email
/// Calendar refused in the Hebrew interface before).
#[test]
fn ordinary_items_open_in_every_interface() {
    let mut rows = 0;
    for lang in [Lang::English, Lang::Hebrew, Lang::French] {
        for title in ["Quarterly report", "Caf\u{e9} menu f\u{fc}r Zo\u{eb}", "\u{6771}\u{4eac}\u{306e}\u{4f1a}\u{8b70}", "Party \u{1f389}"] {
            for id in TEMPLATES {
                let (mut s, p) = stored(lang, id, Field::Title, title);
                direct(&mut s, id, &p).unwrap_or_else(|e| panic!("{lang:?} {id} {title:?}: {e:?}"));
                assert_eq!(open_count(&s), 1, "{lang:?} {id} {title:?}: opened");
                rows += 1;
            }
        }
    }
    assert_eq!(rows, 72);
}

/// Each span a template copies in is read on its own: a look-alike in any one of them is refused,
/// named for the command, and nothing opens.
#[test]
fn each_copied_span_is_read() {
    let rows = [
        ("tasks.statusReport", Field::Title),
        ("tasks.statusReport", Field::NotesLine),
        ("tasks.statusReport", Field::Category),
        ("calendar.email", Field::Title),
        ("calendar.email", Field::Location),
        ("calendar.email", Field::NotesLine),
        ("calendar.email", Field::CalendarName),
        ("calendar.contactAttendees", Field::Title),
        ("calendar.respondEmail", Field::Title),
        ("people.forward", Field::Title),
    ];
    let mut n = 0;
    for lang in [Lang::English, Lang::Hebrew] {
        for (id, field) in rows {
            let (mut s, p) = stored(lang, id, field, LOOK);
            let r = direct(&mut s, id, &p);
            assert!(refused(&r, id), "{lang:?} {id} {field:?}: {r:?}");
            assert_eq!(open_count(&s), 0, "{lang:?} {id} {field:?}: nothing opened");
            n += 1;
        }
    }
    assert_eq!(n, 20);
}

/// The correctness review's protection rows (E8): look-alike, Cyrillic-in-Latin and right-to-left
/// with a comma, through the three template commands it measured, in three interfaces.
#[test]
fn look_alike_titles_stay_refused() {
    let mut n = 0;
    for lang in [Lang::English, Lang::Hebrew, Lang::French] {
        for title in [LOOK, "P\u{430}ypal invoice", "\u{5e9}\u{5dc}\u{5d5}\u{5dd},"] {
            for id in ["tasks.statusReport", "calendar.email", "people.forward"] {
                let (mut s, p) = stored(lang, id, Field::Title, title);
                let r = direct(&mut s, id, &p);
                assert!(refused(&r, id), "{lang:?} {id} {title:?}: {r:?}");
                assert_eq!(open_count(&s), 0);
                n += 1;
            }
        }
    }
    assert_eq!(n, 27);
}

/// The owner's own runs open what they open.
#[test]
fn the_owners_template_commands_are_not_read() {
    for id in TEMPLATES {
        let (mut s, p) = stored(Lang::Hebrew, id, Field::Title, LOOK);
        s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert_eq!(open_count(&s), 1);
    }
}
