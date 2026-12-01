//! Unresolved-type diagnostics — a simple type name written in a type position (`Fooo x;`,
//! `extends Barr`, `List<Bazz>`, `catch (Quxx e)`) that resolves to nothing. Catches the classic
//! typo'd class name before javac does.
//!
//! **An annotation's name counts as a type position**, and it is the one that does not look like
//! one in the tree: `@SpringBootApplication` puts its name in the `name` field of a
//! `marker_annotation` as a plain `identifier`, never as a `type_identifier`. So a file missing
//! that import used to read as clean here while javac refused it — and an annotation is exactly
//! where a missing import is easy to leave behind, because the code around it still makes sense.
//!
//! This is the most false-positive-prone check, so the gate is deliberately tight (docs: never a
//! false "cannot resolve"):
//!   * runs only when `jdk_available` — otherwise `java.lang` / library types wouldn't resolve and
//!     everything would look unknown;
//!   * only **simple** (unqualified) names — a qualified `a.b.C` (`scoped_type_identifier`) is left
//!     alone (we don't second-guess a written FQN);
//!   * excluded up front: in-scope **type parameters** (`<T>`), types **declared in this file**,
//!     `var`, and the ubiquitous `java.lang` names;
//!   * excluded too: a **member type inherited from a supertype** (JLS §8.1.5) — `class Sub extends
//!     Base` has `Base`'s nested `Inner` in scope as a bare `Inner`, and there is no import to look
//!     for because there is nothing to import;
//!   * flagged when the resolver — imports, project index, star-imports, `java.lang` — returns
//!     nothing, **or** returns something this compilation unit could not have named. The second
//!     half matters because the resolver answers generously on purpose: its project index is keyed
//!     by simple name, so `Foo` finds `com.acme.a.Foo` from any package — right for completion and
//!     go-to, wrong here. A class used across a package boundary with no `import` used to read as
//!     clean while javac refused the file. See `bennu_java::prelude::simple_name_reaches`.

use std::collections::{HashMap, HashSet};

use bennu_java::prelude::{extract_symbols, FileSymbols, TypeResolver};
use bennu_lombok::prelude::{file_uses_lombok, imports_keyword, ImportPath};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

/// The bare `java.lang` names an unqualified program may use without importing — always resolvable,
/// so never flag them even if a minimal resolver doesn't seed them.
const JAVA_LANG: &[&str] = &[
    "String", "Object", "Integer", "Long", "Boolean", "Double", "Float", "Character", "Byte",
    "Short", "Number", "CharSequence", "Iterable", "Comparable", "Runnable", "Thread", "Class",
    "Exception", "Throwable", "Error", "RuntimeException", "Void", "Math", "System", "Enum",
    "Cloneable", "Comparable", "Deprecated", "Override", "SuppressWarnings", "SafeVarargs",
    "FunctionalInterface", "Iterable", "StringBuilder", "StringBuffer", "Appendable", "AutoCloseable",
];

/// Parse `source` and flag unresolved simple type names.
pub fn unresolved_types(source: &str, resolver: &dyn TypeResolver) -> Vec<Diagnostic> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let symbols = extract_symbols(source);
    let nodes = crate::engine::check::collect_nodes(tree.root_node());
    unresolved_types_in(&nodes, source, &symbols, resolver, true)
}

