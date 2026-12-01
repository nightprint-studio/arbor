use arbor_scheduler::prelude::Recurrence;
use serde_json::json;

use crate::prelude::*;

fn notify() -> Action {
    Action::Notify { title: "Fatto".into(), message: "".into() }
}

fn on_run(words: &str, outcome: Outcome) -> Watch {
    let trigger = Trigger::RunEnded { program: "bennu".into(), root: Some("C:\\work\\shop".into()), words: words.into(), outcome };
    Watch::new("avvisami quando finisce", trigger, notify(), 1_000).unwrap()
}

fn ended<'a>(label: &'a str, command: &'a str, code: Option<i32>) -> Seen<'a> {
    Seen::RunEnded { program: "bennu", root: "c:/work/shop/", label, command, code }
}

#[test]
fn a_run_is_named_by_its_words_in_label_or_command() {
    assert!(names_run("clean install", "mvn: clean install C:/m2/mvn clean install -DskipTests"));
    assert!(names_run("ordini", "OrdiniApplication java -cp …"));
    assert!(names_run("", "anything at all"));
    assert!(!names_run("clean install", "mvn test"));
}

#[test]
fn the_end_of_a_run_fires_the_watch_on_it_and_only_it() {
    let watch = on_run("clean install", Outcome::Any);
    assert!(watch.matches(&ended("clean install", "mvn clean install", Some(0))));
    assert!(!watch.matches(&ended("test", "mvn test", Some(0))));
    let elsewhere = Seen::RunEnded { program: "bennu", root: "C:/work/other", label: "clean install", command: "", code: Some(0) };
    assert!(!watch.matches(&elsewhere), "another project's run");
    let ready = Seen::ServiceReady { program: "bennu", root: "C:/work/shop", label: "clean install", command: "" };
    assert!(!watch.matches(&ready), "a service starting is not a run ending");
}

#[test]
fn a_watch_on_how_it_went_waits_for_that_end() {
    let failing = on_run("test", Outcome::Failure);
    assert!(failing.matches(&ended("test", "mvn test", Some(1))));
    assert!(failing.matches(&ended("test", "mvn test", None)), "stopped is not a success");
    assert!(!failing.matches(&ended("test", "mvn test", Some(0))));
    assert!(on_run("test", Outcome::Success).matches(&ended("test", "mvn test", Some(0))));
}

#[test]
fn a_service_watch_fires_when_it_says_it_is_up() {
    let trigger = Trigger::ServiceReady { program: "bennu".into(), root: None, words: "ordini".into() };
    let watch = Watch::new("dimmi quando è partito", trigger, notify(), 0).unwrap();
    assert!(watch.matches(&Seen::ServiceReady { program: "bennu", root: "x", label: "OrdiniApplication", command: "java" }));
    assert!(!watch.matches(&Seen::ServiceReady { program: "bennu", root: "x", label: "UtentiApplication", command: "java" }));
}

#[test]
fn a_merge_request_goal_reads_its_state_and_checks() {
    assert!(MrGoal::Closed.reached("merged", &[]));
    assert!(MrGoal::Closed.reached("closed", &[]));
    assert!(!MrGoal::Closed.reached("open", &[]));
    assert!(!MrGoal::Merged.reached("closed", &[]));
    assert!(MrGoal::ChecksDone.reached("open", &["success", "failed"]));
    assert!(!MrGoal::ChecksDone.reached("open", &["success", "running"]));
    assert!(!MrGoal::ChecksDone.reached("open", &[]), "no pipeline yet is not a finished one");
}

#[test]
fn a_matched_watch_leaves_the_list() {
    let mut watches = Watches::in_memory();
    watches.add(on_run("clean install", Outcome::Any)).unwrap();
    watches.add(on_run("test", Outcome::Any)).unwrap();
    let fired = watches.take_matching(&ended("clean install", "mvn clean install", Some(0)));
    assert_eq!(fired.len(), 1);
    assert_eq!(watches.list().len(), 1);
    assert!(watches.take_matching(&ended("clean install", "", Some(0))).is_empty(), "it waits once");
}

