//! JUnit 4 to JUnit 5 in the test sources: the imports, the lifecycle annotations (`@Before` → `@BeforeEach`, `@Ignore` →
//! `@Disabled`, …), `Assert` → `Assertions`, and the runners Spring and Mockito have an extension for.
//!
//! What has no mechanical rewrite is counted in the preview rather than guessed at: `@Test(expected = …)` and
//! `@Test(timeout = …)` (an `assertThrows` / `assertTimeout` around the body), a message passed first to an assertion
//! (JUnit 5 takes it last), a runner without an extension.

use std::sync::Arc;

use bennu_commands::prelude::Place;

use super::{admits, find_word, Plan};
use crate::code_lookup::model::JavaFile;

/// JUnit 4's imports and the JUnit 5 ones they become.
const IMPORTS: &[(&str, &str)] = &[
    ("org.junit.Test", "org.junit.jupiter.api.Test"),
    ("org.junit.Before", "org.junit.jupiter.api.BeforeEach"),
    ("org.junit.After", "org.junit.jupiter.api.AfterEach"),
    ("org.junit.BeforeClass", "org.junit.jupiter.api.BeforeAll"),
    ("org.junit.AfterClass", "org.junit.jupiter.api.AfterAll"),
    ("org.junit.Ignore", "org.junit.jupiter.api.Disabled"),
    ("org.junit.Assert", "org.junit.jupiter.api.Assertions"),
    ("org.junit.Assume", "org.junit.jupiter.api.Assumptions"),
    ("org.junit.runner.RunWith", "org.junit.jupiter.api.extension.ExtendWith"),
    ("org.springframework.test.context.junit4.SpringRunner", "org.springframework.test.context.junit.jupiter.SpringExtension"),
    ("org.springframework.test.context.junit4.SpringJUnit4ClassRunner", "org.springframework.test.context.junit.jupiter.SpringExtension"),
    ("org.mockito.junit.MockitoJUnitRunner", "org.mockito.junit.jupiter.MockitoExtension"),
    ("org.mockito.runners.MockitoJUnitRunner", "org.mockito.junit.jupiter.MockitoExtension"),
];

/// Annotation and class names as code writes them.
const NAMES: &[(&str, &str)] = &[
    ("Before", "BeforeEach"),
    ("After", "AfterEach"),
    ("BeforeClass", "BeforeAll"),
    ("AfterClass", "AfterAll"),
    ("Ignore", "Disabled"),
    ("RunWith", "ExtendWith"),
    ("SpringRunner", "SpringExtension"),
    ("SpringJUnit4ClassRunner", "SpringExtension"),
    ("MockitoJUnitRunner", "MockitoExtension"),
];

pub(super) fn plan(files: &[Arc<JavaFile>], here: &str, place: Option<&Place>) -> Plan {
    let mut plan = Plan::default();
    let (mut migrated, mut by_hand) = (0usize, 0usize);
    for file in files.iter().filter(|f| f.test && admits(place, here, f, None)) {
        if !file.symbols.imports.iter().any(|i| i.path.starts_with("org.junit") && !i.path.starts_with("org.junit.jupiter")) {
            continue;
        }
        by_hand += rewrite(&mut plan, file);
        migrated += 1;
    }
    plan.label = format!("{migrated} file di test");
    if by_hand > 0 {
        plan.label.push_str(&format!("; {by_hand} punti da riscrivere a mano (@Test con expected/timeout, messaggio come primo argomento)"));
    }
    plan
}

