//! A projection written **from a query**: `select x.id as rinoceronte, x.codiuvalente from lega x`
//! becomes an interface with `getRinoceronte()` and `getCodiuvalente()`, typed from the entity the
//! query reads.
//!
//! The query is read, not run — the same way for JPQL and for native SQL, because what is needed from
//! either is the same three things: the select list (an alias, or the last name of a path, names the
//! property), the `from`/`join` aliases (which entity each one stands for), and the entity's own field
//! types. Where a name has no field to take a type from — a function, a column of a table no entity
//! maps — the property is an `Object`, which is a visible gap to fix by hand rather than a guess.
//!
//! What is refused rather than guessed: `select *` (no names to give), and an expression with no
//! alias (`count(*)`, a `case`) — a projection property has to be called something, and the query is
//! where that name belongs, because Spring Data reads it from the column label.

use crate::model::{capitalize, simple_name, strip_generics, Entity, EntityField, JpaModel};

/// One column of the select list, as a projection property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryColumn {
    /// The property name — the alias, or the last name of the path.
    pub name: String,
    /// The select item as written, without its alias (`x.created_at`, `count(*)`) — what a modal shows
    /// in its "source" column.
    pub expr: String,
    /// The Java type as written on the entity (boxed when primitive), or `Object`.
    pub type_text: String,
    /// Why the type is `Object`, when it is — written next to the getter, so the gap is not silent.
    pub note: Option<String>,
}

/// What reading the query found: the columns, and the entity the query reads, when it names one.
#[derive(Debug)]
pub struct QueryShape<'m> {
    pub columns: Vec<QueryColumn>,
    pub entity: Option<&'m Entity>,
}

// ── Lexing ──────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Sym(char),
    /// A string literal: opaque, and never a name.
    Str,
}

impl Tok {
    fn is(&self, kw: &str) -> bool {
        matches!(self, Tok::Word(w) if w.eq_ignore_ascii_case(kw))
    }
    fn word(&self) -> Option<&str> {
        match self {
            Tok::Word(w) => Some(w),
            _ => None,
        }
    }
}

fn lex(query: &str) -> Vec<Tok> {
    let chars: Vec<char> = query.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            _ if c.is_whitespace() => i += 1,
            '-' if chars.get(i + 1) == Some(&'-') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
            }
            '\'' => {
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        // A doubled quote is an escaped one, not the end.
                        if chars.get(i + 1) == Some(&'\'') {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
                out.push(Tok::Str);
            }
            '"' | '`' => {
                let close = c;
                let start = i + 1;
                i += 1;
                while i < chars.len() && chars[i] != close {
                    i += 1;
                }
                out.push(Tok::Word(chars[start..i.min(chars.len())].iter().collect()));
                i += 1;
            }
            _ if c.is_alphanumeric() || c == '_' || c == '$' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                    i += 1;
                }
                out.push(Tok::Word(chars[start..i].iter().collect()));
            }
            _ => {
                out.push(Tok::Sym(c));
                i += 1;
            }
        }
    }
    out
}

