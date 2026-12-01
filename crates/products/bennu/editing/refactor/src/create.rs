//! **Create method** — write the method a call is already asking for.
//!
//! ## Why this is a fix and not an offer
//!
//! Every other transform in this crate is offered wherever it applies, because "can this be
//! extracted" is a question about the text. "Does this method exist" is not: it is a question about
//! the whole classpath, and a class that inherits `handle()` from a superclass three jars away
//! looks, in this file, exactly like one that is calling a method nobody wrote.
//!
//! So nothing here decides that. The **resolver** decides, by emitting `unknown-member` /
//! `unresolved-symbol`, and this renders the repair for the span it points at. That is the same
//! split the rest of the editor makes — text-only fixes in the pure crate, type-aware ones where
//! the types are — and it is why [`create_method`] takes a span rather than a caret.
//!
//! ## What the signature is read from
//!
//! The call site is a specification, and a surprisingly complete one:
//!
//! * **parameter types** — a literal is its own type; an argument that is a local, a parameter or a
//!   field of this class is that declaration's type, copied verbatim so the signature reads like the
//!   code around it; anything else is `Object`, which is honest rather than clever.
//! * **parameter names** — an argument that is a name keeps it. `total(count, 3)` writes
//!   `total(int count, int arg2)`, and the one name the call gave us is worth more than two
//!   invented ones.
//! * **the return type** — from what the call's result is used AS: nothing (`void`), a declared
//!   local's type, the enclosing method's return type under a `return`, `boolean` in a condition.
//! * **`static`** — a call from a static method must reach a static one, or the stub does not
//!   compile at the only site that asked for it.
//!
//! The body is `throw new UnsupportedOperationException`, which is the one body that compiles for
//! every return type — including `void` — and fails loudly rather than returning a plausible `null`.

use bennu_java::prelude::JavaCodeStyle;
use tree_sitter::Node;

use crate::plan::{EditSelection, Outcome, Plan, RefactorEdit, Refusal};
use crate::selection::{descendants, enclosing_callable, enclosing_type, indent_at, is_static, newline, node_at, text};

const ID: (&str, &str) = ("create-method", "Create method");

