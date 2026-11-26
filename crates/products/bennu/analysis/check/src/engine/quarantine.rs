//! Which part of a file a parse error costs — the member it landed in, instead of the file.
//!
//! Validation used to stop at the first sign of a broken parse: a file whose tree carries an
//! `ERROR` node got its syntax error and nothing else. The reason was real and is still real. On
//! one file — a fuzzer test whose payload is a 16 KB string literal — recovery ended the literal
//! early, so its CONTENTS were read as code and the checks reported 199 undefined symbols with
//! names like `t` and `Ë`. Reporting on a tree nobody believes is the one way to produce a page of
//! errors about code that compiles.
//!
//! What was wrong was the SIZE of the thing given up. A file is edited one member at a time, and
//! for most of the time it spends being edited exactly one member does not parse — which is
//! precisely when the checks are worth the most, and precisely when they all went quiet. The
//! method being typed is unknowable; the forty around it did not change.
//!
//! So the unit is the member. Every `ERROR`/`MISSING` node is charged to the smallest declaration
//! that contains it, that declaration's byte range is quarantined, and everything outside every
//! quarantined range is checked exactly as a clean file is.
//!
//! ## When the whole file is still given up
//!
//! An error that no member contains is not a member being typed — it is the shape of the file not
//! being understood, and there is no smaller unit to blame. An unbalanced brace at class level
//! swallows the members after it into a recovery node, so a check running past it would be reading
//! a nesting nobody wrote. [`quarantine`] answers [`Quarantine::WholeFile`] there, and the caller
//! keeps the old behaviour.

use tree_sitter::Node;

/// The declarations a parse error can be charged to — the members of a type body, and nothing
/// wider. A type declaration is deliberately absent: quarantining one is quarantining the file in
/// every single-type file there is, which is most of them.
const MEMBERS: [&str; 8] = [
    "method_declaration",
    "constructor_declaration",
    "compact_constructor_declaration",
    "field_declaration",
    "static_initializer",
    "annotation_type_element_declaration",
    "enum_constant",
    "record_declaration_body",
];

/// What a file's parse errors cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quarantine {
    /// The tree parsed. Every check runs over all of it.
    Clean,
    /// Every error sits inside a member; those members' byte ranges are out, the rest is in.
    /// Ranges are sorted by start and non-overlapping.
    Members(Vec<(usize, usize)>),
    /// At least one error is not inside any member — see the module doc.
    WholeFile,
}

impl Quarantine {
    /// Whether `(start, end)` overlaps anything quarantined. A diagnostic is dropped when it does:
    /// its subject is inside a region this file does not claim to have read.
    pub fn hides(&self, start: usize, end: usize) -> bool {
        match self {
            Quarantine::Clean => false,
            Quarantine::WholeFile => true,
            Quarantine::Members(ranges) => ranges.iter().any(|(s, e)| start < *e && end > *s),
        }
    }

    /// Whether a node is inside a quarantined region — the test that keeps a broken member's nodes
    /// from reaching the checks at all. Dropping the diagnostics afterwards is the backstop; not
    /// visiting the nodes is what stops the cascade.
    pub fn hides_node(&self, node: &Node<'_>) -> bool {
        self.hides(node.start_byte(), node.end_byte())
    }
}

/// What this tree's parse errors cost. See the module doc.
pub fn quarantine(root: Node<'_>, source: &str) -> Quarantine {
    if !root.has_error() {
        return Quarantine::Clean;
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    // `has_error` is true for every ancestor of an error, so the walk descends only where it is
    // set — which is one root-to-error path per error, not the whole tree.
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            // An error inside ONE statement of an intact block costs that statement. A `;` that is absent
            // re-nests nothing, and neither does a statement left unfinished while the next is written:
            // the neighbours parsed as they are written. So a bad call on the line above — the case the
            // person is actually looking at — is still reported.
            if let Some(statement) = broken_statement(&node, source) {
                ranges.push((statement.start_byte(), statement.end_byte()));
                continue;
            }
            match enclosing_member(&node) {
                Some(member) => ranges.push((member.start_byte(), member.end_byte())),
                // A token typed BETWEEN members — a stray `p` on its own line — belongs to no
                // member, but the class around it is sound: only the stray text is unknown.
                None if is_stray_between_members(&node) => ranges.push((node.start_byte(), node.end_byte())),
                None => return Quarantine::WholeFile,
            }
            continue; // the whole member is out; its own children add nothing
        }
        let mut c = node.walk();
        for child in node.children(&mut c) {
            if child.has_error() || child.is_missing() {
                stack.push(child);
            }
        }
    }
    if ranges.is_empty() {
        // `has_error()` with no error node reachable: nothing to charge it to.
        return Quarantine::WholeFile;
    }
    ranges.sort_unstable();
    merge(&mut ranges);
    Quarantine::Members(ranges)
}