/// The index just past the group opened at `open` (`t[open]` is `(`).
fn skip_group(t: &[Tok], open: usize) -> usize {
    let mut depth = 0usize;
    let mut i = open;
    while i < t.len() {
        match t[i] {
            Tok::Sym('(') => depth += 1,
            Tok::Sym(')') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    t.len()
}

// ── The select list ─────────────────────────────────────────────────────────────────────

struct Item {
    expr: Vec<Tok>,
    alias: Option<String>,
}

/// Words that can follow a name without being its alias, and the ones that end a `from` clause.
const NOT_AN_ALIAS: &[&str] = &[
    "from", "where", "join", "inner", "left", "right", "full", "cross", "outer", "natural", "on", "using", "group",
    "order", "having", "limit", "offset", "fetch", "union", "intersect", "except", "window", "for", "end", "null",
    "true", "false", "else", "then", "when", "and", "or", "not", "is", "in", "like", "between",
];

fn is_reserved(w: &str) -> bool {
    NOT_AN_ALIAS.iter().any(|k| k.eq_ignore_ascii_case(w))
}

/// The select list (between `select [distinct]` and the top-level `from`), and where the `from` clause begins.
fn select_items(t: &[Tok]) -> Result<(Vec<Item>, usize), String> {
    let select = t.iter().position(|x| x.is("select")).ok_or("this is not a select query")?;
    let mut i = select + 1;
    if t.get(i).is_some_and(|x| x.is("distinct")) {
        i += 1;
    }
    let mut items: Vec<Item> = Vec::new();
    let mut current: Vec<Tok> = Vec::new();
    let mut from = None;
    while i < t.len() {
        match &t[i] {
            Tok::Sym('(') => {
                let end = skip_group(t, i);
                current.extend_from_slice(&t[i..end]);
                i = end;
                continue;
            }
            Tok::Sym(',') => items.push(item_of(std::mem::take(&mut current))),
            x if x.is("from") => {
                from = Some(i + 1);
                break;
            }
            other => current.push(other.clone()),
        }
        i += 1;
    }
    let from = from.ok_or("the query has no `from`, so there is nothing to read the columns from")?;
    items.push(item_of(current));
    Ok((items, from))
}

/// Split an item into its expression and its alias: `… as name`, or a trailing bare name that is
/// not the last step of a path or a keyword.
fn item_of(mut toks: Vec<Tok>) -> Item {
    let n = toks.len();
    if n >= 3 && toks[n - 2].is("as") {
        if let Some(alias) = toks[n - 1].word().map(str::to_string) {
            toks.truncate(n - 2);
            return Item { expr: toks, alias: Some(alias) };
        }
    }
    if n >= 2 {
        if let (Tok::Word(last), prev) = (&toks[n - 1], &toks[n - 2]) {
            let after_name = matches!(prev, Tok::Word(_) | Tok::Sym(')') | Tok::Str);
            if after_name && !is_reserved(last) {
                let alias = last.clone();
                toks.truncate(n - 1);
                return Item { expr: toks, alias: Some(alias) };
            }
        }
    }
    Item { expr: toks, alias: None }
}

fn text_of(expr: &[Tok]) -> String {
    expr.iter()
        .map(|t| match t {
            Tok::Word(w) => w.clone(),
            Tok::Sym(c) => c.to_string(),
            Tok::Str => "'…'".to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" . ", ".")
        .replace(" ( ", "(")
        .replace(" )", ")")
}

/// `a.b.c` as its names; `None` when the expression is anything but a dotted path.
fn path_of(expr: &[Tok]) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for (i, t) in expr.iter().enumerate() {
        match (i % 2, t) {
            (0, Tok::Word(w)) => names.push(w.clone()),
            (1, Tok::Sym('.')) => {}
            _ => return None,
        }
    }
    (expr.len() % 2 == 1 && !names.is_empty()).then_some(names)
}

// ── Sources: which entity each alias stands for ────────────────────────────────────────

struct Sources<'m> {
    /// Alias (lowercase) → the entity it reads.
    aliases: Vec<(String, &'m Entity)>,
    /// The first source of the `from` clause, when an entity maps it.
    main: Option<&'m Entity>,
}

fn normalised(name: &str) -> String {
    name.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect()
}

/// The entity a name in a `from` clause stands for: a JPQL entity name, a class name, or the table a
/// native query reads — compared without case, and without the underscores of a snake_case table.
fn entity_named<'m>(model: &'m JpaModel, name: &str) -> Option<&'m Entity> {
    if let Some(e) = model.entity(name) {
        return Some(e);
    }
    let key = normalised(name);
    model.entities.iter().find(|e| {
        normalised(&e.simple) == key
            || normalised(&e.entity_name) == key
            || (!e.table.is_empty() && normalised(simple_name(&e.table)) == key)
    })
}

/// The persistent field `name` of `entity` (or of what it inherits): by its Java name, then by the
/// column it is stored in, then by the name a naming strategy would give it.
fn field_named<'m>(model: &'m JpaModel, entity: &'m Entity, name: &str) -> Option<&'m EntityField> {
    let fields = model.fields_of(entity);
    let key = normalised(name);
    fields
        .iter()
        .copied()
        .filter(|f| !f.transient)
        .find(|f| f.name == name)
        .or_else(|| fields.iter().copied().filter(|f| !f.transient).find(|f| !f.column.is_empty() && f.column.eq_ignore_ascii_case(name)))
        .or_else(|| fields.iter().copied().filter(|f| !f.transient).find(|f| normalised(&f.name) == key))
}

fn sources<'m>(model: &'m JpaModel, t: &[Tok], from: usize) -> Sources<'m> {
    let mut out = Sources { aliases: Vec::new(), main: None };
    let mut i = from;
    let mut expect_source = true;
    while i < t.len() {
        if expect_source {
            expect_source = false;
            i = read_source(model, t, i, &mut out);
            continue;
        }
        match &t[i] {
            x if x.is("where") || x.is("group") || x.is("order") || x.is("having") || x.is("limit")
                || x.is("union") || x.is("offset") || x.is("fetch") || x.is("window") => break,
            x if x.is("join") => {
                i += 1;
                if t.get(i).is_some_and(|x| x.is("fetch")) {
                    i += 1;
                }
                expect_source = true;
            }
            Tok::Sym(',') => {
                i += 1;
                expect_source = true;
            }
            Tok::Sym('(') => i = skip_group(t, i),
            _ => i += 1,
        }
    }
    out
}