#[test]
fn a_timed_watch_fires_once_or_moves_on() {
    let mut watches = Watches::in_memory();
    let once = Watch::new("alle 18", Trigger::At { recurrence: Recurrence::Once { at_ms: 5_000 } }, notify(), 0).unwrap();
    let every = Watch::new("ogni minuto", Trigger::At { recurrence: Recurrence::Interval { secs: 60, anchor_ms: 0 } }, notify(), 0).unwrap();
    watches.add(once).unwrap();
    watches.add(every).unwrap();
    assert_eq!(watches.next_due_ms(), Some(5_000));
    assert!(watches.take_due(4_999).is_empty());
    assert_eq!(watches.take_due(5_000).len(), 1, "the one at 5s");
    assert_eq!(watches.list().len(), 1);
    assert_eq!(watches.take_due(60_000).len(), 1, "the interval");
    assert!(watches.list()[0].next_ms.unwrap() > 60_000, "and it moved to its next time");
}

#[test]
fn a_time_already_past_is_refused() {
    let past = Trigger::At { recurrence: Recurrence::Once { at_ms: 10 } };
    assert!(Watch::new("ieri", past, notify(), 1_000).is_err());
}

#[test]
fn only_watches_on_the_world_are_kept_on_disk() {
    let dir = std::env::temp_dir().join(format!("arbor-watch-test-{}", std::process::id()));
    let path = dir.join("watches.json");
    let _ = std::fs::remove_file(&path);
    {
        let mut watches = Watches::open(path.clone());
        watches.add(on_run("clean install", Outcome::Any)).unwrap();
        let mr = Trigger::Mr { repo: "C:/work/shop".into(), number: 12, goal: MrGoal::Closed };
        let merge = Action::Call { program: "corvus".into(), method: "merge_mr".into(), params: json!({ "number": 13 }), repo: Some("C:/work/shop".into()), what: "merge della MR 13".into() };
        watches.add(Watch::new("quando la 12 è chiusa fai il merge della 13", mr, merge, 0).unwrap()).unwrap();
    }
    let reopened = Watches::open(path.clone());
    assert_eq!(reopened.list().len(), 1, "the run watch went with the session");
    assert!(matches!(reopened.list()[0].trigger, Trigger::Mr { number: 12, .. }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_overdue_watch_fires_at_its_time_unless_the_run_ends_first() {
    let late = || Trigger::Overdue { program: "bennu".into(), words: "clean install".into(), minutes: 10 };
    let mut watches = Watches::in_memory();
    watches.add(Watch::new("se dura più di 10 minuti", late(), notify(), 0).unwrap()).unwrap();
    assert!(watches.take_due(9 * 60_000).is_empty());
    assert_eq!(watches.take_due(10 * 60_000).len(), 1);
    assert!(watches.list().is_empty(), "it fires once");

    watches.add(Watch::new("se dura più di 10 minuti", late(), notify(), 0).unwrap()).unwrap();
    assert_eq!(watches.drop_ended(&ended("clean install", "mvn clean install", Some(0))), 1, "the run ended in time");
    assert!(watches.take_due(10 * 60_000).is_empty());
}

#[test]
fn a_log_line_and_the_polled_ones() {
    let trigger = Trigger::LogLine { program: "bennu".into(), words: "".into(), pattern: "OutOfMemory".into() };
    let watch = Watch::new("se nel log compare OutOfMemory", trigger, notify(), 0).unwrap();
    assert!(watch.matches(&Seen::Line { program: "bennu", label: "App", text: "java.lang.OutOfMemoryError: Java heap space" }));
    assert!(!watch.matches(&Seen::Line { program: "bennu", label: "App", text: "Started" }));
    assert!(!watch.persistent() && !watch.polled());
    let pipeline = Watch::new("pipeline", Trigger::Pipeline { repo: "C:/r".into(), branch: "main".into(), outcome: Outcome::Failure }, notify(), 0).unwrap();
    assert!(pipeline.persistent() && pipeline.polled());
    let mut watches = Watches::in_memory();
    watches.add(watch).unwrap();
    assert!(watches.wants_lines());
}
