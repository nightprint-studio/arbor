//! Does a repository query line up with the projection it is returned as?
//!
//! A projection interface is filled by **name**: Spring Data hands each getter the column of the same
//! name, and a getter with no such column does not fail — it returns `null`, for ever, and nothing says
//! so. The same is true of a query whose alias was re-spelled, a column that moved, a type that changed
//! on one side. This reads a repository method's `@Query` and the interface (or DTO) it returns and says
//! where the two disagree.
//!
//! ## What is claimed, and what is not
//!
//! The columns come from reading the query text ([`crate::projection_query`]), never from running it, so
//! the check is exactly as good as that reading. Where it cannot name every column (`select *`, an
//! expression with no alias, a constructor expression) it says **nothing** — the rule of every check in
//! this crate. The type comparison only fires across *families* (a number read as text); a `BigDecimal`
//! column behind a `Long` getter is converted by Spring and is left alone.
//!
//! Native SQL has one extra trap: an **unquoted alias is folded** by the database (PostgreSQL to lower
//! case, Oracle and H2 to upper), so `as createdAt` arrives as `createdat`. Whether that bites depends on
//! the database, which is not known here — so a getter that matches the spelling as written is reported
//! at `info` level, and one that differs from it in case at `warning`.

use crate::index::element_type;
use crate::model::{simple_name, strip_generics, JpaModel, Projection, ProjectionGetter, QueryDef, RepoMethod};
use crate::projection_query::shape;
use crate::scan::scan_java;

/// How serious a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Info,
    Warning,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Info => "info",
            Level::Warning => "warning",
        }
    }
}

/// One replacement, in the buffer the audit was made over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// What would put a row right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub label: String,
    pub edits: Vec<Edit>,
}

/// One line of the comparison: a getter and the column it reads, or a column nothing reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// `getCreatedAt`; empty for a column that no getter reads.
    pub getter: String,
    /// The property it reads — what the column has to be called.
    pub property: String,
    pub getter_type: String,
    /// The column as the query writes it; empty when there is none.
    pub column: String,
    /// Empty when it is not known (`Object` is never reported).
    pub column_type: String,
    pub level: Level,
    /// Stable code (`jpa.projection-case`); empty for an `ok` row.
    pub code: &'static str,
    pub message: String,
    /// Where in the repository file the diagnostic goes.
    pub start: usize,
    pub end: usize,
    pub fix: Option<Fix>,
}

/// The comparison for one repository method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audit {
    pub method: String,
    pub projection: String,
    pub native: bool,
    pub rows: Vec<Row>,
}

impl Audit {
    /// Rows that are not simply fine.
    pub fn findings(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.level != Level::Ok)
    }
}

// ── Reading the buffer ──────────────────────────────────────────────────────────────────

/// Every checkable repository method in a buffer.
pub fn audits(model: &JpaModel, path: &str, source: &str) -> Vec<Audit> {
    if model.projections.is_empty() || !source.contains("Query") {
        return Vec::new();
    }
    let Some(facts) = scan_java(path, source) else { return Vec::new() };
    let unit = crate::index::JavaUnit { facts, text: source.to_string() };
    crate::index::repositories(std::slice::from_ref(&unit))
        .iter()
        .flat_map(|r| r.methods.iter())
        .filter_map(|m| audit_method(model, source, m))
        .collect()
}

/// The getters of `p` and of everything it extends, and whether all of that could be read. An
/// interface that extends one the project does not have still has its own getters checked — but then
/// "no getter reads this column" is no longer a claim that can be made.
fn getters<'m>(model: &'m JpaModel, p: &'m Projection, depth: usize) -> (Vec<&'m ProjectionGetter>, bool) {
    let mut out: Vec<&ProjectionGetter> = p.getters.iter().collect();
    let mut complete = depth < 6;
    for parent in &p.extends {
        match model.projection(parent) {
            Some(pp) if pp.kind == "interface" && depth < 6 => {
                let (more, ok) = getters(model, pp, depth + 1);
                out.extend(more);
                complete &= ok;
            }
            _ => complete = false,
        }
    }
    (out, complete)
}

