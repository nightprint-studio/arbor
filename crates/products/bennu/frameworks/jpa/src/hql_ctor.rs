//! `select new com.acme.Row(o.id, o.name, …)` — the arguments, against the constructors the class has.
//!
//! The provider picks the constructor **by the types of the select items**, when the query first runs;
//! a count that matches nothing, or a type that fits no constructor, is "Unable to locate appropriate
//! constructor" — a runtime error, in a query that is otherwise a string. Everything needed to say so
//! earlier is in the sources: the class's constructors ([`crate::dto_ctors`]) and what each item is.
//!
//! ## What is judged
//!
//! - the **number** of arguments, against every constructor the class has — only when the list of them
//!   is complete (Lombok can write some out of sight);
//! - the **type** of an argument, when it is certain: a path to an entity's scalar field, a string or
//!   boolean literal, `count(…)`, a string function, a `CASE` whose branches agree. `NULL` fits any
//!   reference type and no primitive.
//!
//! Anything else — an arithmetic expression, an aggregate over a column, an entity or an enum on either
//! side — is not typed, and nothing is said about its position. Between two *numeric* types
//! (`Integer` where `Long` is taken) it is a warning, not an error: the provider's rule has changed
//! between versions, and a check must not be the thing that disagrees with the one in use.
//!
//! A name that is no class this crate has read is left alone: it may live in a jar.

use std::collections::BTreeSet;

use crate::hql_complete::aliases;
use crate::model::{strip_generics, DtoClass, JpaModel};
use crate::sql_lex::{lex, Kind, Lexeme};

/// Something wrong with a `new …(…)`, as a span of the query text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub start: usize,
    pub end: usize,
    /// `error` | `warning`.
    pub level: &'static str,
    pub message: String,
}

/// One `new Name(args)`.
struct Call<'a> {
    name: String,
    name_span: (usize, usize),
    args: Vec<&'a [Lexeme]>,
}

/// Every `new Name(…)` of a query, its arguments split at the commas of the top level.
fn calls<'a>(lexemes: &'a [Lexeme], text: &str) -> Vec<Call<'a>> {
    let mut out = Vec::new();
    for (i, l) in lexemes.iter().enumerate() {
        if !l.is("new") {
            continue;
        }
        // The class name: words joined by dots, up to the opening parenthesis.
        let (mut j, mut name) = (i + 1, String::new());
        let start = match lexemes.get(j) {
            Some(first) if first.kind == Kind::Word => first.start,
            _ => continue,
        };
        let mut end = start;
        while let Some(w) = lexemes.get(j).filter(|w| w.kind == Kind::Word) {
            name.push_str(w.text(text));
            end = w.end;
            match (lexemes.get(j + 1), lexemes.get(j + 2)) {
                (Some(dot), Some(next)) if dot.kind == Kind::Other && dot.text(text) == "." && next.kind == Kind::Word => {
                    name.push('.');
                    j += 2;
                }
                _ => {
                    j += 1;
                    break;
                }
            }
        }
        if lexemes.get(j).map(|o| o.kind) != Some(Kind::Open) {
            continue;
        }
        let open = j;
        let (mut depth, mut from, mut args, mut closed) = (1usize, open + 1, Vec::new(), false);
        for (k, t) in lexemes.iter().enumerate().skip(open + 1) {
            match t.kind {
                Kind::Open => depth += 1,
                Kind::Close => {
                    depth -= 1;
                    if depth == 0 {
                        if k > from || !args.is_empty() {
                            args.push(&lexemes[from..k]);
                        }
                        closed = true;
                        break;
                    }
                }
                Kind::Comma if depth == 1 => {
                    args.push(&lexemes[from..k]);
                    from = k + 1;
                }
                _ => {}
            }
        }
        if closed {
            out.push(Call { name, name_span: (start, end), args });
        }
    }
    out
}

/// The class names a query instantiates — what the index has to go and read.
pub fn constructor_names(text: &str) -> Vec<String> {
    let lexed = lex(text);
    calls(&lexed.lexemes, text).into_iter().map(|c| c.name).collect()
}

/// The class a written name means: a qualified one exactly, a simple one when only one has it.
fn find_dto<'m>(model: &'m JpaModel, name: &str) -> Option<&'m DtoClass> {
    let name = name.replace('$', ".");
    if name.contains('.') {
        return model.dtos.iter().find(|d| d.fqcn == name);
    }
    let mut same = model.dtos.iter().filter(|d| d.simple == name);
    let first = same.next()?;
    same.next().is_none().then_some(first)
}

