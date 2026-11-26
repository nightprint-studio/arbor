//! The constructors of a class a query builds with `select new …`.
//!
//! `select new com.acme.Row(o.id, o.name)` is resolved by the provider against the class's
//! constructors **by the types of the arguments**, when the query first runs — and a mismatch is
//! "Unable to locate appropriate constructor", which is a runtime error with the whole query in it. The
//! class is an ordinary one that mentions no persistence, so the index never reads it; what is read
//! here is only the classes some query names.
//!
//! ## Which constructors a class has
//!
//! The written ones, and what Lombok writes beside them: `@AllArgsConstructor` (every field),
//! `@NoArgsConstructor` (none), `@Value` and `@Data` when nothing is written. A record has its
//! canonical one. No constructor at all is the default, no-argument one.
//!
//! Where Lombok's output cannot be known from the declaration — `@RequiredArgsConstructor` (the final
//! fields *without an initialiser*), `@Builder`, `@Data` over final fields — the list is marked
//! **incomplete**, and a check that would say "no constructor takes N arguments" says nothing: it
//! would be speaking about constructors it cannot see.

use std::collections::HashSet;

use crate::index::JavaUnit;
use crate::model::{Ctor, DtoClass};
use crate::scan::TypeFacts;

/// The classes of `units` whose simple name is in `wanted`.
pub fn dtos(units: &[JavaUnit], wanted: &HashSet<String>) -> Vec<DtoClass> {
    let mut out: Vec<DtoClass> = Vec::new();
    for u in units {
        for t in &u.facts.types {
            if !matches!(t.kind, "class" | "record") || !wanted.contains(&t.name) || out.iter().any(|d| d.fqcn == t.fqcn) {
                continue;
            }
            let (ctors, complete) = constructors_of(t);
            out.push(DtoClass { fqcn: t.fqcn.clone(), simple: t.name.clone(), ctors, complete, file: u.facts.file.clone() });
        }
    }
    out
}

fn has(t: &TypeFacts, annotation: &str) -> bool {
    t.annotations.iter().any(|a| a.name == annotation)
}

/// Every constructor the declaration gives the class, and whether that is all of them.
pub fn constructors_of(t: &TypeFacts) -> (Vec<Ctor>, bool) {
    let fields: Vec<String> = t.fields.iter().filter(|f| !f.is_static).map(|f| f.type_text.clone()).collect();
    let written: Vec<Ctor> = t
        .methods
        .iter()
        .filter(|m| m.is_constructor)
        .map(|m| Ctor { params: m.params.iter().map(|p| p.type_text.clone()).collect() })
        .collect();
    let mut ctors = written.clone();
    let mut complete = true;

    if t.kind == "record" {
        // The canonical constructor, unless a written one already is it.
        let canonical = Ctor { params: fields };
        if !ctors.contains(&canonical) {
            ctors.push(canonical);
        }
        return (ctors, complete);
    }

    let all_args = Ctor { params: fields };
    if has(t, "AllArgsConstructor") {
        // Lombok leaves out an initialised `final` field, which a declaration does not show.
        if t.fields.iter().any(|f| !f.is_static && f.is_final) {
            complete = false;
        }
        ctors.push(all_args.clone());
    }
    if has(t, "NoArgsConstructor") {
        ctors.push(Ctor::default());
    }
    if has(t, "RequiredArgsConstructor") {
        complete = false;
    }
    if written.is_empty() {
        let lombok_made = has(t, "AllArgsConstructor") || has(t, "NoArgsConstructor") || has(t, "RequiredArgsConstructor");
        if has(t, "Builder") || has(t, "SuperBuilder") {
            complete = false;
        } else if has(t, "Value") {
            ctors.push(all_args);
        } else if has(t, "Data") {
            // A required-args constructor: the final fields — which of them have no initialiser is not shown.
            if t.fields.iter().any(|f| !f.is_static && f.is_final) {
                complete = false;
            } else {
                ctors.push(Ctor::default());
            }
        } else if !lombok_made {
            // Nothing written and nothing generated: Java's default constructor.
            ctors.push(Ctor::default());
        }
    }
    (ctors, complete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::scan_java;

    fn of(src: &str) -> (Vec<Vec<String>>, bool) {
        let facts = scan_java("/p/D.java", src).unwrap();
        let (ctors, complete) = constructors_of(&facts.types[0]);
        (ctors.into_iter().map(|c| c.params).collect(), complete)
    }

    fn params(list: &[&[&str]]) -> Vec<Vec<String>> {
        list.iter().map(|p| p.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn written_constructors_are_the_constructors() {
        let (c, complete) = of("package p;\nclass D { Long id; D() {} D(Long id, String name) {} }");
        assert_eq!(c, params(&[&[], &["Long", "String"]]));
        assert!(complete);
    }

    #[test]
    fn a_class_with_no_constructor_has_the_default_one() {
        assert_eq!(of("package p;\nclass D { Long id; }"), (params(&[&[]]), true));
    }

    #[test]
    fn a_record_has_its_canonical_constructor() {
        let (c, complete) = of("package p;\nrecord D(Long id, String name) { D(Long id) { this(id, null); } }");
        assert_eq!(c, params(&[&["Long"], &["Long", "String"]]));
        assert!(complete);
    }

    #[test]
    fn lombok_writes_the_constructors_it_is_asked_for() {
        assert_eq!(of("package p;\n@Value class D { Long id; String name; }"), (params(&[&["Long", "String"]]), true));
        assert_eq!(of("package p;\n@AllArgsConstructor @NoArgsConstructor class D { Long id; String name; }"), (params(&[&["Long", "String"], &[]]), true));
        assert_eq!(of("package p;\n@Data class D { Long id; }"), (params(&[&[]]), true));
        // A written constructor stops `@Value` and `@Data` from writing theirs.
        assert_eq!(of("package p;\n@Value class D { Long id; D(Long id) {} }"), (params(&[&["Long"]]), true));
    }

    #[test]
    fn what_lombok_writes_out_of_sight_makes_the_list_incomplete() {
        assert!(!of("package p;\n@RequiredArgsConstructor class D { final Long id; }").1);
        assert!(!of("package p;\n@Builder class D { Long id; }").1);
        assert!(!of("package p;\n@Data class D { final Long id; }").1);
        assert!(!of("package p;\n@AllArgsConstructor class D { final Long id = 1L; }").1);
    }
}