/// What a **resolver** knows about a call site, for the places the text alone cannot say.
///
/// This crate reads the tree and nothing else, so an argument that is a literal or a plain local is
/// typed from its declaration and everything else — `total(order.getCustomer())`,
/// `log(a + b)`, `x = call()` — used to be `Object`. The caller that has a resolver (the editor
/// backend) implements this, and what it answers is written into the signature; what it declines
/// stays `Object`, which is honest rather than clever.
///
/// Both answers are **source text of a type** (`List<Order>`, `int`), already in the form a
/// signature writes — the implementation also knows which imports that text needs.
pub trait CallTypes {
    /// The type of the argument expression `node`.
    fn argument(&self, node: &Node<'_>) -> Option<String>;
    /// The type the position of `call` wants — what its result is assigned to, passed as, or returned as.
    fn result(&self, call: &Node<'_>) -> Option<String>;
}

/// No resolver: every question is declined, and the signature is what the text says.
pub struct NoTypes;

impl CallTypes for NoTypes {
    fn argument(&self, _node: &Node<'_>) -> Option<String> {
        None
    }
    fn result(&self, _call: &Node<'_>) -> Option<String> {
        None
    }
}

/// Plan the method a call at `[start, end)` is asking for.
///
/// `[start, end)` is the diagnostic's span — the call's *name*. A caret works too: pass it as an
/// empty range.
pub fn create_method(root: Node<'_>, source: &str, start: usize, end: usize) -> Outcome {
    create_method_with(root, source, start, end, &NoTypes, &JavaCodeStyle::default())
}

/// [`create_method`], with the types a resolver can add — see [`CallTypes`] — and the parameters
/// written as the code `style` says.
pub fn create_method_with(
    root: Node<'_>,
    source: &str,
    start: usize,
    end: usize,
    types: &dyn CallTypes,
    style: &JavaCodeStyle,
) -> Outcome {
    let (id, label) = ID;
    let at = node_at(root, start)?;
    let call = crate::selection::enclosing(at, &["method_invocation"])?;
    let name_node = call.child_by_field_name("name")?;
    // The span has to be the NAME. A diagnostic on the receiver or on an argument is about
    // something else, and generating a method from it would be answering a question nobody asked.
    if end > start && (name_node.start_byte() > start || name_node.end_byte() < end) {
        return None;
    }
    let name = text(&name_node, source).to_string();

    // A call on another object belongs in that object's class, which is another file. This
    // transform edits one buffer and has no resolver, so it cannot say WHICH file — but the
    // question is answerable, and `foreign_call_at` is the half of it that reads the call site.
    // The refusal stays for a caller that has no resolver to finish the job with.
    if let Some(receiver) = call.child_by_field_name("object") {
        if text(&receiver, source) != "this" {
            return Some(Err(Refusal::new(
                id,
                label,
                format!("`{}` is not this class — create the method in its own file", text(&receiver, source)),
            )));
        }
    }

    let method = enclosing_callable(call)?;
    let type_decl = enclosing_type(call)?;
    if has_method(&type_decl, &name, source) {
        return None; // it exists here; the diagnostic was about something else
    }

    let request = LocalCall {
        params: parameters_for(&call, &method, &type_decl, source, types),
        returns: return_type_for(&call, &method, source, types),
        is_static: is_static(&method, source),
        name,
    };
    Some(Ok(stub_below(&method, source, &request, style)))
}

/// The plan that writes `call`'s stub just below `method` — one placement and one stub for every
/// way a method gets created, so a call and a method reference never produce two shapes.
///
/// The caret lands just inside the body, and the body's placeholder statement is selected, the way
/// IntelliJ leaves it: the stub's body is the only line the user has to replace, and with it
/// selected the first keystroke does.
fn stub_below(method: &Node<'_>, source: &str, call: &LocalCall, style: &JavaCodeStyle) -> Plan {
    let (id, _) = ID;
    let indent = indent_at(source, method.start_byte());
    let nl = newline(source);
    let text = format!("{nl}{nl}{indent}{}", call.render(&indent, nl, style));
    let insert_at = method.end_byte();
    // Just past the body's `{`. Never a fixed count past it: one byte further is the middle of a
    // CRLF, which is where the caret used to land on a Windows file.
    let body_at = text.find('{').map_or(text.len(), |open| open + 1);
    // Derived from the caret rather than from the render, so the two can never point at different
    // bodies.
    let select = placeholder_statement(&text, body_at).map(|(start, end)| EditSelection { edit: 0, start, end });
    Plan::new(
        id,
        &format!("Create method '{}'", call.name),
        vec![RefactorEdit::new(insert_at, insert_at, text, "declaration")],
    )
    .named(call.name.clone())
    .caret_at(insert_at + body_at)
    .selecting(select)
}

/// The statement a body starts with, read from `body_at` (just inside its `{`): `[start, end)` bytes
/// of `text` over the first line of the body, without the indent before it or the newline after.
/// `None` when the body holds nothing to select — its `}` is the next thing written.
fn placeholder_statement(text: &str, body_at: usize) -> Option<(usize, usize)> {
    let rest = text.get(body_at..)?;
    let start = body_at + (rest.len() - rest.trim_start().len());
    let line = &text[start..];
    let statement = line[..line.find(['\r', '\n']).unwrap_or(line.len())].trim_end();
    if statement.is_empty() || statement.starts_with('}') {
        return None;
    }
    Some((start, start + statement.len()))
}

/// Whether this type already declares a method of that name — any arity.
///
/// Any arity on purpose: an overload the call does not match is a *different* diagnostic, and
/// generating a second `handle` beside the first is not what "create method" means.
fn has_method(type_decl: &Node<'_>, name: &str, source: &str) -> bool {
    descendants(*type_decl, "method_declaration").iter().any(|m| {
        m.child_by_field_name("name").is_some_and(|n| text(&n, source) == name)
    })
}

/// A method **this class calls and does not declare**.
///
/// The same reading of a call site [`create_method`] makes, handed back instead of applied — so
/// the completion popup can offer to declare it where a member goes, rather than waiting for the
/// diagnostic and an Alt+Enter. Writing `randomico()` in a method and then `rand` in the class
/// body is a sequence anybody types, and the second half had no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCall {
    pub name: String,
    /// `(type text, parameter name)` per argument, read off the call site.
    pub params: Vec<(String, String)>,
    /// What the call's result is used as: `void` when nothing.
    pub returns: String,
    /// A call from a `static` method must reach a `static` one, or the stub does not compile at
    /// the only site that asked for it.
    pub is_static: bool,
}

impl LocalCall {
    /// The member as source. `private`, because nothing outside this class has asked for it yet —
    /// which is also the narrowest thing that compiles, and the easiest to widen later.
    pub fn render(&self, indent: &str, newline: &str, style: &JavaCodeStyle) -> String {
        let statics = if self.is_static { "static " } else { "" };
        let params = render_params(&self.params, style);
        format!(
            "private {statics}{} {}({params}) {{{newline}{indent}    throw new UnsupportedOperationException(\"TODO: {}\");{newline}{indent}}}",
            self.returns, self.name, self.name
        )
    }

    /// `(String, int) : void` — the shape a completion row shows beside the name.
    pub fn detail(&self) -> String {
        let types: Vec<&str> = self.params.iter().map(|(t, _)| t.as_str()).collect();
        format!("({}) : {}", types.join(", "), self.returns)
    }
}

/// Every method `type_decl` calls on ITSELF and does not declare, one entry per name.
///
/// Only a bare `name(…)` or `this.name(…)`: a call on anything else belongs to another class, and
/// [`foreign_call_at`] is that question. One entry per name because the popup offers a name — two
/// call sites of the same undeclared method are one member to write, and the first is the one
/// whose arguments describe it.
///
/// Says nothing about whether the name is INHERITED — that is a question about the whole
/// classpath, and this crate has no resolver. The caller filters.
pub fn undeclared_calls(source: &str, type_decl: Node<'_>) -> Vec<LocalCall> {
    undeclared_calls_with(source, type_decl, &NoTypes)
}

/// [`undeclared_calls`], with the types a resolver can add — see [`CallTypes`].
pub fn undeclared_calls_with(source: &str, type_decl: Node<'_>, types: &dyn CallTypes) -> Vec<LocalCall> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for call in descendants(type_decl, "method_invocation") {
        // A call on another object — not ours.
        if let Some(receiver) = call.child_by_field_name("object") {
            if text(&receiver, source) != "this" {
                continue;
            }
        }
        let Some(name_node) = call.child_by_field_name("name") else { continue };
        let name = text(&name_node, source).to_string();
        if seen.contains(&name) || has_method(&type_decl, &name, source) {
            continue;
        }
        let Some(method) = enclosing_callable(call) else { continue };
        seen.push(name.clone());
        out.push(LocalCall {
            params: parameters_for(&call, &method, &type_decl, source, types),
            returns: return_type_for(&call, &method, source, types),
            is_static: is_static(&method, source),
            name,
        });
    }
    out
}