/// Every problem with the `new …(…)` of `text`.
pub fn check(model: &JpaModel, text: &str) -> Vec<Problem> {
    if model.dtos.is_empty() {
        return Vec::new();
    }
    let lexed = lex(text);
    if lexed.unterminated.is_some() {
        return Vec::new();
    }
    let scope = aliases(model, text);
    let mut out = Vec::new();
    for call in calls(&lexed.lexemes, text) {
        let Some(dto) = find_dto(model, &call.name) else { continue };
        // A stray comma leaves an empty argument; that is another check's, and a count taken over it is wrong.
        if call.args.iter().any(|a| a.is_empty()) {
            continue;
        }
        judge(model, &scope, text, dto, &call, &mut out);
    }
    out
}

fn judge(model: &JpaModel, scope: &crate::hql_complete::Aliases<'_>, text: &str, dto: &DtoClass, call: &Call<'_>, out: &mut Vec<Problem>) {
    let n = call.args.len();
    let varargs = dto.ctors.iter().any(|c| c.params.iter().any(|p| p.contains("...")));
    let fits_count: Vec<_> = dto.ctors.iter().filter(|c| c.params.len() == n).collect();
    if fits_count.is_empty() {
        if dto.complete && !varargs {
            let arities: BTreeSet<usize> = dto.ctors.iter().map(|c| c.params.len()).collect();
            let list = arities.iter().map(usize::to_string).collect::<Vec<_>>().join(" or ");
            out.push(Problem {
                start: call.name_span.0,
                end: call.name_span.1,
                level: "error",
                message: format!(
                    "`{}` has no constructor taking {n} argument{} — it takes {list}. The provider fails with \"Unable to locate appropriate constructor\".",
                    dto.simple,
                    if n == 1 { "" } else { "s" }
                ),
            });
        }
        return;
    }
    let typed: Vec<Option<ArgTy>> = call.args.iter().map(|a| arg_ty(model, scope, a, text)).collect();
    // Per constructor of that arity: the verdict on each argument.
    let verdicts: Vec<Vec<Fit>> = fits_count
        .iter()
        .map(|c| c.params.iter().zip(&typed).map(|(p, t)| t.as_ref().map_or(Fit::Unknown, |t| fit(p, t))).collect())
        .collect();
    if verdicts.iter().any(|v| v.iter().all(|f| !matches!(f, Fit::No { .. }))) {
        return; // one of them could take these
    }
    if let [only] = fits_count.as_slice() {
        for (k, (arg, f)) in call.args.iter().zip(&verdicts[0]).enumerate() {
            let Fit::No { level, reason } = f else { continue };
            let level: &'static str = *level;
            let (s, e) = (arg[0].start, arg[arg.len() - 1].end);
            out.push(Problem {
                start: s,
                end: e,
                level,
                message: format!(
                    "Argument {} (`{}`) {reason}; the constructor of `{}` takes `{}` there. The provider matches the constructor by type.",
                    k + 1,
                    shorten(&text[s..e]),
                    dto.simple,
                    only.params[k]
                ),
            });
        }
    } else {
        let level = if verdicts.iter().all(|v| v.iter().any(|f| matches!(f, Fit::No { level: "error", .. }))) { "error" } else { "warning" };
        out.push(Problem {
            start: call.name_span.0,
            end: call.name_span.1,
            level,
            message: format!("None of the constructors of `{}` that take {n} arguments accepts the types these have.", dto.simple),
        });
    }
}

fn shorten(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 40 { format!("{}…", one.chars().take(40).collect::<String>()) } else { one }
}

// ── what an argument is ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum ArgTy {
    Null,
    Known(String),
}

fn boxed(simple: &str) -> &str {
    match simple {
        "int" => "Integer",
        "long" => "Long",
        "boolean" => "Boolean",
        "double" => "Double",
        "float" => "Float",
        "short" => "Short",
        "byte" => "Byte",
        "char" => "Character",
        other => other,
    }
}

fn is_primitive(simple: &str) -> bool {
    boxed(simple) != simple
}

fn simple_of(ty: &str) -> String {
    let stripped = strip_generics(ty);
    stripped.rsplit('.').next().unwrap_or(&stripped).trim().to_string()
}

/// The type of one select item, when it is certain.
fn arg_ty(model: &JpaModel, scope: &crate::hql_complete::Aliases<'_>, toks: &[Lexeme], text: &str) -> Option<ArgTy> {
    // `x as alias` — the alias is the select item's name, not part of its type.
    let toks = match toks {
        [rest @ .., a, name] if a.is("as") && name.kind == Kind::Word => rest,
        all => all,
    };
    let first = toks.first()?;
    if let [only] = toks {
        return match only.kind {
            Kind::Str => Some(ArgTy::Known("String".into())),
            Kind::Word if only.word == "null" => Some(ArgTy::Null),
            Kind::Word if only.word == "true" || only.word == "false" => Some(ArgTy::Known("Boolean".into())),
            _ => None,
        };
    }
    if first.is("case") && toks.last().is_some_and(|l| l.is("end")) {
        return case_ty(model, scope, toks, text);
    }
    // `fn(…)`
    if first.kind == Kind::Word && toks.get(1).map(|t| t.kind) == Some(Kind::Open) && toks.last().map(|t| t.kind) == Some(Kind::Close) {
        return match first.word.as_str() {
            "count" => Some(ArgTy::Known("Long".into())),
            "upper" | "lower" | "trim" | "concat" | "substring" | "str" => Some(ArgTy::Known("String".into())),
            "length" | "locate" => Some(ArgTy::Known("Integer".into())),
            _ => None,
        };
    }
    path_ty(model, scope, toks, text)
}

