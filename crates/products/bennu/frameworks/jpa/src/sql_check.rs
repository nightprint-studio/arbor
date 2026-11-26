//! Mistakes in the text of a query — JPQL or native SQL — that the provider or the database rejects, and
//! that Java reads as one ordinary string.
//!
//! Read lexically and the same for both languages ([`crate::sql_lex`]): what is asked of the text is
//! where a comma, a parenthesis, a placeholder or a keyword is, and a string or a comment is never
//! looked into. What is certain is an error; what a database may accept and another refuses is a
//! warning. Nothing here knows the schema — which column exists is the database's answer, given by
//! Picus's check of native queries.
//!
//! - a **comma** the query cannot survive, and parentheses or a string that are never closed;
//! - **`:name` and `?1`** in one query, and positional numbers with a gap;
//! - an **entity name** written in the wrong case — HQL entity names are case-sensitive;
//! - an **aggregate beside a plain column** with no `group by`.
//!
//! A literal that is one piece of `"select " + x + " from t"` is not a query on its own, so the checks
//! that need the whole of one (the balance, the group by) leave it alone.

use bennu_proto::prelude::Diagnostic;

use crate::hql;
use crate::hql_check::stray_commas;
use crate::hql_sites;
use crate::mapping_fix::{Edit, Finding, FixFor};
use crate::model::{JpaModel, QueryDef};
use crate::sql_lex::{lex, Kind, Lexeme};

/// Every query mistake in the strings of `source`.
pub fn check(model: &JpaModel, source: &str) -> Vec<Diagnostic> {
    findings(model, source).into_iter().map(|f| f.diagnostic).collect()
}

/// The fixes for them.
pub fn fixes(model: &JpaModel, source: &str) -> Vec<FixFor> {
    findings(model, source)
        .into_iter()
        .flat_map(|f| {
            let (code, start, end) = (f.diagnostic.code.to_string(), f.diagnostic.start, f.diagnostic.end);
            f.fixes.into_iter().map(move |fix| FixFor { code: code.clone(), start, end, fix })
        })
        .collect()
}

