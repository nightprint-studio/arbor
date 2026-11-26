//! Finding where a Java file **puts a value on the session** (or the request) — the half of
//! `session_types` that reads one file's syntax tree and nothing else.
//!
//! What is read as a write is deliberately wider than `session.put("k", v)`, because legacy code
//! spells it a dozen ways and the one that is missed is the one a hover is then missing for:
//!
//! - the receiver is **a session by its name** (`session`, `getSession()`, `sessione`, `sessionMap`)
//!   or **by its declaration**: a variable of type `HttpSession`, one initialised from a call to
//!   `getSession()`, and — in a class that `implements SessionAware` — its `Map` fields, which is the
//!   whole of how a Struts action holds the session under any name the author liked;
//! - the key is a string literal **or a constant**: `session.put(Costanti.DETT_ELENCHI, x)` is how a
//!   project that has more than a handful of keys writes them, and the constant's value is read from
//!   its declaration (`static final String`, or any field of an interface).
//!
//! Nothing here asks what the *value* is — that is an inference, and the caller's.

use std::collections::HashSet;

use bennu_web::prelude::AttrScope;
use tree_sitter::Node;

/// How a write names its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Key {
    /// `"dettElenchi"`.
    Literal(String),
    /// `DETT_ELENCHI` or `Costanti.DETT_ELENCHI` — the value is in the constant's declaration.
    Constant { owner: Option<String>, name: String },
}

/// One put: which map, under which key, with which value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Write {
    pub scope: AttrScope,
    pub key: Key,
    /// Byte span of the value expression.
    pub value: (usize, usize),
    /// Byte span of the key as written (inside its quotes, for a literal) — where a go-to lands.
    pub key_span: (usize, usize),
    /// The simple name of the class the write is in — which constant an unqualified key means.
    pub owner: String,
}

/// A `String` constant: `static final String NAME = "value"`, or a field of an interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Constant {
    pub owner: String,
    pub name: String,
    pub value: String,
}

/// What one file holds.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    pub writes: Vec<Write>,
    pub constants: Vec<Constant>,
}

/// The writes and the constants of a Java `source`.
pub(crate) fn scan(source: &str) -> Scan {
    // Most of a project has nothing to do with sessions or constants; the parse is what costs.
    let wants_writes = source.contains("ession") || source.contains("equest");
    let wants_constants = source.contains("static final String") || source.contains("interface");
    if !wants_writes && !wants_constants {
        return Scan::default();
    }
    let Some(tree) = bennu_java::prelude::parse_java(source) else { return Scan::default() };
    let root = tree.root_node();
    let aliases = if wants_writes { Aliases::of(root, source) } else { Aliases::default() };
    let mut out = Scan::default();
    let mut todo = vec![root];
    while let Some(node) = todo.pop() {
        match node.kind() {
            "method_invocation" if wants_writes => out.writes.extend(write_of(node, source, &aliases)),
            // An interface's fields are `constant_declaration`s in the grammar.
            "field_declaration" | "constant_declaration" if wants_constants => constants_of(node, source, &mut out.constants),
            _ => {}
        }
        let mut cursor = node.walk();
        todo.extend(node.children(&mut cursor));
    }
    out.writes.sort_by_key(|w| w.value.0);
    out
}

/// The value of a key: a literal is its own, a constant is read from where it is declared.
///
/// `owner` is the class the write sits in, tried first for an unqualified name — a class that
/// declares its own `KEY` and writes `session.put(KEY, …)` means that one — and the name alone is
/// taken only when every constant of that name has the same value. Two `NAME`s with different values
/// and nothing to tell them apart is an ambiguity, and the key is dropped rather than guessed.
pub(crate) fn resolve_key(key: &Key, owner: &str, constants: &[Constant]) -> Option<String> {
    let Key::Constant { owner: qualifier, name } = key else {
        let Key::Literal(value) = key else { return None };
        return Some(value.clone());
    };
    let by_name: Vec<&Constant> = constants.iter().filter(|c| &c.name == name).collect();
    let unique = |list: &[&Constant]| -> Option<String> {
        let first = list.first()?;
        list.iter().all(|c| c.value == first.value).then(|| first.value.clone())
    };
    if let Some(q) = qualifier {
        let owned: Vec<&Constant> = by_name.iter().copied().filter(|c| &c.owner == q).collect();
        if let Some(v) = unique(&owned) {
            return Some(v);
        }
    }
    let own: Vec<&Constant> = by_name.iter().copied().filter(|c| c.owner == owner).collect();
    unique(&own).or_else(|| unique(&by_name))
}

