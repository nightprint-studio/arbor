//! [`FoldRegion`] — where an editor may collapse a SQL buffer, **read from the real parse tree**.
//!
//! The editor used to have nothing to fold with: SQL highlights through a stream mode, which carries
//! no structure, and a regular expression over the text cannot tell an `END` that closes a block from
//! one inside a string, a comment or a dollar-quoted body. The parser can, so the question is asked of
//! it, once per buffer, and the answer is a list of byte ranges the editor turns into folds.
//!
//! ## What a region is
//!
//! `start..end` is the text that **disappears** when the fold is closed; what is left on screen is the
//! header line, the placeholder, and whatever follows `end`. The ranges are chosen so that what stays
//! visible is the part that names the thing:
//!
//! * a routine, trigger, view, package, table, index or type keeps its whole header (the signature of a
//!   function, the `CREATE VIEW v AS` line) and hides the body;
//! * a `$$ … $$` body keeps its closing tag, a subquery or CTE keeps its closing parenthesis, and the
//!   statement's `;` is never inside a region — so a collapsed block still reads as a complete
//!   statement.
//!
//! [`FoldRegion::label`] is what the placeholder says about the hidden text: a verbatim, whitespace
//! collapsed, truncated excerpt (`select a, b from t`), never a paraphrase. Where the text that would
//! be quoted is already on the visible header line the label is left empty rather than repeated.
//!
//! ## What does not fold
//!
//! Anything the parser flagged as erroneous: a half-typed `CREATE FUNCTION … AS $$ BEGIN` has no
//! trustworthy end, and folding up to a guess would hide code the author is still writing. Regions
//! that do not span a line break (nothing to hide) are dropped as well, and when two regions would
//! put their arrow on the same line only the outermost is kept — the gutter has one arrow per line.

use serde::Serialize;
use tree_sitter::Node;

use crate::parser::SqlParser;

/// What a region is, for the placeholder's wording and for telling the settings apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FoldKind {
    /// A function or procedure body, standalone or declared inside a package or block.
    Routine,
    Trigger,
    /// A view or materialized view (and the query of a `CREATE TABLE … AS`).
    View,
    Table,
    Index,
    /// An Oracle package specification or body.
    Package,
    Type,
    /// `[DECLARE …] BEGIN … END`.
    Block,
    /// PostgreSQL `DO $$ … $$`.
    DoBlock,
    /// A parenthesised query. Only produced when [`FoldOptions::nested_queries`] is set.
    Subquery,
    /// The body of a `WITH x AS ( … )`. Only produced when [`FoldOptions::nested_queries`] is set.
    Cte,
}

/// What to fold beyond the object definitions and blocks.
#[derive(Debug, Clone, Copy, Default)]
pub struct FoldOptions {
    /// Also fold multi-line parenthesised subqueries and CTE bodies. Off by default: a query with
    /// several of them turns into a staircase of arrows, which is noise unless asked for.
    pub nested_queries: bool,
}

/// One collapsible region, in **byte** offsets of the parsed text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoldRegion {
    /// First hidden byte — the end of the header line (or just after the `(` of a subquery).
    pub start: usize,
    /// One past the last hidden byte.
    pub end: usize,
    pub kind: FoldKind,
    /// What the placeholder says about the hidden text; empty when there is nothing to add.
    pub label: String,
    /// How many line breaks the fold hides.
    pub lines: usize,
}

/// How long a label may get before it is cut, in characters. The placeholder sits on a line that also
/// holds a header, so it has to stay short.
const LABEL_MAX: usize = 70;
/// How many names a label lists before it says `…`.
const NAMES_MAX: usize = 4;
/// A tree deeper than this is not walked further: a pathological input must not overflow the stack.
const DEPTH_MAX: usize = 200;