/// Tree-driven core: iterates the shared `nodes` + reuses the caller's `symbols`.
///
/// `classpath_complete` gates the one judgement that needs the whole classpath: a qualified name
/// whose package holds nothing. A `java.*` package is judged regardless, as imports are.
pub fn unresolved_types_in(
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    classpath_complete: bool,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();

    // Names that are always resolvable in this file: declared types (incl. nested) + type params.
    let mut known: HashSet<String> = symbols.types.iter().map(|t| t.name.clone()).collect();
    collect_type_params(nodes, bytes, &mut known);

    let mut inherited = InheritedTypes::new(symbols, resolver);
    let mut out = Vec::new();
    for &n in nodes {
        // Two shapes in the tree name a type, and only one of them is called `type_identifier`.
        //
        // An annotation's own name is parsed as a plain `identifier` (or `scoped_identifier`),
        // because it sits in the `name` field of `marker_annotation` / `annotation` rather than in
        // a type position — which is why this loop used to walk straight past
        // `@SpringBootApplication` with no import above it. javac calls that "cannot find symbol"
        // like any other, so it is reported here like any other.
        let name_node = match n.kind() {
            "type_identifier" => {
                // Qualified name segment (`a.b.C`) or a *declared* type-parameter name → not a use
                // we judge.
                if matches!(
                    bennu_java::prelude::parent_of(n).map(|p| p.kind()),
                    Some("scoped_type_identifier") | Some("type_parameter")
                ) {
                    continue;
                }
                // The qualifier of a method reference (`x::method`) — tree-sitter parses the LHS as
                // a `type_identifier` even when it's actually a VARIABLE / field / parameter
                // (`list::add`, `helper::process`), which it can't disambiguate from a class
                // (`Integer::parseInt`). So it is judged as a type only when it can be nothing
                // else: written like a class name (an upper-case initial and a lower-case letter
                // somewhere, which leaves out a `CONSTANT::get`) and not a name this file uses as
                // a value anywhere. `GComuni::getCodistat` with no such class is javac's
                // "cannot find symbol", the same as `new GComuni()`; `list::add` stays unjudged.
                if bennu_java::prelude::parent_of(n).map(|p| p.kind()) == Some("method_reference") {
                    let Ok(text) = n.utf8_text(bytes) else { continue };
                    if !looks_like_class_name(text) || is_used_as_value(nodes, text, bytes) {
                        continue;
                    }
                }
                // `outer.new Inner()` names a member type of `outer`'s type, not a type in scope.
                let creation = match bennu_java::prelude::parent_of(n) {
                    Some(p) if p.kind() == "generic_type" => bennu_java::prelude::parent_of(p),
                    other => other,
                };
                if creation.is_some_and(crate::support::nodes::is_qualified_creation) {
                    continue;
                }
                n
            }
            // `Outer.Inner` — a nested type written through the class that declares it.
            //
            // Its segments are skipped above, and rightly: in `com.acme.Foo` neither `com` nor
            // `acme` is a type, and flagging them would report a package. But the whole thing IS a
            // type use, and skipping the segments meant nothing judged it — so a nested type that
            // does not exist was silent wherever it was written qualified, which is the ordinary
            // way to write one from outside.
            //
            // Two conditions, and both are needed to stay at zero false positives.
            //
            // The qualifier must resolve to a **project** type. That is what tells `Outer.Inner`
            // from `com.acme.Foo` — a package qualifier resolves to nothing — and it keeps every
            // library nested type out of this: `Map.Entry` is spelled `Map$Entry` in bytecode, and
            // asking the classpath about the source spelling is how a check invents a finding.
            //
            // And existence is asked of the INDEX, not of the name resolver. Resolving a written
            // type answers what the name would MEAN — it happily builds `p/Cfg/MyProva` out of a
            // qualifier that resolves and a segment nobody declared — where the question here is
            // whether anything is there.
            "scoped_type_identifier" => {
                let Some(qualifier) = n.named_child(0) else { continue };
                let Some(last) = n.named_child(n.named_child_count().saturating_sub(1)) else {
                    continue;
                };
                if qualifier.id() == last.id() || last.kind() != "type_identifier" {
                    continue;
                }
                let (Ok(qtext), Ok(simple)) = (qualifier.utf8_text(bytes), last.utf8_text(bytes))
                else {
                    continue;
                };
                // `Greeter.super::greet` — an interface's super-method reference, not a type
                // named `super` (the grammar reads the qualifier as a scoped type).
                if matches!(simple, "super" | "this") {
                    continue;
                }
                // A lowercase dotted qualifier comes back from the name reading as the package's own
                // slashed spelling (`java/util`) — the "best reading available" for a name nothing
                // bound. Only a qualifier that is a type somebody can READ is a type here.
                let owner = crate::support::resolve::type_binary_at(qtext, qualifier, bytes, symbols, resolver)
                    .filter(|b| resolver.members_of(b).is_some() || resolver.is_project_type(b));
                let Some(owner) = owner else {
                    // Not a type: a package, or a type we cannot read. Only the WHOLE name is
                    // judged — in `java.util.Absent` the inner `java.util` is a package prefix,
                    // not a type use of its own.
                    let outermost = bennu_java::prelude::parent_of(n).map(|p| p.kind()) != Some("scoped_type_identifier");
                    if outermost {
                        let head = qtext.split('.').next().unwrap_or(qtext).trim();
                        let written = QualifiedName { qualifier, last, qtext, simple };
                        if !known.contains(head) {
                            out.extend(missing_package_member(&written, resolver, classpath_complete));
                        }
                    }
                    continue;
                };
                // `Codes.GENERIC` where a class goes — `new Codes.GENERIC()`, `throw new …` — names a
                // FIELD (a constant, an enum constant), whoever declares the owner: the project, a
                // library or the JDK. Certain, so it needs no project owner: the owner's own members
                // say a field of that name is there, and no member type of that name is.
                if let Some(diag) = field_written_as_type(resolver, &owner, simple, last) {
                    out.push(diag);
                    continue;
                }
                if !resolver.is_project_type(&owner) {
                    continue;
                }
                if resolver.is_project_type(&format!("{owner}/{simple}")) {
                    continue;
                }
                // A member type INHERITED from a supertype is named through the subclass too
                // (JLS §8.1.5): `class Sub extends Base` writes `Sub.Inner` for `Base.Inner`.
                if bennu_java::prelude::inherited_member_type_of(resolver, &owner, simple).is_some()
                {
                    continue;
                }
                out.push(
                    crate::engine::check_id::CheckId::UnresolvedType
                        .at(last, format!("Cannot resolve symbol `{simple}`")),
                );
                continue;
            }
            "marker_annotation" | "annotation" => {
                let Some(name) = n.child_by_field_name("name") else { continue };
                // `@org.junit.Test` is a written FQN — left alone for the same reason a
                // `scoped_type_identifier` is: we do not second-guess a name somebody spelled out.
                if name.kind() != "identifier" {
                    continue;
                }
                name
            }
            // The qualifier of a method reference, as the grammar reads it today: an `identifier`, where it
            // used to be a `type_identifier` — a class and a variable look alike to it. Judged as a type
            // by the same rule as above: written like a class, and nothing in the file uses the name as
            // a value.
            "identifier" if is_method_ref_qualifier(n) => {
                let Ok(text) = n.utf8_text(bytes) else { continue };
                if !looks_like_class_name(text) || is_used_as_value(nodes, text, bytes) {
                    continue;
                }
                n
            }
            _ => continue,
        };
        let n = name_node;
        let Ok(name) = n.utf8_text(bytes) else { continue };
        if name == "var" || known.contains(name) || JAVA_LANG.contains(&name) {
            continue;
        }
        // Lombok `val` (an inferred `final` local) parses as a `type_identifier` named `val`. When
        // it's the type of a local declaration AND the file imports Lombok's `val` (so it's really the
        // inference keyword, not a class), skip it like `var` — `val x = repo.find();` isn't flagged
        // "Cannot resolve symbol `val`". Without the import, `val` isn't Lombok's and IS a real
        // unresolved type, so it stays flagged.
        if name == "val"
            && bennu_java::prelude::parent_of(n).map(|p| p.kind()) == Some("local_variable_declaration")
            && imports_lombok_val(symbols)
        {
            continue;
        }
        // Lombok's `@__`, the placeholder that carries annotations onto generated code:
        // `@Getter(onMethod_ = @__(@JsonProperty))`. No such type is declared anywhere — Lombok
        // reads it out of the tree and throws it away — so a resolver is right that it resolves to
        // nothing, and reporting it is still wrong: the line compiles, and IntelliJ says nothing.
        // Gated on the two things that make it Lombok's rather than a class somebody failed to
        // import: it is the value of an `onMethod` / `onConstructor` / `onParam` element (with or
        // without Lombok's trailing underscore), and the file imports Lombok.
        if name == "__" && lombok_on_x_value(n, bytes) && imports_lombok(symbols) {
            continue;
        }
        // Bound by an import, the file's OWN package (no import needed) or `java.lang` — the shared
        // scoping rule, not "some class of that name exists somewhere in the project". Declared-in-file
        // types and type parameters were excluded by `known` above, and an inherited member type is the
        // check right below.
        if crate::support::resolve::type_binary_in_file_scope(name, symbols, resolver).is_some() {
            continue;
        }
        // A member type inherited from a supertype is in scope by its simple name with no
        // import (JLS §8.1.5) — `class Sub extends Base` writes `Inner` for `Base.Inner`,
        // and there is nothing to import. Checked last: it costs resolver calls, and by
        // here every cheaper rule has already declined.
        if inherited.declares(name) {
            continue;
        }
        out.push(crate::engine::check_id::CheckId::UnresolvedType.at(n, format!("Cannot resolve symbol `{name}`")));
    }
    out
}

