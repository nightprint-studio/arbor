//! Navigation FROM a library class — find usages and go-to-implementation with the caret inside a
//! dependency's source view (a `-sources.jar` entry or a stub decompiled from bytecode), asked
//! against the project that opened it.
//!
//! The view is a buffer the project does not hold: it sits under Bennu's data dir, not under any
//! source root, and the type it declares lives in a jar. What has to come back is the PROJECT's side
//! of that type — the call sites of a library method, the classes implementing a library interface.
//!
//! Built the production way: the reference walk resolves nothing of the dependency tier (it gets the
//! JDK-only view), and the policy resolver — the full classpath — arrives afterwards.

mod common;
use common::*;

/// The project: one class calling the library's static factory, one implementing its interface.
fn proj() -> Project {
    let p = Project::new(&[
        (
            "app/Search.java",
            "package app;\n\
             import lib.Filter;\n\
             import lib.PredicateFilters;\n\
             public class Search {\n\
             \x20   public Filter<String> byName(String name) {\n\
             \x20       return PredicateFilters.exactValue(name);\n\
             \x20   }\n\
             \x20   public boolean run(Filter<String> f) { return f.accept(\"x\"); }\n\
             }\n",
        ),
        (
            "app/NotEmpty.java",
            "package app;\n\
             import lib.Filter;\n\
             public class NotEmpty implements Filter<String> {\n\
             \x20   @Override\n\
             \x20   public boolean accept(String s) { return !s.isEmpty(); }\n\
             }\n",
        ),
    ]);
    p.grant_library_policy();
    p
}

/// Where the editor writes a decompiled stub — outside every project root.
const PREDICATE_VIEW: &str = "/data/bennu/decompiled/lib/PredicateFilters.java";
const FILTER_VIEW: &str = "/data/bennu/decompiled/lib/Filter.java";

/// A decompiled stub of `lib.PredicateFilters`, shaped as the view renders it.
const PREDICATE_SRC: &str = "package lib;\n\
\n\
public class PredicateFilters {\n\
\x20   public static <T> Filter<T> exactValue(T value) { throw new UnsupportedOperationException(); }\n\
}\n";

const FILTER_SRC: &str = "package lib;\n\
\n\
public interface Filter<T> {\n\
\x20   boolean accept(T value);\n\
}\n";

#[test]
fn usages_of_a_library_static_method_are_the_projects_call_sites() {
    let p = proj();
    let r = p
        .find_usages_in(PREDICATE_VIEW, PREDICATE_SRC, at(PREDICATE_SRC, "exactValue"))
        .expect("the caret on a library method classifies");
    let files: Vec<&str> = r.usages.iter().map(|u| u.file.as_str()).collect();
    assert_eq!(files, vec!["app/Search.java"], "{r:?}");
}

#[test]
fn usages_of_a_library_type_are_the_projects_references() {
    let p = proj();
    let r = p
        .find_usages_in(FILTER_VIEW, FILTER_SRC, at(FILTER_SRC, "Filter<T>"))
        .expect("the caret on a library type classifies");
    assert!(
        r.usages.iter().any(|u| u.file == "app/NotEmpty.java"),
        "the implements clause is a use of the type: {r:?}"
    );
}

#[test]
fn usages_of_a_library_interface_method_include_calls_through_the_interface() {
    let p = proj();
    let r = p
        .find_usages_in(FILTER_VIEW, FILTER_SRC, at(FILTER_SRC, "accept"))
        .expect("the caret on a library interface method classifies");
    assert!(r.usages.iter().any(|u| u.file == "app/Search.java"), "{r:?}");
}

#[test]
fn implementations_of_a_library_interface_are_the_projects_classes() {
    let p = proj();
    let (_, items) = p
        .implementations_in(FILTER_VIEW, FILTER_SRC, at(FILTER_SRC, "Filter<T>"))
        .expect("the caret on a library interface classifies");
    let files: Vec<&str> = items.iter().map(|i| i.file.as_str()).collect();
    assert_eq!(files, vec!["app/NotEmpty.java"], "{items:?}");
}

#[test]
fn implementations_of_a_library_interface_method_are_the_projects_overrides() {
    let p = proj();
    let (_, items) = p
        .implementations_in(FILTER_VIEW, FILTER_SRC, at(FILTER_SRC, "accept"))
        .expect("the caret on a library interface method classifies");
    let files: Vec<&str> = items.iter().map(|i| i.file.as_str()).collect();
    assert_eq!(files, vec!["app/NotEmpty.java"], "{items:?}");
}
