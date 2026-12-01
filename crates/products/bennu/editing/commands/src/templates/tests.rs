//! The templates read back: shapes mined, merged, filled, ranked, asked.

use super::*;
use crate::decl::tests::sandbox;
use crate::habits::NoHabits;
use crate::habits::Habits;
use crate::outcome::{fill, Code, Outcome};
use crate::words;
use crate::scope::scope_at;

const USES: &str = "package demo;\npublic class Uses {\n    private MessageService messageService;\n    private Notifier notifier;\n    void a() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).kind(MessageKind.A11).build());\n        messageService.list(MessageFilter.builder().status(MessageStatus.SENT).kind(MessageKind.B20).build());\n        notifier.send(\"Ciao\", Priority.HIGH, true);\n        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n    }\n}\n";

fn decls() -> Decls {
    let mut d = sandbox();
    d.add_source("Notifier.java", "package demo;\npublic interface Notifier { void send(String text, Priority priority, boolean urgent); }");
    d.add_source("Uses.java", USES);
    d
}

fn templates() -> Templates {
    Templates::from_sources(&decls(), [("Uses.java", USES)])
}

const HERE: &str = "package demo;\npublic class Screen {\n    private MessageService messageService;\n    private Notifier notifier;\n    void show() {\n        var x = CARET;\n    }\n}\n";

fn read(cmd: &str) -> Option<Outcome> {
    let offset = HERE.find("CARET").unwrap();
    let src = HERE.replace("CARET", "");
    templates().answer(&decls(), &scope_at(&src, offset), &words::tokens(cmd), &NoHabits, Site::default())
}

fn code(cmd: &str) -> String {
    match read(cmd) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        other => panic!("«{cmd}»: {other:?}"),
    }
}

#[test]
fn the_same_text_on_another_receiver_is_another_shape() {
    let files = [
        ("A.java", "package demo;\npublic class A {\n  private java.util.Set<Priority> set;\n  private Notifier notifier;\n  void a() { set.remove(Priority.HIGH); }\n}"),
        ("Notifier.java", "package demo;\npublic interface Notifier { void remove(MessageKind k); }"),
        ("B.java", "package demo;\npublic class B {\n  private Notifier notifier;\n  void b() { notifier.remove(MessageKind.A11); }\n}"),
    ];
    let mut d = decls();
    for (f, s) in files {
        d.add_source(f, s);
    }
    let t = Templates::from_sources(&d, files);
    let removes: Vec<&Shape> = t.shapes.iter().filter(|s| s.method == "remove" && !s.synthetic).collect();
    assert_eq!(removes.len(), 2, "{removes:?}");
}

#[test]
fn identical_shapes_merge_and_slots_are_typed() {
    let t = templates();
    let two = t.shapes.iter().find(|s| s.slots.len() == 2 && s.method == "list").unwrap();
    assert_eq!(two.count, 2);
    assert_eq!(two.text, "⦃r⦄.list(MessageFilter.builder().status(⦃0⦄).kind(⦃1⦄).build())");
    assert_eq!(two.slots, [("status".to_string(), "MessageStatus".to_string()), ("kind".into(), "MessageKind".into())]);
    let send = t.shapes.iter().find(|s| s.method == "send").unwrap();
    assert_eq!(send.slots, [("text".to_string(), "String".to_string()), ("priority".into(), "Priority".into()), ("urgent".into(), "boolean".into())]);
}

#[test]
fn a_file_read_again_replaces_what_it_wrote() {
    let mut t = templates();
    let two = |t: &Templates| t.shapes.iter().find(|s| !s.synthetic && s.slots.len() == 2 && s.method == "list").map(|s| (s.count, s.files.get("Uses.java").copied()));
    assert_eq!(two(&t), Some((2, Some(2))));
    t.remove_source("Uses.java");
    assert_eq!(two(&t), None, "a shape only that file wrote is gone");
    assert!(t.shapes.iter().any(|s| s.synthetic), "the declared ones stay");
    t.add_source(&decls(), "Uses.java", USES);
    assert_eq!(two(&t), Some((2, Some(2))));
}

#[test]
fn a_call_only_tests_write_stays_in_the_tests() {
    let lib = [
        ("Options.java", "package c;\npublic interface Options { boolean contains(Object option); }"),
        ("Holder.java", "package c;\npublic class Holder { private Options options; }"),
    ];
    let test = ("src/test/java/c/OptionsTest.java", "package c;\nclass OptionsTest {\n  private Options options;\n  void a() { options.contains(Flag.Kind.SECRET); }\n}");
    let d = Decls::from_sources(lib.iter().copied().chain([test]));
    let t = Templates::from_sources(&d, [test]);
    let here = "package c;\npublic class X {\n  private Options options;\n  void c() {\n    CARET\n  }\n}";
    let offset = here.find("CARET").unwrap();
    let src = here.replace("CARET", "");
    let cmd = words::tokens("contains options secret");
    let in_code = t.answer(&d, &scope_at(&src, offset), &cmd, &NoHabits, Site::at("src/main/java/c/X.java"));
    assert!(in_code.is_none(), "the test's call and its value are not the code's: {in_code:?}");
    let Some(Outcome::Code(c)) = t.answer(&d, &scope_at(&src, offset), &cmd, &NoHabits, Site::at("src/test/java/c/OtherTest.java")) else { panic!() };
    assert_eq!(c.template, "options.contains(Flag.Kind.SECRET)");
}