/// Every query string of `source`: the ones passed to `createQuery(…)` and the like, and the
/// `@Query` of a repository's methods with their count queries — the two places a query is written
/// that [`hql_sites`] and the repository index each know only half of.
/// Where the field `field` of the entity `owner_fqcn` is written in the queries of `source` (offsets in
/// the file) — what renaming the field has to rewrite beyond the Java. See [`crate::query_nav::field_spans`].
pub fn field_rename_spans(model: &JpaModel, source: &str, owner_fqcn: &str, field: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> =
        queries(source).iter().flat_map(|q| crate::query_nav::field_spans(model, q, owner_fqcn, field)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn queries(source: &str) -> Vec<QueryDef> {
    let mut all = hql_sites::sites(source);
    if let Some(facts) = crate::scan::scan_java("/query.java", source) {
        let unit = crate::index::JavaUnit { facts, text: source.to_string() };
        for r in crate::index::repositories(std::slice::from_ref(&unit)) {
            for m in r.methods {
                let Some(q) = m.query else { continue };
                for one in std::iter::once(q.clone()).chain(q.count.map(|c| *c)) {
                    if !all.iter().any(|a| a.start == one.start) {
                        all.push(one);
                    }
                }
            }
        }
    }
    all
}

fn findings(model: &JpaModel, source: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    unknown_named_queries(model, source, &mut out);
    for q in queries(source) {
        let whole = !is_piece(source, &q);
        let at = |start: usize, end: usize| (q.start + start, q.start + end);

        for bad in stray_commas(&q.text) {
            let (s, e) = at(bad.start, bad.end);
            out.push(Finding::new(s, e, "error", "jpa.query-stray-comma", bad.message).fix("Remove the stray comma", vec![Edit::delete(s, e)]));
        }

        placeholders(&q, &mut out);

        let lexed = lex(&q.text);
        let before = out.len();
        if whole {
            balance(&q, &lexed.lexemes, lexed.unterminated, &mut out);
            if lexed.unterminated.is_none() {
                if let Some((s, e)) = missing_group_by(&lexed.lexemes) {
                    let (s, e) = at(s, e);
                    out.push(Finding::new(
                        s,
                        e,
                        "warning",
                        "jpa.query-missing-group-by",
                        "An aggregate is selected beside a column that is not aggregated and there is no `group by` — PostgreSQL, Oracle and SQL Server reject it \
                         (\"must appear in the GROUP BY clause\"). Group by the column, or aggregate it."
                            .to_string(),
                    ));
                }
            }
        }

        if !q.native {
            hql_line_comments(&q, &mut out);
            entity_case(model, &q, &lexed.lexemes, &mut out);
            // `select new Dto(…)`: the arguments against the constructors the class has.
            for bad in crate::hql_ctor::check(model, &q.text) {
                let (s, e) = at(bad.start, bad.end);
                out.push(Finding::new(s, e, bad.level, "jpa.constructor-mismatch", bad.message));
            }
        } else if whole && out.len() == before {
            // Native SQL that the lexical checks found nothing wrong with: ask the SQL grammar. Only when
            // they said nothing — what they found is the same mistake the parser would report, said better.
            if let Some((s, e, message)) = crate::native_syntax::first_error(&q.text) {
                let (s, e) = at(s, e);
                out.push(Finding::new(s, e, "warning", "jpa.native-syntax", message));
            }
        }
    }
    out
}

/// A `-- …` comment in an HQL / JPQL query: Hibernate's parser has no such comment and reads the words
/// after it as part of the query — see [`crate::hql_check::line_comments`]. The fix takes the comment out,
/// with its line when it is alone on it.
fn hql_line_comments(q: &QueryDef, out: &mut Vec<Finding>) {
    let text = &q.text;
    for (start, end) in crate::hql_check::line_comments(text) {
        let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
        let alone = text[line_start..start].trim().is_empty();
        // The whole line, newline included, when the comment is all there is on it.
        let (from, to) = if alone {
            (line_start, if text[end..].starts_with('\n') { end + 1 } else { end })
        } else {
            (text[..start].trim_end_matches([' ', '\t']).len(), end)
        };
        out.push(
            Finding::new(
                q.start + start,
                q.start + end,
                "error",
                "jpa.hql-line-comment",
                "HQL has no `--` comments: Hibernate's parser reads the dashes as two minus signs and the words after them as part of the query, \
                 and stops with \"missing ')'\" when the Spring context starts. Remove the comment (SQL is the language that has them)."
                    .to_string(),
            )
            .fix("Remove the comment", vec![Edit::delete(q.start + from, q.start + to)]),
        );
    }
}

/// A name given to `createNamedQuery`, `getNamedQuery` or `@Query(name = …)` that **no named query
/// carries** — a guaranteed failure the first time the line runs (`No query defined for that name`), and
/// nothing about it is visible until then.
///
/// Judged against every definition the project holds: `@NamedQuery` / `@NamedNativeQuery`, `orm.xml`,
/// the `<query>` / `<sql-query>` of a Hibernate mapping file, and `jpa-named-queries.properties`. A name
/// that is not a plain literal is not read at all. One that is defined only in a dependency's jar cannot
/// be seen from here — which is the one way this can be wrong, and why a close name is *offered* rather
/// than assumed.
fn unknown_named_queries(model: &JpaModel, source: &str, out: &mut Vec<Finding>) {
    for r in crate::named_query::references(source) {
        if !model.named_query(&r.name).is_empty() {
            continue;
        }
        let near = crate::named_query::nearest(&r.name, model.named_queries.iter().map(|q| q.name.as_str()));
        let hint = near.map(|n| format!(" Did you mean `{n}`?")).unwrap_or_default();
        let mut finding = Finding::new(
            r.start,
            r.end,
            "error",
            "jpa.unknown-named-query",
            format!(
                "No named query called `{}` is defined — not as `@NamedQuery`, in an `orm.xml` or a `*.hbm.xml`, nor in `jpa-named-queries.properties`.{hint}",
                r.name
            ),
        );
        if let Some(n) = near {
            finding = finding.fix(format!("Change to `{n}`"), vec![Edit::replace(r.start, r.end, n)]);
        }
        out.push(finding);
    }
}

/// Whether the literal is one piece of a concatenation — `"select " + x`, or `x + " from t"`.
fn is_piece(source: &str, q: &QueryDef) -> bool {
    let b = source.as_bytes();
    let mut i = q.start.min(b.len());
    while i > 0 && b[i - 1] == b'"' {
        i -= 1;
    }
    while i > 0 && b[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let mut j = q.end.min(b.len());
    while j < b.len() && b[j] == b'"' {
        j += 1;
    }
    while j < b.len() && b[j].is_ascii_whitespace() {
        j += 1;
    }
    (i > 0 && b[i - 1] == b'+') || b.get(j) == Some(&b'+')
}

// ── Placeholders ────────────────────────────────────────────────────────────────────────────

fn placeholders(q: &QueryDef, out: &mut Vec<Finding>) {
    let found = hql::placeholders(&q.text);
    let first_positional = found.iter().find(|p| p.positional);
    if let (Some(p), true) = (first_positional, found.iter().any(|p| !p.positional)) {
        out.push(Finding::new(
            q.start + p.start,
            q.start + p.end,
            "warning",
            "jpa.query-mixed-params",
            "This query binds both `:name` and `?1` parameters — JPA does not allow the two styles together, and Hibernate refuses the query. Use one of them."
                .to_string(),
        ));
    }
    let mut numbered: Vec<(u32, usize, usize)> = found
        .iter()
        .filter(|p| p.positional)
        .filter_map(|p| p.name.parse::<u32>().ok().map(|n| (n, p.start, p.end)))
        .collect();
    numbered.sort_by_key(|(n, ..)| *n);
    for (i, (n, s, e)) in numbered.iter().enumerate() {
        if *n != i as u32 + 1 {
            out.push(Finding::new(
                q.start + s,
                q.start + e,
                "warning",
                "jpa.query-positional-gap",
                format!("Positional parameters are numbered from 1 without gaps, and `?{n}` comes where `?{}` is missing — Hibernate 6 rejects the query.", i + 1),
            ));
            break;
        }
    }
}

// ── Balance ─────────────────────────────────────────────────────────────────────────────────

fn balance(q: &QueryDef, toks: &[Lexeme], unterminated: Option<usize>, out: &mut Vec<Finding>) {
    if let Some(at) = unterminated {
        out.push(Finding::new(
            q.start + at,
            q.start + q.text.len().min(at + 1),
            "error",
            "jpa.query-unterminated-string",
            "This string literal is never closed — everything after the quote is read as part of it.".to_string(),
        ));
        return;
    }
    let mut open: Vec<&Lexeme> = Vec::new();
    for t in toks {
        match t.kind {
            Kind::Open => open.push(t),
            Kind::Close => {
                if open.pop().is_none() {
                    out.push(Finding::new(
                        q.start + t.start,
                        q.start + t.end,
                        "error",
                        "jpa.query-unbalanced",
                        "This `)` closes nothing — the parentheses of the query do not balance.".to_string(),
                    ));
                    return;
                }
            }
            _ => {}
        }
    }
    if let Some(t) = open.last() {
        out.push(Finding::new(
            q.start + t.start,
            q.start + t.end,
            "error",
            "jpa.query-unbalanced",
            "This `(` is never closed — the parentheses of the query do not balance.".to_string(),
        ));
    }
}

// ── Entity names ────────────────────────────────────────────────────────────────────────────

/// `from order o` where the entity is `Order`: HQL entity names are case-sensitive.
fn entity_case(model: &JpaModel, q: &QueryDef, toks: &[Lexeme], out: &mut Vec<Finding>) {
    for (i, t) in toks.iter().enumerate() {
        if !(t.is("from") || t.is("join") || t.is("update") || t.is("into")) {
            continue;
        }
        let mut j = i + 1;
        if toks.get(j).is_some_and(|n| n.is("fetch")) {
            j += 1;
        }
        let Some(name) = toks.get(j).filter(|n| n.kind == Kind::Word) else { continue };
        // `join o.items i` and `from o.items` are paths, not entity names.
        if toks.get(j + 1).is_some_and(|n| n.kind == Kind::Other && n.text(&q.text) == ".") {
            continue;
        }
        let written = name.text(&q.text);
        if model.entities.iter().any(|e| e.entity_name == written || e.simple == written) {
            continue;
        }
        let same: Vec<_> = model.entities.iter().filter(|e| e.entity_name.eq_ignore_ascii_case(written)).collect();
        let [entity] = same.as_slice() else { continue };
        let (s, e) = (q.start + name.start, q.start + name.end);
        out.push(
            Finding::new(
                s,
                e,
                "error",
                "jpa.unknown-entity-case",
                format!(
                    "`{written}` is not an entity — HQL entity names are case-sensitive, and the one meant is `{}`. The provider rejects the query when it parses it.",
                    entity.entity_name
                ),
            )
            .fix(format!("Use `{}`", entity.entity_name), vec![Edit::replace(s, e, entity.entity_name.clone())]),
        );
    }
}

// ── Group by ────────────────────────────────────────────────────────────────────────────────

const AGGREGATES: &[&str] = &["count", "sum", "avg", "min", "max"];
/// First words that make an item something other than a bare column.
const NOT_A_COLUMN: &[&str] = &["case", "null", "true", "false", "distinct", "new", "cast", "select", "all"];

/// The span of a plain column selected beside an aggregate in a query with no `group by`.
fn missing_group_by(toks: &[Lexeme]) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut select = None;
    for (i, t) in toks.iter().enumerate() {
        match t.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth = depth.saturating_sub(1),
            _ if depth == 0 && t.is("select") && select.is_none() => select = Some(i),
            _ => {}
        }
    }
    let select = select?;
    // Anything that groups or windows makes a plain column legitimate.
    if toks.iter().any(|t| t.is("over")) {
        return None;
    }
    let mut depth = 0usize;
    let mut items: Vec<&[Lexeme]> = Vec::new();
    let mut start = select + 1;
    if toks.get(start).is_some_and(|t| t.is("distinct")) {
        start += 1;
    }
    let mut ended = false;
    for (i, t) in toks.iter().enumerate().skip(start) {
        match t.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Comma if depth == 0 => {
                items.push(&toks[start..i]);
                start = i + 1;
            }
            _ if depth == 0 && t.is("from") => {
                items.push(&toks[start..i]);
                ended = true;
                break;
            }
            _ => {}
        }
    }
    if !ended {
        return None;
    }
    // A `group by` after the `from`.
    let mut depth = 0usize;
    for t in &toks[select..] {
        match t.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth = depth.saturating_sub(1),
            _ if depth == 0 && (t.is("group") || t.is("union") || t.is("intersect") || t.is("except")) => return None,
            _ => {}
        }
    }

    let aggregate = |item: &[Lexeme]| {
        item.windows(2).any(|w| w[0].kind == Kind::Word && AGGREGATES.contains(&w[0].word.as_str()) && w[1].kind == Kind::Open)
    };
    // `o.status` or `status`, with or without an alias — and nothing that is a call, a literal or an operator.
    let plain = |item: &[Lexeme]| {
        let Some(first) = item.first() else { return false };
        first.kind == Kind::Word
            && first.word.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && !NOT_A_COLUMN.contains(&first.word.as_str())
            && item.iter().all(|t| t.kind == Kind::Word || t.kind == Kind::Other)
    };
    if !items.iter().any(|i| aggregate(i)) {
        return None;
    }
    let column = items.iter().find(|i| plain(i))?;
    Some((column.first()?.start, column.last()?.end))
}

#[cfg(test)]
mod tests;