// ── receivers ───────────────────────────────────────────────────────────────────────

/// Names that hold a session or a request by how they are **declared**.
#[derive(Debug, Default)]
struct Aliases {
    session: HashSet<String>,
    request: HashSet<String>,
}

const SESSION_TYPES: &[&str] = &["HttpSession", "PortletSession"];
const REQUEST_TYPES: &[&str] = &["HttpServletRequest", "ServletRequest", "PortletRequest", "ActionRequest", "RenderRequest"];

impl Aliases {
    fn of(root: Node<'_>, source: &str) -> Self {
        let mut out = Aliases::default();
        let mut todo = vec![root];
        while let Some(node) = todo.pop() {
            match node.kind() {
                "local_variable_declaration" | "field_declaration" => out.declaration(node, source),
                "formal_parameter" => {
                    if let (Some(ty), Some(name)) = (type_of(node, source), text_of(node.child_by_field_name("name"), source)) {
                        out.by_type(&ty, name);
                    }
                }
                _ => {}
            }
            let mut cursor = node.walk();
            todo.extend(node.children(&mut cursor));
        }
        out
    }

    fn declaration(&mut self, node: Node<'_>, source: &str) {
        let Some(ty) = type_of(node, source) else { return };
        // A Struts action holds its session in whatever `Map` field its `setSession(Map)` fills.
        let in_session_aware = node.kind() == "field_declaration" && enclosing_class_header(node, source).is_some_and(|h| h.contains("SessionAware"));
        let mut cursor = node.walk();
        for declarator in node.children(&mut cursor).filter(|c| c.kind() == "variable_declarator") {
            let Some(name) = text_of(declarator.child_by_field_name("name"), source) else { continue };
            self.by_type(&ty, name);
            if in_session_aware && ty.starts_with("Map") {
                self.session.insert(name.to_string());
            }
            // `Map<String, Object> s = ActionContext.getContext().getSession();`
            if text_of(declarator.child_by_field_name("value"), source).is_some_and(|v| v.contains("getSession")) {
                self.session.insert(name.to_string());
            }
        }
    }

    fn by_type(&mut self, ty: &str, name: &str) {
        let simple = ty.split('<').next().unwrap_or(ty).rsplit('.').next().unwrap_or(ty).trim();
        if SESSION_TYPES.contains(&simple) {
            self.session.insert(name.to_string());
        } else if REQUEST_TYPES.contains(&simple) {
            self.request.insert(name.to_string());
        }
    }
}

fn text_of<'s>(node: Option<Node<'_>>, source: &'s str) -> Option<&'s str> {
    node?.utf8_text(source.as_bytes()).ok()
}

fn type_of(node: Node<'_>, source: &str) -> Option<String> {
    text_of(node.child_by_field_name("type"), source).map(str::to_string)
}

/// The text of the enclosing class from its start to its body — modifiers, name and `implements`.
fn enclosing_class_header<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if n.kind() == "class_declaration" {
            let body = n.child_by_field_name("body")?;
            return source.get(n.start_byte()..body.start_byte());
        }
        cur = n.parent();
    }
    None
}