#[test]
fn an_italian_verb_in_a_method_name_is_its_action() {
    // `aggiornaBozza` updates: «trova … bozza» does not mean it, even though it says «bozza»
    let files = [
        ("Stato.java", "package p;\npublic enum Stato { BOZZA, INVIATA }"),
        ("ComunicazioneService.java", "package p;\nimport java.util.List;\npublic interface ComunicazioneService {\n  List<Comunicazione> cerca(Stato stato);\n  void aggiornaBozza(Stato stato);\n}"),
        ("Comunicazione.java", "package p;\npublic class Comunicazione { private Long id; }"),
    ];
    let d = Decls::from_sources(files.iter().copied());
    let t = Templates::from_sources(&d, files.iter().copied());
    let here = "package p;\npublic class X {\n  private ComunicazioneService comunicazioneService;\n  void f() {\n    CARET\n  }\n}";
    let offset = here.find("CARET").unwrap();
    let Some(Outcome::Code(c)) = t.answer(&d, &scope_at(&here.replace("CARET", ""), offset), &words::tokens("trova comunicazione in stato bozza"), &NoHabits, Site::default()) else { panic!() };
    assert_eq!(c.template, "comunicazioneService.cerca(Stato.BOZZA)");
}

#[test]
fn a_value_the_project_wraps_in_a_call_is_still_a_slot() {
    // `.status(exact(MessageStatus.DRAFT))`: the wrapper stays, the constant is the slot
    let uses = "package demo;\npublic class Uses {\n    private MessageService messageService;\n    void a() {\n        messageService.list(MessageFilter.builder().status(Criteria.exact(MessageStatus.DRAFT)).build());\n    }\n    void b() {\n        messageService.list(MessageFilter.builder().status(Criteria.exact(MessageStatus.SENT)).build());\n    }\n}\n";
    let mut d = decls();
    d.add_source("Uses2.java", uses);
    let t = Templates::from_sources(&d, [("Uses2.java", uses)]);
    let shape = t.shapes.iter().find(|s| !s.synthetic && s.text.contains("Criteria.exact")).expect("a shape with the wrapper");
    assert_eq!(shape.text, "⦃r⦄.list(MessageFilter.builder().status(Criteria.exact(⦃0⦄)).build())");
    let offset = HERE.find("CARET").unwrap();
    let Some(Outcome::Code(c)) = t.answer(&d, &scope_at(&HERE.replace("CARET", ""), offset), &words::tokens("cerca messaggi stato falliti"), &NoHabits, Site::default()) else { panic!() };
    assert_eq!(fill(&c.template, &c.asks, &[]), "messageService.list(MessageFilter.builder().status(Criteria.exact(MessageStatus.FAILED)).build())");
}

#[test]
fn a_command_fills_the_shape_it_fits_completely() {
    assert_eq!(code("lista messaggi inviati a11"), "messageService.list(MessageFilter.builder().status(MessageStatus.SENT).kind(MessageKind.A11).build())");
    assert_eq!(code("lista messaggi falliti"), "messageService.list(MessageFilter.builder().status(MessageStatus.FAILED).build())");
}

#[test]
fn a_method_the_engine_has_no_verb_for_is_reached_by_its_words() {
    assert_eq!(code("send notifier text promemoria priority alta urgent"), "notifier.send(\"promemoria\", Priority.HIGH, true)");
    assert_eq!(code("send notifier text ciao priority bassa non urgent"), "notifier.send(\"ciao\", Priority.LOW, false)");
}

#[test]
fn words_that_fit_no_shape_completely_are_no_answer() {
    assert!(read("lista messaggi astronave").is_none());
    let Some(Outcome::Code(c)) = read("conta messaggi bozza") else { panic!() };
    assert!(c.why.iter().any(|w| w.text.contains("dichiarazione")), "the project never counts: the declaration answers");
}

#[test]
fn a_file_held_out_takes_its_shapes_with_it() {
    let offset = HERE.find("CARET").unwrap();
    let src = HERE.replace("CARET", "");
    let Some(Outcome::Code(c)) = templates().answer(&decls(), &scope_at(&src, offset), &words::tokens("lista messaggi falliti"), &NoHabits, Site::held_out("Uses.java")) else { panic!() };
    assert!(c.why.iter().any(|w| w.text.contains("dichiarazione")), "only the declaration is left: {:?}", c.why);
}