/// Compare one method's query with the projection it returns. `None` when there is nothing to
/// compare: no `@Query`, an entity returned, a type the project does not have, a query that cannot be
/// read column by column.
pub fn audit_method(model: &JpaModel, source: &str, m: &RepoMethod) -> Option<Audit> {
    let q = m.query.as_ref()?;
    if m.modifying {
        return None;
    }
    let element = element_type(&m.return_type);
    if model.entity(&element).is_some() {
        return None;
    }
    let p = model.projection(&element)?;
    let method_end = m.offset + m.name.len();
    let mut audit = Audit { method: m.name.clone(), projection: p.simple.clone(), native: q.native, rows: Vec::new() };

    // A class cannot be built from a native result. (A JPQL query reaches a class through
    // `select new …`, which is a different check.)
    if p.kind != "interface" {
        if q.native {
            audit.rows.push(Row {
                getter: String::new(),
                property: String::new(),
                getter_type: p.simple.clone(),
                column: String::new(),
                column_type: String::new(),
                level: Level::Warning,
                code: "jpa.native-class-projection",
                message: format!(
                    "`{}` is a {}: Spring Data usually cannot build a class from a native query result. Return an interface projection and convert it.",
                    p.simple, p.kind
                ),
                start: m.offset,
                end: method_end,
                fix: None,
            });
            return Some(audit);
        }
        return None;
    }

    let columns = shape(model, &q.text).ok()?.columns;
    let (all, complete) = getters(model, p, 0);
    let escape = !in_text_block(source, q.start);
    let mut read = vec![false; columns.len()];

    for g in all.iter().filter(|g| !g.open) {
        let exact = columns.iter().position(|c| c.name == g.property);
        let loose = || columns.iter().position(|c| c.name.eq_ignore_ascii_case(&g.property));
        let at_method = (m.offset, method_end);
        let mut row = Row {
            getter: g.method.clone(),
            property: g.property.clone(),
            getter_type: g.type_text.clone(),
            column: String::new(),
            column_type: String::new(),
            level: Level::Ok,
            code: "",
            message: "maps".to_string(),
            start: at_method.0,
            end: at_method.1,
            fix: None,
        };
        match exact.or_else(loose) {
            None => {
                row.level = Level::Warning;
                row.code = "jpa.projection-missing-column";
                row.message = format!(
                    "`{}()` has no column `{}` in the query — it always returns null.",
                    g.method, g.property
                );
            }
            Some(i) => {
                read[i] = true;
                let c = &columns[i];
                row.column = c.name.clone();
                if c.type_text != "Object" {
                    row.column_type = c.type_text.clone();
                }
                let site = alias_site(&q.text, &c.name);
                if let Some(s) = &site {
                    row.start = q.start + s.start;
                    row.end = q.start + s.end;
                }
                if exact.is_none() {
                    row.level = Level::Warning;
                    row.code = "jpa.projection-case";
                    row.message = format!(
                        "The query calls this column `{}` but `{}()` reads `{}`: names are matched exactly, so it returns null.",
                        c.name, g.method, g.property
                    );
                    row.fix = site.map(|s| rename_fix(q, &s, &g.property, q.native, escape));
                } else if q.native && !quoted(&q.text, &c.name) && c.name.chars().any(char::is_uppercase) {
                    row.level = Level::Info;
                    row.code = "jpa.projection-alias-folded";
                    row.message = format!(
                        "`{}` is an unquoted alias in native SQL: PostgreSQL returns it as `{}` (Oracle and H2 in upper case), which `{}()` would not match. Quote it to keep the spelling.",
                        c.name,
                        c.name.to_lowercase(),
                        g.method
                    );
                    row.fix = site.map(|s| rename_fix(q, &s, &g.property, true, escape));
                }
                if let (Some(a), Some(b)) = (family(&g.type_text), family(&c.type_text)) {
                    if a != b && row.level == Level::Ok {
                        row.level = Level::Warning;
                        row.code = "jpa.projection-type";
                        row.message = format!(
                            "`{}()` returns {} but the column is {} ({a} read as {b}).",
                            g.method,
                            simple_name(&strip_generics(&g.type_text)),
                            c.type_text
                        );
                    }
                }
            }
        }
        audit.rows.push(row);
    }

    // The other way round: a column nobody reads. Only said when every getter could be seen.
    if complete {
        for (_, c) in columns.iter().enumerate().filter(|(i, _)| !read[*i]) {
            let site = alias_site(&q.text, &c.name);
            audit.rows.push(Row {
                getter: String::new(),
                property: c.name.clone(),
                getter_type: String::new(),
                column: c.name.clone(),
                column_type: if c.type_text == "Object" { String::new() } else { c.type_text.clone() },
                level: Level::Info,
                code: "jpa.projection-unused-column",
                message: format!("`{}` is selected but no getter of `{}` reads it.", c.name, p.simple),
                start: site.as_ref().map_or(m.offset, |s| q.start + s.start),
                end: site.as_ref().map_or(method_end, |s| q.start + s.end),
                fix: None,
            });
        }
    }
    Some(audit)
}