/// The simple name of the nearest enclosing type.
fn enclosing_type(node: Node<'_>, source: &str) -> (String, bool) {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if matches!(n.kind(), "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration") {
            let name = text_of(n.child_by_field_name("name"), source).unwrap_or("").to_string();
            return (name, n.kind() == "interface_declaration");
        }
        cur = n.parent();
    }
    (String::new(), false)
}

// ── a write ─────────────────────────────────────────────────────────────────────────

fn write_of(node: Node<'_>, source: &str, aliases: &Aliases) -> Option<Write> {
    let name = text_of(node.child_by_field_name("name"), source)?;
    let receiver = text_of(node.child_by_field_name("object"), source)?;
    let bare = receiver.strip_prefix("this.").unwrap_or(receiver);
    let lower = receiver.to_ascii_lowercase();
    // Session before request: `request.getSession().setAttribute(…)` says both.
    let session = aliases.session.contains(bare) || lower.contains("session");
    let request = aliases.request.contains(bare) || lower.contains("request");
    let scope = match name {
        "put" | "putValue" | "setAttribute" if session => AttrScope::Session,
        "setAttribute" if request => AttrScope::Request,
        _ => return None,
    };
    let args = node.child_by_field_name("arguments")?;
    let mut cursor = args.walk();
    let params: Vec<Node<'_>> = args.named_children(&mut cursor).filter(|n| !n.kind().ends_with("comment")).collect();
    let [key, value] = params.as_slice() else { return None };
    let (key_value, key_span) = key_of(*key, source)?;
    let (owner, _) = enclosing_type(node, source);
    Some(Write { scope, key: key_value, value: (value.start_byte(), value.end_byte()), key_span, owner })
}

fn key_of(key: Node<'_>, source: &str) -> Option<(Key, (usize, usize))> {
    let text = key.utf8_text(source.as_bytes()).ok()?;
    match key.kind() {
        "string_literal" => {
            let inner = text.strip_prefix('"')?.strip_suffix('"')?;
            // An escape means the string is not what it looks like, and a key is matched by spelling.
            if inner.is_empty() || inner.contains('\\') {
                return None;
            }
            Some((Key::Literal(inner.to_string()), (key.start_byte() + 1, key.end_byte().saturating_sub(1))))
        }
        "identifier" => Some((Key::Constant { owner: None, name: text.to_string() }, (key.start_byte(), key.end_byte()))),
        "field_access" => {
            let object = text_of(key.child_by_field_name("object"), source)?;
            let field = text_of(key.child_by_field_name("field"), source)?;
            let owner = object.rsplit('.').next().unwrap_or(object).to_string();
            Some((Key::Constant { owner: Some(owner), name: field.to_string() }, (key.start_byte(), key.end_byte())))
        }
        _ => None,
    }
}

// ── constants ───────────────────────────────────────────────────────────────────────

fn constants_of(field: Node<'_>, source: &str, out: &mut Vec<Constant>) {
    let (owner, in_interface) = enclosing_type(field, source);
    let modifiers = field.children(&mut field.walk()).find(|c| c.kind() == "modifiers").and_then(|m| m.utf8_text(source.as_bytes()).ok()).unwrap_or("");
    // A field of an interface is a constant whatever it says; elsewhere it has to say so.
    let constant = in_interface || (modifiers.contains("static") && modifiers.contains("final"));
    if !constant || type_of(field, source).as_deref() != Some("String") {
        return;
    }
    let mut cursor = field.walk();
    for declarator in field.children(&mut cursor).filter(|c| c.kind() == "variable_declarator") {
        let (Some(name), Some(value)) = (text_of(declarator.child_by_field_name("name"), source), declarator.child_by_field_name("value")) else {
            continue;
        };
        if value.kind() != "string_literal" {
            continue;
        }
        let Ok(text) = value.utf8_text(source.as_bytes()) else { continue };
        let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else { continue };
        if !inner.contains('\\') {
            out.push(Constant { owner: owner.clone(), name: name.to_string(), value: inner.to_string() });
        }
    }
}

#[cfg(test)]
mod tests;