/// One `from` / `join` source — `lega x`, `Lega as x`, `public.lega x`, `x.customer c`, `(select …) s` —
/// recorded under its alias. Returns where reading goes on.
fn read_source<'m>(model: &'m JpaModel, t: &[Tok], mut i: usize, out: &mut Sources<'m>) -> usize {
    if matches!(t.get(i), Some(Tok::Sym('('))) {
        i = skip_group(t, i);
        return skip_alias(t, i).1;
    }
    let mut names = Vec::new();
    while let Some(w) = t.get(i).and_then(Tok::word) {
        names.push(w.to_string());
        i += 1;
        if matches!(t.get(i), Some(Tok::Sym('.'))) && t.get(i + 1).and_then(Tok::word).is_some() {
            i += 1;
        } else {
            break;
        }
    }
    let (alias, next) = skip_alias(t, i);
    let Some(last) = names.last() else { return next };
    let target = if names.len() >= 2 {
        // `x.customer c`: a path from an alias already seen.
        out.aliases
            .iter()
            .find(|(a, _)| a.eq_ignore_ascii_case(&names[0]))
            .map(|(_, e)| *e)
            .and_then(|start| walk(model, start, &names[1..]))
            .or_else(|| entity_named(model, last))
    } else {
        entity_named(model, last)
    };
    if let Some(entity) = target {
        let key = alias.unwrap_or_else(|| last.clone()).to_lowercase();
        out.aliases.push((key, entity));
        if out.main.is_none() {
            out.main = Some(entity);
        }
    }
    next
}

/// An optional `[as] alias` at `i`: the alias, and the index after it.
fn skip_alias(t: &[Tok], mut i: usize) -> (Option<String>, usize) {
    if t.get(i).is_some_and(|x| x.is("as")) {
        i += 1;
    }
    match t.get(i).and_then(Tok::word) {
        Some(w) if !is_reserved(w) => (Some(w.to_string()), i + 1),
        _ => (None, i),
    }
}

/// Follow `names` through relations from `start`, returning the entity at the end of the path.
fn walk<'m>(model: &'m JpaModel, start: &'m Entity, names: &[String]) -> Option<&'m Entity> {
    let mut current = start;
    for name in names {
        let field = field_named(model, current, name)?;
        current = model.entity(&field.target)?;
    }
    Some(current)
}

// ── Types ───────────────────────────────────────────────────────────────────────────────

fn boxed(type_text: &str) -> String {
    match type_text {
        "boolean" => "Boolean",
        "byte" => "Byte",
        "short" => "Short",
        "int" => "Integer",
        "long" => "Long",
        "float" => "Float",
        "double" => "Double",
        "char" => "Character",
        other => other,
    }
    .to_string()
}

/// The type of a path read from `main` (when it has no alias in front) or from the alias it starts with.
fn type_of_path(model: &JpaModel, src: &Sources, names: &[String]) -> Option<String> {
    let (start, rest): (&Entity, &[String]) = match src.aliases.iter().find(|(a, _)| a.eq_ignore_ascii_case(&names[0])) {
        Some((_, e)) if names.len() > 1 => (*e, &names[1..]),
        _ => (src.main?, names),
    };
    let (last, through) = rest.split_last()?;
    let owner = walk(model, start, through)?;
    field_named(model, owner, last).map(|f| boxed(f.type_text.trim()))
}

/// What the select item evaluates to, as far as can be said without running it — and, when it is
/// `Object`, why.
fn type_and_note(model: &JpaModel, src: &Sources, expr: &[Tok]) -> (String, Option<String>) {
    let ty = type_of_expression(model, src, expr);
    if ty != "Object" {
        return (ty, None);
    }
    let note = if matches!(expr, [Tok::Word(w)] if w.eq_ignore_ascii_case("null")) {
        "NULL has no type of its own — write the one you need (another arm of a UNION may give it)"
    } else {
        "type not known — no entity field to take it from"
    };
    (ty, Some(note.to_string()))
}