#[test]
fn a_method_nobody_calls_yet_is_reached_through_its_declaration() {
    // `Notifier.send(String, Priority, boolean)` is called in Uses; `MessageService.count` with a builder is not a value
    // method, but a plain one is synthesized
    let mut d = decls();
    d.add_source("Alarm.java", "package demo;\npublic interface Alarm { void raise(Priority level, String reason); }");
    d.add_source("Holder.java", "package demo;\npublic class Holder { private Alarm alarm; }");
    let t = Templates::from_sources(&d, [("Uses.java", USES)]);
    assert!(t.shapes.iter().any(|s| s.synthetic && s.method == "raise"));
    // send is written by the project: its own shape answers, the synthetic one steps aside
    let here0 = "package demo;\npublic class S {\n    private Notifier notifier;\n    void f() {\n        CARET\n    }\n}\n";
    let off0 = here0.find("CARET").unwrap();
    let Some(Outcome::Code(c0)) = t.answer(&d, &scope_at(&here0.replace("CARET", ""), off0), &words::tokens("send notifier text ciao priority alta urgent"), &NoHabits, Site::default()) else { panic!() };
    assert!(c0.asks.is_empty() && !c0.why[0].text.contains("dichiarazione"));
    let here = "package demo;\npublic class S {\n    private Alarm alarm;\n    void f() {\n        CARET\n    }\n}\n";
    let offset = here.find("CARET").unwrap();
    let src = here.replace("CARET", "");
    let Some(Outcome::Code(c)) = t.answer(&d, &scope_at(&src, offset), &words::tokens("raise alarm level alta reason disco pieno"), &NoHabits, Site::default()) else { panic!() };
    assert_eq!(fill(&c.template, &c.asks, &[]), "alarm.raise(Priority.HIGH, \"disco pieno\")");
    assert!(c.why[0].text.contains("dichiarazione"));
}

#[test]
fn a_receiver_not_at_hand_is_injected() {
    let offset = "package demo;\npublic class E {\n    void show() {\n        var x = ".len();
    let src = "package demo;\npublic class E {\n    void show() {\n        var x = ;\n    }\n}\n";
    let Some(Outcome::Code(c)) = templates().answer(&decls(), &scope_at(src, offset), &words::tokens("lista messaggi falliti"), &NoHabits, Site::default()) else { panic!() };
    assert_eq!(c.inject.as_deref(), Some("private final MessageService messageService;"));
}

/// Two notifiers, each called once in its own package, with the same call: the words fit both.
fn rivals() -> (Decls, Templates) {
    let files = [
        ("p/Priority.java", "package p;\npublic enum Priority { HIGH, LOW }"),
        ("mail/MailNotifier.java", "package mail;\npublic interface MailNotifier { void send(Priority priority); }"),
        ("sms/SmsNotifier.java", "package sms;\npublic interface SmsNotifier { void send(Priority priority); }"),
        ("mail/A.java", "package mail;\npublic class A {\n  private MailNotifier mailNotifier;\n  void a() { mailNotifier.send(Priority.HIGH); }\n}"),
        ("sms/B.java", "package sms;\npublic class B {\n  private SmsNotifier smsNotifier;\n  void b() { smsNotifier.send(Priority.LOW); }\n}"),
    ];
    let d = Decls::from_sources(files.iter().copied());
    let t = Templates::from_sources(&d, files.iter().copied());
    (d, t)
}

const AT_BOTH: &str = "package x;\npublic class Here {\n    private MailNotifier mailNotifier;\n    private SmsNotifier smsNotifier;\n    void f() {\n        CARET\n    }\n}\n";

fn rival_answer(habits: &dyn Habits, site: Site) -> Code {
    let (d, t) = rivals();
    let offset = AT_BOTH.find("CARET").unwrap();
    let Some(Outcome::Code(c)) = t.answer(&d, &scope_at(&AT_BOTH.replace("CARET", ""), offset), &words::tokens("send notifier priority alta"), habits, site) else { panic!() };
    c
}

#[test]
fn equal_shapes_are_a_question_anywhere_else() {
    let c = rival_answer(&NoHabits, Site::default());
    assert_eq!(c.asks.len(), 1);
    assert_eq!(c.asks[0].options.len(), 2);
    let c = rival_answer(&NoHabits, Site::at("other/Here.java"));
    assert_eq!(c.asks.len(), 1, "a third package is near neither");
}

#[test]
fn the_shape_written_in_this_package_wins() {
    let c = rival_answer(&NoHabits, Site::at("sms/Here.java"));
    assert!(c.asks.is_empty());
    assert_eq!(c.template, "smsNotifier.send(Priority.HIGH)");
    let c = rival_answer(&NoHabits, Site::at("mail/Here.java"));
    assert_eq!(c.template, "mailNotifier.send(Priority.HIGH)");
}

#[test]
fn a_held_out_file_does_not_make_its_shapes_local() {
    // the mail shape is written only in A.java: held out, it is gone, and the sms one answers
    let c = rival_answer(&NoHabits, Site::held_out("mail/A.java"));
    assert_eq!(c.template, "smsNotifier.send(Priority.HIGH)");
}