/// A method reference to a method **this class** would declare — `this::name`, or `Outer::name`
/// naming the type it is written in.
///
/// As much a request for a method as a call is, and as common a way of making one:
/// `.map(this::toIdentity)` gets written before `toIdentity` exists as often as `toIdentity(jwt)`
/// does. What it cannot say on its own is the signature — a reference has no arguments to read.
/// That is the functional interface it is passed as, which is a resolver's question, so this hands
/// back where the reference is and the caller asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalReference {
    pub name: String,
    /// `Outer::name` asks for a `static` method, `this::name` for an instance one.
    pub is_static: bool,
    /// The whole `method_reference` expression — the node whose target type is the signature.
    pub start: usize,
    pub end: usize,
}

/// Every method reference `type_decl` makes to a method it does not declare, one per name.
///
/// Like [`undeclared_calls`], says nothing about whether the name is inherited; the caller filters.
pub fn undeclared_references(source: &str, type_decl: Node<'_>) -> Vec<LocalReference> {
    let mut out: Vec<LocalReference> = Vec::new();
    for reference in descendants(type_decl, "method_reference") {
        // A reference written inside a nested type is that type's request, not this one's.
        if enclosing_type(reference).map(|t| t.id()) != Some(type_decl.id()) {
            continue;
        }
        let Some(local) = read_local_reference(&reference, source) else { continue };
        if out.iter().any(|r| r.name == local.name) || has_method(&type_decl, &local.name, source) {
            continue;
        }
        out.push(local);
    }
    out
}

/// The reference whose **name** is at `[start, end)` — the span an `unknown-member` diagnostic
/// underlines — when it names a method of the class it is written in that the class does not
/// declare.
pub fn local_reference_at(
    root: Node<'_>,
    source: &str,
    start: usize,
    end: usize,
) -> Option<LocalReference> {
    let at = node_at(root, start)?;
    let reference = crate::selection::enclosing(at, &["method_reference"])?;
    let name = reference.named_child(reference.named_child_count().checked_sub(1)?)?;
    if end > start && (name.start_byte() > start || name.end_byte() < end) {
        return None;
    }
    let local = read_local_reference(&reference, source)?;
    let type_decl = enclosing_type(reference)?;
    (!has_method(&type_decl, &local.name, source)).then_some(local)
}

/// Read `this::name` / `Outer::name` as a request to the class it is written in; `None` for a
/// reference to anything else.
fn read_local_reference<'t>(reference: &Node<'t>, source: &str) -> Option<LocalReference> {
    let mut cursor = reference.walk();
    let children: Vec<Node<'t>> = reference.named_children(&mut cursor).collect();
    let (qualifier, name) = (children.first()?, children.last()?);
    // One named child is `Foo::new`, where the "name" would be the qualifier itself.
    if qualifier.id() == name.id() || name.kind() != "identifier" {
        return None;
    }
    let written = text(qualifier, source);
    let type_decl = enclosing_type(*reference)?;
    let is_static = if written == "this" {
        false
    } else if type_decl.child_by_field_name("name").is_some_and(|n| text(&n, source) == written) {
        true
    } else {
        // `System.out::println`, `list::add` — a method of another class, which this one would
        // never be the place to declare.
        return None;
    };
    Some(LocalReference {
        name: text(name, source).to_string(),
        is_static,
        start: reference.start_byte(),
        end: reference.end_byte(),
    })
}

/// The plan that writes `call` just below the method `anchor` sits in — the placement and the stub
/// [`create_method`] uses, for a signature the caller worked out itself (a method reference's comes
/// from its functional interface, which takes a resolver).
pub fn declare_local_method(
    root: Node<'_>,
    source: &str,
    anchor: usize,
    call: &LocalCall,
    style: &JavaCodeStyle,
) -> Option<Plan> {
    let method = enclosing_callable(node_at(root, anchor)?)?;
    Some(stub_below(&method, source, call, style))
}

/// What a call on **another object** is asking that object's class for.
///
/// The half of "create method" that the call site can answer: the name, the parameter types and
/// names read off the arguments, and the return type read off what the result is used as. What it
/// cannot answer is *which class* — the receiver's type is a question about the whole classpath,
/// and this crate has no resolver. The caller that does resolves it, finds the file, and writes
/// the member there.
///
/// `None` when the span is not the name of a call on a named receiver — a bare call, or
/// `this.foo()`, is [`create_method`]'s, and it writes into the file it is already editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignCall {
    /// The method being called.
    pub name: String,
    /// The receiver **as written** — for the label, so the offer says whose class it goes in.
    pub receiver: String,
    /// `(type text, parameter name)` per argument, in order. The type is written the way the call
    /// site writes it, which is a simple name — so the target file may need an import for it.
    pub params: Vec<(String, String)>,
    /// What the call's result is used as: `void` when nothing, else a declared type.
    pub returns: String,
}

impl ForeignCall {
    /// The member as source: `public`, because it is called from another class. The body is
    /// `throw new UnsupportedOperationException`, which compiles for every return type — `void`
    /// included — and fails loudly rather than returning a plausible `null`.
    pub fn render(&self, indent: &str, newline: &str, style: &JavaCodeStyle) -> String {
        let params = render_params(&self.params, style);
        format!(
            "public {} {}({params}) {{{newline}{indent}    throw new UnsupportedOperationException(\"TODO: {}\");{newline}{indent}}}",
            self.returns, self.name, self.name
        )
    }

    /// Every type the member names, so the caller can import what the target file is missing.
    /// `(String, int) : void` — the shape a completion row shows beside the name, the same one
    /// [`LocalCall::detail`] renders.
    pub fn detail(&self) -> String {
        let types: Vec<&str> = self.params.iter().map(|(t, _)| t.as_str()).collect();
        format!("({}) : {}", types.join(", "), self.returns)
    }