/// Whether `name` is written the way a class is: an upper-case initial and at least one lower-case
/// letter. `CONSTANT` and `myField` are values by every convention a method-reference qualifier can
/// be told apart by.
fn looks_like_class_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && name.chars().any(|c| c.is_ascii_lowercase())
}

/// Whether the file uses `name` as a VALUE anywhere — a variable, field or parameter declared with
/// it, or read as `name.member()`. Tree-sitter reads every such use as an `identifier` (a type is a
/// `type_identifier`), so one is enough to say the name may not be a class at all.
///
/// A method reference's own qualifier does not count: it is the very thing being asked about, and
/// counting it made every `Name::method` a use of `Name` as a value.
fn is_used_as_value(nodes: &[Node], name: &str, bytes: &[u8]) -> bool {
    nodes.iter().any(|n| n.kind() == "identifier" && n.utf8_text(bytes) == Ok(name) && !is_method_ref_qualifier(*n))
}

/// Whether `n` is the left-hand side of a `x::method` / `X::new`.
fn is_method_ref_qualifier(n: Node) -> bool {
    bennu_java::prelude::parent_of(n)
        .is_some_and(|p| p.kind() == "method_reference" && p.child(0).is_some_and(|first| first.id() == n.id()))
}

/// `Owner.NAME` written where a type goes, when `NAME` is a field of `Owner` and no member type of
/// `Owner` — declared or inherited — has that name. A field and a member type may share a name (they
/// live in different namespaces), which is why the member type is ruled out first.
fn field_written_as_type(resolver: &dyn TypeResolver, owner: &str, simple: &str, at: Node) -> Option<Diagnostic> {
    if !has_field(resolver, owner, simple) {
        return None;
    }
    let nested = [format!("{owner}${simple}"), format!("{owner}/{simple}")];
    if nested.iter().any(|b| resolver.members_of(b).is_some()) {
        return None;
    }
    if bennu_java::prelude::inherited_member_type_of(resolver, owner, simple).is_some() {
        return None;
    }
    let owner_simple = owner.rsplit(['/', '$']).next().unwrap_or(owner);
    Some(crate::engine::check_id::CheckId::UnresolvedType.at(
        at,
        format!("Cannot resolve symbol `{simple}`: it is a field of `{owner_simple}`, not a class"),
    ))
}

/// Whether `owner` declares or inherits a field named `name` — a constant interface's `GENERIC` is
/// read through every class that implements it. Every supertype the resolver can read is climbed
/// once; one it cannot read simply adds nothing, so the answer only ever errs towards "no field".
fn has_field(resolver: &dyn TypeResolver, owner: &str, name: &str) -> bool {
    let mut seen: HashSet<String> = HashSet::new();
    let mut stack = vec![owner.to_string()];
    while let Some(binary) = stack.pop() {
        if seen.len() > 64 || !seen.insert(binary.clone()) {
            continue;
        }
        let Some(members) = resolver.members_of(&binary) else { continue };
        if members.fields.iter().any(|f| f.name == name) {
            return true;
        }
        stack.extend(members.superclass.iter().chain(members.interfaces.iter()).map(|t| t.binary_name.clone()));
    }
    false
}

/// A qualified type name `qtext.simple`, its two halves' nodes and texts.
struct QualifiedName<'t, 's> {
    qualifier: Node<'t>,
    last: Node<'t>,
    qtext: &'s str,
    simple: &'s str,
}