#[test]
fn the_users_rules_choose_and_restrict() {
    // `per … usa …` puts a call first; `… solo con …` keeps it out unless the word is said
    crate::rules::use_rules_here(&["per notifier usa SmsNotifier".to_string()]);
    let c = rival_answer(&NoHabits, Site::default());
    assert_eq!(c.template, "smsNotifier.send(Priority.HIGH)");
    crate::rules::use_rules_here(&["SmsNotifier solo con sms".to_string()]);
    let c = rival_answer(&NoHabits, Site::default());
    assert_eq!(c.template, "mailNotifier.send(Priority.HIGH)");
    crate::rules::use_rules_here(&[]);
}

#[test]
fn why_shows_every_candidate_with_its_score_and_the_ones_set_aside() {
    let (d, t) = rivals();
    let offset = AT_BOTH.find("CARET").unwrap();
    let scope = scope_at(&AT_BOTH.replace("CARET", ""), offset);
    let ctx = crate::expr::Ctx::of(&scope);
    let e = t.explain(&d, &ctx, &words::tokens("send notifier priority alta"), &NoHabits, crate::expr::Mode::Expr, crate::grammar::Action::Find, Site::default());
    let labels: Vec<&str> = e.candidates.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"MailNotifier.send") && labels.contains(&"SmsNotifier.send"), "{labels:?}");
    assert!(e.candidates.iter().all(|c| c.features.len() == crate::tuning::FEATURES.len()));
    let total: f32 = e.candidates.iter().map(|c| c.confidence).sum();
    assert!((total - 1.0).abs() < 0.01);
    assert!(e.rejected.iter().any(|r| r.why.contains("dichiarazion") || r.why.contains("scrive già")), "{:?}", e.rejected);
}

#[test]
fn weights_and_a_margin_rank_by_score() {
    // with weights that make the project's frequency count most, and a margin, the two notifiers are still a question
    let mut w = crate::tuning::BENNU_WEIGHTS.to_vec();
    w[6] = 50.0;
    crate::tuning::use_tuning_here(Some(crate::tuning::Tuning { weights: Some(w), tie_margin: 0.5, min_confidence: 0.0 }));
    let c = rival_answer(&NoHabits, Site::default());
    assert_eq!(c.asks.len(), 1, "equal scores within the margin: a question");
    crate::tuning::use_tuning_here(None);
}

#[test]
fn what_the_user_kept_before_comes_first() {
    let mut h = crate::habits::Learned::default();
    h.useful.insert("SmsNotifier.send".into(), 0.9);
    h.useful.insert("MailNotifier.send".into(), 0.2);
    let c = rival_answer(&h, Site::default());
    assert!(c.asks.is_empty(), "kept more often: no question");
    assert_eq!(c.template, "smsNotifier.send(Priority.HIGH)");
}

#[test]
fn a_remembered_choice_between_shapes_is_kept_or_offered_first() {
    let key = rival_answer(&NoHabits, Site::default()).asks[0].key.clone();
    assert_eq!(key, "service:MailNotifier|SmsNotifier@Here");
    let mut h = crate::habits::Learned::default();
    h.choices.insert(key.clone(), ("SmsNotifier".into(), true));
    let c = rival_answer(&h, Site::default());
    assert!(c.asks.is_empty(), "remembered: no question");
    assert_eq!(c.template, "smsNotifier.send(Priority.HIGH)");
    h.choices.insert(key, ("SmsNotifier".into(), false));
    let c = rival_answer(&h, Site::default());
    assert_eq!(c.asks.len(), 1, "only the last choice: still asked");
    assert_eq!(c.asks[0].options[c.asks[0].preselect].label, "SmsNotifier");
}

mod cases {
    use super::super::*;
    use crate::habits::NoHabits;
    use crate::outcome::{fill, Outcome};
    use crate::words;
    use crate::scope::scope_at;

    fn read(files: &[(&str, &str)], here: &str, cmd: &str) -> Option<String> {
        let decls = Decls::from_sources(files.iter().copied());
        let t = Templates::from_sources(&decls, files.iter().copied());
        let offset = here.find("CARET").unwrap();
        let src = here.replace("CARET", "");
        match t.answer(&decls, &scope_at(&src, offset), &words::tokens(cmd), &NoHabits, Site::default()) {
            Some(Outcome::Code(c)) => Some(fill(&c.template, &c.asks, &[])),
            _ => None,
        }
    }

    #[test]
    fn a_nested_enum_comes_back_qualified_as_the_project_writes_it() {
        let files = [
            ("Snake.java", "package g;\npublic class Snake {\n  public enum Direction { NORTH, SOUTH, EAST, WEST }\n  public void setDirection(Direction direction) {}\n}"),
            ("Game.java", "package g;\npublic class Game {\n  private Snake snake;\n  void a() { snake.setDirection(Snake.Direction.NORTH); }\n}"),
        ];
        let here = "package g;\npublic class Other {\n  private Snake snake;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "set direction snake south").as_deref(), Some("snake.setDirection(Snake.Direction.SOUTH)"));
        assert_eq!(read(&files, here, "set direction snake direction south").as_deref(), Some("snake.setDirection(Snake.Direction.SOUTH)"), "the field named twice");
    }

