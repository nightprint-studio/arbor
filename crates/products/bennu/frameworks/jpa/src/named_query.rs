//! Named queries: the `@NamedQuery` / `@NamedNativeQuery` (or `<named-query>`, or a line of
//! `jpa-named-queries.properties`) that DEFINES a name, and the `@Query(name = "…")` /
//! `createNamedQuery("…")` that USES it.
//!
//! Read off the text rather than off the annotation model, for two reasons. A `@NamedQueries({ … })`
//! container flattens its members' strings into one list where a name and a query are
//! indistinguishable, and a reference is worth following in any class — a DAO, a service — not only
//! in what the repository index recognises. What is read is deliberately narrow: a single plain
//! string literal. A name built by concatenation or taken from a constant is one this module cannot
//! see whole, and a link drawn on half of one would point at the wrong place.

use crate::model::{line_at, NamedQuery};

/// A use of a named query: the name as written, and the span of its contents in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameRef {
    pub name: String,
    pub start: usize,
    pub end: usize,
    /// What wrote it — `@Query(name)` or `createNamedQuery` — for the picker's second line.
    pub via: &'static str,
}

// ── Java ────────────────────────────────────────────────────────────────────────────────

/// Every `@NamedQuery` and `@NamedNativeQuery` in `source`, containers (`@NamedQueries`) included
/// since their members are found by their own annotation.
pub fn java_definitions(file: &str, source: &str) -> Vec<NamedQuery> {
    let mut out = Vec::new();
    for (annotation, native) in [("NamedQuery", false), ("NamedNativeQuery", true)] {
        for call in annotation_calls(source, annotation) {
            let Some((start, end)) = string_arg(source, call, "name") else { continue };
            let query = joined_literals(source, call, "query").unwrap_or_default();
            out.push(NamedQuery {
                name: source[start..end].to_string(),
                native,
                file: file.to_string(),
                offset: start,
                line: line_at(source, start),
                origin: format!("@{annotation}"),
                query,
            });
        }
    }
    out.sort_by_key(|q| q.offset);
    out
}

/// The calls that take a named query's name: JPA's `createNamedQuery`, and the `getNamedQuery` /
/// `getNamedNativeQuery` of a Hibernate `Session` — the way a legacy DAO asks for one.
const NAMED_CALLS: &[&str] = &["createNamedQuery", "getNamedQuery", "getNamedNativeQuery"];

/// The defined name closest to `name`, when it is close enough to be a typo of it.
pub fn nearest<'a>(name: &str, defined: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (name.chars().count() / 4).max(2);
    defined
        .map(|d| (edit_distance(&name.to_lowercase(), &d.to_lowercase()), d))
        .filter(|(distance, _)| *distance <= limit)
        .min_by_key(|(distance, d)| (*distance, d.len()))
        .map(|(_, d)| d)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != *cb)).min(row[j] + 1).min(up + 1);
            diagonal = up;
        }
    }
    row[b.len()]
}

/// Every use of a named query in `source`.
pub fn references(source: &str) -> Vec<NameRef> {
    let mut out = Vec::new();
    for call in annotation_calls(source, "Query") {
        if let Some((start, end)) = string_arg(source, call, "name") {
            out.push(NameRef { name: source[start..end].to_string(), start, end, via: "@Query(name)" });
        }
    }
    let bytes = source.as_bytes();
    for_code(source, |i| {
        if !is_word_start(bytes, i) {
            return;
        }
        let Some(method) = NAMED_CALLS.iter().find(|m| source[i..].starts_with(**m)) else { return };
        let after = i + method.len();
        if bytes.get(after).is_some_and(|c| is_ident(*c)) {
            return;
        }
        let open = skip_space(bytes, after);
        if bytes.get(open) != Some(&b'(') {
            return;
        }
        let at = skip_space(bytes, open + 1);
        if let Some((start, end)) = plain_literal(source, at) {
            out.push(NameRef { name: source[start..end].to_string(), start, end, via: method });
        }
    });
    out.sort_by_key(|r| r.start);
    out
}