impl SqlParser {
    /// The collapsible regions of `source`, sorted by start, at most one per line.
    ///
    /// Never fails: a buffer the grammar cannot read yields an empty list.
    pub fn folds(&mut self, source: &str, options: FoldOptions) -> Vec<FoldRegion> {
        let Some(tree) = self.tree_of(source) else { return Vec::new() };
        let mut comments = Vec::new();
        collect_comments(tree.root_node(), &mut comments, 0);
        let mut walker = Walker { src: source, comments, options, out: Vec::new() };
        walker.visit(tree.root_node(), 0);
        walker.finish()
    }
}

/// Convenience for a caller with a single buffer; prefer [`SqlParser::folds`] in a loop.
pub fn folds(source: &str, options: FoldOptions) -> Vec<FoldRegion> {
    SqlParser::new().folds(source, options)
}

fn collect_comments(node: Node, out: &mut Vec<(usize, usize)>, depth: usize) {
    if depth > DEPTH_MAX {
        return;
    }
    if matches!(node.kind(), "line_comment" | "block_comment") {
        out.push((node.start_byte(), node.end_byte()));
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, out, depth + 1);
    }
}

struct Walker<'a> {
    src: &'a str,
    /// Byte ranges of every comment, in source order — excised from labels.
    comments: Vec<(usize, usize)>,
    options: FoldOptions,
    out: Vec<FoldRegion>,
}