    #[test]
    fn a_text_field_named_again_after_its_text_is_the_same_field() {
        let files = [
            ("Sender.java", "package s;\npublic interface Sender { void send(String message); }"),
            ("Uses.java", "package s;\npublic class Uses {\n  private Sender sender;\n  void a() { sender.send(\"ciao\"); }\n  void b() { sender.send(\"hey\"); }\n}"),
        ];
        let here = "package s;\npublic class X {\n  private Sender sender;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "send sender message test message").as_deref(), Some("sender.send(\"test\")"));
    }

    #[test]
    fn a_constant_inside_a_text_stays_text_when_no_other_slot_takes_it() {
        let files = [
            ("Sender.java", "package s;\npublic interface Sender { void send(String message); }"),
            ("Greetings.java", "package s;\npublic final class Greetings { public static final String NATALE = \"N\"; }"),
            ("Uses.java", "package s;\npublic class Uses {\n  private Sender sender;\n  void a() { sender.send(\"ciao\"); }\n  void b() { sender.send(\"hey\"); }\n}"),
        ];
        let here = "package s;\npublic class X {\n  private Sender sender;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "send sender message buon natale").as_deref(), Some("sender.send(\"buon natale\")"));
        assert_eq!(read(&files, here, "send sender message natale felice").as_deref(), Some("sender.send(\"natale felice\")"), "first word of a text");
    }

    #[test]
    fn a_text_the_project_always_writes_as_text_is_not_a_constant() {
        let files = [
            ("Sender.java", "package s;\npublic interface Sender { void send(String message); }"),
            ("Greetings.java", "package s;\npublic final class Greetings { public static final String NATALE = \"N\"; }"),
            ("Uses.java", "package s;\npublic class Uses {\n  private Sender sender;\n  void a() { sender.send(\"ciao\"); }\n  void b() { sender.send(\"hey\"); }\n}"),
        ];
        let here = "package s;\npublic class X {\n  private Sender sender;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "send sender message natale").as_deref(), Some("sender.send(\"natale\")"));
    }

    #[test]
    fn a_word_of_a_field_name_is_not_a_constant_ending_with_it() {
        let files = [
            ("Frame.java", "package f;\npublic final class Frame { static final int ITEM_OBJECT = 7; }"),
            ("Opcodes.java", "package f;\npublic interface Opcodes { int T_BYTE = 8; }"),
            ("ByteVector.java", "package f;\npublic class ByteVector { public ByteVector putByte(int byteValue) { return this; } }"),
            ("Uses.java", "package f;\npublic class Uses {\n  private ByteVector entries;\n  void a() { entries.putByte(Frame.ITEM_OBJECT); }\n  void b() { entries.putByte(Opcodes.T_BYTE); }\n}"),
        ];
        let here = "package f;\npublic class X {\n  private ByteVector entries;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "put byte byte vector byte value item object").as_deref(), Some("entries.putByte(Frame.ITEM_OBJECT)"));
    }

    #[test]
    fn a_field_name_starting_with_the_subject_still_names_the_field() {
        let files = [
            ("HttpHeaders.java", "package h;\npublic class HttpHeaders {\n  public static final String ACCEPT = \"Accept\";\n  public void add(String headerName, String headerValue) {}\n}"),
            ("Uses.java", "package h;\npublic class Uses {\n  private HttpHeaders headers;\n  void a() { headers.add(HttpHeaders.ACCEPT, \"text\"); }\n  void b() { headers.add(HttpHeaders.ACCEPT, \"xml\"); }\n}"),
        ];
        let here = "package h;\npublic class X {\n  private HttpHeaders headers;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "add http headers header name accept header value json").as_deref(), Some("headers.add(HttpHeaders.ACCEPT, \"json\")"));
    }

    #[test]
    fn of_two_constants_with_one_name_the_owner_the_project_writes_there() {
        let files = [
            ("Frame.java", "package f;\npublic final class Frame { static final int ITEM_OBJECT = 7; }"),
            ("Opcodes.java", "package f;\npublic interface Opcodes { int ITEM_OBJECT = 9; int NOP = 0; }"),
            ("ByteVector.java", "package f;\npublic class ByteVector { public ByteVector putByte(int b) { return this; } }"),
            ("Uses.java", "package f;\npublic class Uses {\n  private ByteVector entries;\n  void a() { entries.putByte(Frame.ITEM_OBJECT); }\n  void b() { entries.putByte(Frame.ITEM_OBJECT); }\n}"),
        ];
        let here = "package f;\npublic class X {\n  private ByteVector entries;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "put byte byte vector item object").as_deref(), Some("entries.putByte(Frame.ITEM_OBJECT)"));
    }

    #[test]
    fn a_method_word_that_names_a_slot_still_names_it() {
        let files = [
            ("AuthorRepository.java", "package a;\npublic interface AuthorRepository { java.util.List<Author> queryFindByName(String name); }"),
            ("Uses.java", "package a;\npublic class Uses {\n  private AuthorRepository authorRepository;\n  void a() { authorRepository.queryFindByName(\"Martin\"); }\n}"),
        ];
        let here = "package a;\npublic class X {\n  private AuthorRepository authorRepository;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "find author name josh long").as_deref(), Some("authorRepository.queryFindByName(\"josh long\")"));
    }

    #[test]
    fn a_library_constant_takes_the_values_the_project_passes() {
        let files = [
            ("Options.java", "package c;\npublic interface Options { boolean contains(Object option); }"),
            ("Uses.java", "package c;\npublic class Uses {\n  private Options configDataOptions;\n  void a() { configDataOptions.contains(ConfigData.Option.IGNORE_IMPORTS); }\n  void b() { configDataOptions.contains(ConfigData.Option.PROFILE_SPECIFIC); }\n}"),
        ];
        let here = "package c;\npublic class X {\n  private Options configDataOptions;\n  void c() {\n    CARET\n  }\n}";
        assert_eq!(read(&files, here, "contains options profile specific").as_deref(), Some("configDataOptions.contains(ConfigData.Option.PROFILE_SPECIFIC)"));
        assert_eq!(read(&files, here, "contains options astronave"), None, "a value the project never passes is not invented");
        assert_eq!(read(&files, here, "contains options option profile specific").as_deref(), Some("configDataOptions.contains(ConfigData.Option.PROFILE_SPECIFIC)"), "the slot's name said before it");
    }
}