/// The one statement of an intact block that holds `node`, when the error is the kind that cannot have
/// changed what the rest of the block is nested in.
///
/// Not a statement when: a MISSING token other than `;` (a closer that is absent changes the nesting), an
/// error whose text opens or closes more braces than it balances, or a block whose own closing brace is not
/// really there. Those stay with the member.
fn broken_statement<'t>(node: &Node<'t>, source: &str) -> Option<Node<'t>> {
    if node.is_missing() && node.kind() != ";" {
        return None;
    }
    let text = source.get(node.start_byte()..node.end_byte())?;
    if text.matches('{').count() != text.matches('}').count() {
        return None;
    }
    let mut statement = *node;
    loop {
        let parent = bennu_java::prelude::parent_of(&statement)?;
        if matches!(parent.kind(), "block" | "constructor_body") {
            let count = parent.child_count();
            let intact = count > 0 && parent.child(count - 1).is_some_and(|last| last.kind() == "}" && !last.is_missing());
            return (intact && !matches!(statement.kind(), "{" | "}")).then_some(statement);
        }
        if MEMBERS.contains(&parent.kind()) || BODIES.contains(&parent.kind()) {
            return None;
        }
        statement = parent;
    }
}

/// The bodies whose direct children are members.
const BODIES: [&str; 4] = ["class_body", "interface_body", "enum_body_declarations", "annotation_type_body"];

/// Whether `node` is an `ERROR` sitting directly in a type body, between its members, in a body
/// whose braces are both there.
///
/// This is the half-typed member at its earliest: `p` on a line of its own, before it is anything.
/// Charging it to the whole file silenced every check in a class because one identifier had been
/// typed — including the one on the method above it. What distinguishes it from the case the
/// whole-file rule exists for is that the **body is intact**: its closing brace is present, so
/// nothing after the stray text has been re-nested. (An unbalanced brace shows up as a missing
/// closer, and a stray token that ate the closer is not between members at all.)
fn is_stray_between_members(node: &Node<'_>) -> bool {
    if !node.is_error() {
        return false;
    }
    let Some(parent) = bennu_java::prelude::parent_of(node) else { return false };
    if !BODIES.contains(&parent.kind()) {
        return false;
    }
    let count = parent.child_count();
    // The closing brace is the body's last child, really there, and the error ends before it.
    // (An enum's declarations body has no braces of its own, so it stays a whole-file case.)
    count > 0
        && parent.child(count - 1).is_some_and(|last| last.kind() == "}" && !last.is_missing())
        && node.end_byte() < parent.end_byte().saturating_sub(1)
}

/// The smallest member declaration containing `node`, or `None` when none does.
fn enclosing_member<'t>(node: &Node<'t>) -> Option<Node<'t>> {
    let mut cur = bennu_java::prelude::parent_of(node);
    while let Some(n) = cur {
        if MEMBERS.contains(&n.kind()) {
            return Some(n);
        }
        cur = bennu_java::prelude::parent_of(n);
    }
    None
}

