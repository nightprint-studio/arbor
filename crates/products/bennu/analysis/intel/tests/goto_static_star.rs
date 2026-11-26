//! Go-to-declaration on a bare constant that a **star** static import binds (`import static a.b.C.*;`).
//!
//! A named import says which member it binds; a star one binds whatever the owner has, so the owner
//! has to be asked — and "has" includes what it inherits, what it is nested in and what an enum is.

mod common;
use common::*;

fn client(import: &str, body: &str) -> (String, String) {
    (
        "Client.java".to_string(),
        format!("package app;\n{import}\npublic class Client {{\n    {body}\n}}\n"),
    )
}

fn run(files: &[(&str, &str)], import: &str, body: &str, needle: &str) -> Option<String> {
    let c = client(import, body);
    let mut all: Vec<(&str, &str)> = files.to_vec();
    all.push((c.0.as_str(), c.1.as_str()));
    let p = Project::new(&all);
    let s = p.source("Client.java").to_string();
    p.goto("Client.java", at(&s, needle)).map(|d| d.file)
}

#[test]
fn a_constant_the_owner_declares() {
    let files = [("Limits.java", "package app;\npublic class Limits {\n    public static final int LIMIT = 7;\n}\n")];
    let found = run(&files, "import static app.Limits.*;", "public int go() { return LIMIT; }", "LIMIT; }");
    assert_eq!(found.as_deref(), Some("Limits.java"));
}

#[test]
fn a_constant_the_owner_inherits_from_an_interface() {
    let files = [
        ("Base.java", "package app;\npublic interface Base {\n    int LIMIT = 7;\n}\n"),
        ("Limits.java", "package app;\npublic class Limits implements Base {\n}\n"),
    ];
    let found = run(&files, "import static app.Limits.*;", "public int go() { return LIMIT; }", "LIMIT; }");
    assert_eq!(found.as_deref(), Some("Base.java"));
}

#[test]
fn a_constant_the_owner_inherits_from_a_class() {
    let files = [
        ("Base.java", "package app;\npublic class Base {\n    public static final int LIMIT = 7;\n}\n"),
        ("Limits.java", "package app;\npublic class Limits extends Base {\n}\n"),
    ];
    let found = run(&files, "import static app.Limits.*;", "public int go() { return LIMIT; }", "LIMIT; }");
    assert_eq!(found.as_deref(), Some("Base.java"));
}

#[test]
fn an_enum_constant() {
    let files = [("Color.java", "package app;\npublic enum Color {\n    RED, GREEN\n}\n")];
    let found = run(&files, "import static app.Color.*;", "public Color go() { return RED; }", "RED; }");
    assert_eq!(found.as_deref(), Some("Color.java"));
}

#[test]
fn a_constant_of_a_nested_owner() {
    let files = [("Outer.java", "package app;\npublic class Outer {\n    public static class Inner {\n        public static final int LIMIT = 7;\n    }\n}\n")];
    let found = run(&files, "import static app.Outer.Inner.*;", "public int go() { return LIMIT; }", "LIMIT; }");
    assert_eq!(found.as_deref(), Some("Outer.java"));
}

#[test]
fn a_constant_in_a_field_initializer_and_an_annotation_free_position() {
    let files = [("Limits.java", "package app;\npublic class Limits {\n    public static final int LIMIT = 7;\n}\n")];
    let found = run(&files, "import static app.Limits.*;", "private static final int DOUBLE = LIMIT * 2;", "LIMIT * 2");
    assert_eq!(found.as_deref(), Some("Limits.java"));
}

#[test]
fn a_constant_in_a_switch_label() {
    let files = [("Limits.java", "package app;\npublic class Limits {\n    public static final int LIMIT = 7;\n}\n")];
    let found = run(
        &files,
        "import static app.Limits.*;",
        "public int go(int k) { switch (k) { case LIMIT: return 1; default: return 0; } }",
        "LIMIT:",
    );
    assert_eq!(found.as_deref(), Some("Limits.java"));
}