/// A filter, its builder and an enum read from a jar: no source, no annotations, parameters without names.
fn library_filter() -> Vec<crate::decl::Class> {
    use crate::decl::{Class, Kind, Method};
    let m = |name: &str, params: &[&str], ret: &str, is_static: bool| Method {
        name: name.into(),
        params: params.iter().enumerate().map(|(i, t)| (t.to_string(), format!("arg{i}"))).collect(),
        ret: ret.into(),
        full_ret: ret.into(),
        is_static,
    };
    vec![
        Class { name: "ArchiveFilter".into(), fqcn: "lib.ArchiveFilter".into(), methods: vec![m("builder", &[], "ArchiveFilterBuilder", true)], library: true, ..Default::default() },
        Class {
            name: "ArchiveFilterBuilder".into(),
            fqcn: "lib.ArchiveFilter.ArchiveFilterBuilder".into(),
            outer: Some("ArchiveFilter".into()),
            methods: vec![m("stato", &["ArchiveState"], "ArchiveFilterBuilder", false), m("build", &[], "ArchiveFilter", false)],
            library: true,
            ..Default::default()
        },
        Class { name: "ArchiveState".into(), fqcn: "lib.ArchiveState".into(), kind: Kind::Enum, constants: vec!["BOZZA".into(), "INVIATA".into()], library: true, ..Default::default() },
    ]
}

#[test]
fn a_filter_from_a_jar_still_has_its_builder_and_its_constants() {
    let src = "package demo;\npublic class Screen {\n    private ArchiveService archiveService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let mut d = decls();
    d.add_source("ArchiveService.java", "package demo;\npublic interface ArchiveService { java.util.List<Message> search(ArchiveFilter filter); }");
    // without the jar's types the declaration cannot say what «stato» is
    let t = Templates::synthesized(&d);
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "cerca archive in stato bozza", &NoHabits, Site::default());
    assert!(!e.candidates.iter().any(|c| c.label == "ArchiveService.search"));
    for c in library_filter() {
        d.add(c);
    }
    let t = Templates::synthesized(&d);
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "cerca archive in stato bozza", &NoHabits, Site::default());
    let c = e.candidates.iter().find(|c| c.label == "ArchiveService.search").expect("the filter's builder is known");
    assert_eq!(c.code, "archiveService.search(ArchiveFilter.builder().stato(ArchiveState.BOZZA).build())");
    // and a jar's type is no service by itself
    assert!(!t.shapes.iter().any(|s| s.receiver_type.starts_with("ArchiveFilter")));
}

#[test]
fn a_constant_of_a_library_type_the_project_writes_is_matched_by_name() {
    let a = "package demo;\npublic class UsesA {\n    private ArchiveService archiveService;\n    void a() {\n        archiveService.search(ArchiveFilter.builder().stato(Criteria.exact(ArchiveState.BOZZA)).build());\n    }\n}\n";
    let b = a.replace("UsesA", "UsesB").replace("BOZZA", "INVIATA");
    let mut d = decls();
    d.add_source("ArchiveService.java", "package demo;\npublic interface ArchiveService { java.util.List<Message> search(ArchiveFilter filter); }");
    d.add_source("UsesA.java", a);
    d.add_source("UsesB.java", &b);
    let t = Templates::from_sources(&d, [("UsesA.java", a), ("UsesB.java", b.as_str())]);
    let src = "package demo;\npublic class Screen {\n    private ArchiveService archiveService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "cerca archive in stato bozza", &NoHabits, Site::default());
    let c = e.candidates.iter().find(|c| c.label == "ArchiveService.search").expect("written by the project");
    assert_eq!(c.code, "archiveService.search(ArchiveFilter.builder().stato(Criteria.exact(ArchiveState.BOZZA)).build())");
}