impl<'a> Walker<'a> {
    fn visit(&mut self, node: Node, depth: usize) {
        if depth > DEPTH_MAX || node.kind() == "ERROR" {
            return;
        }
        // A node with an error inside is not folded — but its healthy children still may be.
        let sound = !node.has_error() && !node.is_missing();
        if sound {
            self.fold_node(node);
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        for child in children {
            self.visit(child, depth + 1);
        }
    }

    fn fold_node(&mut self, node: Node) {
        match node.kind() {
            "create_function_statement" | "create_procedure_statement" => self.routine(node),
            "nested_routine_declaration" => self.nested_routine(node),
            "create_trigger_statement" => self.trigger(node),
            "create_view_statement" | "create_materialized_view_statement" => self.query_owner(node, FoldKind::View),
            "create_table_statement" => self.table(node),
            "create_index_statement" => self.index(node),
            "create_package_statement" | "create_package_body_statement" => self.package(node),
            "create_type_statement" => self.type_decl(node),
            "plsql_block" => self.block(node),
            "plsql_body" if node.parent().is_some_and(|p| p.kind() == "plsql_routine_body") => {
                self.push(FoldKind::Block, line_end(self.src, node.start_byte()), node.end_byte(), String::new());
            }
            "do_statement" => self.do_block(node),
            "subquery" if self.options.nested_queries => self.subquery(node),
            "common_table_expression" if self.options.nested_queries => self.cte(node),
            _ => {}
        }
    }

    // ── object definitions ──────────────────────────────────────────────────

    /// `CREATE FUNCTION … AS $$ … $$` / `IS … BEGIN … END`: the signature stays, the body goes.
    fn routine(&mut self, node: Node) {
        let Some(body) = find_child(node, "routine_body") else { return };
        let Some(keyword) = body.child(0) else { return };
        let from = line_end(self.src, keyword.end_byte());
        if let Some(to) = self.routine_body_end(body) {
            self.push(FoldKind::Routine, from, to, String::new());
        }
    }

    /// Where the hidden part of a routine body stops: before the closing `$$`/quote, or at the end of
    /// a PL/SQL body.
    fn routine_body_end(&self, routine_body: Node) -> Option<usize> {
        let inner = routine_body.child_by_field_name("body")?;
        match inner.kind() {
            "dollar_quoted_string" => dollar_close(self.src, inner),
            "string_literal" => Some(inner.end_byte().saturating_sub(1)),
            _ => Some(inner.end_byte()),
        }
    }

    /// A routine declared in a package or block: `PROCEDURE p(...) IS … BEGIN … END;`.
    fn nested_routine(&mut self, node: Node) {
        let Some(body) = find_child(node, "plsql_routine_body") else { return };
        let Some(before) = prev_token(body) else { return };
        let from = line_end(self.src, before.end_byte());
        self.push(FoldKind::Routine, from, body.end_byte(), String::new());
    }

    fn trigger(&mut self, node: Node) {
        let Some(body) = node.child_by_field_name("body") else { return };
        let Some(before) = prev_token(body) else { return };
        let from = line_end(self.src, before.end_byte());
        let label = if body.kind() == "plsql_block" { self.dml_label(body, from) } else { String::new() };
        self.push(FoldKind::Trigger, from, body.end_byte(), label);
    }

    /// A view, a materialized view or `CREATE TABLE … AS`: the header stays, the query goes.
    fn query_owner(&mut self, node: Node, kind: FoldKind) {
        let Some(query) = node.child_by_field_name("query") else { return };
        let Some(before) = prev_token(query) else { return };
        let from = line_end(self.src, before.end_byte());
        let label = if query.start_byte() >= from { self.query_label(query) } else { String::new() };
        self.push(kind, from, query.end_byte(), label);
    }

    fn table(&mut self, node: Node) {
        if node.child_by_field_name("query").is_some() {
            return self.query_owner(node, FoldKind::View);
        }
        let Some((open, close)) = paren_pair(node) else { return };
        let from = line_end(self.src, open.end_byte());
        let mut cursor = node.walk();
        let names: Vec<String> = node
            .named_children(&mut cursor)
            .filter(|c| c.kind() == "column_definition" && c.start_byte() >= from)
            .filter_map(|c| c.child_by_field_name("name"))
            .map(|n| self.text(n))
            .collect();
        self.push(FoldKind::Table, from, close.start_byte(), names_label(&names));
    }

    fn index(&mut self, node: Node) {
        let Some((open, close)) = paren_pair(node) else { return };
        let from = line_end(self.src, open.end_byte());
        let label = self.excerpt(from, close.start_byte());
        self.push(FoldKind::Index, from, close.start_byte(), label);
    }

    /// An Oracle package: the label lists the routines it declares.
    fn package(&mut self, node: Node) {
        let mut cursor = node.walk();
        let opener = node
            .children(&mut cursor)
            .find(|c| !c.is_named() && matches!(self.text(*c).to_ascii_lowercase().as_str(), "is" | "as"));
        let Some(opener) = opener else { return };
        let from = line_end(self.src, opener.end_byte());
        let mut cursor = node.walk();
        let names: Vec<String> = node
            .named_children(&mut cursor)
            .filter(|c| c.kind() == "nested_routine_declaration" && c.start_byte() >= from)
            .filter_map(|c| c.child_by_field_name("name"))
            .map(|n| self.text(n))
            .collect();
        self.push(FoldKind::Package, from, node.end_byte(), names_label(&names));
    }

    fn type_decl(&mut self, node: Node) {
        let Some(name) = node.child_by_field_name("name") else { return };
        let from = line_end(self.src, name.end_byte());
        let label = self.excerpt(from, node.end_byte());
        self.push(FoldKind::Type, from, node.end_byte(), label);
    }

    // ── blocks ──────────────────────────────────────────────────────────────

    /// `[DECLARE …] BEGIN … END`. A trigger's own block belongs to the trigger's fold.
    fn block(&mut self, node: Node) {
        if node.parent().is_some_and(|p| p.kind() == "create_trigger_statement") {
            return;
        }
        let from = line_end(self.src, node.start_byte());
        let label = self.dml_label(node, from);
        self.push(FoldKind::Block, from, node.end_byte(), label);
    }

    /// `DO $$ … $$`: the closing tag stays so the statement still reads as closed. The body is a string
    /// to this grammar, so there is nothing structural to say about it.
    fn do_block(&mut self, node: Node) {
        let Some(body) = node.child_by_field_name("body") else { return };
        if body.kind() != "dollar_quoted_string" {
            return;
        }
        let Some(to) = dollar_close(self.src, body) else { return };
        self.push(FoldKind::DoBlock, line_end(self.src, body.start_byte()), to, String::new());
    }

    // ── nested queries (opt-in) ─────────────────────────────────────────────

    /// `( select … )`: everything between the parentheses; both stay.
    fn subquery(&mut self, node: Node) {
        let Some((open, close)) = paren_pair(node) else { return };
        let Some(query) = node.named_child(0).filter(|q| q.kind() == "select_statement") else { return };
        self.push(FoldKind::Subquery, open.end_byte(), close.start_byte(), self.query_label(query));
    }

    /// `name AS ( query )`: the parentheses stay, with `name AS (` in front of the placeholder.
    fn cte(&mut self, node: Node) {
        let Some(query) = node.child_by_field_name("query") else { return };
        let Some((open, close)) = paren_pair(node) else { return };
        self.push(FoldKind::Cte, open.end_byte(), close.start_byte(), self.query_label(query));
    }

    // ── labels ──────────────────────────────────────────────────────────────

    /// A query in one line: `select a, b from t`, with `with …` / the set operator when they exist.
    ///
    /// The head of the statement is quoted as written (`select distinct …` stays `distinct`); only the
    /// middle is left out, and the placeholder's `⋯` says so.
    fn query_label(&self, query: Node) -> String {
        if query.kind() != "select_statement" {
            return self.excerpt(query.start_byte(), query.end_byte());
        }
        let Some(core) = main_core(query) else {
            return self.excerpt(query.start_byte(), query.end_byte());
        };
        let head_end = core.child_by_field_name("list").map_or(core.end_byte(), |l| l.end_byte());
        let mut label = String::new();
        if find_child(query, "with_clause").is_some() {
            label.push_str("with … ");
        }
        label.push_str(&self.excerpt(core.start_byte(), head_end));
        if let Some(name) = find_child(core, "from_clause").and_then(first_table_name) {
            label.push_str(" from ");
            label.push_str(&self.text(name));
        }
        if let Some(set) = find_child(query, "set_operation") {
            // `union all` is two nodes under one field, so the operator is the span from the first to the last.
            let mut cursor = set.walk();
            let words: Vec<Node> = set.children_by_field_name("operator", &mut cursor).collect();
            if let (Some(first), Some(last)) = (words.first(), words.last()) {
                label.push(' ');
                label.push_str(&self.excerpt(first.start_byte(), last.end_byte()));
                label.push_str(" …");
            }
        }
        truncate(&label, LABEL_MAX)
    }

    /// `insert into T`, `update T`, `delete from T`, `merge into T` — the first DML a block performs,
    /// which is what a block is *about* in an upgrade script. Empty when it would repeat the header.
    fn dml_label(&self, block: Node, from: usize) -> String {
        let Some(dml) = first_of_kinds(block, &["insert_statement", "update_statement", "delete_statement", "merge_statement"]) else {
            return String::new();
        };
        let target = dml.child_by_field_name("table").or_else(|| dml.child_by_field_name("target"));
        let Some(target) = target else { return String::new() };
        if dml.start_byte() < from {
            return String::new();
        }
        truncate(&self.excerpt(dml.start_byte(), target.end_byte()), LABEL_MAX)
    }

    // ── plumbing ────────────────────────────────────────────────────────────

    fn text(&self, node: Node) -> String {
        self.src.get(node.start_byte()..node.end_byte()).unwrap_or("").to_string()
    }

    /// The text of `start..end` on one line, without comments, truncated.
    fn excerpt(&self, start: usize, end: usize) -> String {
        truncate(&collapse(self.src, start, end, &self.comments), LABEL_MAX)
    }

    fn push(&mut self, kind: FoldKind, start: usize, end: usize, label: String) {
        let Some(hidden) = self.src.get(start..end) else { return };
        let lines = hidden.bytes().filter(|b| *b == b'\n').count();
        if lines == 0 {
            return;
        }
        self.out.push(FoldRegion { start, end, kind, label, lines });
    }

    /// Sorted by start, one region per line (the outermost, which was pushed first, wins).
    fn finish(self) -> Vec<FoldRegion> {
        // Line of a byte offset by binary search over the newline positions, built once: counting
        // from the start per region would be quadratic on a large script.
        let breaks: Vec<usize> = self.src.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i).collect();
        let mut seen = std::collections::HashSet::new();
        let mut kept: Vec<FoldRegion> = Vec::new();
        for region in self.out {
            let line = breaks.partition_point(|&at| at < region.start);
            if seen.insert(line) {
                kept.push(region);
            }
        }
        kept.sort_by_key(|r| r.start);
        kept
    }
}