/// The `(open, close)` byte offsets of every `@annotation(…)` written as code.
fn annotation_calls(source: &str, annotation: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for_code(source, |i| {
        if bytes[i] != b'@' || !source[i + 1..].starts_with(annotation) {
            return;
        }
        let after = i + 1 + annotation.len();
        if bytes.get(after).is_some_and(|c| is_ident(*c)) {
            return;
        }
        let open = skip_space(bytes, after);
        if bytes.get(open) != Some(&b'(') {
            return;
        }
        if let Some(close) = matching_paren(bytes, open) {
            out.push((open, close));
        }
    });
    out
}

/// The contents span of `key = "…"` among the arguments of the call at `(open, close)` — at the
/// call's own level, so a nested annotation's `name` is not mistaken for it.
fn string_arg(source: &str, call: (usize, usize), key: &str) -> Option<(usize, usize)> {
    plain_literal(source, key_value_start(source, call, key)?)
}

/// Where the value of `key = …` starts among the arguments of the call at `(open, close)`.
fn key_value_start(source: &str, (open, close): (usize, usize), key: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut i = open + 1;
    while i < close {
        if let Some(next) = skip_opaque(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_word_start(bytes, i) && source[i..].starts_with(key) => {
                let after = i + key.len();
                if !bytes.get(after).is_some_and(|c| is_ident(*c)) {
                    let eq = skip_space(bytes, after);
                    if bytes.get(eq) == Some(&b'=') && bytes.get(eq + 1) != Some(&b'=') {
                        return Some(skip_space(bytes, eq + 1));
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The text of `key = "a" + "b" + …`: every piece joined, escapes read the way Java does. `None` when
/// a piece is not a plain literal (a constant, a method call), because half a query is worse than none.
///
/// Legacy queries are written as concatenations far more often than as one literal, so this is the
/// form that decides whether a named query's text can be shown or made into a projection at all.
fn joined_literals(source: &str, call: (usize, usize), key: &str) -> Option<String> {
    let bytes = source.as_bytes();
    let mut at = key_value_start(source, call, key)?;
    let mut out = String::new();
    loop {
        if bytes.get(at) != Some(&b'"') || source[at..].starts_with("\"\"\"") {
            return None;
        }
        let close = skip_opaque(bytes, at)?;
        if bytes.get(close - 1) != Some(&b'"') || close - 1 <= at {
            return None;
        }
        out.push_str(&unescape(&source[at + 1..close - 1]));
        let next = skip_space(bytes, close);
        match bytes.get(next) {
            Some(b'+') => at = skip_space(bytes, next + 1),
            Some(b',' | b')') => return Some(out),
            _ => return None,
        }
    }
}

/// A Java string literal's contents as the text it stands for. Line breaks and tabs become spaces:
/// in a query they separate words and nothing else.
fn unescape(literal: &str) -> String {
    let mut out = String::with_capacity(literal.len());
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 't' | 'r') => out.push(' '),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// The contents of the single-line string literal opening at `at`, when it stands alone as an
/// argument — not the first piece of `"a" + B`, and not a text block.
fn plain_literal(source: &str, at: usize) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    if bytes.get(at) != Some(&b'"') || source[at..].starts_with("\"\"\"") {
        return None;
    }
    let close = skip_opaque(bytes, at)?;
    // At least one character between the quotes: an empty name names nothing.
    if bytes.get(close - 1) != Some(&b'"') || close - 1 <= at + 1 {
        return None;
    }
    matches!(bytes.get(skip_space(bytes, close)), Some(b',' | b')')).then_some((at + 1, close - 1))
}

// ── A tiny lexer: enough to tell code from strings and comments ────────────────────────

/// Calls `visit(i)` for every byte of `source` that is code — outside comments and literals.
fn for_code(source: &str, mut visit: impl FnMut(usize)) {
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_opaque(bytes, i) {
            i = next;
            continue;
        }
        visit(i);
        i += 1;
    }
}

/// Where the comment, string or char literal starting at `i` ends; `None` when `i` starts none.
fn skip_opaque(b: &[u8], i: usize) -> Option<usize> {
    match (b[i], b.get(i + 1).copied()) {
        (b'/', Some(b'/')) => Some(b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n)),
        (b'/', Some(b'*')) => Some(find(b, i + 2, b"*/").map_or(b.len(), |n| n + 2)),
        (b'"', Some(b'"')) if b.get(i + 2) == Some(&b'"') => {
            let mut j = i + 3;
            while j < b.len() {
                match b[j] {
                    b'\\' => j += 2,
                    b'"' if b[j..].starts_with(b"\"\"\"") => return Some(j + 3),
                    _ => j += 1,
                }
            }
            Some(b.len())
        }
        (b'"', _) => {
            let mut j = i + 1;
            while j < b.len() {
                match b[j] {
                    b'\\' => j += 2,
                    b'"' => return Some(j + 1),
                    // An unterminated literal ends at its line, so one stray quote cannot swallow the file.
                    b'\n' => return Some(j),
                    _ => j += 1,
                }
            }
            Some(b.len())
        }
        (b'\'', _) => {
            let end = if b.get(i + 1) == Some(&b'\\') { i + 3 } else { i + 2 };
            // Anything that is not `'x'` or `'\x'` is not a char literal; step over the quote only.
            Some(if b.get(end) == Some(&b'\'') { end + 1 } else { i + 1 })
        }
        _ => None,
    }
}

fn find(b: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    b.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|n| from + n)
}

fn matching_paren(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        if let Some(next) = skip_opaque(b, i) {
            i = next;
            continue;
        }
        match b[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn skip_space(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

fn is_word_start(b: &[u8], i: usize) -> bool {
    is_ident(b[i]) && (i == 0 || !is_ident(b[i - 1]))
}

// ── XML and properties ──────────────────────────────────────────────────────────────────

/// `<named-query name="…">` and `<named-native-query name="…">` of an `orm.xml`.
pub fn xml_definitions(file: &str, source: &str) -> Vec<NamedQuery> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(lt) = source[from..].find('<').map(|n| from + n) {
        let rest = &source[lt..];
        if rest.starts_with("<!--") {
            from = rest.find("-->").map_or(source.len(), |n| lt + n + 3);
            continue;
        }
        from = lt + 1;
        // `<query>` and `<sql-query>` are the classic Hibernate mapping file's spelling (`*.hbm.xml`), and
        // a legacy project's named queries live there. The tag must end at its name: `<query-param>` is
        // something else.
        let boundary = |tag: &str| rest.starts_with(tag) && rest[tag.len()..].starts_with(|c: char| c.is_whitespace() || c == '>');
        let (tag, native) = if rest.starts_with("<named-native-query") {
            ("<named-native-query", true)
        } else if rest.starts_with("<named-query") {
            ("<named-query", false)
        } else if boundary("<sql-query") {
            ("<sql-query", true)
        } else if boundary("<query") {
            ("<query", false)
        } else {
            continue;
        };
        let head_end = rest.find('>').unwrap_or(rest.len());
        let head = &rest[..head_end];
        let Some(attr) = head.find(" name=").or_else(|| head.find("\tname=")).or_else(|| head.find("\nname=")) else {
            continue;
        };
        let value_at = attr + " name=".len();
        let Some(quote) = head[value_at..].chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
        let start = lt + value_at + 1;
        let Some(len) = source[start..].find(quote) else { continue };
        out.push(NamedQuery {
            name: source[start..start + len].to_string(),
            native,
            file: file.to_string(),
            offset: start,
            line: line_at(source, start),
            origin: if matches!(tag, "<query" | "<sql-query") {
                format!("{} in a Hibernate mapping file", tag.trim_start_matches('<'))
            } else {
                format!("{} in orm.xml", tag.trim_start_matches('<'))
            },
            query: String::new(),
        });
    }
    out
}

/// Whether `file` is the properties file Spring Data reads named queries from.
pub fn is_named_queries_properties(file: &str) -> bool {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file).to_ascii_lowercase();
    name.ends_with(".properties") && name.contains("named-queries")
}

/// One `Entity.method=select …` per line of `jpa-named-queries.properties`.
pub fn properties_definitions(file: &str, source: &str) -> Vec<NamedQuery> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let line_start = at;
        at += line.len();
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') || body.starts_with('!') {
            continue;
        }
        let Some(sep) = body.find(['=', ':']) else { continue };
        let key = body[..sep].trim_end();
        if key.is_empty() {
            continue;
        }
        let start = line_start + (line.len() - body.len());
        out.push(NamedQuery {
            name: key.to_string(),
            native: false,
            file: file.to_string(),
            offset: start,
            line: line_at(source, start),
            origin: "jpa-named-queries.properties".to_string(),
            query: body[sep + 1..].trim().to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTITY: &str = r#"
@Entity
@NamedNativeQuery(name = "VWsAperturaDocAmm.getEspletamentoBustaAmm", query = "select * from V")
@NamedQueries({
    @NamedQuery(name = "Order.open", query = "select o from Order o"),
    @NamedQuery(query = "select 1", name = "Order.byId")
})
class VWsAperturaDocAmm {}
"#;

    fn names(defs: &[NamedQuery]) -> Vec<&str> {
        defs.iter().map(|d| d.name.as_str()).collect()
    }

    #[test]
    fn every_named_query_form_in_a_class_is_found_with_its_language() {
        let defs = java_definitions("/p/E.java", ENTITY);
        assert_eq!(names(&defs), ["VWsAperturaDocAmm.getEspletamentoBustaAmm", "Order.open", "Order.byId"]);
        assert!(defs[0].native && !defs[1].native);
        assert_eq!(defs[1].query, "select o from Order o");
        assert_eq!(&ENTITY[defs[2].offset..defs[2].offset + 10], "Order.byId", "the span is the name's contents");
    }

    #[test]
    fn a_query_written_as_a_concatenation_is_read_whole_with_its_escapes() {
        let src = "@NamedNativeQuery(name = \"A\", query = \"select a, \\n\"\n  + \"b from t \" +\n \"where c = \\\"x\\\"\", resultClass = X.class)";
        let defs = java_definitions("/p/A.java", src);
        assert_eq!(defs[0].query, "select a,  b from t where c = \"x\"");
    }

    #[test]
    fn a_query_with_a_constant_in_it_is_not_offered_half_read() {
        let src = "@NamedQuery(name = \"A\", query = \"select a from \" + TABLE + \" x\")";
        let defs = java_definitions("/p/A.java", src);
        assert_eq!(defs[0].name, "A");
        assert!(defs[0].query.is_empty(), "{:?}", defs[0].query);
    }

    #[test]
    fn a_query_attribute_written_first_does_not_hide_the_name() {
        assert!(java_definitions("/p/E.java", ENTITY).iter().any(|d| d.name == "Order.byId"));
    }

    #[test]
    fn a_name_built_from_a_constant_or_a_concatenation_is_not_a_definition() {
        let src = r#"@NamedQuery(name = PREFIX + "all", query = "q") class A {}
                     @NamedQuery(name = NAME, query = "q") class B {}"#;
        assert!(java_definitions("/p/A.java", src).is_empty());
    }

    #[test]
    fn a_commented_out_or_quoted_annotation_is_not_one() {
        let src = "// @NamedQuery(name = \"a\", query = \"q\")\nString s = \"@NamedQuery(name = \\\"b\\\")\";\n/* @NamedQuery(name = \"c\") */";
        assert!(java_definitions("/p/A.java", src).is_empty());
    }

    #[test]
    fn both_ways_of_using_a_name_are_references() {
        let src = r#"interface R {
  @Query(name = "Order.open", nativeQuery = true) List<Order> open();
  @Query("select o from Order o") List<Order> all();
}
class S { void f() { em.createNamedQuery("Order.byId", Order.class); } }"#;
        let refs = references(src);
        let found: Vec<(&str, &str)> = refs.iter().map(|r| (r.name.as_str(), r.via)).collect();
        assert_eq!(found, [("Order.open", "@Query(name)"), ("Order.byId", "createNamedQuery")]);
        assert_eq!(&src[refs[0].start..refs[0].end], "Order.open");
    }

    #[test]
    fn a_query_with_only_a_value_is_not_a_reference() {
        assert!(references("@Query(\"select o from Order o\") void m();").is_empty());
        assert!(references("@Query(value = \"select 1\", nativeQuery = true) void m();").is_empty());
    }

    #[test]
    fn orm_xml_definitions_are_found_and_comments_skipped() {
        let xml = "<entity-mappings>\n<!-- <named-query name=\"gone\"/> -->\n<named-query name=\"A.all\"><query>q</query></named-query>\n<named-native-query name='A.raw'/>\n</entity-mappings>";
        let defs = xml_definitions("/p/orm.xml", xml);
        assert_eq!(names(&defs), ["A.all", "A.raw"]);
        assert!(!defs[0].native && defs[1].native);
        assert_eq!(&xml[defs[0].offset..defs[0].offset + 5], "A.all");
    }

    #[test]
    fn a_hibernate_session_asks_for_a_named_query_the_same_way_and_a_mapping_file_defines_one() {
        let uses = references("class D { void go() { session.getNamedQuery(\"a.b\"); s.getNamedNativeQuery(\"c.d\"); em.createNamedQuery(\"e.f\"); s.getNamedQueryX(\"no\"); } }");
        assert_eq!(uses.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["a.b", "c.d", "e.f"]);
        assert_eq!(uses[0].via, "getNamedQuery");
        // `*.hbm.xml`: `<query>` and `<sql-query>`, and not `<query-param>`.
        let hbm = "<hibernate-mapping>\n  <query name=\"Cat.byName\">from Cat c</query>\n  <sql-query name=\"Cat.native\">select 1</sql-query>\n  <query name=\"Cat.withParam\">from Cat c where c.n = :n<query-param name=\"n\" type=\"string\"/></query>\n</hibernate-mapping>";
        let defs = xml_definitions("/p/Cat.hbm.xml", hbm);
        assert_eq!(names(&defs), ["Cat.byName", "Cat.native", "Cat.withParam"]);
        assert!(defs[1].native && !defs[0].native);
        assert!(defs[0].origin.contains("Hibernate mapping file"), "{}", defs[0].origin);
    }

    #[test]
    fn the_nearest_defined_name_is_offered_only_when_it_is_close() {
        let defined = ["Order.findOpen", "Order.findAll", "Customer.byName"];
        assert_eq!(nearest("Order.findOpne", defined.iter().copied()), Some("Order.findOpen"));
        assert_eq!(nearest("order.findopen", defined.iter().copied()), Some("Order.findOpen"));
        assert_eq!(nearest("Totally.different", defined.iter().copied()), None);
        assert_eq!(nearest("x", std::iter::empty()), None);
    }

    #[test]
    fn properties_lines_define_names_and_comments_do_not() {
        let props = "# named queries\nUser.findByName=select u from User u\n\n  User.byId : select u from User u where u.id = ?1\n";
        let defs = properties_definitions("/p/jpa-named-queries.properties", props);
        assert_eq!(names(&defs), ["User.findByName", "User.byId"]);
        assert_eq!(&props[defs[1].offset..defs[1].offset + 9], "User.byId");
        assert!(is_named_queries_properties("C:\\p\\META-INF\\jpa-named-queries.properties"));
        assert!(!is_named_queries_properties("/p/application.properties"));
    }
}
