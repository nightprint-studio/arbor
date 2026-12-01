//! Times to come, read out of a sentence.

use crate::prelude::*;

fn when(text: &str) -> (When, String) {
    read_when(text).unwrap_or_else(|| panic!("no time read in `{text}`"))
}

fn next(time: &str, day: Option<&str>) -> When {
    When::Next { time: time.into(), day: day.map(String::from) }
}

#[test]
fn a_delay_is_minutes_from_now() {
    assert_eq!(when("avvisami tra 30 minuti").0, When::In { minutes: 30 });
    assert_eq!(when("ricordamelo fra mezz'ora").0, When::In { minutes: 30 });
    assert_eq!(when("tra un'ora fai il push").0, When::In { minutes: 60 });
    assert_eq!(when("tra 2 ore").0, When::In { minutes: 120 });
    assert_eq!(when("remind me in an hour").0, When::In { minutes: 60 });
    assert_eq!(when("in half an hour").0, When::In { minutes: 30 });
}

#[test]
fn a_time_of_day_with_or_without_its_day() {
    assert_eq!(when("alle 18 ricordami il push"), (next("18:00", None), "ricordami il push".into()));
    assert_eq!(when("domani alle 9:30 avvisami").0, next("09:30", Some("tomorrow")));
    assert_eq!(when("alle 18 di domani").0, next("18:00", Some("tomorrow")));
    assert_eq!(when("lunedì alle 9").0, next("09:00", Some("mon")));
    assert_eq!(when("alle 6 di sera").0, next("18:00", None));
    assert_eq!(when("alle 9 e mezza").0, next("09:30", None));
    assert_eq!(when("tomorrow at 6pm").0, next("18:00", Some("tomorrow")));
    assert_eq!(when("domani").0, next("09:00", Some("tomorrow")), "a day alone is its morning");
}

#[test]
fn a_repetition() {
    assert_eq!(when("ogni 10 minuti controlla").0, When::Every { minutes: 10 });
    assert_eq!(when("ogni ora").0, When::Every { minutes: 60 });
    assert_eq!(when("ogni giorno alle 18").0, When::Daily { time: "18:00".into() });
    assert_eq!(when("tutti i giorni alle 8").0, When::Daily { time: "08:00".into() });
    assert_eq!(
        when("ogni lunedì e venerdì alle 9 fai la clean install").0,
        When::Weekly { days: vec!["mon".into(), "fri".into()], time: "09:00".into() }
    );
    assert_eq!(when("every day at 7am").0, When::Daily { time: "07:00".into() });
}

#[test]
fn numbers_that_are_not_times_stay_in_the_sentence() {
    assert_eq!(read_when("fai il merge della 13"), None);
    assert_eq!(read_when("quando la mr 12 è chiusa"), None);
    assert_eq!(read_when("oggi"), None, "today alone says no time");
    assert_eq!(read_when("in un file"), None);
}

#[test]
fn the_friendly_form_is_what_a_scheduler_reads() {
    let json = serde_json::to_value(next("18:00", Some("tomorrow"))).unwrap();
    assert_eq!(json, serde_json::json!({ "kind": "next", "time": "18:00", "day": "tomorrow" }));
}