// ── free helpers ────────────────────────────────────────────────────────────

/// The end of the line `pos` is on, before its `\r\n`/`\n`.
fn line_end(src: &str, pos: usize) -> usize {
    let rest = src.get(pos..).unwrap_or("");
    match rest.find('\n') {
        Some(i) => {
            let end = pos + i;
            if end > pos && src.as_bytes()[end - 1] == b'\r' { end - 1 } else { end }
        }
        None => src.len(),
    }
}

/// The previous sibling that is a real token, skipping comments.
fn prev_token(node: Node) -> Option<Node> {
    let mut prev = node.prev_sibling();
    while let Some(p) = prev {
        if !matches!(p.kind(), "line_comment" | "block_comment") {
            return Some(p);
        }
        prev = p.prev_sibling();
    }
    None
}

fn find_child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).find(|c| c.kind() == kind);
    found
}

/// The `select_core` the query is *about*: the leftmost arm of its set operation, never one inside
/// its `WITH` clause.
fn main_core<'t>(query: Node<'t>) -> Option<Node<'t>> {
    let mut cursor = query.walk();
    let children: Vec<Node> = query.children(&mut cursor).filter(|c| c.kind() != "with_clause").collect();
    for child in children {
        if child.kind() == "select_core" {
            return Some(child);
        }
        if let Some(found) = first_of_kinds(child, &["select_core"]) {
            return Some(found);
        }
    }
    None
}

