//! Whether a native `@Query` is SQL at all — asked of Picus's grammar rather than of a hand-written lexer.
//!
//! [`crate::sql_check`] knows where a comma or a parenthesis is; it cannot tell that `select a from
//! where b` is no query. `picus-parse` is a real parser over a permissive PostgreSQL / Oracle grammar,
//! and what it reports — text it could not fit anywhere, a token it needed and did not find — is a
//! syntax error with an exact position.
//!
//! Native only: JPQL is not SQL (entity names, `join fetch`, `member of`, `new Dto(…)`), and a SQL grammar
//! would call every one of those an error.
//!
//! The text is parsed as it is written, with one change: a placeholder is renamed to an identifier of the
//! **same length** (`:name` → `_name`, `?1` → `_1`), because `:` and `?` are the driver's and not part of
//! the language, and the same length keeps every reported range where it is in the query.
//!
//! One finding per query, the first: after the first error a parser's recovery produces others that are
//! the same mistake read again. And a warning, not an error, because the grammar is PostgreSQL's and
//! Oracle's — a query written for MySQL, H2 or SQL Server may use a spelling it does not know.

use picus_parse::prelude::{parse, DialectScope, EngineKind, ParseErrorKind};

use crate::hql;

/// The first syntax error of the native query `text`: its span in `text`, and what to say.
pub fn first_error(text: &str) -> Option<(usize, usize, String)> {
    if text.trim().is_empty() {
        return None;
    }
    let masked = mask(text);
    let parsed = parse(&masked, DialectScope::One(EngineKind::Postgres));
    let error = parsed.errors.first()?;
    let (start, mut end) = (error.range.start.min(text.len()), error.range.end.min(text.len()));
    // A token the parser expected has no text: point at the character where it should have been.
    if end <= start {
        end = (start + 1).min(text.len());
    }
    let start = floor_boundary(text, start);
    let end = ceil_boundary(text, end.max(start));
    let message = match error.kind {
        ParseErrorKind::Syntax => format!(
            "The SQL parser cannot read `{}` here — the database will very likely reject this query{}.",
            error.text.trim(),
            context(&error.parent)
        ),
        ParseErrorKind::Missing => format!(
            "The SQL parser expected {} here — the database will very likely reject this query{}.",
            error.expected.as_deref().map_or("more".to_string(), |e| format!("`{e}`")),
            context(&error.parent)
        ),
    };
    Some((start, end, message))
}

/// `select_core` → "in a select"; the grammar's node kinds are not for a reader, so only the ones that say
/// something are turned into words.
fn context(parent: &str) -> String {
    let phrase = match parent {
        "select_core" | "select_statement" => "in the select",
        "from_clause" => "in the from clause",
        "where_clause" => "in the where clause",
        "join_clause" | "join" => "in a join",
        "source_file" => "at the top of the query",
        "" => return String::new(),
        other => return format!(" (in a `{other}`)"),
    };
    format!(" ({phrase})")
}

/// The query with every placeholder renamed to an identifier of the same length.
fn mask(text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for p in hql::placeholders_all(text) {
        let end = p.end.min(bytes.len());
        for (i, b) in bytes[p.start..end].iter_mut().enumerate() {
            // The sigil becomes `_`; what follows is a name already, or a digit — both identifier text.
            // A SpEL expression (`:#{#p.x}`) is flattened to letters so no brace reaches the parser.
            *b = if i == 0 || !(b.is_ascii_alphanumeric() || *b == b'_') { b'_' } else { *b };
        }
    }
    // A SpEL expression in a query (`:#{#filter.name}`) is the driver's too: flattened to one identifier.
    let mut from = 0;
    while let Some(found) = text[from..].find(":#{") {
        let open = from + found;
        let close = text[open..].find('}').map_or(text.len(), |c| open + c + 1);
        for (i, b) in bytes[open..close].iter_mut().enumerate() {
            *b = if i == 0 { b'_' } else { b'x' };
        }
        from = close;
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

fn floor_boundary(text: &str, mut i: usize) -> usize {
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(text: &str, mut i: usize) -> usize {
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_query_has_no_error_and_placeholders_are_not_syntax() {
        assert!(first_error("select o.id, o.name from orders o where o.id = :id and o.n in (:names) order by o.id").is_none());
        assert!(first_error("select * from orders where id = ?1 and name = ?2").is_none());
        assert!(first_error("select cast(x as text) from t where y = 'a:b, ?1'").is_none());
        assert!(first_error("").is_none());
    }

    #[test]
    fn a_broken_query_is_reported_where_it_breaks() {
        let q = "select a from where b = 1";
        let (s, e, msg) = first_error(q).expect("a from with no table is a syntax error");
        // The parser reads `where` as the table and breaks on what follows — so the span is where it gave up.
        assert!(e > s && e <= q.len() && s >= q.find("from").unwrap(), "{s}..{e} {msg}");
        assert!(!msg.contains("``"), "{msg}");
        // The grammar is permissive about a trailing comma; `sql_check` catches that one lexically.
        assert!(first_error("select a, from orders").is_none());
        assert!(first_error("select a from orders where (b = 1").is_some());
    }

    #[test]
    fn the_span_is_always_inside_the_text_on_a_char_boundary() {
        for q in ["select 'è' from", "select è, from t", "select (", "update"] {
            if let Some((s, e, _)) = first_error(q) {
                assert!(s <= e && e <= q.len() && q.is_char_boundary(s) && q.is_char_boundary(e), "{q}: {s}..{e}");
            }
        }
    }
}