    pub fn type_names(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.params.iter().map(|(t, _)| t.as_str()).collect();
        out.push(&self.returns);
        out
    }
}

/// Read the call at `[start, end)` as a request to **another** class — see [`ForeignCall`].
pub fn foreign_call_at(
    root: Node<'_>,
    source: &str,
    start: usize,
    end: usize,
) -> Option<ForeignCall> {
    foreign_call_at_with(root, source, start, end, &NoTypes)
}

/// [`foreign_call_at`], with the types a resolver can add — see [`CallTypes`].
pub fn foreign_call_at_with(
    root: Node<'_>,
    source: &str,
    start: usize,
    end: usize,
    types: &dyn CallTypes,
) -> Option<ForeignCall> {
    let at = node_at(root, start)?;
    let call = crate::selection::enclosing(at, &["method_invocation"])?;
    let name_node = call.child_by_field_name("name")?;
    if end > start && (name_node.start_byte() > start || name_node.end_byte() < end) {
        return None;
    }
    // A receiver, and not `this`: `this.foo()` and a bare `foo()` are calls on the class being
    // edited, which `create_method` writes into directly.
    let receiver = call.child_by_field_name("object")?;
    let receiver_text = text(&receiver, source).to_string();
    if receiver_text == "this" {
        return None;
    }
    let method = enclosing_callable(call)?;
    let type_decl = enclosing_type(call)?;
    Some(ForeignCall {
        name: text(&name_node, source).to_string(),
        receiver: receiver_text,
        params: parameters_for(&call, &method, &type_decl, source, types),
        returns: return_type_for(&call, &method, source, types),
    })
}

/// `Type name` for every argument of the call.
fn parameters_for(
    call: &Node<'_>,
    method: &Node<'_>,
    type_decl: &Node<'_>,
    source: &str,
    types: &dyn CallTypes,
) -> Vec<(String, String)> {
    let Some(arguments) = call.child_by_field_name("arguments") else { return Vec::new() };
    let mut cursor = arguments.walk();
    let mut taken: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (i, argument) in arguments.named_children(&mut cursor).enumerate() {
        let type_text = argument_type(&argument, method, type_decl, source, types);
        let mut name = argument_name(&argument, source).unwrap_or_else(|| format!("arg{}", i + 1));
        while taken.contains(&name) {
            name = format!("{name}{}", i + 1);
        }
        taken.push(name.clone());
        out.push((type_text, name));
    }
    out
}

/// The parameter list as written in a signature — `final` where the code style says so.
fn render_params(params: &[(String, String)], style: &JavaCodeStyle) -> String {
    params
        .iter()
        .map(|(t, n)| style.param(t, n))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The type of an argument: what the text declares, then what the resolver says, then `Object`.
///
/// The text comes first where it speaks — a declared `List<Order> orders` is copied verbatim, so the
/// signature reads like the code around it. The resolver answers for what the text cannot: a `var`
/// local, a method call, an expression, an array element.
fn argument_type(
    argument: &Node<'_>,
    method: &Node<'_>,
    type_decl: &Node<'_>,
    source: &str,
    types: &dyn CallTypes,
) -> String {
    if let Some(literal) = literal_type(argument, source) {
        return literal;
    }
    // A `var` / `val` local says nothing about its type, so the text declines it — writing `var`
    // into a parameter list is not a worse guess, it is a syntax error.
    let declared = |t: Option<String>| t.filter(|t| !crate::selection::is_inferred_type(t));
    let from_text = match argument.kind() {
        "identifier" => declared(declared_type_of(text(argument, source), method, type_decl, source)),
        "field_access" => declared(
            argument
                .child_by_field_name("field")
                .and_then(|f| declared_type_of(text(&f, source), method, type_decl, source)),
        ),
        "object_creation_expression" | "cast_expression" => {
            argument.child_by_field_name("type").map(|t| text(&t, source).to_string())
        }
        _ => None,
    };
    from_text
        .or_else(|| types.argument(argument))
        .unwrap_or_else(|| "Object".to_string())
}

fn literal_type(node: &Node<'_>, source: &str) -> Option<String> {
    let ty = match node.kind() {
        "string_literal" => "String",
        "character_literal" => "char",
        "true" | "false" => "boolean",
        "decimal_integer_literal" | "hex_integer_literal" | "octal_integer_literal"
        | "binary_integer_literal" => {
            if text(node, source).ends_with(['l', 'L']) {
                "long"
            } else {
                "int"
            }
        }
        "decimal_floating_point_literal" | "hex_floating_point_literal" => {
            if text(node, source).ends_with(['f', 'F']) {
                "float"
            } else {
                "double"
            }
        }
        _ => return None,
    };
    Some(ty.to_string())
}

/// An argument that is a name lends it to the parameter — the one piece of naming the call site
/// actually knows.
fn argument_name(argument: &Node<'_>, source: &str) -> Option<String> {
    match argument.kind() {
        "identifier" => Some(text(argument, source).to_string()),
        "field_access" => argument.child_by_field_name("field").map(|f| text(&f, source).to_string()),
        _ => None,
    }
}

/// The declared type of a name visible here: a local, a parameter, or a field of this class.
fn declared_type_of(
    name: &str,
    method: &Node<'_>,
    type_decl: &Node<'_>,
    source: &str,
) -> Option<String> {
    let named = |declaration: &Node<'_>, declarator: &Node<'_>| -> Option<String> {
        let matches = declarator
            .child_by_field_name("name")
            .is_some_and(|n| text(&n, source) == name);
        let ty = declaration.child_by_field_name("type")?;
        matches.then(|| text(&ty, source).to_string())
    };
    for declaration in descendants(*method, "local_variable_declaration") {
        for declarator in descendants(declaration, "variable_declarator") {
            if let Some(found) = named(&declaration, &declarator) {
                return Some(found);
            }
        }
    }
    for parameter in descendants(*method, "formal_parameter") {
        if parameter.child_by_field_name("name").is_some_and(|n| text(&n, source) == name) {
            return parameter.child_by_field_name("type").map(|t| text(&t, source).to_string());
        }
    }
    for field in descendants(*type_decl, "field_declaration") {
        for declarator in descendants(field, "variable_declarator") {
            if let Some(found) = named(&field, &declarator) {
                return Some(found);
            }
        }
    }
    None
}

/// What the call's result is used as.
fn return_type_for(call: &Node<'_>, method: &Node<'_>, source: &str, types: &dyn CallTypes) -> String {
    // A condition's parentheses are a node of their own, so `if (ready())` reaches the `if` only
    // through them — and without this step every condition answers `Object`.
    let mut node = *call;
    while node.parent().is_some_and(|p| p.kind() == "parenthesized_expression") {
        node = node.parent().unwrap_or(node);
    }
    let call = &node;
    let Some(parent) = call.parent() else { return "void".to_string() };
    // The type a written declaration names, unless it is `var` (which names nothing).
    let named = |t: Option<Node<'_>>| {
        t.map(|t| text(&t, source).to_string()).filter(|t| !crate::selection::is_inferred_type(t))
    };
    let from_text = match parent.kind() {
        // Nobody reads it.
        "expression_statement" => return "void".to_string(),
        // `Foo f = call();` — the declaration says exactly what is wanted.
        "variable_declarator" => named(parent.parent().and_then(|d| d.child_by_field_name("type"))),
        // `return call();` — the enclosing method already declared it.
        "return_statement" => named(method.child_by_field_name("type")),
        // `if (call())`, `while (call())` — the grammar leaves no doubt.
        "if_statement" | "while_statement" | "do_statement" => Some("boolean".to_string()),
        "unary_expression" if text(&parent, source).starts_with('!') => Some("boolean".to_string()),
        _ => None,
    };
    // What the text cannot say — an assignment to a field, a `var`, a position the grammar is silent
    // about — is the resolver's to answer; what it declines stays `Object`.
    from_text.or_else(|| types.result(call)).unwrap_or_else(|| "Object".to_string())
}