/// The file's edits; how many places are left to do by hand.
fn rewrite(plan: &mut Plan, file: &JavaFile) -> usize {
    let src = file.source.as_str();
    for import in &file.symbols.imports {
        let Some(span) = import.span else { continue };
        // `import static org.junit.Assert.*;` and `import static org.junit.Assert.assertEquals;` alike
        let (owner, member) = if import.static_ && !import.star { import.path.rsplit_once('.').map_or((import.path.as_str(), None), |(o, m)| (o, Some(m))) } else { (import.path.as_str(), None) };
        let Some((_, to)) = IMPORTS.iter().find(|(from, _)| *from == owner) else { continue };
        let path = match (import.star, member) {
            (true, _) => format!("{to}.*"),
            (false, Some(m)) => format!("{to}.{m}"),
            (false, None) => to.to_string(),
        };
        let keyword = if import.static_ { "import static" } else { "import" };
        plan.edit(&file.path, src, span.start, span.end, format!("{keyword} {path};"), "import", false);
    }
    let mut by_hand = 0;
    for t in file.types() {
        let annotations = t.annotations.iter().chain(t.methods.iter().flat_map(|m| m.annotations.iter()));
        for a in annotations {
            if a.name == "Test" && !a.args.is_empty() {
                by_hand += 1;
                continue;
            }
            if let Some((_, to)) = NAMES.iter().find(|(from, _)| *from == a.name) {
                plan.edit(&file.path, src, a.start + 1, a.start + 1 + a.name.len(), *to, "reference", false);
            }
            // `@RunWith(SpringRunner.class)` → `@ExtendWith(SpringExtension.class)`
            if a.name == "RunWith" {
                for (from, to) in NAMES.iter().filter(|(f, _)| f.ends_with("Runner")) {
                    if let Some(i) = find_word(&src[..a.end], from, a.start) {
                        plan.edit(&file.path, src, i, i + from.len(), *to, "reference", false);
                    }
                }
            }
        }
    }
    // `Assert.assertEquals(…)` → `Assertions.assertEquals(…)`
    let mut at = 0;
    while let Some(i) = find_word(src, "Assert", at) {
        if src[i + 6..].starts_with('.') && !in_import_line(src, i) {
            plan.edit(&file.path, src, i, i + 6, "Assertions", "reference", false);
        }
        at = i + 6;
    }
    by_hand + messages_first(src)
}

fn in_import_line(src: &str, at: usize) -> bool {
    let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    src[line_start..at].trim_start().starts_with("import")
}

/// Assertions whose first argument is a string literal: JUnit 4's message, which JUnit 5 takes last.
fn messages_first(src: &str) -> usize {
    ["assertEquals(\"", "assertTrue(\"", "assertFalse(\"", "assertNotNull(\"", "assertNull(\"", "assertSame(\""].iter().map(|p| src.matches(p).count()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk_edit::{applied, parsed};

    const T: &str = "C:/p/src/test/java/it/app/OrderTest.java";
    const SRC: &str = "package it.app;\n\nimport org.junit.Before;\nimport org.junit.Test;\nimport org.junit.Assert;\nimport org.junit.runner.RunWith;\nimport org.springframework.test.context.junit4.SpringRunner;\nimport static org.junit.Assert.assertTrue;\n\n@RunWith(SpringRunner.class)\npublic class OrderTest {\n    @Before\n    public void setUp() {}\n\n    @Test\n    public void totals() {\n        Assert.assertEquals(1, 1);\n        assertTrue(true);\n    }\n\n    @Test(expected = IllegalStateException.class)\n    public void fails() {}\n}\n";

    #[test]
    fn imports_annotations_and_assertions_move_to_jupiter() {
        let files = parsed(&[(T, SRC)]);
        let p = plan(&files, "", None);
        let out = applied(&p, T, SRC);
        assert!(out.contains("import org.junit.jupiter.api.BeforeEach;\nimport org.junit.jupiter.api.Test;\nimport org.junit.jupiter.api.Assertions;"), "{out}");
        assert!(out.contains("import org.junit.jupiter.api.extension.ExtendWith;\nimport org.springframework.test.context.junit.jupiter.SpringExtension;"), "{out}");
        assert!(out.contains("import static org.junit.jupiter.api.Assertions.assertTrue;"), "{out}");
        assert!(out.contains("@ExtendWith(SpringExtension.class)"), "{out}");
        assert!(out.contains("    @BeforeEach\n    public void setUp()"), "{out}");
        assert!(out.contains("Assertions.assertEquals(1, 1);"), "{out}");
        assert!(out.contains("@Test(expected = IllegalStateException.class)"), "left for a hand: {out}");
        assert!(p.label.contains("1 punti"), "{}", p.label);
    }

    #[test]
    fn main_sources_and_jupiter_tests_are_left_alone() {
        let jupiter = "import org.junit.jupiter.api.Test;\nclass A { @Test void t() {} }\n";
        let main = "import org.junit.Test;\nclass B {}\n";
        let files = parsed(&[("C:/p/src/test/java/A.java", jupiter), ("C:/p/src/main/java/B.java", main)]);
        assert!(plan(&files, "", None).files.is_empty());
    }
}