/// The name of the first relation of a `FROM`, when that first item is a plain table — a derived
/// table first means there is no honest single name to quote.
fn first_table_name<'t>(from_clause: Node<'t>) -> Option<Node<'t>> {
    let mut item = from_clause.named_child(0)?;
    while item.kind() == "join_clause" {
        item = item.child_by_field_name("left").or_else(|| item.named_child(0))?;
    }
    (item.kind() == "table_reference").then(|| item.child_by_field_name("name")).flatten()
}

fn first_of_kinds<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if kinds.contains(&child.kind()) {
            return Some(child);
        }
        if let Some(found) = first_of_kinds(child, kinds) {
            return Some(found);
        }
    }
    None
}

/// The first `(` and last `)` that are direct children of `node`.
fn paren_pair(node: Node) -> Option<(Node, Node)> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let open = children.iter().find(|c| c.kind() == "(")?;
    let close = children.iter().rev().find(|c| c.kind() == ")")?;
    (open.end_byte() <= close.start_byte()).then_some((*open, *close))
}

/// Where the closing `$tag$` of a dollar-quoted string starts, or `None` when the literal is not
/// closed by the tag it opened with.
fn dollar_close(src: &str, string: Node) -> Option<usize> {
    let text = src.get(string.start_byte()..string.end_byte())?;
    let tag_len = text.get(1..)?.find('$')? + 2;
    let tag = text.get(..tag_len)?;
    (text.len() >= tag_len * 2 && text.ends_with(tag)).then(|| string.end_byte() - tag_len)
}

fn names_label(names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let mut shown = names.iter().take(NAMES_MAX).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > NAMES_MAX {
        shown.push_str(", …");
    }
    truncate(&shown, LABEL_MAX)
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}

