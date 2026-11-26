//! Link a projection interface to a DTO that **already exists**: write `static Dto from(Row row)` in it.
//!
//! [`crate::projection_dto`] writes a *new* DTO next to the interface. A project usually has the DTO
//! already — the type its services and controllers hold — and what is missing is only the line that
//! converts a row into one. This writes that line, in the DTO, and refuses to when it cannot be sure
//! the text compiles.
//!
//! ## How the DTO is built
//!
//! Read off the declaration, in the order Java would use them:
//!
//! 1. a **record** — its canonical constructor, the components in order;
//! 2. a class with **constructors** — the one with the most parameters whose names are all fields of
//!    the class (the names are how a parameter is matched to a getter; a constructor of other names
//!    is not guessed at);
//! 3. no constructor and `@Value` / `@AllArgsConstructor` — the all-args constructor Lombok writes,
//!    fields in declaration order;
//! 4. no constructor and nothing else (or `@NoArgsConstructor`) — the default constructor and the
//!    **setters** — written, or Lombok's `@Setter` / `@Data`.
//!
//! Anything else — `@Builder`, `@Data` over final fields, several constructors that tie — is *not
//! built*, and the reason is the message: a wrong guess at an argument order compiles whenever two
//! neighbours share a type, which is the worst way to be wrong.
//!
//! ## Two places use this
//!
//! Alt+Enter on a DTO's header offers it for every projection whose getters cover the DTO; the
//! Projection dialog writes it into the DTO the user picked, for the interface it is writing. The
//! rules — which names match, which types are compatible — are here, so the two cannot drift.

use bennu_ext::prelude::{ExtEdit, ExtIntention};

use crate::index::JavaUnit;
use crate::mapping_fix::{import_edit, Edit};
use crate::model::{capitalize, JpaModel};
use crate::projection_dto::{caret_on_header, closing_brace};
use crate::scan::{scan_java, TypeFacts};

/// How a DTO is constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Build {
    /// `new Dto(a, b)` — the property each argument takes, in order.
    Ctor(Vec<String>),
    /// `new Dto()` then `setX(…)` — the properties that have a setter.
    Setters(Vec<String>),
    /// Not buildable from here, and why.
    Unknown(&'static str),
}

/// What a DTO holds and how it is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtoShape {
    pub name: String,
    /// `(property, type as written)` in declaration order.
    pub props: Vec<(String, String)>,
    pub build: Build,
    /// The parameter types (as written) of the static `from` methods it already has.
    pub from_params: Vec<String>,
}

fn has(t: &TypeFacts, ann: &str) -> bool {
    t.annotations.iter().any(|a| a.name == ann)
}

/// The shape of a class or record, or `None` for any other kind of type.
pub fn shape_of(t: &TypeFacts, method: &str) -> Option<DtoShape> {
    if !matches!(t.kind, "class" | "record") || t.is_abstract {
        return None;
    }
    let props: Vec<(String, String)> =
        t.fields.iter().filter(|f| !f.is_static).map(|f| (f.name.clone(), f.type_text.clone())).collect();
    let from_params = t
        .methods
        .iter()
        .filter(|m| m.is_static && m.name == method && m.params.len() == 1)
        .map(|m| m.params[0].type_text.clone())
        .collect();
    let names: Vec<String> = props.iter().map(|(n, _)| n.clone()).collect();
    let build = if t.kind == "record" {
        Build::Ctor(names)
    } else {
        class_build(t, &names)
    };
    Some(DtoShape { name: t.name.clone(), props, build, from_params })
}

fn class_build(t: &TypeFacts, names: &[String]) -> Build {
    let ctors: Vec<_> = t.methods.iter().filter(|m| m.is_constructor).collect();
    if !ctors.is_empty() {
        // Only a constructor whose every parameter is a field, and the widest of those.
        let usable: Vec<Vec<String>> = ctors
            .iter()
            .map(|c| c.params.iter().map(|p| p.name.clone()).collect::<Vec<_>>())
            .filter(|ps: &Vec<String>| !ps.is_empty() && ps.iter().all(|p| names.contains(p)))
            .collect();
        let widest = usable.iter().map(Vec::len).max();
        let mut best = usable.iter().filter(|u| Some(u.len()) == widest);
        return match (best.next(), best.next()) {
            (Some(only), None) => Build::Ctor(only.clone()),
            (Some(_), Some(_)) => Build::Unknown("several constructors take the same number of fields — which one to call is not guessed"),
            (None, _) if ctors.iter().any(|c| c.params.is_empty()) => setters(t, names),
            (None, _) => Build::Unknown("no constructor whose parameters are the DTO's fields"),
        };
    }
    if has(t, "Builder") {
        return Build::Unknown("it is built with @Builder — add a constructor, or write the call by hand");
    }
    if has(t, "Value") || has(t, "AllArgsConstructor") {
        return Build::Ctor(names.to_vec());
    }
    if has(t, "Data") && t.fields.iter().any(|f| !f.is_static && f.is_final) {
        return Build::Unknown("@Data takes final fields in a constructor — add @AllArgsConstructor");
    }
    if has(t, "RequiredArgsConstructor") {
        return Build::Unknown("@RequiredArgsConstructor takes only the final fields");
    }
    setters(t, names)
}