/// The type a `CASE` evaluates to: the type its `THEN` / `ELSE` results agree on. A `NULL` branch says
/// nothing (it is the padding), so `case … then g.x else null end` is the type of `g.x`; branches that
/// disagree, or that nothing can type, make it `Object`.
fn type_of_case(model: &JpaModel, src: &Sources, expr: &[Tok]) -> String {
    let mut results: Vec<&[Tok]> = Vec::new();
    let (mut depth, mut start) = (0usize, None::<usize>);
    for (i, t) in expr.iter().enumerate() {
        match t {
            Tok::Sym('(') => depth += 1,
            Tok::Sym(')') => depth = depth.saturating_sub(1),
            // Every keyword ends the result that was open; `then` and `else` open the next one.
            x if depth == 0 && (x.is("then") || x.is("else") || x.is("when") || x.is("end")) => {
                if let Some(s) = start.take() {
                    results.push(&expr[s..i]);
                }
                if x.is("then") || x.is("else") {
                    start = Some(i + 1);
                }
            }
            _ => {}
        }
    }
    let mut found: Option<String> = None;
    for r in results {
        let ty = match r {
            [] => continue,
            [Tok::Word(w)] if w.eq_ignore_ascii_case("null") => continue,
            [Tok::Word(w)] if w.eq_ignore_ascii_case("true") || w.eq_ignore_ascii_case("false") => "Boolean".to_string(),
            [Tok::Str] => "String".to_string(),
            [Tok::Word(w)] if w.chars().all(|c| c.is_ascii_digit()) => "Integer".to_string(),
            other => type_of_expression(model, src, other),
        };
        if ty == "Object" {
            return ty;
        }
        match &found {
            Some(f) if *f != ty => return "Object".to_string(),
            _ => found = Some(ty),
        }
    }
    found.unwrap_or_else(|| "Object".to_string())
}

fn type_of_expression(model: &JpaModel, src: &Sources, expr: &[Tok]) -> String {
    if expr.first().is_some_and(|t| t.is("case")) {
        return type_of_case(model, src, expr);
    }
    if let Some(names) = path_of(expr) {
        return type_of_path(model, src, &names).unwrap_or_else(|| "Object".to_string());
    }
    // `f(args)`: an aggregate says its own type, or the one of what it folds.
    if let (Some(Tok::Word(f)), Some(Tok::Sym('(')), true) = (expr.first(), expr.get(1), expr.len() >= 3) {
        let inner = path_of(&expr[2..expr.len() - 1]);
        let folded = || inner.as_ref().and_then(|p| type_of_path(model, src, p));
        match f.to_ascii_lowercase().as_str() {
            "count" => return "Long".to_string(),
            "avg" => return "Double".to_string(),
            "sum" | "min" | "max" => return folded().unwrap_or_else(|| "Object".to_string()),
            _ => {}
        }
    }
    "Object".to_string()
}

/// The query text out of the Java it was pasted in: `@Query("""…""")`, `@Query(value = "…", nativeQuery = true)`,
/// or literals joined by `+`. Anything that is not wrapped comes back as it is. The second value is the
/// `nativeQuery` flag when the wrapper states one — users paste straight from the repository, and that
/// flag is the only thing the text itself cannot say.
///
/// Only the literal that IS the query is kept: a `countQuery = "…"` or `name = "…"` beside it is another
/// string and is skipped. Escapes are resolved as Java does (`\"`, `\\`, `\n`); a text block keeps its
/// line breaks, which a query does not mind.
pub fn unwrap_java(raw: &str) -> (String, Option<bool>) {
    let t = raw.trim();
    if !(t.starts_with('@') || t.starts_with('"')) {
        return (raw.to_string(), None);
    }
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut native = None;
    let mut i = 0usize;
    // The argument being read: `None` for the unnamed first one, which is `value`.
    let mut key: Option<String> = None;
    let mut last_word = String::new();
    while i < chars.len() {
        let c = chars[i];
        match c {
            ',' => {
                key = None;
                last_word.clear();
                i += 1;
            }
            '=' => {
                key = Some(std::mem::take(&mut last_word));
                i += 1;
            }
            '"' => {
                let text_block = chars.get(i + 1) == Some(&'"') && chars.get(i + 2) == Some(&'"');
                let mut lit = String::new();
                if text_block {
                    i += 3;
                    while i < chars.len() && !(chars[i] == '"' && chars.get(i + 1) == Some(&'"') && chars.get(i + 2) == Some(&'"')) {
                        if chars[i] == '\\' && i + 1 < chars.len() {
                            lit.push(unescape(chars[i + 1]));
                            i += 2;
                        } else {
                            lit.push(chars[i]);
                            i += 1;
                        }
                    }
                    i += 3;
                } else {
                    i += 1;
                    while i < chars.len() && chars[i] != '"' {
                        if chars[i] == '\\' && i + 1 < chars.len() {
                            lit.push(unescape(chars[i + 1]));
                            i += 2;
                        } else {
                            lit.push(chars[i]);
                            i += 1;
                        }
                    }
                    i += 1;
                }
                let is_query = key.as_deref().map_or(true, |k| k == "value" || k == "query");
                if is_query {
                    out.push_str(&lit);
                }
            }
            _ if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                if key.as_deref() == Some("nativeQuery") {
                    native = Some(word == "true");
                }
                last_word = word;
            }
            _ => i += 1,
        }
    }
    if out.trim().is_empty() {
        return (raw.to_string(), None);
    }
    (out, native)
}

fn unescape(c: char) -> char {
    match c {
        'n' | 't' | 'r' => ' ',
        other => other,
    }
}