#[test]
fn a_fixed_library_value_beside_the_values_is_kept_as_written() {
    let a = "package demo;\npublic class UsesA {\n    private MessageService messageService;\n    void a() {\n        messageService.page(MessageFilter.builder().status(MessageStatus.DRAFT).build(), Pageable.unpaged());\n    }\n}\n";
    let mut d = decls();
    d.add_source("UsesA.java", a);
    let t = Templates::from_sources(&d, [("UsesA.java", a)]);
    assert!(t.shapes.iter().any(|s| s.text == "⦃r⦄.page(MessageFilter.builder().status(⦃0⦄).build(), Pageable.unpaged())"), "{:?}", t.shapes.iter().map(|s| &s.text).collect::<Vec<_>>());
}

#[test]
fn the_number_the_subject_is_said_in_picks_one_or_many() {
    let mut d = decls();
    d.add_source("ParcelState.java", "package demo;\npublic enum ParcelState { NUOVO, SPEDITO }");
    d.add_source("ParcelFilter.java", "package demo;\n@Builder\npublic class ParcelFilter { private ParcelState stato; }");
    d.add_source("Parcel.java", "package demo;\npublic class Parcel { private String code; }");
    d.add_source("ParcelService.java", "package demo;\npublic interface ParcelService { java.util.List<Parcel> cercaTutti(ParcelFilter filter); java.util.Optional<Parcel> cercaUno(ParcelFilter filter); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private ParcelService parcelService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let first = |cmd: &str| {
        let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, cmd, &NoHabits, Site::default());
        e.candidates.first().map(|c| c.label.clone()).unwrap_or_default()
    };
    assert_eq!(first("cerca parcel in stato nuovo"), "ParcelService.cercaUno");
    assert_eq!(first("cerca parcels in stato nuovo"), "ParcelService.cercaTutti");
    crate::rules::use_rules_here(&["parcels è singolare".to_string()]);
    assert_eq!(first("cerca parcels in stato nuovo"), "ParcelService.cercaUno");
    crate::rules::use_rules_here(&[]);
}

#[test]
fn an_ignored_word_still_counts_where_it_names_something() {
    let d = decls();
    let t = templates();
    let src = HERE.replace("CARET", "");
    let offset = HERE.find("CARET").unwrap();
    // «subito» means nothing here, «inviati» is a state: ignoring both drops only the first
    crate::rules::use_rules_here(&["ignora subito\nignora inviati".to_string()]);
    let kept = crate::rules::without_ignored(&d, "lista messaggi subito inviati");
    assert_eq!(kept, "lista messaggi inviati");
    let r = crate::engine::answer_in(&d, &t, &src, offset, "lista messaggi subito", &[], &NoHabits, Site::default());
    assert!(matches!(r.map(|r| r.outcome), Some(Outcome::Code(_))));
    crate::rules::use_rules_here(&[]);
}