/// A type that does not exist, and what the code using it says it should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingType {
    pub name: String,
    /// `class`, `interface` or `@interface` — the declaration keyword, verbatim.
    pub keyword: &'static str,
}

/// Read a missing type off the span an `unresolved-type` diagnostic points at.
///
/// The **use** decides the kind, because it is the only evidence there is and it is usually right:
/// a name in an `implements` clause has to be an interface, a name after `@` has to be an
/// annotation type, and everything else is a class until somebody says otherwise.
pub fn missing_type_at(
    root: Node<'_>,
    source: &str,
    start: usize,
    end: usize,
) -> Option<MissingType> {
    let at = node_at(root, start)?;
    let named = matches!(at.kind(), "type_identifier" | "identifier");
    if !named || (end > start && (at.start_byte() > start || at.end_byte() < end)) {
        return None;
    }
    let name = text(&at, source).to_string();
    // A type name is capitalised, and without that this fires on every unresolved variable —
    // "create class `count`" is not a repair anybody wants offered.
    if !name.chars().next().is_some_and(char::is_uppercase) {
        return None;
    }
    let mut keyword = "class";
    let mut node = at;
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "super_interfaces" | "extends_interfaces" => {
                keyword = "interface";
                break;
            }
            "annotation" | "marker_annotation" => {
                keyword = "@interface";
                break;
            }
            // The places a type name is simply a type: stop, and leave it a class.
            "object_creation_expression" | "superclass" | "formal_parameter"
            | "local_variable_declaration" | "field_declaration" | "method_declaration"
            | "cast_expression" | "catch_type" | "array_type" => break,
            _ => node = parent,
        }
    }
    Some(MissingType { name, keyword })
}