/// Read `query`: its columns as properties, and the entity it reads.
///
/// A set operation is read arm by arm: the names are the first arm's, and a column whose type that
/// arm cannot give — a `NULL AS x`, the usual way one arm pads out a column the other has — takes
/// the type the same position has in another arm.
pub fn shape<'m>(model: &'m JpaModel, query: &str) -> Result<QueryShape<'m>, String> {
    let (query, _) = unwrap_java(query);
    let tokens = lex(&query);
    let arms = split_arms(&tokens);
    let (mut columns, entity) = read_arm(model, arms[0])?;
    for arm in &arms[1..] {
        let Ok((other, _)) = read_arm(model, arm) else { continue };
        for (i, column) in columns.iter_mut().enumerate() {
            if column.type_text != "Object" {
                continue;
            }
            if let Some(known) = other.get(i).filter(|o| o.type_text != "Object") {
                column.type_text = known.type_text.clone();
                column.note = None;
            }
        }
    }
    Ok(QueryShape { columns, entity })
}

/// The arms of a set operation (`UNION [ALL]`, `INTERSECT`, `EXCEPT`), each without the keyword that
/// introduced it; one arm for a plain query.
fn split_arms(t: &[Tok]) -> Vec<&[Tok]> {
    let mut arms = Vec::new();
    let (mut depth, mut start, mut i) = (0usize, 0usize, 0usize);
    while i < t.len() {
        match &t[i] {
            Tok::Sym('(') => depth += 1,
            Tok::Sym(')') => depth = depth.saturating_sub(1),
            x if depth == 0 && (x.is("union") || x.is("intersect") || x.is("except")) => {
                arms.push(&t[start..i]);
                i += 1;
                if t.get(i).is_some_and(|x| x.is("all") || x.is("distinct")) {
                    i += 1;
                }
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    arms.push(&t[start..]);
    arms
}

/// The columns of one select (one arm), and the entity its `from` reads.
fn read_arm<'m>(model: &'m JpaModel, tokens: &[Tok]) -> Result<(Vec<QueryColumn>, Option<&'m Entity>), String> {
    let (items, from) = select_items(tokens)?;
    let src = sources(model, tokens, from);
    let mut columns: Vec<QueryColumn> = Vec::new();
    for item in &items {
        // A comma with nothing after it (`select x.id, from t`) or a query caught mid-typing: say what
        // is wrong instead of naming an expression that is not there.
        if item.expr.is_empty() {
            if items.len() == 1 {
                return Err("the select list is empty — write the columns after `select`".to_string());
            }
            // Naming the column before the comma is what tells the reader *where* it is.
            return Err(match columns.last() {
                Some(prev) => format!(
                    "there is a comma with no column after it (after `{}`) — remove it or write the column",
                    prev.name
                ),
                None => "there is a comma with no column after it — remove it or write the column".to_string(),
            });
        }
        let expr_text = text_of(&item.expr);
        let bare_star = matches!(item.expr.as_slice(), [Tok::Sym('*')] | [Tok::Word(_), Tok::Sym('.'), Tok::Sym('*')]);
        if bare_star {
            return Err("`select *` has no column names to give the properties — list the columns".to_string());
        }
        let name = match (&item.alias, path_of(&item.expr)) {
            (Some(alias), _) => alias.clone(),
            (None, Some(path)) => path.last().cloned().unwrap_or_default(),
            (None, None) => {
                return Err(format!("`{expr_text}` needs an alias (`… as name`): a property has to be called something"));
            }
        };
        if name.is_empty() || columns.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("two columns are called `{name}` — give one of them another alias"));
        }
        let (type_text, note) = type_and_note(model, &src, &item.expr);
        columns.push(QueryColumn { name, expr: expr_text, type_text, note });
    }
    Ok((columns, src.main))
}

// ── The interface ───────────────────────────────────────────────────────────────────────

/// Well-known types a getter may need an import for, by simple name.
const WELL_KNOWN: &[(&str, &str)] = &[
    ("BigDecimal", "java.math.BigDecimal"),
    ("BigInteger", "java.math.BigInteger"),
    ("LocalDate", "java.time.LocalDate"),
    ("LocalDateTime", "java.time.LocalDateTime"),
    ("LocalTime", "java.time.LocalTime"),
    ("Instant", "java.time.Instant"),
    ("OffsetDateTime", "java.time.OffsetDateTime"),
    ("ZonedDateTime", "java.time.ZonedDateTime"),
    ("Duration", "java.time.Duration"),
    ("Date", "java.util.Date"),
    ("UUID", "java.util.UUID"),
    ("List", "java.util.List"),
    ("Set", "java.util.Set"),
    ("Map", "java.util.Map"),
    ("Timestamp", "java.sql.Timestamp"),
];