/// `src[start..end]` with comments removed and every run of white space outside a string literal
/// reduced to one space. White space inside `'…'` is kept as written (only line breaks flatten), so
/// the excerpt never shows a literal other than the one in the file.
fn collapse(src: &str, start: usize, end: usize, comments: &[(usize, usize)]) -> String {
    let mut raw = String::new();
    let mut pos = start;
    for &(c_start, c_end) in comments {
        if c_end <= pos || c_start >= end {
            continue;
        }
        if c_start > pos {
            raw.push_str(src.get(pos..c_start).unwrap_or(""));
        }
        raw.push(' ');
        pos = c_end.min(end);
    }
    if pos < end {
        raw.push_str(src.get(pos..end).unwrap_or(""));
    }

    let mut out = String::with_capacity(raw.len());
    let mut in_string = false;
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch == '\'' {
            in_string = !in_string;
        }
        if ch.is_whitespace() && (!in_string || ch == '\n' || ch == '\r') {
            pending_space = true;
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(sql: &str) -> Vec<FoldRegion> {
        folds(sql, FoldOptions { nested_queries: true })
    }

    fn base(sql: &str) -> Vec<FoldRegion> {
        folds(sql, FoldOptions::default())
    }

    fn hidden<'s>(sql: &'s str, r: &FoldRegion) -> &'s str {
        &sql[r.start..r.end]
    }

    #[test]
    fn a_view_keeps_its_header_and_names_what_it_selects() {
        let sql = "CREATE VIEW v_ws AS\nselect a, b\nfrom tabella\nwhere x = 1;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, FoldKind::View);
        assert_eq!(r[0].label, "select a, b from tabella");
        assert_eq!(r[0].lines, 3);
        assert_eq!(hidden(sql, &r[0]), "\nselect a, b\nfrom tabella\nwhere x = 1");
        // the terminator is never inside a fold
        assert_eq!(&sql[r[0].end..], ";");
    }

    #[test]
    fn a_label_is_not_repeated_when_the_header_line_already_shows_it() {
        let sql = "CREATE VIEW v AS select a,\n b\nfrom t;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].label, "");
    }

    #[test]
    fn a_postgres_function_hides_its_body_but_not_the_closing_tag_or_language() {
        let sql = "CREATE OR REPLACE FUNCTION f(a int)\nRETURNS int AS $$\nBEGIN\n  RETURN a;\nEND;\n$$ LANGUAGE plpgsql;";
        let r = base(sql);
        let routine: Vec<_> = r.iter().filter(|f| f.kind == FoldKind::Routine).collect();
        assert_eq!(routine.len(), 1, "{r:?}");
        assert!(hidden(sql, routine[0]).starts_with("\nBEGIN"));
        assert_eq!(&sql[routine[0].end..], "$$ LANGUAGE plpgsql;");
        // the signature is outside the fold
        assert!(sql[..routine[0].start].contains("RETURNS int AS $$"));
    }

    #[test]
    fn end_inside_strings_and_comments_does_not_close_a_block() {
        let sql = "BEGIN\n  x := 'END;';\n  -- END;\n  /* END; */\n  y := 1;\nEND;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, FoldKind::Block);
        assert!(hidden(sql, &r[0]).ends_with("y := 1;\nEND"));
        assert_eq!(&sql[r[0].end..], ";");
    }

    #[test]
    fn a_do_block_keeps_its_closing_tag() {
        let sql = "DO $$\nBEGIN\n  PERFORM 1;\nEND\n$$ LANGUAGE plpgsql;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, FoldKind::DoBlock);
        assert_eq!(&sql[r[0].end..], "$$ LANGUAGE plpgsql;");
    }

    #[test]
    fn a_tagged_dollar_body_closes_with_its_own_tag() {
        let sql = "DO $body$\nBEGIN\n  RAISE NOTICE '$$ END';\nEND\n$body$;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(&sql[r[0].end..], "$body$;");
    }

    #[test]
    fn an_oracle_block_names_the_first_table_it_writes_to() {
        let sql = "DECLARE\n  n NUMBER;\nBEGIN\n  INSERT INTO ORDINI (A) VALUES (1);\n  n := 2;\nEND;\n/";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, FoldKind::Block);
        assert_eq!(r[0].label, "INSERT INTO ORDINI");
    }

    #[test]
    fn nested_blocks_fold_independently() {
        let sql = "BEGIN\n  NULL;\n  BEGIN\n    NULL;\n  END;\nEND;";
        let r = base(sql);
        assert_eq!(r.len(), 2, "{r:?}");
        assert!(r[0].start < r[1].start && r[1].end < r[0].end);
    }

    #[test]
    fn incomplete_text_does_not_fold() {
        assert!(base("CREATE FUNCTION f() RETURNS int AS $$\nBEGIN\n  RETURN 1;\n").is_empty());
        assert!(base("BEGIN\n  NULL;\n  NULL;\n").is_empty());
        assert!(base("CREATE VIEW v AS\nselect a from").is_empty());
    }

    #[test]
    fn one_line_statements_have_nothing_to_hide() {
        assert!(base("CREATE VIEW v AS select 1;").is_empty());
        assert!(base("BEGIN NULL; END;").is_empty());
        assert!(base("select 1;\nselect 2;").is_empty());
    }

    #[test]
    fn a_table_lists_its_first_columns() {
        let sql = "CREATE TABLE t (\n  id int,\n  nome text,\n  creato date\n);";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, FoldKind::Table);
        assert_eq!(r[0].label, "id, nome, creato");
        assert_eq!(&sql[r[0].end..], ");");
    }

    #[test]
    fn a_package_lists_the_routines_it_declares() {
        let sql = "CREATE OR REPLACE PACKAGE BODY pk AS\n  PROCEDURE a IS\n  BEGIN\n    NULL;\n  END;\n  PROCEDURE b IS\n  BEGIN\n    NULL;\n  END;\nEND pk;";
        let r = base(sql);
        let package = r.iter().find(|f| f.kind == FoldKind::Package).expect("package fold");
        assert_eq!(package.label, "a, b");
        assert_eq!(r.iter().filter(|f| f.kind == FoldKind::Routine).count(), 2, "{r:?}");
    }

    #[test]
    fn subqueries_and_ctes_fold_only_when_asked() {
        let sql = "select *\nfrom (\n  select a, b\n  from tabella\n) x;";
        assert!(base(sql).is_empty());
        let r = all(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].kind, FoldKind::Subquery);
        assert_eq!(r[0].label, "select a, b from tabella");
        // the closing parenthesis stays
        assert!(sql[r[0].end..].starts_with(") x"));

        let cte = "with x as (\n  select a\n  from t\n)\nselect * from x;";
        let r = all(cte);
        let c = r.iter().find(|f| f.kind == FoldKind::Cte).expect("cte fold");
        assert_eq!(c.label, "select a from t");
        assert!(cte[..c.start].ends_with("with x as ("));
    }

    #[test]
    fn a_query_label_keeps_distinct_and_the_set_operator() {
        let sql = "CREATE VIEW v AS\nselect distinct a\nfrom t\nunion all\nselect a from u;";
        let r = base(sql);
        assert_eq!(r[0].label, "select distinct a from t union all …");
    }

    #[test]
    fn comments_are_not_quoted_in_a_label() {
        let sql = "CREATE VIEW v AS\nselect a, -- il codice\n  b /* anche questo */\nfrom t;";
        let r = base(sql);
        assert_eq!(r[0].label, "select a, b from t");
    }

    #[test]
    fn a_long_label_is_cut_with_an_ellipsis() {
        let columns = (0..40).map(|i| format!("colonna_{i}")).collect::<Vec<_>>().join(", ");
        let sql = format!("CREATE VIEW v AS\nselect {columns}\nfrom t;");
        let r = base(&sql);
        assert!(r[0].label.ends_with('…'), "{}", r[0].label);
        assert!(r[0].label.chars().count() <= LABEL_MAX + 1);
    }

    #[test]
    fn offsets_are_bytes_of_the_text() {
        let sql = "-- però\nCREATE VIEW v AS\nselect 'à'\nfrom t;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(hidden(sql, &r[0]).contains("'à'"));
    }

    #[test]
    fn one_arrow_per_line_the_outermost_wins() {
        let sql = "select * from (select a from (select b\n  from t) y) x;";
        let r = all(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(hidden(sql, &r[0]).contains("select b"));
    }

    #[test]
    fn crlf_headers_end_before_the_carriage_return() {
        let sql = "CREATE VIEW v AS\r\nselect a\r\nfrom t;";
        let r = base(sql);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(&sql[..r[0].start], "CREATE VIEW v AS");
    }
}