/// A qualified type written through a PACKAGE that does not hold it: `java.util.Absent` (javac's
/// `cannot find symbol`), or `com.nowhere.Thing` whose package holds nothing at all (`package …
/// does not exist`).
///
/// Asked only once the qualifier failed to resolve as a type, and decided only by a resolver that
/// enumerated what it holds — `package_exists` answering `None` leaves the name alone. A package
/// outside `java.*` additionally needs the whole classpath, for the reason `unresolved_imports` does.
fn missing_package_member(
    name: &QualifiedName,
    resolver: &dyn TypeResolver,
    classpath_complete: bool,
) -> Option<Diagnostic> {
    // Only a qualifier spelled like a package: an uppercase segment is a type we could not read, and
    // "its package does not exist" would be the wrong sentence about it.
    let package_like = name
        .qtext
        .split('.')
        .all(|segment| segment.trim().chars().next().is_some_and(char::is_lowercase));
    if !package_like || name.qtext.contains(['<', '@']) {
        return None;
    }
    let java_core = name.qtext == "java" || name.qtext.starts_with("java.");
    if !(classpath_complete || java_core) {
        return None;
    }
    let package = name.qtext.replace('.', "/");
    let binary = format!("{package}/{}", name.simple);
    if resolver.members_of(&binary).is_some() || resolver.is_project_type(&binary) {
        return None;
    }
    if resolver.package_exists(&package)? {
        // The whole name is itself a package (`java.util` written where a type goes is some
        // other error, not this one).
        if resolver.package_exists(&binary) == Some(true) {
            return None;
        }
        return Some(
            crate::engine::check_id::CheckId::UnresolvedType
                .at(name.last, format!("Cannot resolve symbol `{}`", name.simple)),
        );
    }
    Some(crate::engine::check_id::CheckId::UnresolvedType.at(
        name.qualifier,
        format!("Package `{}` does not exist", name.qtext),
    ))
}

/// Simple names in scope because a type declared in this file **inherits** them.
///
/// Two deliberate economies. It is **lazy**: the supertype roots cost a resolver lookup
/// each and most files never reach this question, so nothing is computed until a name is
/// about to be flagged. And it is **file-wide** rather than per-enclosing-type — a name
/// inherited by any type in the file clears it everywhere in the file. Over-including is
/// the conservative direction here (the same trade `collect_type_params` makes): the cost
/// is a missed typo in the rare file that declares two unrelated classes, against the
/// certainty of never reporting good code as broken.
struct InheritedTypes<'a> {
    symbols: &'a FileSymbols,
    resolver: &'a dyn TypeResolver,
    /// The supertypes of every type declared here, resolved on first use.
    roots: Option<Vec<String>>,
    /// name → answer, so a name written twenty times costs one walk.
    seen: HashMap<String, bool>,
}

impl<'a> InheritedTypes<'a> {
    fn new(symbols: &'a FileSymbols, resolver: &'a dyn TypeResolver) -> Self {
        Self { symbols, resolver, roots: None, seen: HashMap::new() }
    }

    /// Whether `simple` names a member type inherited by something declared in this file.
    fn declares(&mut self, simple: &str) -> bool {
        if let Some(&answer) = self.seen.get(simple) {
            return answer;
        }
        if self.roots.is_none() {
            self.roots = Some(supertype_roots(self.symbols, self.resolver));
        }
        let resolver = self.resolver;
        let answer = self.roots.as_ref().is_some_and(|roots| {
            roots
                .iter()
                .any(|root| crate::support::resolve::inherited_member_type(root, simple, resolver).is_some())
        });
        self.seen.insert(simple.to_string(), answer);
        answer
    }
}

/// Every supertype named by a type declared in this file, as binary names. An `extends`
/// or `implements` that doesn't resolve is dropped: we cannot see through it, and a
/// caller that reads "not inherited" from an unreadable ancestor would be guessing.
fn supertype_roots(symbols: &FileSymbols, resolver: &dyn TypeResolver) -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    for declared in &symbols.types {
        for written in declared.extends.iter().chain(declared.implements.iter()) {
            if let Some(binary) = crate::support::resolve::type_binary(written, symbols, resolver) {
                if !roots.contains(&binary) {
                    roots.push(binary);
                }
            }
        }
    }
    roots
}

/// Whether the file imports Lombok's `val` — the specific `import lombok.val;` or a `lombok.*`
/// wildcard. Only then is a `val`-typed local the Lombok inference keyword rather than an unresolved
/// class named `val`. The symbol model already holds the imports, so this is a field copy onto the
/// shared gate's shape.
/// Whether this `@__` sits where Lombok's `onX` syntax puts it — the value of an `onMethod`,
/// `onConstructor` or `onParam` element, whose Java-8 spellings end in `_`.
fn lombok_on_x_value(name_node: Node, bytes: &[u8]) -> bool {
    // `identifier(__)` → `annotation` / `marker_annotation` → `element_value_pair(key = onMethod_)`.
    let Some(pair) = bennu_java::prelude::parent_of(name_node).and_then(|a| bennu_java::prelude::parent_of(a)) else { return false };
    if pair.kind() != "element_value_pair" {
        return false;
    }
    let Some(key) = pair.child_by_field_name("key").and_then(|k| k.utf8_text(bytes).ok()) else {
        return false;
    };
    // `onMethod`, `onConstructor`, `onParam`, with or without the `_` javac 8 and later need.
    bennu_lombok::prelude::on_x_element(key).is_some()
}

fn imports_lombok(symbols: &FileSymbols) -> bool {
    file_uses_lombok(symbols.imports.iter().map(|i| ImportPath {
        path: &i.path,
        star: i.star,
        is_static: i.static_,
    }))
}

fn imports_lombok_val(symbols: &FileSymbols) -> bool {
    imports_keyword(
        "val",
        symbols.imports.iter().map(|i| ImportPath {
            path: &i.path,
            star: i.star,
            is_static: i.static_,
        }),
    )
}