/// The fully-qualified name a written type needs imported, if any.
pub(crate) fn import_of(model: &JpaModel, type_text: &str, own_package: &str) -> Option<String> {
    let base = strip_generics(type_text);
    if base.contains('.') {
        return (!base.starts_with("java.lang.")).then_some(base);
    }
    if let Some((_, fqcn)) = WELL_KNOWN.iter().find(|(s, _)| *s == base) {
        return Some((*fqcn).to_string());
    }
    let entity = model.entity(&base)?;
    (entity.fqcn.rsplit_once('.').map(|(p, _)| p) != Some(own_package)).then(|| entity.fqcn.clone())
}

/// A type as the file writes it: simple when it is imported, qualified when nothing imports it.
pub(crate) fn displayed(model: &JpaModel, type_text: &str, qualify: bool, own_package: &str) -> String {
    let base = strip_generics(type_text);
    let rest = &type_text.trim()[base.len().min(type_text.trim().len())..];
    if qualify {
        let full = import_of(model, type_text, own_package).unwrap_or_else(|| base.clone());
        format!("{full}{rest}")
    } else {
        format!("{}{rest}", simple_name(&base))
    }
}

/// The projection interface for `query`: the getters, and the imports they need.
///
/// `nested` writes the types qualified instead of importing them — an interface spliced into a
/// repository file cannot add an import to it.
pub fn interface_text(
    model: &JpaModel,
    shape: &QueryShape,
    name: &str,
    package: &str,
    nested: bool,
) -> (String, Vec<String>) {
    let getters: Vec<String> = shape
        .columns
        .iter()
        .map(|c| {
            let getter = format!("{} get{}();", displayed(model, &c.type_text, nested, package), capitalize(&c.name));
            match &c.note {
                Some(note) => format!("{getter} // {note}"),
                None => getter,
            }
        })
        .collect();
    let mut imports: Vec<String> = if nested {
        Vec::new()
    } else {
        shape.columns.iter().filter_map(|c| import_of(model, &c.type_text, package)).collect()
    };
    imports.sort();
    imports.dedup();
    (format!("interface {name} {{\n{}\n}}", getters.iter().map(|g| format!("    {g}")).collect::<Vec<_>>().join("\n")), imports)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, ty: &str, column: &str) -> EntityField {
        EntityField { name: name.into(), type_text: ty.into(), column: column.into(), ..EntityField::default() }
    }

    fn model() -> JpaModel {
        JpaModel {
            entities: vec![
                Entity {
                    fqcn: "com.acme.Lega".into(),
                    simple: "Lega".into(),
                    entity_name: "Lega".into(),
                    table: "LEGA".into(),
                    fields: vec![
                        EntityField { is_id: true, ..field("id", "long", "") },
                        field("codiUvalente", "String", ""),
                        field("peso", "java.math.BigDecimal", "PESO_KG"),
                        EntityField { relation: "ManyToOne".into(), target: "Cliente".into(), ..field("cliente", "Cliente", "") },
                    ],
                    ..Entity::default()
                },
                Entity {
                    fqcn: "com.acme.Cliente".into(),
                    simple: "Cliente".into(),
                    entity_name: "Cliente".into(),
                    fields: vec![field("ragioneSociale", "String", "RAGIONE_SOCIALE")],
                    ..Entity::default()
                },
            ],
            ..JpaModel::default()
        }
    }

    fn columns(query: &str) -> Vec<(String, String)> {
        let m = model();
        shape(&m, query).unwrap().columns.into_iter().map(|c| (c.name, c.type_text)).collect()
    }

    #[test]
    fn an_alias_names_the_property_and_the_column_gives_the_type() {
        // The native shape: a lowercase table, a column the entity spells in camelCase.
        assert_eq!(
            columns("select x.id as rinoceronte, x.codiuvalente from lega x"),
            [("rinoceronte".to_string(), "Long".to_string()), ("codiuvalente".to_string(), "String".to_string())],
            "a primitive id is boxed: a projection getter may see null"
        );
    }

    #[test]
    fn jpql_is_read_the_same_way() {
        assert_eq!(
            columns("select l.id, l.codiUvalente from Lega l where l.id > :min"),
            [("id".to_string(), "Long".to_string()), ("codiUvalente".to_string(), "String".to_string())]
        );
    }

    #[test]
    fn a_column_is_found_by_its_stored_name_and_by_its_path_through_a_join() {
        assert_eq!(
            columns("select l.peso_kg as peso, c.ragione_sociale as cliente from lega l join l.cliente c"),
            [("peso".to_string(), "java.math.BigDecimal".to_string()), ("cliente".to_string(), "String".to_string())]
        );
        assert_eq!(
            columns("select l.cliente.ragioneSociale from Lega l"),
            [("ragioneSociale".to_string(), "String".to_string())]
        );
    }

    #[test]
    fn an_implicit_alias_and_a_missing_one_both_work() {
        assert_eq!(columns("select x.id rinoceronte from lega x")[0].0, "rinoceronte");
        assert_eq!(columns("select id, codiuvalente from lega")[1].0, "codiuvalente");
    }

    #[test]
    fn aggregates_say_their_type_and_unknown_functions_are_objects() {
        let c = columns("select count(*) as n, max(x.peso) as massimo, upper(x.codiuvalente) as u from lega x");
        assert_eq!(c[0].1, "Long");
        assert_eq!(c[1].1, "java.math.BigDecimal");
        assert_eq!(c[2].1, "Object");
    }

    #[test]
    fn a_comma_inside_a_function_or_a_string_does_not_split_a_column() {
        let c = columns("select coalesce(x.codiuvalente, 'a,b') as v, x.id from lega x");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].0, "v");
    }

    #[test]
    fn a_table_no_entity_maps_still_gives_names_with_object_types() {
        assert_eq!(columns("select t.a, t.b as bee from altra t"), [("a".to_string(), "Object".to_string()), ("bee".to_string(), "Object".to_string())]);
    }

    #[test]
    fn a_null_column_takes_its_type_from_another_arm_of_a_union() {
        // The usual reason a column is `NULL AS x`: one arm pads out what the other arm has.
        let c = columns("select x.id, null as nota from lega x union all select y.id, y.codiuvalente from lega y");
        assert_eq!(c[1], ("nota".to_string(), "String".to_string()));
        // …in whichever arm the real column is, and however many arms there are.
        let c = columns(
            "select y.id, y.codiuvalente from lega y union select x.id, null from lega x union select z.id, null from lega z",
        );
        assert_eq!(c[1].1, "String");
    }

    #[test]
    fn a_null_with_nothing_to_take_its_type_from_is_an_object_that_says_why() {
        let m = model();
        let s = shape(&m, "select x.id, null as nota from lega x").unwrap();
        assert_eq!(s.columns[1].type_text, "Object");
        assert!(s.columns[1].note.as_deref().is_some_and(|n| n.contains("NULL has no type")), "{:?}", s.columns[1]);
        let (text, _) = interface_text(&m, &s, "LegaRow", "com.acme", false);
        assert!(text.contains("Object getNota(); // NULL has no type"), "{text}");
        assert!(!text.contains("Long getId(); //"), "a typed getter carries no note");
    }

    /// The view a user pasted: commented-out `NULL AS …` columns, `CASE` columns, and (in the first
    /// form) a comma left behind after the last live column.
    fn graduatoria(trailing_comma: bool, with_ribauo: bool) -> (JpaModel, String) {
        let f = |name: &str, ty: &str| EntityField { name: name.into(), type_text: ty.into(), ..EntityField::default() };
        let mut fields = vec![
            f("numplico", "String"), f("cfopeconomico", "String"), f("codopeconomico", "String"), f("denopeconomico", "String"),
            f("rti", "Integer"), f("codmodagg", "Integer"), f("ribcal", "String"), f("impoff", "java.math.BigDecimal"),
            f("descgraduatoria", "String"), f("inversa", "Integer"), f("amminversa", "String"), f("idanonimo", "String"),
            f("usernome", "String"),
        ];
        if with_ribauo {
            fields.push(f("ribauo", "java.math.BigDecimal"));
        }
        let m = JpaModel {
            entities: vec![Entity {
                fqcn: "p.VWsGaraGraduatoria".into(), simple: "VWsGaraGraduatoria".into(), entity_name: "VWsGaraGraduatoria".into(),
                fields, ..Entity::default()
            }],
            ..JpaModel::default()
        };
        let comma = if trailing_comma { "," } else { "" };
        let query = format!(
            "@Query(\"\"\"\n  SELECT g.numplico AS numeroPlico,\n g.cfopeconomico AS codiceFiscale,\n g.codopeconomico AS codiceOperatore,\n g.denopeconomico AS ragioneSociale,\n CASE WHEN g.rti = 1 THEN TRUE ELSE FALSE END AS rti,\n g.codmodagg AS codiceModAgg,\n g.ribcal AS tipoRibasso,\n g.impoff AS importoOfferto,\n g.ribauo AS ribassoOfferto,\n CASE WHEN g.codmodagg = 6 THEN g.ribauo ELSE NULL END AS punteggioTotale,\n g.descgraduatoria AS graduatoria,\n CASE WHEN g.inversa = 1 THEN TRUE ELSE FALSE END AS proceduraInversa,\n g.amminversa AS esitoProceduraInversa,\n -- NULL AS statoBusta,\n -- NULL AS codiceAmmissione,\n -- NULL AS ammissione,\n g.idanonimo AS idAnonimo,\n g.usernome AS username{comma}\n -- NULL AS faseGara,\n -- NULL AS punteggioTecnico,\n -- NULL AS riparametrazioneEconomica\n FROM VWsGaraGraduatoria g WHERE g.codice = :ngara\n\"\"\")"
        );
        (m, query)
    }

    #[test]
    fn a_trailing_comma_before_commented_lines_names_the_column_it_follows() {
        let (m, q) = graduatoria(true, true);
        let err = shape(&m, &q).unwrap_err();
        assert!(err.contains("comma with no column after it"), "{err}");
        assert!(err.contains("`username`"), "the column before the comma says where it is: {err}");
    }

    #[test]
    fn the_same_view_without_the_comma_reads_in_full_with_case_columns_typed() {
        let (m, q) = graduatoria(false, true);
        let s = shape(&m, &q).unwrap();
        let by = |n: &str| s.columns.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no column {n}"));
        // The commented `NULL AS …` lines contribute nothing.
        assert_eq!(s.columns.len(), 15, "{:?}", s.columns.iter().map(|c| &c.name).collect::<Vec<_>>());
        assert!(s.columns.iter().all(|c| !c.name.contains("statoBusta") && c.name != "faseGara"));
        assert_eq!(by("rti").type_text, "Boolean", "a CASE of TRUE / FALSE");
        assert_eq!(by("proceduraInversa").type_text, "Boolean");
        assert_eq!(by("punteggioTotale").type_text, "java.math.BigDecimal", "typed from g.ribauo, the NULL branch is padding");
        assert_eq!(by("rti").expr.starts_with("CASE"), true);
    }

    #[test]
    fn a_case_over_a_column_nothing_maps_is_an_object_that_says_why() {
        let (m, q) = graduatoria(false, false);
        let s = shape(&m, &q).unwrap();
        let c = s.columns.iter().find(|c| c.name == "punteggioTotale").unwrap();
        assert_eq!(c.type_text, "Object");
        assert!(c.note.is_some());
    }

    #[test]
    fn the_java_a_query_is_pasted_in_is_stripped_before_it_is_read() {
        let m = model();
        let plain = ["select x.id as rinoceronte, x.codiuvalente from lega x"];
        for wrapped in [
            "@Query(\"select x.id as rinoceronte, x.codiuvalente from lega x\")",
            "@Query(value = \"select x.id as rinoceronte, x.codiuvalente from lega x\", nativeQuery = true)",
            "@Query(\"select x.id as rinoceronte, \" + \"x.codiuvalente from lega x\")",
            "\"select x.id as rinoceronte, \" +\n \"x.codiuvalente from lega x\"",
        ] {
            let s = shape(&m, wrapped).unwrap_or_else(|e| panic!("{wrapped}: {e}"));
            assert_eq!(s.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["rinoceronte", "codiuvalente"], "{wrapped}");
        }
        assert_eq!(unwrap_java(plain[0]).0, plain[0], "unwrapped text is left as it is");
        let (text, native) = unwrap_java("@Query(value = \"select 1 from t\", countQuery = \"select count(*) from t\", nativeQuery = true)");
        assert_eq!((text.as_str(), native), ("select 1 from t", Some(true)), "a countQuery is another string");
    }

    #[test]
    fn a_comma_with_no_column_after_it_is_named_as_such() {
        let m = model();
        let err = shape(&m, "select x.id, from lega x").unwrap_err();
        assert!(err.contains("comma with no column"), "{err}");
        assert!(!err.contains("``"), "no empty expression is quoted: {err}");
    }

    #[test]
    fn what_cannot_be_named_is_refused_with_the_fix() {
        let m = model();
        let star = shape(&m, "select * from lega").unwrap_err();
        assert!(star.contains("list the columns"), "{star}");
        let bare = shape(&m, "select count(*) from lega").unwrap_err();
        assert!(bare.contains("alias"), "{bare}");
        let twice = shape(&m, "select x.id, y.id from lega x, lega y").unwrap_err();
        assert!(twice.contains("two columns"), "{twice}");
        assert!(shape(&m, "update lega set a = 1").is_err());
    }

    #[test]
    fn the_interface_imports_what_its_getters_need_or_qualifies_it_when_nested() {
        let m = model();
        let s = shape(&m, "select x.id as rinoceronte, x.peso, x.cliente.ragioneSociale from lega x").unwrap();
        let (text, imports) = interface_text(&m, &s, "LegaRow", "com.acme", false);
        assert_eq!(imports, ["java.math.BigDecimal"]);
        assert!(text.contains("Long getRinoceronte();") && text.contains("BigDecimal getPeso();"), "{text}");
        let (nested, none) = interface_text(&m, &s, "LegaRow", "com.acme", true);
        assert!(none.is_empty());
        assert!(nested.contains("java.math.BigDecimal getPeso();"), "{nested}");
    }
}