#[test]
fn a_text_constant_that_speaks_of_another_field_does_not_fill_this_one() {
    let mut d = decls();
    d.add_source("Labels.java", "package demo;\npublic final class Labels {\n    /** Stato bozza */\n    public static final String DRAFT_STATE = \"D\";\n}");
    d.add_source("UserFilter.java", "package demo;\n@Builder\npublic class UserFilter { private String username; }");
    d.add_source("Inbox.java", "package demo;\npublic class Inbox { private String stato; }");
    d.add_source("InboxRepository.java", "package demo;\npublic interface InboxRepository { java.util.List<Inbox> listForUser(UserFilter filter); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private InboxRepository inboxRepository;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "cerca inbox in stato bozza", &NoHabits, Site::default());
    assert!(!e.candidates.iter().any(|c| c.code.contains("username(Labels")), "{:?}", e.candidates.iter().map(|c| &c.code).collect::<Vec<_>>());
}

#[test]
fn with_no_verb_the_method_words_said_decide() {
    let mut d = decls();
    d.add_source("Tender.java", "package demo;\npublic class Tender { private String code; }");
    d.add_source("TenderCheck.java", "package demo;\npublic interface TenderCheck { boolean isTenderExpired(Tender tender); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private TenderCheck tenderCheck;\n    void show(Tender tender) {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "tender expired", &NoHabits, Site::default());
    assert!(e.candidates.iter().any(|c| c.label == "TenderCheck.isTenderExpired"), "{:?}", e.rejected);
    let r: Vec<_> = e.rejected.iter().map(|r| (&r.label, &r.why)).collect();
    let mut u = r.clone();
    u.dedup();
    assert_eq!(r.len(), u.len());
}

#[test]
fn a_method_typed_by_its_name_is_reached_without_its_service() {
    let mut d = decls();
    d.add_source("Tender.java", "package demo;\npublic class Tender { private String code; }");
    d.add_source("OfferEnvelopeCheck.java", "package demo;\npublic interface OfferEnvelopeCheck { boolean is_tender_expired(Tender tender); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private OfferEnvelopeCheck check;\n    void show(Tender tender) {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    for cmd in ["is_tender_expired", "isTenderExpired", "is tender expired"] {
        let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, cmd, &NoHabits, Site::default());
        assert_eq!(e.candidates.first().map(|c| c.code.as_str()), Some("check.is_tender_expired(tender)"), "«{cmd}»: {:?}", e.rejected);
    }
}

#[test]
fn a_hint_of_the_service_and_a_word_of_the_method_beat_the_service_alone() {
    let mut d = decls();
    d.add_source("Tender.java", "package demo;\npublic class Tender { private String code; }");
    d.add_source("TenderService.java", "package demo;\npublic interface TenderService { java.util.List<Tender> findAll(); }");
    d.add_source("TenderOfferCheck.java", "package demo;\npublic interface TenderOfferCheck { boolean is_gara_expired(Tender tender); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private TenderService tenderService;\n    private TenderOfferCheck check;\n    void show(Tender tender) {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "tender expired", &NoHabits, Site::default());
    assert_eq!(e.candidates.first().map(|c| c.label.as_str()), Some("TenderOfferCheck.is_gara_expired"), "{:?}", e.rejected);
}

#[test]
fn a_factory_returning_a_type_of_the_wrapper_fills_it() {
    let mut d = decls();
    d.add_source("PredicateFilter.java", "package lib;\npublic interface PredicateFilter<T> { boolean test(T v); }");
    d.add_source("ExactFilter.java", "package lib;\npublic class ExactFilter<T> implements PredicateFilter<T> {\n    public static <T> ExactFilter<T> exact_value(T value) { return null; }\n}");
    d.add_source("ParcelState.java", "package demo;\npublic enum ParcelState { NUOVO, SPEDITO }");
    d.add_source("ParcelFilter.java", "package demo;\n@Builder\npublic class ParcelFilter { private PredicateFilter<ParcelState> stato; }");
    d.add_source("Parcel.java", "package demo;\npublic class Parcel { private String code; }");
    d.add_source("ParcelService.java", "package demo;\npublic interface ParcelService { java.util.List<Parcel> cercaTutti(ParcelFilter filter); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private ParcelService parcelService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "cerca parcels in stato nuovo", &NoHabits, Site::default());
    assert_eq!(e.candidates.first().map(|c| c.code.as_str()), Some("parcelService.cercaTutti(ParcelFilter.builder().stato(ExactFilter.exact_value(ParcelState.NUOVO)).build())"), "{:?}", e.rejected);
}

#[test]
fn of_a_factory_and_a_constructor_the_way_the_project_writes_wins() {
    struct WritesNew;
    impl Habits for WritesNew {
        fn writes(&self, way: &str) -> u32 {
            if way == "new ExactFilter" { 7 } else { 0 }
        }
    }
    let mut d = decls();
    d.add_source("PredicateFilter.java", "package lib;\npublic interface PredicateFilter<T> { boolean test(T v); }");
    d.add_source("ExactFilter.java", "package lib;\npublic class ExactFilter<T> implements PredicateFilter<T> {\n    public ExactFilter(T value) { }\n    public static <T> ExactFilter<T> exact_value(T value) { return null; }\n}");
    d.add_source("ParcelState.java", "package demo;\npublic enum ParcelState { NUOVO, SPEDITO }");
    d.add_source("ParcelFilter.java", "package demo;\n@Builder\npublic class ParcelFilter { private PredicateFilter<ParcelState> stato; }");
    d.add_source("Parcel.java", "package demo;\npublic class Parcel { private String code; }");
    d.add_source("ParcelService.java", "package demo;\npublic interface ParcelService { java.util.List<Parcel> cercaTutti(ParcelFilter filter); }");
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private ParcelService parcelService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let first = |h: &dyn Habits| crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "cerca parcels in stato nuovo", h, Site::default()).candidates.first().map(|c| c.code.clone()).unwrap_or_default();
    assert!(first(&NoHabits).contains("ExactFilter.exact_value(ParcelState.NUOVO)"));
    assert!(first(&WritesNew).contains("new ExactFilter<>(ParcelState.NUOVO)"), "{}", first(&WritesNew));
}

#[test]
fn the_dictionary_features_read_the_verb_and_the_number() {
    let d = crate::decl::tests::sandbox();
    let t = Templates::synthesized(&d);
    let src = "package demo;\npublic class Screen {\n    private MessageService messageService;\n    void show() {\n        var x = CARET;\n    }\n}\n";
    let offset = src.find("CARET").unwrap();
    let feature = |c: &crate::templates::Candidate, name: &str| c.features.iter().find(|f| f.name == name).map(|f| f.value);
    let e = crate::engine::explain_in(&d, &t, &src.replace("CARET", ""), offset, "lista messaggi in bozza", &NoHabits, Site::default());
    let list = e.candidates.iter().find(|c| c.label == "MessageService.list").expect("list is a candidate");
    // a plural asked of a method that gives a list, with the verb that says so
    assert_eq!(feature(list, "number_fit"), Some(1.0), "{:?}", list.features);
    assert_eq!(feature(list, "verb_fit"), Some(1.0), "{:?}", list.features);
    assert_eq!(list.features.len(), crate::tuning::FEATURES.len());
}
