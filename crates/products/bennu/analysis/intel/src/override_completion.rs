//! The methods a class may override, as a popup under `@Override`.
//!
//! The ghost text offers ONE method (see `flc_stubs`); this is the list, for the moment the name is not
//! remembered: write `@Override`, go to the next line, and ask for completion — every method the class
//! must or may override is there, with its signature and the type that declares it, and accepting one
//! writes the whole declaration.
//!
//! Nothing is guessed. The list is the one behind *Implement / override methods*
//! ([`bennu_query::prelude::overridable_at`]): a method the class already declares is not in it, and
//! the order is [`Overridable::preference`] — what the compiler demands first.
//!
//! A method whose signature needs ONE import carries it (`auto_import`); one that needs several is left
//! to the dialog, because a row can carry a single import and a declaration without its imports does
//! not compile.

use bennu_complete::prelude::{MatchCase, Typed};
use bennu_intentions::prelude::{render_override, OverrideSpec};
use bennu_java::prelude::TypeResolver;
use bennu_proto::prelude::CompletionItem;
use bennu_query::prelude::{overridable_at, split_completion_prefix, Overridable};

/// The rows to offer at `offset`, best first; empty unless the caret starts a member under `@Override`.
pub fn override_completions(
    source: &str,
    offset: usize,
    resolver: &dyn TypeResolver,
    case: MatchCase,
    final_params: bool,
) -> Vec<CompletionItem> {
    let mut at = offset.min(source.len());
    while at > 0 && !source.is_char_boundary(at) {
        at -= 1;
    }
    let (start, prefix) = split_completion_prefix(source, at);
    if source[..start].trim_end().ends_with('.') {
        return Vec::new();
    }
    let line_start = source[..start].rfind('\n').map_or(0, |p| p + 1);
    // the first thing on its line: a member that begins here, not a word in the middle of one
    if !source[line_start..start].trim().is_empty() {
        return Vec::new();
    }
    let indent = &source[line_start..start];
    let Some(annotation_start) = override_line_above(source, line_start) else {
        return Vec::new();
    };
    // The annotation and what is typed are blanked: alone over nothing they would break the class around them.
    let line_end = source[at..].find('\n').map_or(source.len(), |p| at + p);
    let mut clean = source.to_string();
    clean.replace_range(annotation_start..line_end, &" ".repeat(line_end - annotation_start));
    let options = overridable_at(&clean, annotation_start, resolver);
    let typed = Typed::new(&prefix, case);
    let crlf = source.contains("\r\n");
    let mut ranked: Vec<&Overridable> = options.iter().filter(|o| typed.matches(&o.name)).collect();
    ranked.sort_by(|a, b| {
        a.preference()
            .cmp(&b.preference())
            .then(a.declaring_type.cmp(&b.declaring_type))
            .then(a.name.cmp(&b.name))
    });
    ranked
        .into_iter()
        .enumerate()
        .filter_map(|(rank, o)| {
            let missing = missing_imports(source, &o.types);
            if missing.len() > 1 {
                return None;
            }
            let text = declaration_below_annotation(o, indent, final_params);
            Some(CompletionItem {
                label: o.name.clone(),
                kind: "generate".to_string(),
                detail: Some(o.signature.clone()),
                insert_text: Some(if crlf { text.replace('\n', "\r\n") } else { text }),
                auto_import: missing.into_iter().next(),
                owner: Some(o.declaring_type.replace('.', "/")),
                sort_text: Some(format!("{rank:04}")),
                ..Default::default()
            })
        })
        .collect()
}

/// Where the line above `line_start` begins, when it holds `@Override` and nothing else.
fn override_line_above(source: &str, line_start: usize) -> Option<usize> {
    let above = source[..line_start].trim_end_matches(['\n', '\r']);
    let above_start = above.rfind('\n').map_or(0, |p| p + 1);
    (above[above_start..].trim() == "@Override").then_some(above_start)
}

/// The declaration with its `@Override` line left out (it is already written) and its first line unindented
/// (the caret is already there).
fn declaration_below_annotation(o: &Overridable, indent: &str, final_params: bool) -> String {
    let full = render_override(
        &OverrideSpec {
            name: o.name.clone(),
            params: o.params.clone(),
            return_type: o.return_type.clone(),
            visibility: o.visibility.clone(),
            is_abstract: o.is_abstract,
            throws: o.throws.clone(),
        },
        indent,
        final_params,
    );
    let rest = full.split_once('\n').map_or(full.as_str(), |(_, rest)| rest);
    rest.strip_prefix(indent).unwrap_or(rest).to_string()
}

/// The dotted names, among the JVM binary names `types`, that `source` could not write short: not in
/// `java.lang`, not imported (alone or by its package), not in the file's own package. Primitives and
/// the default package need nothing. A nested type is imported by its outer name.
pub fn missing_imports(source: &str, types: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in types {
        let dotted = t.replace('/', ".");
        let outer = dotted.split('$').next().unwrap_or(&dotted);
        let Some((pkg, _)) = outer.rsplit_once('.') else { continue };
        let known = pkg == "java.lang"
            || source.contains(&format!("import {outer};"))
            || source.contains(&format!("import {pkg}.*;"))
            || source.lines().any(|l| l.trim() == format!("package {pkg};"));
        if !known && !out.iter().any(|m| m == outer) {
            out.push(outer.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_the_file_can_write_short_needs_no_import() {
        let src = "package shop;\n\nimport java.util.List;\n\nclass A {}\n";
        let t = |s: &str| vec![s.to_string()];
        assert!(missing_imports(src, &t("java/lang/String")).is_empty());
        assert!(missing_imports(src, &t("java/util/List")).is_empty());
        assert!(missing_imports(src, &t("shop/Order")).is_empty());
        assert!(missing_imports(src, &t("int")).is_empty());
        assert_eq!(missing_imports(src, &t("java/util/Map$Entry")), vec!["java.util.Map".to_string()]);
    }

    #[test]
    fn the_annotation_line_is_found_only_when_it_stands_alone() {
        let src = "class A {\n    @Override\n    \n}\n";
        let line = src.find("    \n").unwrap();
        assert_eq!(override_line_above(src, line), Some(src.find("    @Override").unwrap()));
        let other = "class A {\n    @Deprecated\n    \n}\n";
        assert_eq!(override_line_above(other, other.find("    \n}").unwrap()), None);
    }

    #[test]
    fn the_declaration_has_no_second_annotation_and_no_leading_indent() {
        let o = Overridable {
            name: "run".into(),
            params: vec![],
            return_type: "void".into(),
            visibility: "public".into(),
            is_abstract: true,
            throws: vec![],
            declaring_type: "java.lang.Runnable".into(),
            signature: "void run()".into(),
            types: vec![],
        };
        let text = declaration_below_annotation(&o, "    ", false);
        assert!(text.starts_with("public void run() {"), "{text}");
        assert!(!text.contains("@Override"), "{text}");
        assert!(text.lines().nth(1).is_some_and(|l| l.starts_with("        ")), "{text}");
    }
}