/// `alias.field(.field)*` to an entity's scalar field.
fn path_ty(model: &JpaModel, scope: &crate::hql_complete::Aliases<'_>, toks: &[Lexeme], text: &str) -> Option<ArgTy> {
    let mut segments: Vec<&str> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match (i % 2, t.kind) {
            (0, Kind::Word) => segments.push(t.text(text)),
            (1, Kind::Other) if t.text(text) == "." => {}
            _ => return None,
        }
    }
    if toks.len() % 2 == 0 || segments.len() < 2 {
        return None;
    }
    let mut entity = *scope.get(segments[0])?;
    for (i, name) in segments.iter().enumerate().skip(1) {
        let fields = model.fields_of(entity);
        let field = fields.iter().find(|f| f.name == *name && !f.transient)?;
        if i == segments.len() - 1 {
            if !field.relation.is_empty() || field.embedded {
                return None;
            }
            return Some(ArgTy::Known(boxed(&simple_of(&field.type_text)).to_string()));
        }
        if field.relation.is_empty() {
            return None;
        }
        entity = model.entity(&field.target)?;
    }
    None
}

/// A `CASE`'s type: what its branches agree on, `NULL` aside.
fn case_ty(model: &JpaModel, scope: &crate::hql_complete::Aliases<'_>, toks: &[Lexeme], text: &str) -> Option<ArgTy> {
    if toks.iter().filter(|t| t.is("case")).count() > 1 {
        return None;
    }
    let (mut depth, mut branches, mut from): (usize, Vec<&[Lexeme]>, Option<usize>) = (0, Vec::new(), None);
    for (i, t) in toks.iter().enumerate() {
        match t.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Word if depth == 0 && (t.word == "then" || t.word == "else") => {
                if let Some(f) = from.take() {
                    branches.push(&toks[f..i]);
                }
                from = Some(i + 1);
            }
            Kind::Word if depth == 0 && (t.word == "when" || t.word == "end") => {
                if let Some(f) = from.take() {
                    branches.push(&toks[f..i]);
                }
            }
            _ => {}
        }
    }
    let mut agreed: Option<ArgTy> = None;
    for b in branches {
        match arg_ty(model, scope, b, text)? {
            ArgTy::Null => {}
            known => match &agreed {
                None => agreed = Some(known),
                Some(a) if *a == known => {}
                Some(_) => return None,
            },
        }
    }
    agreed
}

// ── whether it fits ─────────────────────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
enum Fit {
    Yes,
    Unknown,
    No { level: &'static str, reason: String },
}

const NUMERIC: &[&str] = &["Integer", "Long", "Short", "Byte", "Double", "Float", "BigDecimal", "BigInteger"];
const OTHER_BASIC: &[&str] = &["String", "Boolean", "Character", "Date", "Timestamp", "Time", "LocalDate", "LocalDateTime", "LocalTime", "Instant", "UUID"];

fn basic(simple: &str) -> bool {
    NUMERIC.contains(&simple) || OTHER_BASIC.contains(&simple)
}

fn fit(param: &str, arg: &ArgTy) -> Fit {
    if param.contains('[') || param.contains("...") {
        return Fit::Unknown;
    }
    let simple = simple_of(param);
    match arg {
        ArgTy::Null if is_primitive(&simple) => Fit::No { level: "error", reason: "is `NULL`, which a primitive cannot take".to_string() },
        ArgTy::Null => Fit::Yes,
        ArgTy::Known(a) => {
            let p = boxed(&simple);
            if p == a || p == "Object" {
                return Fit::Yes;
            }
            if p == "Number" {
                return if NUMERIC.contains(&a.as_str()) { Fit::Yes } else if basic(a) { mismatch(a, "error") } else { Fit::Unknown };
            }
            // `java.util.Date` takes the SQL date types as well.
            if p == "Date" && matches!(a.as_str(), "Timestamp" | "Time") {
                return Fit::Yes;
            }
            if !basic(p) || !basic(a) {
                return Fit::Unknown; // an entity, an enum, a type this crate does not know the family of
            }
            let level = if NUMERIC.contains(&p) && NUMERIC.contains(&a.as_str()) { "warning" } else { "error" };
            mismatch(a, level)
        }
    }
}

fn mismatch(arg: &str, level: &'static str) -> Fit {
    Fit::No { level, reason: format!("is a `{arg}`") }
}

#[cfg(test)]
mod tests;