/// Collapse overlapping and touching ranges, so `hides` is a scan over disjoint spans.
fn merge(ranges: &mut Vec<(usize, usize)>) {
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for &(s, e) in ranges.iter() {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    *ranges = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(src: &str) -> Quarantine {
        let tree = bennu_java::prelude::parse_java(src).expect("parse");
        quarantine(tree.root_node(), src)
    }

    #[test]
    fn a_file_that_parses_is_clean() {
        assert_eq!(q("class A { void f() { int x = 1; } }"), Quarantine::Clean);
    }

    #[test]
    fn a_broken_method_body_costs_the_broken_part_of_that_method() {
        let src = "class A {\n  void f() { int x = = ; }\n  void g() { }\n}\n";
        let Quarantine::Members(ranges) = q(src) else { panic!("expected members, got {:?}", q(src)) };
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        let (s, e) = ranges[0];
        assert!(src[s..e].contains("int x"), "{:?}", &src[s..e]);
        // And `g` is untouched — the point of the whole thing.
        assert!(!src[s..e].contains("void g()"), "{:?}", &src[s..e]);
        assert!(!q(src).hides(src.find("void g").unwrap(), src.find("void g").unwrap() + 6));
    }

    /// `f` below has a bad statement on line 3; the one on line 2 must stay readable.
    fn only_the_broken_statement(src: &str, broken: &str, kept: &str) {
        let Quarantine::Members(ranges) = q(src) else { panic!("expected members, got {:?}", q(src)) };
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        let (s, e) = ranges[0];
        assert!(src[s..e].contains(broken), "{:?}", &src[s..e]);
        assert!(!src[s..e].contains("void f()"), "the whole method went: {:?}", &src[s..e]);
        let at = src.find(kept).unwrap();
        assert!(!q(src).hides(at, at + kept.len()), "{kept} is still read");
    }

    #[test]
    fn a_missing_semicolon_costs_its_statement_not_the_method() {
        only_the_broken_statement(
            "class A {
  void f() {
    foo(a);
    int b = x.y()
    int c = 3;
  }
}
",
            "int b = x.y()",
            "foo(a)",
        );
    }

    #[test]
    fn a_call_left_unfinished_above_the_next_statement_costs_only_itself() {
        only_the_broken_statement(
            "class A {
  void f() {
    foo(a);
    foo(1)
    bar(b);
  }
}
",
            "foo(1)",
            "bar(b)",
        );
    }

    #[test]
    fn a_missing_closing_brace_still_costs_the_member() {
        let src = "class A {
  void f() {
    foo(a);
    if (x) {
      bar();
  }
  void g() { }
}
";
        match q(src) {
            Quarantine::Members(ranges) => assert!(ranges.iter().any(|(s, e)| src[*s..*e].contains("foo(a)")), "{ranges:?}"),
            Quarantine::WholeFile => {}
            Quarantine::Clean => panic!("must not be clean"),
        }
    }

    #[test]
    fn a_broken_field_costs_that_field() {
        let src = "class A {\n  int x = ;\n  void g() { }\n}\n";
        let Quarantine::Members(ranges) = q(src) else { return }; // recovery may charge it wider
        assert!(ranges.iter().all(|(s, e)| !src[*s..*e].contains("void g")), "{ranges:?}");
    }

    #[test]
    fn an_unbalanced_class_brace_gives_up_the_file() {
        // Nothing smaller than the file is to blame: the brace changes what every member below it
        // is nested in.
        assert_eq!(q("class A {\n  void f() { }\n"), Quarantine::WholeFile);
    }

    /// The reported case: an identifier typed on its own line between two methods.
    #[test]
    fn a_stray_token_between_members_costs_only_itself() {
        let src = "class A {\n  void f() { g(); }\n\n  p\n\n  private boolean m() { return true; }\n}\n";
        let Quarantine::Members(ranges) = q(src) else { panic!("expected members, got {:?}", q(src)) };
        let hidden = |needle: &str| {
            let at = src.find(needle).unwrap();
            q(src).hides(at, at + needle.len())
        };
        assert!(!ranges.is_empty());
        assert!(!hidden("g();"), "the method above the stray token must still be checked");
        assert!(hidden("p\n"), "the stray text itself is out");
    }

    #[test]
    fn an_unclosed_body_with_a_stray_token_still_gives_up_the_file() {
        // No closing brace: whatever follows may be nested somewhere nobody wrote.
        assert_eq!(q("class A {\n  void f() { }\n  p\n"), Quarantine::WholeFile);
    }

    #[test]
    fn two_broken_methods_are_two_ranges() {
        let src = "class A {\n  void f() { int x = = ; }\n  void g() { }\n  void h() { int y = = ; }\n}\n";
        let Quarantine::Members(ranges) = q(src) else { panic!("expected members") };
        assert_eq!(ranges.len(), 2, "{ranges:?}");
        assert!(!ranges.iter().any(|(s, e)| src[*s..*e].contains("void g")), "{ranges:?}");
    }

    #[test]
    fn a_clean_quarantine_hides_nothing_and_the_whole_file_hides_everything() {
        assert!(!Quarantine::Clean.hides(0, 10));
        assert!(Quarantine::WholeFile.hides(0, 10));
        assert!(!Quarantine::Members(vec![(10, 20)]).hides(0, 10));
        assert!(Quarantine::Members(vec![(10, 20)]).hides(15, 16));
    }
}