/// Gather every type-parameter name declared anywhere in the file (`<T>`, `<K, V>`, `<T extends X>`).
/// Collected file-wide (not per-scope) — over-including is conservative: a name that's a type
/// parameter somewhere is never flagged as an unresolved type.
fn collect_type_params(nodes: &[Node], bytes: &[u8], out: &mut HashSet<String>) {
    for &n in nodes {
        if n.kind() == "type_parameter" {
            // The param name is the first `type_identifier` child.
            let mut tc = n.walk();
            for ch in n.named_children(&mut tc) {
                if ch.kind() == "type_identifier" {
                    if let Ok(t) = ch.utf8_text(bytes) {
                        out.insert(t.to_string());
                    }
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::{ClassMembers, Import};
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    struct MapResolver {
        simple: HashMap<String, String>,
        /// Binary names for which `members_of` returns a (stub) type — i.e. types that EXIST. The
        /// same-package resolution probes `members_of("<pkg>/<name>")`, so a same-package test seeds
        /// the sibling's binary here.
        known: HashSet<String>,
        /// `binary → superclass binary`, for the hierarchies the inherited-member-type walk
        /// climbs. Anything absent extends `Object`, which is where the walk stops.
        supers: HashMap<String, String>,
        /// `binary → field names` it declares.
        fields: HashMap<String, Vec<String>>,
    }

    impl TypeResolver for MapResolver {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.known.contains(binary).then(|| {
                Arc::new(ClassMembers {
                    type_params: Vec::new(),
                    superclass: Some(bennu_java::prelude::TypeRef::simple(
                        self.supers
                            .get(binary)
                            .cloned()
                            .unwrap_or_else(|| "java/lang/Object".to_string()),
                    )),
                    interfaces: Vec::new(),
                    methods: Vec::new(),
                    fields: self
                        .fields
                        .get(binary)
                        .into_iter()
                        .flatten()
                        .map(|f| bennu_java::prelude::Member::field(f.as_str(), bennu_java::prelude::TypeRef::simple("int")))
                        .collect(),
                    flags: Default::default(),
                })
            })
        }
        fn resolve_simple_name(&self, name: &str, imports: &[Import]) -> Option<String> {
            if let Some(b) = self.simple.get(name) {
                return Some(b.clone());
            }
            // Honour single-type imports the way the real resolver does.
            imports.iter().find_map(|i| {
                (i.simple_name() == Some(name)).then(|| i.path.replace('.', "/"))
            })
        }
    }

    /// `Widget` and `Gadget`, in the **default package** — because the sources below declare no
    /// `package`, and since the check asks whether a name is in SCOPE the fixture has to be legal
    /// Java rather than merely resolvable. A default-package file reaches a default-package type
    /// with no import; it could not reach a `com.acme.Widget` without one, and a fixture that
    /// pretended otherwise would be testing a file javac rejects.
    fn resolver() -> MapResolver {
        let simple = [("Widget", "Widget"), ("Gadget", "Gadget")]
            .into_iter()
            .map(|(s, b)| (s.to_string(), b.to_string()))
            .collect();
        MapResolver { simple, known: HashSet::new(), supers: HashMap::new(), fields: HashMap::new() }
    }

    /// `Codes` — a class the project does not declare (a jar's), with a constant `GENERIC`.
    fn with_codes() -> MapResolver {
        let mut r = resolver();
        r.simple.insert("Codes".to_string(), "Codes".to_string());
        r.known.insert("Codes".to_string());
        r.fields.insert("Codes".to_string(), vec!["GENERIC".to_string()]);
        r
    }

    /// A constant written where a class goes is "cannot find symbol" even when its owner comes from a
    /// jar: `throw new Codes.GENERIC();`.
    #[test]
    fn a_field_of_a_library_class_written_as_a_type_is_flagged() {
        let found = diags_with("class C { void f() { throw new Codes.GENERIC(); } }", &with_codes());
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("GENERIC") && found[0].contains("field"), "{found:?}");
    }

    /// A field and a member type may share a name: then the name is the type, and legal.
    #[test]
    fn a_member_type_sharing_a_fields_name_is_not_flagged() {
        let mut r = with_codes();
        r.known.insert("Codes$GENERIC".to_string());
        assert!(diags_with("class C { void f() { throw new Codes.GENERIC(); } }", &r).is_empty());
    }

    /// The constant can be inherited — a constant interface the owner implements.
    #[test]
    fn an_inherited_constant_written_as_a_type_is_flagged() {
        let mut r = resolver();
        r.simple.insert("Impl".to_string(), "Impl".to_string());
        r.known.insert("Impl".to_string());
        r.known.insert("Consts".to_string());
        r.supers.insert("Impl".to_string(), "Consts".to_string());
        r.fields.insert("Consts".to_string(), vec!["GENERIC".to_string()]);
        assert_eq!(diags_with("class C { Object o = new Impl.GENERIC(); }", &r).len(), 1);
    }

    fn diags(src: &str) -> Vec<String> {
        unresolved_types(src, &resolver()).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn resolvable_type_is_ok() {
        assert!(diags("class C { Widget w; }").is_empty());
    }

    #[test]
    fn unknown_type_is_flagged() {
        let d = diags("class C { Wodget w; }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("Wodget"), "{d:?}");
    }

    /// A missing class written **inside a type argument** is as missing as one written alone: `List<Wodget>`
    /// is "cannot find symbol" on `Wodget`, however the list itself resolves — in a field, a parameter, a
    /// return type, a nested argument, and a `new`.
    #[test]
    fn an_unknown_class_in_a_type_argument_is_flagged_wherever_it_is_written() {
        let src = "import java.util.List;\nimport java.util.Map;\nimport java.util.ArrayList;\n\
                   class C {\n  List<Wodget> field;\n  Map<String, List<Gadgetx>> nested;\n  List<Widget> fine;\n  \
                   List<Zed> make(List<Yak> in) { return new ArrayList<Xan>(); }\n}";
        let mut r = resolver();
        for (s, b) in [("List", "java/util/List"), ("Map", "java/util/Map"), ("ArrayList", "java/util/ArrayList")] {
            r.simple.insert(s.to_string(), b.to_string());
        }
        let found: Vec<String> = unresolved_types(src, &r).into_iter().map(|d| d.message).collect();
        for missing in ["Wodget", "Gadgetx", "Zed", "Yak", "Xan"] {
            assert!(found.iter().any(|m| m.contains(missing)), "`{missing}` inside a type argument is not reported: {found:?}");
        }
        assert!(!found.iter().any(|m| m.contains("Widget")), "{found:?}");
    }

    /// The same, in a package of its own with a sibling that exists: a class that is **not** next to the file
    /// is as missing inside `List<…>` as outside it, and one that is needs no import there either.
    #[test]
    fn a_missing_same_package_class_in_a_type_argument_is_flagged_and_an_existing_one_is_not() {
        let src = "package com.acme;\nimport java.util.List;\nclass Dto {\n  private List<Sibling> ok;\n  private List<Absent> missing;\n  private Absent2 alone;\n}";
        let mut r = resolver();
        r.simple.insert("List".to_string(), "java/util/List".to_string());
        r.known.insert("com/acme/Sibling".to_string());
        let found: Vec<String> = unresolved_types(src, &r).into_iter().map(|d| d.message).collect();
        assert!(found.iter().any(|m| m.contains("Absent`") || m.ends_with("`Absent`")), "`Absent` in List<…> is not reported: {found:?}");
        assert!(found.iter().any(|m| m.contains("Absent2")), "{found:?}");
        assert!(!found.iter().any(|m| m.contains("Sibling")), "{found:?}");
    }

    #[test]
    fn java_lang_is_never_flagged() {
        assert!(diags("class C { String s; Object o; Exception e; }").is_empty());
    }

    #[test]
    fn same_file_type_is_ok() {
        // `Helper` is declared in the file → resolvable even though the resolver doesn't know it.
        assert!(diags("class C { Helper h; } class Helper {}").is_empty());
    }

    #[test]
    fn same_package_type_needs_no_import() {
        // `B` (in `com.acme`) references its sibling `Sibling` (also `com.acme`) with NO import — legal
        // in Java, and must NOT be flagged. The flat simple-name index doesn't know `Sibling`, but its
        // exact binary `com/acme/Sibling` resolves (same package).
        let mut r = resolver();
        r.known.insert("com/acme/Sibling".to_string());
        let src = "package com.acme;\nclass B { Sibling s; }";
        let d: Vec<String> = unresolved_types(src, &r).into_iter().map(|x| x.message).collect();
        assert!(d.is_empty(), "a same-package type resolves without an import: {d:?}");

        // A name that is NOT a same-package type (and unknown everywhere) is still flagged.
        let bad = "package com.acme;\nclass B { Nonesuch s; }";
        let d2: Vec<String> = unresolved_types(bad, &r).into_iter().map(|x| x.message).collect();
        assert_eq!(d2.len(), 1, "{d2:?}");
        assert!(d2[0].contains("Nonesuch"), "{d2:?}");
    }

    /// A project type in ANOTHER package needs an import like any other.
    ///
    /// The resolver says yes to it either way — its index is keyed by simple name, so `Helper`
    /// finds `com.acme.util.Helper` from anywhere in the project, which is what completion and
    /// go-to are for. javac asks a narrower question, and this check has to ask javac's: a legacy
    /// codebase with ten modules can lose an import in a move and see nothing at all about it
    /// until the build runs.
    #[test]
    fn a_project_type_in_another_package_still_needs_its_import() {
        let mut r = resolver();
        r.simple.insert("Helper".to_string(), "com/acme/util/Helper".to_string());

        let bare = "package com.acme.web;\nclass B { Helper h; }";
        let d: Vec<String> = unresolved_types(bare, &r).into_iter().map(|x| x.message).collect();
        assert_eq!(d.len(), 1, "resolving is not being in scope: {d:?}");
        assert!(d[0].contains("Helper"), "{d:?}");

        // The import — the repair `Alt+Enter` offers — settles it.
        let imported = "package com.acme.web;\nimport com.acme.util.Helper;\nclass B { Helper h; }";
        let d2: Vec<String> =
            unresolved_types(imported, &r).into_iter().map(|x| x.message).collect();
        assert!(d2.is_empty(), "{d2:?}");

        // …and so does an import-on-demand of its package, which is how legacy code often has it.
        let star = "package com.acme.web;\nimport com.acme.util.*;\nclass B { Helper h; }";
        let d3: Vec<String> = unresolved_types(star, &r).into_iter().map(|x| x.message).collect();
        assert!(d3.is_empty(), "{d3:?}");
    }

    #[test]
    fn an_annotation_that_was_never_imported_is_flagged() {
        // The case that started this: the class around it is perfectly ordinary, so nothing else
        // in the file looks wrong — and javac refuses it.
        let d = diags("@SpringBootApplication\nclass App {}");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("SpringBootApplication"), "{d:?}");
    }

    #[test]
    fn an_annotation_with_arguments_is_flagged_the_same_way() {
        // `annotation` rather than `marker_annotation` — a different node kind, the same question.
        let d = diags("class C { @RequestMapping(\"/x\") void m() {} }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("RequestMapping"), "{d:?}");
    }

    #[test]
    fn a_resolvable_annotation_is_not_flagged() {
        let mut r = resolver();
        r.simple.insert("Service".to_string(), "org/springframework/stereotype/Service".to_string());
        let src = "import org.springframework.stereotype.Service;\n@Service\nclass C {}";
        let d: Vec<String> =
            unresolved_types(src, &r).into_iter().map(|x| x.message).collect();
        assert!(d.is_empty(), "{d:?}");
        // Resolving is not the same as being in scope: the identical annotation with the import
        // taken away is what javac refuses, and what this check is for.
        let bare: Vec<String> =
            unresolved_types("@Service\nclass C {}", &r).into_iter().map(|x| x.message).collect();
        assert_eq!(bare.len(), 1, "{bare:?}");
        assert!(bare[0].contains("Service"), "{bare:?}");
    }

    #[test]
    fn an_annotation_imported_by_name_resolves() {
        let src = "import org.junit.Test;\nclass C { @Test void t() {} }";
        let d: Vec<String> =
            unresolved_types(src, &resolver()).into_iter().map(|x| x.message).collect();
        assert!(d.is_empty(), "the import is the whole point: {d:?}");
    }

    #[test]
    fn the_jdk_annotations_that_need_no_import_are_never_flagged() {
        assert!(diags("class C { @Override public String toString() { return \"\"; } }").is_empty());
        assert!(diags("@Deprecated class C {}").is_empty());
        assert!(diags("class C { @SuppressWarnings(\"unchecked\") void m() {} }").is_empty());
    }

    #[test]
    fn an_annotation_declared_in_this_file_is_not_flagged() {
        assert!(diags("@interface Marker {}\n@Marker class C {}").is_empty());
    }

    #[test]
    fn a_fully_qualified_annotation_is_left_alone() {
        // A written FQN is not second-guessed, exactly as a `scoped_type_identifier` is not.
        assert!(diags("class C { @org.junit.Test void t() {} }").is_empty());
    }

    #[test]
    fn type_parameter_is_not_flagged() {
        // `T` is a type parameter, not an unresolved type.
        assert!(diags("class Box<T> { T value; T get() { return value; } }").is_empty());
    }

    #[test]
    fn var_and_imported_lombok_val_locals_are_not_flagged() {
        // The JDK `var` is always fine; Lombok `val` is fine ONLY when imported → then neither is
        // flagged as an unresolved symbol.
        let src = "import lombok.val;\nclass C { void m() { var x = 1; val y = new Widget(); } }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn lombok_val_without_import_is_flagged() {
        // No `import lombok.val;` → `val` is not the inference keyword, it's an unresolved type.
        let d = diags("class C { void m() { val y = new Widget(); } }");
        assert!(d.iter().any(|m| m.contains("val")), "unimported val is a real unresolved type: {d:?}");
    }

    /// Lombok's `@__`, the placeholder that carries annotations onto the code Lombok writes:
    /// `@Getter(onMethod_ = @__(@JsonProperty))`. Nothing declares the type, and the file compiles —
    /// Lombok reads the placeholder out of the tree and discards it — so reporting it is a false
    /// positive on a shape used all over a Lombok codebase.
    #[test]
    fn lombok_on_x_placeholder_is_not_flagged() {
        // `@Widget` stands in for `@Getter` — the annotation the resolver in these tests knows;
        // what is under test is the placeholder inside it, and the Lombok import that gates it.
        let src = "import lombok.*;\nclass C { @Widget(onMethod_ = @__(@Widget)) int i; }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
        // Both spellings, and the constructor variant.
        let plain = "import lombok.*;\nclass C { @Widget(onMethod = @__(@Widget)) int i; }";
        assert!(diags(plain).is_empty(), "{:?}", diags(plain));
        let ctor = "import lombok.*;\n@Widget(onConstructor_ = @__(@Widget)) class C { }";
        assert!(diags(ctor).is_empty(), "{:?}", diags(ctor));
    }

    /// And the carve-out is exactly that shape, not the name. A `@__` written anywhere else, or in a
    /// file with no Lombok, is an annotation nothing declares — which is what it looks like.
    #[test]
    fn a_placeholder_outside_lombok_is_still_flagged() {
        let elsewhere = "import lombok.*;\nclass C { @__ int i; }";
        assert!(diags(elsewhere).iter().any(|m| m.contains("__")), "{:?}", diags(elsewhere));
        let no_lombok = "class C { @Widget(onMethod_ = @__(@Widget)) int i; }";
        assert!(diags(no_lombok).iter().any(|m| m.contains("__")), "{:?}", diags(no_lombok));
    }

    /// The annotations INSIDE the placeholder are ordinary annotations and stay checked — that is
    /// the whole reason the placeholder is written.
    #[test]
    fn what_the_placeholder_carries_is_still_checked() {
        let src = "import lombok.*;\nclass C { @Widget(onMethod_ = @__(@Nope)) int i; }";
        assert!(diags(src).iter().any(|m| m.contains("Nope")), "{:?}", diags(src));
    }

    #[test]
    fn method_reference_qualifier_is_not_flagged() {
        // `list::add` / `helper::process` — the LHS is a VARIABLE, parsed as a `type_identifier` by
        // tree-sitter, but it must not be flagged as an unresolved type (the false positive the user
        // hit). The declared types here (`Widget`, `String`) resolve, so only the ref qualifier is
        // under test.
        assert!(diags("class C { void m() { Widget c = list::add; } }").is_empty());
        assert!(diags("class C { void m() { String r = helper::process; } }").is_empty());
        assert!(diags("class C { void m() { var f = data::make; } }").is_empty());
    }

    /// `GComuni::getCodistat` with no such class is the same "cannot find symbol" as `new GComuni()`,
    /// reported on the qualifier.
    #[test]
    fn an_unknown_class_as_a_method_reference_qualifier_is_flagged() {
        let d = diags("class C { void m() { var f = list.stream().map(GComuni::getCodistat); } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("GComuni"), "{d:?}");
        assert_eq!(d, diags("class C { void m() { Object o = new GComuni(); } }"), "same message as a `new`");
        // A constructor reference too.
        assert_eq!(diags("class C { void m() { Object f = GComuni::new; } }").len(), 1);
    }

    /// Everything that is not a class stays unjudged: values, `this`/`super`, arrays, constants,
    /// resolvable and declared types, `java.lang`.
    #[test]
    fn method_reference_qualifiers_that_are_not_unknown_classes_stay_silent() {
        for src in [
            "class C { void m() { Object f = this::foo; } void foo() {} }",
            "class C { void m() { Object f = super::toString; } }",
            "class C { void m() { Object f = obj::bar; } }",
            "class C { void m() { Object f = String[]::new; } }",
            "class C { void m() { Object f = int[]::clone; } }",
            "class C { void m() { Object f = LOGGER::info; } }",
            "class C { void m() { Object f = Widget::size; } }",
            "class C { void m() { Object f = Helper::go; } } class Helper { static void go() {} }",
            "class C { void m() { Object f = String::valueOf; } }",
            "class C { void m() { Object f = java.util.List::of; } }",
            // A variable that happens to be capitalised: it is read as a value elsewhere.
            "class C { Object Cache; void m() { Object f = Cache::get; } }",
            "class C { void m(Object Cache) { Object f = Cache::get; } }",
        ] {
            assert!(diags(src).is_empty(), "{src}: {:?}", diags(src));
        }
    }

    #[test]
    fn method_type_parameter_is_not_flagged() {
        assert!(diags("class C { <R> R pick(R a, R b) { return a; } }").is_empty());
    }

    #[test]
    fn qualified_name_is_left_alone() {
        // A written FQN is not second-guessed (no false positive on `com.acme.Whatever`).
        assert!(diags("class C { com.acme.Whatever w; }").is_empty());
    }

    #[test]
    fn imported_type_is_ok() {
        assert!(diags("import java.util.List;\nclass C { List xs; }").is_empty());
    }

    #[test]
    fn unknown_in_extends_is_flagged() {
        let d = diags("class C extends Nonesuch {}");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("Nonesuch"), "{d:?}");
    }

    #[test]
    fn unknown_in_generics_and_catch_is_flagged() {
        assert_eq!(diags("class C { java.util.List<Bogus> xs; }").len(), 1);
        let d = diags("class C { void m() { try {} catch (Ouch e) {} } }");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("Ouch"), "{d:?}");
    }

    // ── Member types inherited from a supertype (JLS §8.1.5) ────────────────────
    //
    // A subclass using a static nested class of the class it extends. Nobody imports it,
    // because there is nothing to import — the name is in scope by inheritance — so
    // flagging it says a perfectly good build is broken.

    /// `Base`, plus a nested `Inner` seeded under whichever binary form the test wants. In the
    /// default package, like the rest of the fixture — see [`resolver`].
    fn with_base(nested: &str) -> MapResolver {
        let mut r = resolver();
        r.simple.insert("Base".to_string(), "Base".to_string());
        r.known.insert("Base".to_string());
        r.known.insert(nested.to_string());
        r
    }

    fn diags_with(src: &str, r: &MapResolver) -> Vec<String> {
        unresolved_types(src, r).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn nested_type_of_a_superclass_needs_no_import() {
        let r = with_base("Base$Inner");
        let d = diags_with("class Sub extends Base { Inner i; }", &r);
        assert!(d.is_empty(), "{d:?}");
    }

    /// A project-source supertype is keyed off its dotted FQN, so its nested type is
    /// `…/Base/Inner` rather than `…$Inner`. Both forms have to answer.
    #[test]
    fn nested_type_in_the_project_slash_form_also_resolves() {
        let r = with_base("Base/Inner");
        let d = diags_with("class Sub extends Base { Inner i; }", &r);
        assert!(d.is_empty(), "{d:?}");
    }

    /// Inherited means the whole chain, not just the immediate parent — a legacy hierarchy
    /// keeps the shared nested types at its root.
    #[test]
    fn nested_type_is_found_through_the_whole_chain() {
        let mut r = resolver();
        r.simple.insert("Base".to_string(), "Base".to_string());
        r.known.insert("Base".to_string());
        r.known.insert("Root".to_string());
        r.known.insert("Root$Inner".to_string());
        r.supers.insert("Base".to_string(), "Root".to_string());
        let d = diags_with("class Sub extends Base { Inner i; }", &r);
        assert!(d.is_empty(), "{d:?}");
    }

    /// The fix must not blunt the check: a name that is genuinely nowhere is still flagged,
    /// including inside a subclass that does inherit other names.
    #[test]
    fn a_real_typo_in_a_subclass_is_still_flagged() {
        let r = with_base("Base$Inner");
        let d = diags_with("class Sub extends Base { Innr i; }", &r);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("Innr"), "{d:?}");
    }

    /// A class that extends nothing inherits nothing — the roots are empty and the name is
    /// flagged exactly as before.
    #[test]
    fn a_class_with_no_supertype_gains_nothing() {
        let r = with_base("Base$Inner");
        let d = diags_with("class Free { Inner i; }", &r);
        assert_eq!(d.len(), 1, "{d:?}");
    }
}