/// The whole source of a new file declaring `name`.
///
/// Deliberately empty inside: a generated class with invented members is a class somebody has to
/// read before deleting. The package line is the one thing that must be right, because it is the
/// one thing the compiler will not let you fix by typing.
pub fn new_type_source(package: Option<&str>, keyword: &str, name: &str) -> String {
    let header = match package.filter(|p| !p.is_empty()) {
        Some(package) => format!("package {package};\n\n"),
        None => String::new(),
    };
    format!("{header}public {keyword} {name} {{\n}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::parse_java;

    fn run(source: &str, call: &str) -> Outcome {
        let tree = parse_java(source).unwrap();
        let at = source.find(call).unwrap();
        create_method(tree.root_node(), source, at, at + call.find('(').unwrap_or(call.len()))
    }

    /// A resolver stand-in: answers by the TEXT of the node it is asked about.
    struct Knows {
        /// A `Node` carries no text, so the stand-in keeps the source it reads names from.
        source: String,
        arguments: Vec<(&'static str, &'static str)>,
        result: Option<&'static str>,
    }

    impl Knows {
        fn new(source: &str, arguments: &[(&'static str, &'static str)], result: Option<&'static str>) -> Self {
            Knows { source: source.to_string(), arguments: arguments.to_vec(), result }
        }
    }

    impl CallTypes for Knows {
        fn argument(&self, node: &Node<'_>) -> Option<String> {
            let written = node.utf8_text(self.source.as_bytes()).ok()?;
            self.arguments.iter().find(|(text, _)| *text == written).map(|(_, ty)| (*ty).to_string())
        }
        fn result(&self, _call: &Node<'_>) -> Option<String> {
            self.result.map(str::to_string)
        }
    }

    fn run_typed(source: &str, call: &str, types: &Knows) -> Outcome {
        let tree = parse_java(source).unwrap();
        let at = source.find(call).unwrap();
        create_method_with(tree.root_node(), source, at, at + call.find('(').unwrap_or(call.len()), types, &JavaCodeStyle::default())
    }

    /// The reported bug: everything the text could not read became `Object`.
    #[test]
    fn what_the_text_cannot_say_is_asked_of_the_resolver() {
        let source = "class A {\n    void f(Order order) {\n        report(order.total(), order.customer().name());\n    }\n}";
        let types = Knows::new(source, &[("order.total()", "long"), ("order.customer().name()", "String")], None);
        let Some(Ok(plan)) = run_typed(source, "report(order", &types) else { panic!("no plan") };
        let applied = plan.apply(source);
        assert!(applied.contains("private void report(long arg1, String arg2) {"), "{applied}");
    }

    #[test]
    fn without_a_resolver_the_same_call_is_still_object() {
        let source = "class A {\n    void f(Order order) {\n        report(order.total());\n    }\n}";
        let Some(Ok(plan)) = run(source, "report(order") else { panic!("no plan") };
        assert!(plan.apply(source).contains("private void report(Object arg1) {"), "{}", plan.apply(source));
    }

    /// A `var` local names nothing in the text, but the resolver knows what it was initialised with.
    #[test]
    fn a_var_local_is_typed_by_the_resolver() {
        let source = "class A {\n    void f() {\n        var total = compute();\n        report(total);\n    }\n}";
        let types = Knows::new(source, &[("total", "BigDecimal")], None);
        let Some(Ok(plan)) = run_typed(source, "report(total", &types) else { panic!("no plan") };
        assert!(plan.apply(source).contains("private void report(BigDecimal total) {"), "{}", plan.apply(source));
    }

    /// The text wins where it speaks: a declared type is copied verbatim, never replaced.
    #[test]
    fn a_declared_type_is_not_overridden_by_the_resolver() {
        let source = "class A {\n    void f(java.util.List<String> rows) {\n        report(rows);\n    }\n}";
        let types = Knows::new(source, &[("rows", "Collection<?>")], None);
        let Some(Ok(plan)) = run_typed(source, "report(rows", &types) else { panic!("no plan") };
        assert!(plan.apply(source).contains("report(java.util.List<String> rows)"), "{}", plan.apply(source));
    }

    #[test]
    fn the_return_type_a_position_wants_comes_from_the_resolver_when_the_text_is_silent() {
        let source = "class A {\n    private long total;\n    void f() {\n        total = compute();\n    }\n}";
        let Some(Ok(plan)) = run_typed(source, "compute()", &Knows::new(source, &[], Some("long"))) else { panic!("no plan") };
        assert!(plan.apply(source).contains("private long compute() {"), "{}", plan.apply(source));
        let Some(Ok(plain)) = run(source, "compute()") else { panic!("no plan") };
        assert!(plain.apply(source).contains("private Object compute() {"), "{}", plain.apply(source));
    }

    /// `var x = call()` says nothing about the type, and writing `var` as a return type is not Java.
    #[test]
    fn a_var_declaration_never_writes_var_as_the_return_type() {
        let source = "class A {\n    void f() {\n        var x = compute();\n    }\n}";
        let Some(Ok(plan)) = run(source, "compute()") else { panic!("no plan") };
        let applied = plan.apply(source);
        assert!(!applied.contains("private var compute"), "{applied}");
        assert!(applied.contains("private Object compute() {"), "{applied}");
    }

    #[test]
    fn a_call_that_reads_nothing_becomes_a_void_method() {
        let source = "class A {\n    void f() {\n        report();\n    }\n}";
        let Some(Ok(plan)) = run(source, "report()") else { panic!("no plan") };
        let applied = plan.apply(source);
        assert!(applied.contains("private void report() {"), "{applied}");
        assert!(applied.contains("throw new UnsupportedOperationException(\"TODO: report\");"), "{applied}");
    }

    /// The call site is the specification: the arguments' declared types, and their names.
    #[test]
    fn the_arguments_declared_types_and_names_become_the_signature() {
        let source = "class A {\n    void f(String label) {\n        int count = 2;\n        report(label, count, 3);\n    }\n}";
        let Some(Ok(plan)) = run(source, "report(label") else { panic!("no plan") };
        assert!(
            plan.apply(source).contains("private void report(String label, int count, int arg3) {"),
            "{}",
            plan.apply(source)
        );
    }

    #[test]
    fn the_declaration_it_initialises_names_the_return_type() {
        let source = "class A {\n    void f() {\n        java.util.List<String> rows = load();\n    }\n}";
        let Some(Ok(plan)) = run(source, "load()") else { panic!("no plan") };
        assert!(
            plan.apply(source).contains("private java.util.List<String> load() {"),
            "{}",
            plan.apply(source)
        );
    }

    #[test]
    fn a_condition_asks_for_a_boolean() {
        let source = "class A {\n    void f() {\n        if (ready()) {\n            return;\n        }\n    }\n}";
        let Some(Ok(plan)) = run(source, "ready()") else { panic!("no plan") };
        assert!(plan.apply(source).contains("private boolean ready() {"), "{}", plan.apply(source));
    }

    /// A `static` caller can only reach a `static` method — the stub has to compile at the one site
    /// that asked for it.
    #[test]
    fn a_static_caller_gets_a_static_method() {
        let source = "class A {\n    static void f() {\n        report();\n    }\n}";
        let Some(Ok(plan)) = run(source, "report()") else { panic!("no plan") };
        assert!(plan.apply(source).contains("private static void report() {"), "{}", plan.apply(source));
    }

    #[test]
    fn a_method_that_already_exists_is_not_offered() {
        let source = "class A {\n    void f() {\n        report();\n    }\n    void report() {}\n}";
        assert!(run(source, "report();").is_none());
    }

    #[test]
    fn a_call_on_another_object_says_where_it_belongs() {
        let source = "class A {\n    void f(B b) {\n        b.report();\n    }\n}\nclass B {}";
        let Some(Err(refusal)) = run(source, "report()") else { panic!("expected a refusal") };
        assert!(refusal.reason.contains("its own file"), "{}", refusal.reason);
    }

    fn missing(source: &str, needle: &str) -> MissingType {
        let tree = parse_java(source).unwrap();
        let at = source.find(needle).unwrap();
        missing_type_at(tree.root_node(), source, at, at + needle.len()).expect("a missing type")
    }

    #[test]
    fn a_name_in_an_implements_clause_has_to_be_an_interface() {
        let m = missing("class A implements Handler {\n}", "Handler");
        assert_eq!((m.name.as_str(), m.keyword), ("Handler", "interface"));
    }

    #[test]
    fn a_name_after_an_at_sign_has_to_be_an_annotation_type() {
        let m = missing("class A {\n    @Audited\n    void f() {}\n}", "Audited");
        assert_eq!(m.keyword, "@interface");
    }

    #[test]
    fn everything_else_is_a_class() {
        assert_eq!(
            missing("class A {\n    void f() {\n        new Widget();\n    }\n}", "Widget").keyword,
            "class"
        );
        assert_eq!(missing("class A extends Base {\n}", "Base").keyword, "class");
    }

    /// A lowercase name is a variable somebody has not declared, not a type.
    #[test]
    fn a_lowercase_name_is_not_offered_as_a_type() {
        let source = "class A {\n    void f() {\n        count();\n    }\n}";
        let tree = parse_java(source).unwrap();
        let at = source.find("count").unwrap();
        assert!(missing_type_at(tree.root_node(), source, at, at + 5).is_none());
    }

    #[test]
    fn a_new_file_carries_the_package_and_nothing_else() {
        assert_eq!(
            new_type_source(Some("it.acme.web"), "interface", "Handler"),
            "package it.acme.web;\n\npublic interface Handler {\n}\n"
        );
        assert_eq!(new_type_source(None, "class", "Widget"), "public class Widget {\n}\n");
    }

    /// The stub lands after the method that called it, not at the end of the class — near its use is
    /// where it gets written.
    #[test]
    fn the_stub_lands_after_the_method_that_calls_it() {
        let source = "class A {\n    void f() {\n        report();\n    }\n\n    void z() {}\n}";
        let Some(Ok(plan)) = run(source, "report()") else { panic!("no plan") };
        let applied = plan.apply(source);
        let stub = applied.find("private void report").unwrap();
        assert!(stub < applied.find("void z()").unwrap(), "{applied}");
    }

    // ── The call on another object ───────────────────────────────────────────────────────────

    fn foreign(source: &str, call: &str) -> Option<ForeignCall> {
        let tree = parse_java(source).unwrap();
        // The span is the NAME, which is what the diagnostic underlines.
        let name = call.split('(').next().unwrap().rsplit('.').next().unwrap();
        let at = source.find(call).unwrap() + call.find(name).unwrap();
        foreign_call_at(tree.root_node(), source, at, at + name.len())
    }

    /// The call site is the specification, and it is a complete one for everything except which
    /// file the method goes in.
    #[test]
    fn a_call_on_another_object_reads_as_a_request_to_its_class() {
        let source = "class A {\n    void f(Order order, String label) {\n        order.total(label, 3);\n    }\n}";
        let call = foreign(source, "order.total(label").expect("a foreign call");
        assert_eq!(call.name, "total");
        assert_eq!(call.receiver, "order");
        assert_eq!(
            call.params,
            vec![("String".to_string(), "label".to_string()), ("int".to_string(), "arg2".to_string())],
        );
        assert_eq!(call.returns, "void");
    }

    /// `public`, because it is called from another class — and the same loud body every other
    /// generated stub gets.
    #[test]
    fn the_member_is_public_and_throws() {
        let source = "class A {\n    void f(Order order) {\n        String s = order.title();\n    }\n}";
        let call = foreign(source, "order.title()").expect("a foreign call");
        let member = call.render("    ", "\n", &JavaCodeStyle::default());
        assert!(member.starts_with("public String title() {"), "{member}");
        assert!(member.contains("throw new UnsupportedOperationException(\"TODO: title\");"), "{member}");
    }

    /// The stub's parameters are written as Code Style says — `final` when generated ones are.
    #[test]
    fn the_stub_s_parameters_follow_the_code_style() {
        let finals = JavaCodeStyle { final_params: true, ..JavaCodeStyle::default() };
        let source = "class A {\n    void f(Order order) {\n        order.ship(order, 3);\n    }\n}";
        let call = foreign(source, "order.ship(").expect("a foreign call");
        let member = call.render("    ", "\n", &finals);
        assert!(member.starts_with("public void ship(final Order order, final int "), "{member}");

        let local = "class A {\n    void f(String label) {\n        report(label);\n    }\n}";
        let tree = parse_java(local).unwrap();
        let at = local.find("report(").unwrap();
        let Some(Ok(plan)) = create_method_with(tree.root_node(), local, at, at + "report".len(), &NoTypes, &finals)
        else {
            panic!("no plan")
        };
        let applied = plan.apply(local);
        assert!(applied.contains("private void report(final String label) {"), "{applied}");
    }

    /// A bare call and `this.foo()` are calls on the class being edited, which `create_method`
    /// writes into directly — reading them as foreign would send the member to the wrong file.
    #[test]
    fn a_call_on_this_class_is_not_foreign() {
        assert!(foreign("class A {\n    void f() {\n        report();\n    }\n}", "report()").is_none());
        assert!(
            foreign("class A {\n    void f() {\n        this.report();\n    }\n}", "this.report()").is_none()
        );
    }

    /// The types the member names, so the caller can import what the target file is missing.
    #[test]
    fn the_member_reports_the_types_it_names() {
        let source = "class A {\n    void f(Order order, Customer c) {\n        Invoice i = order.bill(c);\n    }\n}";
        let call = foreign(source, "order.bill(c").expect("a foreign call");
        let names = call.type_names();
        assert!(names.contains(&"Customer"), "{names:?}");
        assert!(names.contains(&"Invoice"), "{names:?}");
    }

    // ── A method reference to a method this class does not declare ───────────────────────────

    #[test]
    fn a_reference_on_this_asks_for_an_instance_method() {
        let source = "class A {\n    Object f(java.util.Optional<String> o) {\n        return o.map(this::shout);\n    }\n}";
        let tree = parse_java(source).unwrap();
        let at = source.find("shout").unwrap();
        let reference = local_reference_at(tree.root_node(), source, at, at + 5).expect("a reference");
        assert_eq!((reference.name.as_str(), reference.is_static), ("shout", false));
    }

    #[test]
    fn a_reference_through_the_class_name_asks_for_a_static_one() {
        let source = "class A {\n    void f(java.util.List<String> l) {\n        l.forEach(A::log);\n    }\n}";
        let tree = parse_java(source).unwrap();
        let class = tree.root_node().named_child(0).unwrap();
        let found = undeclared_references(source, class);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].name.as_str(), found[0].is_static), ("log", true));
    }

    /// `System.out::println` is another class's method, and `this::seen` already exists.
    #[test]
    fn another_class_and_a_declared_method_are_not_asked_for() {
        let source = "class A {\n    void f(java.util.List<String> l) {\n        l.forEach(System.out::println);\n        l.forEach(this::seen);\n    }\n    void seen(String s) {}\n}";
        let tree = parse_java(source).unwrap();
        let class = tree.root_node().named_child(0).unwrap();
        assert!(undeclared_references(source, class).is_empty());
    }

    #[test]
    fn the_referenced_method_lands_below_its_user() {
        let source = "class A {\n    Object f(java.util.Optional<String> o) {\n        return o.map(this::shout);\n    }\n\n    void z() {}\n}";
        let tree = parse_java(source).unwrap();
        let call = LocalCall {
            name: "shout".to_string(),
            params: vec![("String".to_string(), "string".to_string())],
            returns: "Object".to_string(),
            is_static: false,
        };
        let at = source.find("this::shout").unwrap();
        let plan = declare_local_method(tree.root_node(), source, at, &call, &JavaCodeStyle::default()).expect("a plan");
        let applied = plan.apply(source);
        let stub = applied.find("private Object shout(String string) {").expect(&applied);
        assert!(stub < applied.find("void z()").unwrap(), "{applied}");
    }

    // ── What is selected once the stub is written ────────────────────────────────────────────

    /// The slice of the applied source the plan selects. These plans hold one edit, so it lands at
    /// its own `start`.
    fn selected(plan: &Plan, source: &str) -> String {
        let select = plan.select.expect("a selection");
        let edit = &plan.edits[select.edit];
        let applied = plan.apply(source);
        applied[edit.start + select.start..edit.start + select.end].to_string()
    }

    /// IntelliJ leaves the stub's body selected, so typing the real body replaces it.
    #[test]
    fn the_stubs_placeholder_statement_is_selected_to_be_typed_over() {
        let source = "class A {\n    void f() {\n        report();\n    }\n}";
        let Some(Ok(plan)) = run(source, "report()") else { panic!("no plan") };
        assert_eq!(selected(&plan, source), "throw new UnsupportedOperationException(\"TODO: report\");");
        let caret = plan.caret.expect("a caret");
        assert!(plan.apply(source)[..caret].ends_with("report() {"), "{}", plan.apply(source));
    }

    /// One byte past the `{` is the middle of a CRLF: the caret stays before it, and the selection
    /// takes the statement without its `\r`.
    #[test]
    fn a_crlf_file_selects_the_statement_without_its_line_break() {
        let source = "class A {\r\n    void f() {\r\n        report();\r\n    }\r\n}";
        let Some(Ok(plan)) = run(source, "report()") else { panic!("no plan") };
        assert_eq!(selected(&plan, source), "throw new UnsupportedOperationException(\"TODO: report\");");
        let applied = plan.apply(source);
        assert!(applied[plan.caret.unwrap()..].starts_with("\r\n"), "{applied:?}");
    }

    #[test]
    fn a_method_created_from_a_reference_selects_its_placeholder_too() {
        let source = "class A {\n    Object f(java.util.Optional<String> o) {\n        return o.map(this::shout);\n    }\n}";
        let tree = parse_java(source).unwrap();
        let call = LocalCall {
            name: "shout".to_string(),
            params: vec![("String".to_string(), "string".to_string())],
            returns: "Object".to_string(),
            is_static: false,
        };
        let plan = declare_local_method(tree.root_node(), source, source.find("this::shout").unwrap(), &call, &JavaCodeStyle::default())
            .expect("a plan");
        assert_eq!(selected(&plan, source), "throw new UnsupportedOperationException(\"TODO: shout\");");
    }
}