fn setters(t: &TypeFacts, names: &[String]) -> Build {
    let on_type = has(t, "Setter") || has(t, "Data");
    let settable = names
        .iter()
        .filter(|n| {
            let setter = format!("set{}", capitalize(n));
            on_type
                || t.methods.iter().any(|m| m.name == setter && m.params.len() == 1)
                || t.fields.iter().any(|f| &f.name == *n && f.annotations.iter().any(|a| a.name == "Setter"))
        })
        .cloned()
        .collect();
    Build::Setters(settable)
}

// ── types ───────────────────────────────────────────────────────────────────────────────

/// Drop package qualifiers and whitespace: `java.util.List<a.B>` → `List<B>`.
fn plain(ty: &str) -> String {
    fn flush(word: &mut String, out: &mut String) {
        out.push_str(word.rsplit('.').next().unwrap_or(""));
        word.clear();
    }
    let (mut out, mut word) = (String::new(), String::new());
    for c in ty.chars().filter(|c| !c.is_whitespace()) {
        if c.is_alphanumeric() || matches!(c, '_' | '$' | '.') {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

const BOXES: &[(&str, &str)] = &[
    ("int", "Integer"), ("long", "Long"), ("boolean", "Boolean"), ("double", "Double"),
    ("float", "Float"), ("short", "Short"), ("byte", "Byte"), ("char", "Character"),
];

#[derive(Debug, PartialEq, Eq)]
enum Fit {
    Same,
    /// A boxed value into a primitive: compiles, and throws when the row holds null.
    Unboxes,
    Different,
}

/// Whether a getter's type can be handed to a slot of the DTO's type.
fn fit(slot: &str, got: &str) -> Fit {
    let (slot, got) = (plain(slot), plain(got));
    if slot == got {
        return Fit::Same;
    }
    for (prim, boxed) in BOXES {
        if slot == *prim && got == *boxed {
            return Fit::Unboxes;
        }
        if slot == *boxed && got == *prim {
            return Fit::Same;
        }
    }
    Fit::Different
}

// ── the link ────────────────────────────────────────────────────────────────────────────

/// One getter of the row the DTO is built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Getter {
    pub property: String,
    pub type_text: String,
    /// `getName` — what is called on the row.
    pub method: String,
}

/// The row type: its fully qualified name (to import it) and its getters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSource {
    pub fqcn: String,
    pub getters: Vec<Getter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// `error` | `warning` | `info`.
    pub level: &'static str,
    pub message: String,
}

fn problem(level: &'static str, message: impl Into<String>) -> Problem {
    Problem { level, message: message.into() }
}

/// What it takes to write the link into a DTO's file.
#[derive(Debug, Clone, Default)]
pub struct LinkWrite {
    /// Empty when `blocked`.
    pub edits: Vec<Edit>,
    /// The method as it is written, for a preview.
    pub method: String,
    pub problems: Vec<Problem>,
}

impl LinkWrite {
    pub fn blocked(&self) -> bool {
        self.problems.iter().any(|p| p.level == "error")
    }
}

/// The type name as it is written in a file of package `own`, and the import it needs: a nested
/// `p.Repo.Row` is `Repo.Row` with `p.Repo` imported; a type of the same package needs none.
fn reference(fqcn: &str, own: &str) -> (String, Option<String>) {
    let segments: Vec<&str> = fqcn.split('.').collect();
    let first_type = segments.iter().position(|s| s.chars().next().is_some_and(char::is_uppercase)).unwrap_or(segments.len() - 1);
    let pkg = segments[..first_type].join(".");
    let written = segments[first_type..].join(".");
    let import = (pkg != own && !pkg.is_empty()).then(|| format!("{pkg}.{}", segments[first_type]));
    (written, import)
}

/// Write `static <Dto> <method>(<Row> row)` into the DTO named `dto` (its simple or qualified name)
/// declared in `text`.
pub fn write_link(path: &str, text: &str, dto: &str, src: &LinkSource, method: &str) -> LinkWrite {
    let mut out = LinkWrite::default();
    let Some(facts) = scan_java(path, text) else {
        out.problems.push(problem("error", "the DTO's file could not be read"));
        return out;
    };
    let Some(t) = facts.types.iter().find(|t| t.fqcn == dto || t.name == dto) else {
        out.problems.push(problem("error", format!("`{dto}` is not declared in that file")));
        return out;
    };
    let Some(shape) = shape_of(t, method) else {
        out.problems.push(problem("error", format!("`{}` is not a class or a record", t.name)));
        return out;
    };
    let (row, import) = reference(&src.fqcn, &facts.package);
    let row_simple = row.rsplit('.').next().unwrap_or(&row).to_string();
    out.problems = check(&shape, src, &row_simple, method);
    if out.blocked() {
        return out;
    }
    let body = method_text(&shape, src, &row, method);
    let Some((at, text_in)) = insertion(text, t, &body, &row) else {
        out.problems.push(problem("error", "the closing brace of the DTO is not on a line of its own — nowhere certain to write"));
        return out;
    };
    out.method = body;
    out.edits.push(Edit::insert(at, text_in));
    if let Some(i) = import {
        let unit = JavaUnit { facts: facts.clone(), text: text.to_string() };
        out.edits.extend(import_edit(&unit, &i));
    }
    out
}

/// Everything wrong or worth knowing about linking `shape` to `src`.
fn check(shape: &DtoShape, src: &LinkSource, row_simple: &str, method: &str) -> Vec<Problem> {
    let mut out = Vec::new();
    if shape.from_params.iter().any(|p| plain(p) == row_simple) {
        out.push(problem("error", format!("`{}` already has {method}({row_simple})", shape.name)));
    }
    if shape.props.is_empty() {
        out.push(problem("error", format!("`{}` has no fields to fill", shape.name)));
    }
    let getter = |p: &str| src.getters.iter().find(|g| g.property == p);
    match &shape.build {
        Build::Unknown(why) => out.push(problem("error", *why)),
        Build::Ctor(args) => {
            for name in args {
                if getter(name).is_none() {
                    out.push(problem("error", format!("`{name}` has no source — the constructor needs it and {row_simple} has no `get{}()`", capitalize(name))));
                }
            }
        }
        Build::Setters(settable) => {
            for (name, _) in &shape.props {
                match (getter(name), settable.contains(name)) {
                    (Some(_), false) => out.push(problem("error", format!("`{name}` has no setter — add one, or @Setter"))),
                    (None, true) => out.push(problem("warning", format!("`{name}` is left unset — {row_simple} has no `get{}()`", capitalize(name)))),
                    _ => {}
                }
            }
        }
    }
    for (name, ty) in &shape.props {
        let Some(g) = getter(name) else { continue };
        let used = match &shape.build {
            Build::Ctor(args) => args.contains(name),
            Build::Setters(s) => s.contains(name),
            Build::Unknown(_) => false,
        };
        if !used {
            continue;
        }
        match fit(ty, &g.type_text) {
            Fit::Same => {}
            Fit::Unboxes => out.push(problem("warning", format!("`{name}` is {ty} and the row gives {} — a null row value throws", g.type_text))),
            Fit::Different => out.push(problem("error", format!("`{name}` is {ty} in the DTO and {} in {row_simple}", g.type_text))),
        }
    }
    let unused: Vec<&str> = src
        .getters
        .iter()
        .filter(|g| !shape.props.iter().any(|(n, _)| *n == g.property))
        .map(|g| g.property.as_str())
        .collect();
    if !unused.is_empty() {
        out.push(problem("info", format!("{} not used by the DTO: {}", row_simple, unused.join(", "))));
    }
    out
}

/// The method, unindented.
fn method_text(shape: &DtoShape, src: &LinkSource, row: &str, method: &str) -> String {
    let call = |name: &str| src.getters.iter().find(|g| g.property == name).map(|g| format!("row.{}()", g.method)).unwrap_or_default();
    let dto = &shape.name;
    match &shape.build {
        Build::Ctor(args) => {
            let args = args.iter().map(|a| call(a)).collect::<Vec<_>>().join(", ");
            format!("public static {dto} {method}({row} row) {{\n    return new {dto}({args});\n}}\n")
        }
        Build::Setters(settable) => {
            let mut s = format!("public static {dto} {method}({row} row) {{\n    {dto} dto = new {dto}();\n");
            for (name, _) in &shape.props {
                if settable.contains(name) && src.getters.iter().any(|g| &g.property == name) {
                    s.push_str(&format!("    dto.set{}({});\n", capitalize(name), call(name)));
                }
            }
            s.push_str("    return dto;\n}\n");
            s
        }
        Build::Unknown(_) => String::new(),
    }
}

/// Where the method goes — before the closing brace of the type — and the text with its indentation.
fn insertion(source: &str, t: &TypeFacts, body: &str, row: &str) -> Option<(usize, String)> {
    let close = closing_brace(source, t.name_offset)?;
    let line_start = source[..close].rfind('\n').map_or(0, |i| i + 1);
    // The brace must open its own line, or "before the line" would land inside the declaration.
    if !source[line_start..close].trim().is_empty() {
        return None;
    }
    let base = &source[line_start..close];
    let member_at = t.fields.iter().map(|f| f.name_offset).chain(t.methods.iter().map(|m| m.name_offset)).min();
    let step = member_at
        .map(|at| {
            let ls = source[..at].rfind('\n').map_or(0, |i| i + 1);
            source[ls..].chars().take_while(|c| *c == ' ' || *c == '\t').collect::<String>()
        })
        .and_then(|indent| indent.strip_prefix(base).filter(|s| !s.is_empty()).map(str::to_string))
        .unwrap_or_else(|| "    ".to_string());
    let pad = format!("{base}{step}");
    let indented = body
        .lines()
        .map(|l| if l.is_empty() { String::new() } else { format!("{pad}{l}") })
        .collect::<Vec<_>>()
        .join("\n");
    let simple = row.rsplit('.').next().unwrap_or(row);
    Some((line_start, format!("\n{pad}/** Builds the DTO from a row of {simple}. */\n{indented}\n")))
}

// ── Alt+Enter ───────────────────────────────────────────────────────────────────────────

/// How many projections are offered at once.
const OFFERS: usize = 3;

/// "Add `from(Row)`" on the header of a DTO, for each projection whose getters can fill it.
///
/// Offered only when the text certainly compiles — the same bar as everything the host applies with
/// one keystroke — and the closest-sized projections first: a DTO of five fields and a row of five
/// getters is the pair somebody meant.
pub fn intentions(model: &JpaModel, path: &str, source: &str, offset: usize) -> Vec<ExtIntention> {
    if !(source.contains("class") || source.contains("record")) || model.projections.is_empty() {
        return Vec::new();
    }
    let Some(facts) = scan_java(path, source) else { return Vec::new() };
    for t in &facts.types {
        if !caret_on_header(source, t.name_offset, offset) || model.entity(&t.fqcn).is_some() {
            continue;
        }
        let Some(shape) = shape_of(t, "from") else { continue };
        if shape.props.is_empty() {
            continue;
        }
        let mut offers: Vec<(usize, ExtIntention)> = model
            .projections
            .iter()
            .filter(|p| p.kind == "interface" && p.extends.is_empty() && !p.getters.is_empty() && p.fqcn != t.fqcn)
            .filter_map(|p| {
                let src = LinkSource {
                    fqcn: p.fqcn.clone(),
                    getters: p
                        .getters
                        .iter()
                        .map(|g| Getter { property: g.property.clone(), type_text: g.type_text.clone(), method: g.method.clone() })
                        .collect(),
                };
                let w = write_link(path, source, &t.fqcn, &src, "from");
                if w.blocked() || w.edits.is_empty() {
                    return None;
                }
                let gap = src.getters.len().abs_diff(shape.props.len());
                let edits = w.edits.iter().map(|e| ExtEdit::replace(e.start, e.end, e.text.clone())).collect();
                Some((
                    gap,
                    ExtIntention {
                        id: format!("jpa.projection.link.{}", p.simple),
                        label: format!("Add from({}) to {} — build it from a row of the projection", p.simple, t.name),
                        edits,
                    },
                ))
            })
            .collect();
        offers.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.label.cmp(&b.1.label)));
        return offers.into_iter().take(OFFERS).map(|(_, i)| i).collect();
    }
    Vec::new()
}

#[cfg(test)]
mod tests;