// ── Types ───────────────────────────────────────────────────────────────────────────────

/// The family a Java type belongs to, for the types where "a number read as text" is meaningful. A
/// type outside the table has no family and is never compared.
pub(crate) fn family(type_text: &str) -> Option<&'static str> {
    match simple_name(&strip_generics(type_text)).trim() {
        "byte" | "short" | "int" | "long" | "float" | "double" | "Byte" | "Short" | "Integer" | "Long" | "Float"
        | "Double" | "BigDecimal" | "BigInteger" | "Number" => Some("a number"),
        "String" | "char" | "Character" | "CharSequence" => Some("text"),
        "boolean" | "Boolean" => Some("a boolean"),
        "LocalDate" | "LocalDateTime" | "LocalTime" | "Instant" | "OffsetDateTime" | "ZonedDateTime" | "Date"
        | "Timestamp" | "Calendar" => Some("a date"),
        "UUID" => Some("a uuid"),
        _ => None,
    }
}

// ── Finding a name in the query text ────────────────────────────────────────────────────

/// Where one select item's name is written in the query, and whether it is an `as` alias or the bare
/// last step of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Site {
    start: usize,
    end: usize,
    as_alias: bool,
}

/// The byte index of the top-level `from` of the first select — the end of the select list.
pub fn select_end(text: &str) -> usize {
    let b = text.as_bytes();
    let (mut depth, mut i) = (0usize, 0usize);
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';
    while i < b.len() {
        match b[i] {
            b'\'' => {
                i += 1;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
            }
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ if depth == 0
                && text.is_char_boundary(i)
                && text[i..].len() >= 4
                && text[i..i + 4].eq_ignore_ascii_case("from")
                && (i == 0 || !word(b[i - 1]))
                && b.get(i + 4).map_or(true, |c| !word(*c)) =>
            {
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    text.len()
}

/// The one place `name` is written as the end of a select item, or `None` when there is not exactly
/// one — a name that is also an argument of a function elsewhere in the list is not guessed at.
fn alias_site(text: &str, name: &str) -> Option<Site> {
    if name.is_empty() {
        return None;
    }
    let head = &text[..select_end(text)];
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let hits: Vec<usize> = head
        .match_indices(name)
        .map(|(i, _)| i)
        .filter(|&i| {
            let before = head[..i].chars().next_back();
            let after = head[i + name.len()..].chars().next();
            let end_of_item = head[i + name.len()..].trim_start().chars().next().map_or(true, |c| c == ',');
            !before.is_some_and(word) && !after.is_some_and(word) && end_of_item
        })
        .collect();
    let [start] = hits[..] else { return None };
    let before = head[..start].trim_end();
    let as_alias = before.len() >= 2
        && before[before.len() - 2..].eq_ignore_ascii_case("as")
        && before[..before.len() - 2].chars().next_back().map_or(true, |c| c.is_whitespace() || c == ')');
    Some(Site { start, end: start + name.len(), as_alias })
}

/// Whether `name` is written quoted somewhere in the query.
fn quoted(text: &str, name: &str) -> bool {
    text.contains(&format!("\"{name}\"")) || text.contains(&format!("\\\"{name}\\\"")) || text.contains(&format!("`{name}`"))
}

/// Whether the literal starting at `at` is a text block — which needs no escaped quote.
fn in_text_block(source: &str, at: usize) -> bool {
    source.get(..at).is_some_and(|s| s.trim_end().ends_with("\"\"\""))
}

/// Re-spell the select item at `site` as `property`, quoted when `quote` (so a database that folds
/// unquoted names keeps the spelling). `escape` is true inside an ordinary string literal, where a quote
/// has to be written `\"`.
fn rename_fix(q: &QueryDef, site: &Site, property: &str, quote: bool, escape: bool) -> Fix {
    let spelled = match (quote, escape) {
        (false, _) => property.to_string(),
        (true, true) => format!("\\\"{property}\\\""),
        (true, false) => format!("\"{property}\""),
    };
    let (start, end) = (q.start + site.start, q.start + site.end);
    let label = if quote { format!("Spell the column as \"{property}\"") } else { format!("Rename the column to {property}") };
    let edit = if site.as_alias {
        Edit { start, end, text: spelled }
    } else {
        // A bare column: it has no alias to re-spell, so it is given the one it never had.
        Edit { start: end, end, text: format!(" as {spelled}") }
    };
    Fix { label, edits: vec![edit] }
}

/// The edits that spell each `(column, property)` of a query's select list as the property — what
/// "rewrite the aliases to match" does. Offsets are in the text the query is embedded in, starting at
/// `start` (the offset of its literal's contents; 0 for a bare query). `native` quotes a name with
/// capitals so the database does not fold it. A column whose name cannot be found exactly once in the
/// select list is left out rather than guessed at (the rule of this module).
pub fn rename_edits(text: &str, start: usize, native: bool, escape: bool, renames: &[(String, String)]) -> Vec<Edit> {
    let q = QueryDef { text: text.to_string(), start, end: start + text.len(), native, ..QueryDef::default() };
    let mut edits: Vec<Edit> = renames
        .iter()
        .filter(|(column, property)| column != property)
        .filter_map(|(column, property)| {
            let site = alias_site(text, column)?;
            let quote = native && property.chars().any(char::is_uppercase);
            rename_fix(&q, &site, property, quote, escape).edits.into_iter().next()
        })
        .collect();
    edits.sort_by_key(|e| e.start);
    edits
}

/// The query text with `edits` (made by [`rename_edits`] with `start` 0) applied.
pub fn apply_rename_edits(text: &str, edits: &[Edit]) -> String {
    let mut out = text.to_string();
    for e in edits.iter().rev() {
        if e.start <= e.end && e.end <= out.len() && out.is_char_boundary(e.start) && out.is_char_boundary(e.end) {
            out.replace_range(e.start..e.end, &e.text);
        }
    }
    out
}

/// Whether the literal whose contents start at `at` of `source` is an ordinary string (a quote inside
/// it is written `\"`) rather than a text block.
pub fn literal_needs_escapes(source: &str, at: usize) -> bool {
    !in_text_block(source, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::JavaUnit;
    use crate::model::{Entity, EntityField};

    const IMPORTS: &str = "import jakarta.persistence.*; import org.springframework.data.jpa.repository.*;";

    fn entity() -> Entity {
        let f = |name: &str, ty: &str| EntityField { name: name.into(), type_text: ty.into(), ..EntityField::default() };
        Entity {
            fqcn: "p.Lega".into(),
            simple: "Lega".into(),
            entity_name: "Lega".into(),
            table: "lega".into(),
            kind: "entity".into(),
            fields: vec![f("id", "Long"), f("codiUvalente", "String"), f("createdAt", "LocalDateTime"), f("total", "java.math.BigDecimal"), f("note", "String")],
            ..Entity::default()
        }
    }

    fn model_with(projection_src: &str) -> JpaModel {
        let text = format!("package p;\n{projection_src}");
        let unit = JavaUnit { facts: scan_java("/p/View.java", &text).unwrap(), text };
        let wanted = ["View".to_string()].into_iter().collect();
        JpaModel { entities: vec![entity()], projections: crate::index::projections(&[unit], &wanted), ..JpaModel::default() }
    }

    fn repo(method: &str) -> String {
        format!("package p;{IMPORTS}\npublic interface R extends JpaRepository<Lega, Long> {{\n  {method}\n}}\n")
    }

    fn run(model: &JpaModel, method: &str) -> Vec<Audit> {
        audits(model, "/p/R.java", &repo(method))
    }

    #[test]
    fn a_getter_with_no_column_is_reported_on_the_method() {
        let m = model_with("interface View { Long getId(); String getMissing(); }");
        let a = run(&m, "@Query(\"select l.id as id from Lega l\") java.util.List<View> rows();");
        let f: Vec<_> = a[0].findings().collect();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].code, "jpa.projection-missing-column");
        assert_eq!(f[0].property, "missing");
    }

    #[test]
    fn a_column_spelled_with_other_capitals_is_a_mismatch_with_a_fix() {
        let m = model_with("interface View { String getCodiUvalente(); }");
        let src = repo("@Query(value = \"select x.codiuvalente from lega x\", nativeQuery = true) java.util.List<View> rows();");
        let a = audits(&m, "/p/R.java", &src);
        let f = a[0].findings().next().unwrap();
        assert_eq!(f.code, "jpa.projection-case");
        let fix = f.fix.as_ref().expect("a bare column is given the alias it never had");
        assert_eq!(fix.edits[0].text, " as \\\"codiUvalente\\\"", "quoted, and escaped inside a Java string");
        assert_eq!(&src[f.start..f.end], "codiuvalente");
    }

    #[test]
    fn a_written_alias_is_respelled_in_place() {
        let m = model_with("interface View { Long getId(); LocalDateTime getCreatedAt(); }");
        let src = repo("@Query(value = \"select x.id as id, x.created_at as createdat from lega x\", nativeQuery = true) java.util.List<View> rows();");
        let a = audits(&m, "/p/R.java", &src);
        let f = a[0].findings().next().unwrap();
        assert_eq!(f.code, "jpa.projection-case");
        let e = &f.fix.as_ref().unwrap().edits[0];
        assert_eq!(&src[e.start..e.end], "createdat", "the alias itself is replaced");
    }

    #[test]
    fn jpql_is_renamed_without_quotes() {
        let m = model_with("interface View { Long getId(); String getCodiUvalente(); }");
        let src = repo("@Query(\"select l.id as id, l.codiUvalente as codiuvalente from Lega l\") java.util.List<View> rows();");
        let f = audits(&m, "/p/R.java", &src)[0].findings().next().unwrap().clone();
        assert_eq!(f.fix.unwrap().edits[0].text, "codiUvalente");
    }

    #[test]
    fn an_unquoted_native_alias_with_capitals_is_only_a_note() {
        let m = model_with("interface View { LocalDateTime getCreatedAt(); }");
        let a = run(&m, "@Query(value = \"select x.created_at as createdAt from lega x\", nativeQuery = true) java.util.List<View> rows();");
        let f = a[0].findings().next().unwrap();
        assert_eq!(f.level, Level::Info, "whether it bites depends on the database, which is not known");
        assert_eq!(f.code, "jpa.projection-alias-folded");
    }

    #[test]
    fn a_number_read_as_text_is_flagged_but_a_wider_number_is_not() {
        let m = model_with("interface View { String getTotal(); Long getId(); }");
        let a = run(&m, "@Query(\"select l.total as total, l.id as id from Lega l\") java.util.List<View> rows();");
        let codes: Vec<_> = a[0].findings().map(|r| (r.property.clone(), r.code)).collect();
        assert_eq!(codes, [("total".to_string(), "jpa.projection-type")]);
        // BigDecimal column behind a Long getter: Spring converts it, so it is left alone.
        let m = model_with("interface View { Long getTotal(); }");
        assert_eq!(run(&m, "@Query(\"select l.total as total from Lega l\") java.util.List<View> rows();")[0].findings().count(), 0);
    }

    #[test]
    fn a_column_nobody_reads_is_an_info_row() {
        let m = model_with("interface View { Long getId(); }");
        let a = run(&m, "@Query(\"select l.id as id, l.note as note from Lega l\") java.util.List<View> rows();");
        let f = a[0].findings().next().unwrap();
        assert_eq!((f.level, f.code, f.column.as_str()), (Level::Info, "jpa.projection-unused-column", "note"));
    }

    #[test]
    fn an_open_getter_is_computed_and_never_compared() {
        let m = model_with("interface View { Long getId(); @Value(\"#{target.id + 1}\") Long getNext(); }");
        let a = run(&m, "@Query(\"select l.id as id from Lega l\") java.util.List<View> rows();");
        assert_eq!(a[0].findings().count(), 0);
    }

    #[test]
    fn a_class_returned_from_a_native_query_is_flagged_and_from_jpql_is_not() {
        let m = model_with("class View { Long id; }");
        let a = run(&m, "@Query(value = \"select x.id as id from lega x\", nativeQuery = true) java.util.List<View> rows();");
        assert_eq!(a[0].findings().next().unwrap().code, "jpa.native-class-projection");
        assert!(run(&m, "@Query(\"select new p.View(l.id) from Lega l\") java.util.List<View> rows();").is_empty());
    }

    /// The rule of the crate: not sure, say nothing.
    #[test]
    fn what_cannot_be_read_column_by_column_is_left_alone() {
        let m = model_with("interface View { Long getId(); String getMissing(); }");
        assert!(run(&m, "@Query(value = \"select * from lega\", nativeQuery = true) java.util.List<View> rows();").is_empty());
        assert!(run(&m, "java.util.List<View> findByTotal(java.math.BigDecimal t);").is_empty(), "a derived method has no select list");
        assert!(run(&m, "@Query(\"select l from Lega l\") java.util.List<Lega> all();").is_empty(), "an entity is not a projection");
    }

    #[test]
    fn an_interface_extending_an_unknown_parent_is_not_told_its_columns_are_unused() {
        let m = model_with("interface View extends Elsewhere { Long getId(); }");
        let a = run(&m, "@Query(\"select l.id as id, l.note as note from Lega l\") java.util.List<View> rows();");
        assert_eq!(a[0].findings().count(), 0, "`note` may be read by a getter that was not seen");
    }

    #[test]
    fn the_element_of_a_wrapper_is_the_projection() {
        let m = model_with("interface View { String getMissing(); }");
        for ret in ["Page<View>", "java.util.Optional<View>", "Slice<View>", "View"] {
            let a = run(&m, &format!("@Query(\"select l.id as id from Lega l\") {ret} rows();"));
            let warnings = a[0].findings().filter(|r| r.level == Level::Warning).count();
            assert_eq!(warnings, 1, "{ret}");
        }
    }
}
