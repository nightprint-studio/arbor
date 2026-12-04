//! Undefined-variable diagnostics — a **bare identifier used as a value** that resolves to nothing:
//! javac's "cannot find symbol: variable x". This is the single most false-positive-prone check in
//! the crate — a bare name can bind through a great many scopes (locals, params, fields, inherited
//! fields, enclosing-class fields, enum constants, static imports, static type qualifiers, …). So the
//! PARAMOUNT rule here is: **never a false positive**. Every doubt SKIPs. It is far better to flag
//! nothing than to flag one legal name.
//!
//! The gate is therefore extreme. Two layers:
//!
//! WHOLE-FILE guards (any → produce NOTHING for the file):
//!   * a parse error anywhere near where we'd flag (`has_error` on the tree root) — a broken buffer
//!     mis-shapes the CST and could make a legal name look bare.
//!   * an `import static X.*;` whose owner `X` (or a supertype) is un-indexed — a wildcard from an
//!     unknown type could supply ANY bare name, so we can't soundly flag anything. A SPECIFIC
//!     `import static X.foo;` and a wildcard whose owner IS fully known are modelled precisely (see
//!     RESOLUTION 6) rather than poisoning the file.
//!
//! PER-IDENTIFIER guards (any failing → SKIP that identifier):
//!   * it must be a genuine *value* reference — an `identifier` node in a primary-expression
//!     position, NOT a declaration name, NOT a method-invocation `name`, NOT a `field_access`/scoped
//!     suffix, NOT a type / annotation / label / case-label / import / package context;
//!   * it must sit in the file's TOP-LEVEL class/enum, possibly through nested / local / anonymous
//!     classes: each one adds its own fields, enum constants and the fields of its supertypes
//!     ([`nested_scope_names`]), and a class whose supertypes are not all indexed (or that Lombok
//!     generates fields for) silences the name. A record, an annotation type or an enum constant's
//!     body is not modelled → SKIP. A lambda IS crossed: its parameters and block locals are scopes
//!     like any other and RESOLUTION 1 reads them. Any ambiguity → SKIP.
//!
//! RESOLUTION — only flagged when the name matches NONE of these AND the type hierarchy is fully known:
//!   1. a local / parameter / for-var / catch-param / try-resource / pattern-var in any enclosing
//!      scope (collected textually from every ancestor `block`, the method params, etc.);
//!   2. a field of the enclosing top-level type or any FULLY-KNOWN supertype — if the hierarchy has
//!      any gap, SKIP (an un-indexed base could declare the field);
//!   3. a resolvable TYPE name (a bare `Foo` can head a static access `Foo.BAR`);
//!   4. an enum constant of the enclosing type;
//!   5. a keyword (`this`/`super`/`true`/`false`/`null`) — these aren't `identifier` nodes anyway,
//!      but we guard defensively.
//!   6. a bare name supplied by an `import static …` — a specific member (`import static X.foo;` → `foo`),
//!      or any member of a fully-known wildcard owner (`import static X.*;`).
//!
//! Only when the name matches none of 1–6, the hierarchy is fully known, no unresolved static wildcard
//! is present, and there's no intervening nested class, do we flag `Cannot resolve symbol `x``.
//!
//! RECEIVERS — a bare identifier heading a call or a field read (`profile.name()`, `profile.name`)
//! is judged too, under two extra gates on top of everything above, because a qualifier head may
//! also be a TYPE (`Math.max`) or a PACKAGE segment (`java.util.List.of()`):
//!   * it must start with a lowercase letter, and no type of that simple name may be declared in the
//!     file (on top of the resolver / same-package / inherited-member-type lookups every name gets);
//!   * it must be the WHOLE receiver — `profile.x()` or a standalone `profile.x`. The head of a longer
//!     dotted chain (`java.util.Collections.emptyList()`, `com.foo.Bar.baz()`, `a.b.c`) may be a
//!     package, and the resolver cannot be asked about packages, so it is always skipped.
//!
//!   A qualified `Outer.super.m()` and `Outer.this` are skipped as receivers: their head is a type.

use std::collections::HashSet;

use bennu_java::prelude::{
    extract_symbols, static_import_targets, FileSymbols, MemberKind, TypeResolver,
};
use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::support::scopes::{
    is_value_position, resolves_as_local_lexically, single_top_level_type, type_scopes_between,
};

use crate::support::nodes::{child_field_name, generated_names, GeneratedNames};
use crate::support::resolve::{type_binary, type_binary_in_file_scope};
use crate::support::walk::{for_each_supertype, hierarchy_fully_known};

/// The bare `java.lang` type names available without an import. A standalone bare identifier matching
/// one of these is a type reference (e.g. heading a static access we may not have modelled as such) —
/// never an undefined variable. Mirrors [`crate::typing::types::JAVA_LANG`] intent: a minimal resolver may not
/// seed these, so we hard-exclude them for soundness. Kept small — only the common ones a legacy file
/// touches bare — but its only effect is to SUPPRESS, so over-inclusion is harmless here.
const JAVA_LANG_TYPES: &[&str] = &[
    "String", "Object", "Integer", "Long", "Boolean", "Double", "Float", "Character", "Byte",
    "Short", "Number", "Math", "System", "Thread", "Class", "Void", "StringBuilder", "StringBuffer",
    "Exception", "Throwable", "Error", "RuntimeException", "Enum", "Runnable", "Comparable",
    "Iterable", "CharSequence",
];

/// Parse `source` and flag bare-identifier value references that resolve to nothing.
pub fn undefined_var(source: &str, resolver: &dyn TypeResolver) -> Vec<Diagnostic> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let symbols = extract_symbols(source);
    let root = tree.root_node();
    let nodes = crate::engine::check::collect_nodes(root);
    undefined_var_errors_in(root, &nodes, source, &symbols, resolver, false)
}

/// The tree-driven core: mirrors [`crate::typing::types::unresolved_types_in`] / [`crate::calls::members::unknown_members_in`].
/// Iterates the shared pre-collected `nodes` (one DFS) and reuses `root` + `symbols` + the `resolver`.
///
/// Uses of the parameters: `root` — the whole-file `has_error` + static-import guard, and locating
/// the single top-level type; `nodes` — the flat node list to scan for candidate identifiers;
/// `source` — the byte text for names; `symbols` — the file's `imports` (static-import guard) and
/// declared `types` (resolve the enclosing type's binary + its enum constants); `resolver` — resolve
/// the enclosing type's field hierarchy and simple type names.
///
/// `classpath_complete` decides whether an UPPERCASE receiver head may be judged: conventionally a
/// type, it is one the resolver can deny only when it has seen every type there is.
pub fn undefined_var_errors_in(
    root: Node,
    nodes: &[Node],
    source: &str,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    classpath_complete: bool,
) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();

    // ── WHOLE-FILE guard: a parse error anywhere → the CST is untrustworthy. ──────────────────────
    // `has_error` on the root reports an ERROR node anywhere in the tree. A broken buffer can nest or
    // re-shape nodes so a legal name looks like a bare value reference (or hide a declaration we'd
    // need to see it). Rather than reason about "near where we'd flag", we bail on any file error —
    // the maximally conservative choice, and this check runs continuously while the user is typing.
    if root.has_error() {
        return Vec::new();
    }

    // ── Locate the file's single TOP-LEVEL class or enum. ────────────────────────────────────────
    // We only analyse identifiers whose enclosing type IS this one (no nested/anonymous/local class in
    // between). If there are zero or several top-level classes/enums, or the one type doesn't resolve
    // to a fully-known hierarchy, we can't gather its fields soundly → produce nothing.
    let Some(top) = single_top_level_type(root, bytes) else {
        return Vec::new();
    };

    // A field-generating annotation means the type's real field list is bigger than anything we can
    // read: under Lombok's `@Slf4j` the bare `log` is a legal reference declared in no source file.
    // Only FIELDS matter here — `@Data`'s accessors or `@RequiredArgsConstructor`'s constructor add
    // no bare value, and going silent on them hid every undeclared name in most Spring classes. See
    // `crate::support::nodes::generated_names`.
    // A logger annotation adds exactly one well-known name, so it only exempts that name (below).
    let generated = generated_names(top.node, bytes);
    if generated.values {
        return Vec::new();
    }

    // Resolve the top-level type to a binary name and require its ENTIRE hierarchy be known — else a
    // field could live in an un-indexed base and every bare field reference would be a false positive.
    let Some(top_binary) = type_binary(&top.decl_name, symbols, resolver) else {
        return Vec::new();
    };
    if !hierarchy_fully_known(resolver, &top_binary) {
        return Vec::new();
    }

    // Field names across the top type + every (fully-known) supertype. Gathered once for the file.
    let mut field_names: HashSet<String> = HashSet::new();
    for_each_supertype(resolver, &top_binary, &mut |_bn, cm| {
        for m in &cm.fields {
            if m.kind == MemberKind::Field {
                field_names.insert(m.name.clone());
            }
        }
    });

    // Enum constants of the top type (a bare `RED` inside an `enum Color { RED, GREEN }` is legal).
    // These are `enum_constant` nodes under the enum body — the resolver's `fields` list may or may
    // not carry them depending on the index, so we read them straight from the CST to be safe.
    let mut enum_constants: HashSet<String> = HashSet::new();
    collect_enum_constants(top.node, bytes, &mut enum_constants);

    // Fields declared in the live buffer, read from the CST. The resolver's member list can lag the
    // buffer (a field typed a second ago); over-inclusion only ever SUPPRESSES, so both are consulted.
    collect_source_fields(top.node, bytes, &mut field_names);

    // Every type simple name declared in this file (nested ones included) — a receiver `holder.V`
    // may name a lowercase nested class the resolver does not see by its simple name.
    let declared_types: HashSet<&str> = symbols.types.iter().map(|t| t.name.as_str()).collect();

    // ── Bare names supplied by `import static …` ─────────────────────────────────────────────────
    // A static import binds an owner's static members into the bare namespace, so such a name is NOT
    // undefined. We model this precisely instead of poisoning the whole file:
    //   * a SPECIFIC `import static X.foo;` declares the bare name `foo` (whether or not X resolves).
    //   * a WILDCARD `import static X.*;` supplies EVERY member of X's hierarchy — but only if that
    //     hierarchy is fully known; if X (or a supertype) is un-indexed it could supply ANY name, so
    //     we bail on the whole file (the old conservative behaviour, now scoped to just this case).
    // Over-inclusion is safe here (it only ever SUPPRESSES a diagnostic), so a wildcard collects every
    // member name (instance ones too) rather than filtering to statics.
    let mut static_import_names: HashSet<String> = HashSet::new();
    for t in static_import_targets(&symbols.imports) {
        match t.member {
            Some(m) => {
                static_import_names.insert(m);
            }
            None => {
                if !hierarchy_fully_known(resolver, &t.owner_binary) {
                    return Vec::new(); // unresolved wildcard owner → can't rule out any name
                }
                for_each_supertype(resolver, &t.owner_binary, &mut |_bn, cm| {
                    for member in cm.methods.iter().chain(cm.fields.iter()) {
                        static_import_names.insert(member.name.clone());
                    }
                });
            }
        }
    }

    let bare_types_known = classpath_complete;
    let mut out = Vec::new();
    let mut bound_names: std::collections::HashMap<&str, bool> = std::collections::HashMap::new();
    let mut nested_names: std::collections::HashMap<usize, Option<NestedNames>> = std::collections::HashMap::new();
    for &n in nodes {
        if n.kind() != "identifier" {
            continue;
        }
        // Is this identifier a genuine bare *value* reference we're allowed to judge? (position +
        // scope guards). Every rejection here is a deliberate SKIP for soundness.
        // A whole-receiver head (`profile.x()`) is not a value position for the shared predicate —
        // it is judged here under the extra type / package gates below.
        let receiver = is_whole_receiver(n);
        // A lambda may be crossed: it declares no fields and does not rebind `this`, and the names it
        // DOES bind — its parameters, its block's locals — are read by `resolves_as_local_lexically` exactly as
        // a method's are. Refusing it left every renamed parameter still used in a callback unjudged.
        // A nested, local or anonymous class is crossed too, when what it adds can be read (see `nested_scope_names`):
        // the method of a subclass is where most legacy code lives, and refusing it left every name in it unjudged.
        if !(receiver || is_value_position(n)) {
            continue;
        }
        let Some(scopes) = type_scopes_between(n, top.node) else { continue };
        let Ok(name) = n.utf8_text(bytes) else { continue };
        // RECEIVER gate: a head named like a type declared in this file IS one. An uppercase head is
        // conventionally a type, so it is judged only on a complete classpath — without one, a
        // `Widget.X` whose `Widget` resolved to nothing may be a library type nobody indexed.
        if receiver
            && (declared_types.contains(name)
                || (!name.chars().next().is_some_and(char::is_lowercase) && !bare_types_known))
        {
            continue;
        }

        // RESOLUTION 5: keyword-ish tokens. `this`/`super`/`true`/`false`/`null` parse as their own
        // node kinds, not `identifier`, so we won't even reach here for them — but guard defensively
        // in case a grammar quirk ever surfaces one as an identifier.
        if matches!(name, "this" | "super" | "true" | "false" | "null" | "var") {
            continue;
        }
        // A `java.lang` type name used bare → a type reference, never an undefined variable.
        if JAVA_LANG_TYPES.contains(&name) {
            continue;
        }
        // Lombok's logger field (`@Slf4j` → `log`) is declared in no source.
        if generated.is_logger_name(name) {
            continue;
        }
        // RESOLUTION 1: a local / param / for-var / catch-param / resource / pattern var in a scope
        // that encloses it — lexically: a block's locals end with the block, which is what makes a
        // loop variable used after its loop a name that binds to nothing.
        if resolves_as_local_lexically(n, top.node, bytes) {
            continue;
        }
        // RESOLUTION 2 again, for each nested type the reference sits in: its own fields, its enum constants and its
        // supertypes' fields. A scope that cannot be read soundly (an unindexed supertype, a Lombok field generator)
        // silences the name, like an unknown hierarchy does for the top-level type.
        if !scopes.is_empty() && nested_scopes_bind(&scopes, &mut nested_names, name, bytes, symbols, resolver) {
            continue;
        }
        // RESOLUTIONS 2–6 depend on the NAME alone — the position was settled by 1 above — so each distinct name
        // is asked once per file. A class that writes the same few names hundreds of times (a Lombok-generated
        // `Fields` constants class used in every annotation) paid the full walk — the supertype chain, the
        // resolver's global lookup — for each use, which was most of the check.
        let bound = *bound_names.entry(name).or_insert_with(|| {
            // 2: a field of the enclosing type or a known supertype.
            field_names.contains(name)
                // 4: an enum constant of the enclosing enum.
                || enum_constants.contains(name)
                // 3: a TYPE name this file can actually name — a bare `Foo` legally heads `Foo.BAR` (static
                // field / nested-type access). A type declared in THIS file is also a valid bare head
                // (`Helper.CONST`). "Can name" is a scoping question, not "does such a class exist" — see
                // `type_binary_in_file_scope`.
                || declared_types.contains(name)
                || type_binary_in_file_scope(name, symbols, resolver).is_some()
                // …and so is a nested type INHERITED from a supertype (JLS §8.1.5): a subclass writes
                // `Inner.CONST` for `Base.Inner.CONST`, with no import, because the name is in scope by
                // inheritance — which neither lookup above can see, since they do not know which type the
                // name was written inside.
                || crate::support::resolve::inherited_member_type(&top_binary, name, resolver).is_some()
                // 6: a bare name brought in by an `import static …` (a specific member, or a member of a
                // fully-known wildcard owner). Precomputed in `static_import_names`.
                || static_import_names.contains(name)
        });
        if bound {
            continue;
        }

        // Matched NONE of 1–6, hierarchy fully known, no unresolved static wildcard, no intervening
        // nested class → the name genuinely resolves to nothing here.
        out.push(crate::engine::check_id::CheckId::UnresolvedSymbol.at(n, format!("Cannot resolve symbol `{name}`")));
    }
    out
}

/// Whether `ident` is the ENTIRE receiver of a call or a field read — `profile.x()`, or a `profile.x`
/// that is not itself qualifying something further.
///
/// The second half is the package guard: in `a.b.c()` / `a.b.C.d` the head `a` may be a package
/// segment (and `b` a lowercase type), which nothing here can rule out. A call's result is never a
/// package, so `profile.x().y()` keeps `profile` a whole receiver.
fn is_whole_receiver(ident: Node) -> bool {
    let Some(parent) = bennu_java::prelude::parent_of(ident) else { return false };
    if child_field_name(parent, ident).as_deref() != Some("object") {
        return false;
    }
    // `Outer.super.m()` / `Outer.super.f` — the head is a type, never a variable.
    if has_child_of_kind(parent, "super") {
        return false;
    }
    match parent.kind() {
        "method_invocation" => true,
        "field_access" => {
            // `Outer.this` — the head is a type.
            if parent.child_by_field_name("field").map(|f| f.kind()) != Some("identifier") {
                return false;
            }
            // `a.b` heading a further `.c` / `.c()` / `::m` → `a` may be a package.
            !bennu_java::prelude::parent_of(parent).is_some_and(|gp| {
                matches!(gp.kind(), "field_access" | "method_invocation" | "method_reference")
            })
        }
        _ => false,
    }
}

/// Whether `node` has a direct child (named or anonymous) of `kind`.
fn has_child_of_kind(node: Node, kind: &str) -> bool {
    let mut c = node.walk();
    let found = node.children(&mut c).any(|ch| ch.kind() == kind);
    found
}

/// What a nested, local or anonymous type brings into scope beyond the top-level type's own names.
struct NestedNames {
    /// Its declared fields, its enum constants, and the fields of every supertype.
    names: HashSet<String>,
    /// The binaries of its supertypes: a member type INHERITED from one (`Inner` of `Base.Inner`) is in scope bare (JLS §8.1.5).
    supertypes: Vec<String>,
    /// What Lombok generates on it, for a logger the names cannot list.
    generated: GeneratedNames,
}

/// Whether `name` binds to something one of the nested `scopes` (nearest first) declares or inherits — or whether
/// one of them cannot be read, which silences the name just the same: absence cannot be asserted.
fn nested_scopes_bind(
    scopes: &[Node],
    cache: &mut std::collections::HashMap<usize, Option<NestedNames>>,
    name: &str,
    bytes: &[u8],
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
) -> bool {
    for scope in scopes {
        let entry = cache.entry(scope.id()).or_insert_with(|| nested_scope_names(*scope, bytes, symbols, resolver));
        match entry {
            None => return true,
            Some(nested) if nested.names.contains(name) || nested.generated.is_logger_name(name) => return true,
            Some(nested) if nested.supertypes.iter().any(|s| crate::support::resolve::inherited_member_type(s, name, resolver).is_some()) => return true,
            Some(_) => {}
        }
    }
    false
}

/// The names `scope` — a named nested/local type's declaration, or an anonymous class's body — adds. `None` when
/// they cannot all be read: a supertype nobody indexed or written in a shape this does not resolve (`a.b.C`), a
/// generator that adds fields nobody can list. Never a guess: every doubt is `None`.
fn nested_scope_names(scope: Node, bytes: &[u8], symbols: &FileSymbols, resolver: &dyn TypeResolver) -> Option<NestedNames> {
    let mut names = HashSet::new();
    let mut generated = GeneratedNames::default();
    let supertypes: Vec<&str> = if scope.kind() == "class_body" {
        // `new T(…) { … }`: T is the supertype; the fields are the body's.
        let creation = bennu_java::prelude::parent_of(scope)?;
        collect_fields_of_body(scope, bytes, &mut names);
        vec![written_simple_name(creation.child_by_field_name("type")?, bytes)?]
    } else {
        generated = generated_names(scope, bytes);
        if generated.values {
            return None;
        }
        collect_source_fields(scope, bytes, &mut names);
        collect_enum_constants(scope, bytes, &mut names);
        // A record's components are its fields (and a compact constructor reads them as parameters).
        if scope.kind() == "record_declaration" {
            names.extend(crate::support::supertypes::record_components(scope, bytes));
        }
        declared_supertypes(scope, bytes)?
    };
    let mut supertype_binaries = Vec::new();
    for simple in supertypes {
        let binary = type_binary_in_file_scope(simple, symbols, resolver)?;
        if !hierarchy_fully_known(resolver, &binary) {
            return None;
        }
        supertype_binaries.push(binary.clone());
        for_each_supertype(resolver, &binary, &mut |_bn, cm| {
            for field in &cm.fields {
                names.insert(field.name.clone());
            }
        });
    }
    Some(NestedNames { names, supertypes: supertype_binaries, generated })
}

/// The simple name a supertype is written with: `Base`, or `Base<T>`. `None` for a qualified or array form.
fn written_simple_name<'a>(ty: Node, bytes: &'a [u8]) -> Option<&'a str> {
    match ty.kind() {
        "type_identifier" => ty.utf8_text(bytes).ok(),
        "generic_type" => ty.named_child(0).filter(|c| c.kind() == "type_identifier").and_then(|c| c.utf8_text(bytes).ok()),
        _ => None,
    }
}

/// The supertypes a class / interface declaration names (`extends`, `implements`; not `permits`), by simple
/// name — `None` when one is written in a shape [`written_simple_name`] does not read.
fn declared_supertypes<'a>(decl: Node, bytes: &'a [u8]) -> Option<Vec<&'a str>> {
    let mut out = Vec::new();
    let mut c = decl.walk();
    for clause in decl.named_children(&mut c) {
        if !matches!(clause.kind(), "superclass" | "super_interfaces" | "extends_interfaces") {
            continue;
        }
        let mut tc = clause.walk();
        for ty in clause.named_children(&mut tc) {
            if ty.kind() == "type_list" {
                let mut lc = ty.walk();
                for t in ty.named_children(&mut lc) {
                    out.push(written_simple_name(t, bytes)?);
                }
            } else {
                out.push(written_simple_name(ty, bytes)?);
            }
        }
    }
    Some(out)
}

/// Collect the field names declared directly in `top`'s body (`field_declaration` → declarator
/// names, interface `constant_declaration`s too). Nested type bodies are not descended.
fn collect_source_fields(top: Node, bytes: &[u8], out: &mut HashSet<String>) {
    let Some(body) = top.child_by_field_name("body") else { return };
    collect_fields_of_body(body, bytes, out);
}

/// [`collect_source_fields`] for a body node handed over directly — an anonymous class's.
fn collect_fields_of_body(body: Node, bytes: &[u8], out: &mut HashSet<String>) {
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            match ch.kind() {
                "field_declaration" | "constant_declaration" => {
                    let mut dc = ch.walk();
                    for d in ch.named_children(&mut dc) {
                        if d.kind() != "variable_declarator" {
                            continue;
                        }
                        if let Some(Ok(t)) = d.child_by_field_name("name").map(|nm| nm.utf8_text(bytes)) {
                            out.insert(t.to_string());
                        }
                    }
                }
                // An enum's members sit one wrapper deeper than a class's.
                "enum_body_declarations" => stack.push(ch),
                _ => {}
            }
        }
    }
}

/// Collect the enum-constant names declared directly in `top` when it's an enum body. A no-op for a
/// class. Read from the CST (`enum_constant` nodes) so we don't depend on whether the resolver's
/// field list includes synthetic enum constants.
fn collect_enum_constants(top: Node, bytes: &[u8], out: &mut HashSet<String>) {
    if top.kind() != "enum_declaration" {
        return;
    }
    let Some(body) = top.child_by_field_name("body") else { return };
    // The body holds an `enum_body_declarations` plus the constant list; scan for `enum_constant`.
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            if ch.kind() == "enum_constant" {
                if let Some(name) = ch.child_by_field_name("name") {
                    if let Ok(t) = name.utf8_text(bytes) {
                        out.insert(t.to_string());
                    }
                }
                // Don't descend into a constant's class body (its own scope) — irrelevant here.
                continue;
            }
            // Only descend the shallow body wrappers, not method bodies etc.
            if matches!(ch.kind(), "enum_body_declarations") {
                stack.push(ch);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_java::prelude::{ClassMembers, Import, Member, TypeRef};
    use std::collections::HashMap;
    use std::sync::Arc;

    /// The same `MapResolver` mock the members / fields tests use: a `binary → members` map + a
    /// `simple → binary` table.
    struct MapResolver {
        members: HashMap<String, ClassMembers>,
        simple: HashMap<String, String>,
    }

    impl TypeResolver for MapResolver {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.members.get(binary).cloned().map(Arc::new)
        }
        fn resolve_simple_name(&self, name: &str, _imports: &[Import]) -> Option<String> {
            self.simple.get(name).cloned()
        }
    }

    fn field(name: &str, ty: &str) -> Member {
        Member::field(name, TypeRef::simple(ty.to_string())).sig(format!("{ty} {name}"))
    }

    /// `com/acme/C extends com/acme/Base`. `C` declares field `count`; `Base` declares inherited field
    /// `base`. `Object` is the ultimate base with no fields. Plus a resolvable `Helper` type (heads a
    /// static access `Helper.CONST`). The hierarchy is FULLY KNOWN so absence can be asserted.
    fn resolver() -> MapResolver {
        let mut members = HashMap::new();
        members.insert(
            "java/lang/Object".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        members.insert(
            "com/acme/Base".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: vec![field("base", "int")],
                flags: Default::default(),
            },
        );
        members.insert(
            "com/acme/C".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("com/acme/Base")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: vec![field("count", "int")],
                flags: Default::default(),
            },
        );
        members.insert(
            "com/acme/Helper".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: vec![field("CONST", "int")],
                flags: Default::default(),
            },
        );
        // `Helper.Item`: a member type, which a subclass (or an anonymous class of one) writes bare.
        members.insert(
            "com/acme/Helper/Item".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        // `java.lang.Math` — a static-import owner with a static field `PI` and method `sqrt`, so the
        // wildcard `import static java.lang.Math.*;` can be modelled precisely (Math + Object known).
        members.insert(
            "java/lang/Math".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: vec![Member::method(
                    "sqrt",
                    TypeRef::simple("double"),
                    vec![TypeRef::simple("double")],
                )],
                fields: vec![field("PI", "double")],
                flags: Default::default(),
            },
        );
        let simple = [
            ("C", "com/acme/C"),
            ("Base", "com/acme/Base"),
            ("Helper", "com/acme/Helper"),
            ("Object", "java/lang/Object"),
            ("String", "java/lang/String"),
        ]
        .into_iter()
        .map(|(s, b)| (s.to_string(), b.to_string()))
        .collect();
        MapResolver { members, simple }
    }

    /// A resolver whose top-level type `C` has an UNKNOWN supertype (`Base` isn't in the map), so the
    /// hierarchy is not fully known → every bare name must be SKIPPED.
    fn resolver_unknown_super() -> MapResolver {
        let mut r = resolver();
        r.members.remove("com/acme/Base");
        r
    }

    /// Wrap `body` in `class C { void m() { … } }` under package `com.acme` (so `C`'s FQN is
    /// `com/acme/C`, matching the resolver) and collect the messages.
    fn diags_with(header: &str, r: &MapResolver) -> Vec<String> {
        undefined_var(header, r).into_iter().map(|d| d.message).collect()
    }

    fn in_method(body: &str) -> String {
        format!("package com.acme;\nclass C extends Base {{ int count; void m() {{ {body} }} }}")
    }

    fn diags(body: &str) -> Vec<String> {
        diags_with(&in_method(body), &resolver())
    }

    // ── POSITIVES (must flag) ────────────────────────────────────────────────────────────────────

    #[test]
    fn a_branch_label_is_not_a_variable() {
        // `outer` names a LABEL, which lives in its own namespace (JLS §6.5.1). Judging it as a bare
        // value made every labelled loop in a project light up with "cannot resolve symbol" —
        // twelve of them in Guava alone. Whether the label exists is `branches.rs`'s question.
        assert!(diags(
            "outer: for (int i = 0; i < 3; i++) { for (int j = 0; j < 3; j++) { if (j == 1) continue outer; if (i == 2) break outer; } }"
        )
        .is_empty());
    }

    #[test]
    fn undefined_bare_identifier_is_flagged() {
        // `name` local exists, but `nam` is nothing → flagged.
        let d = diags("String name = \"x\"; System.out.println(nam);");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`nam`"), "{d:?}");
    }

    // ── lexical scope: a local ends with the block that declares it ─────────────────────────────

    #[track_caller]
    fn flags_only(body: &str, name: &str) {
        let d = diags(body);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains(&format!("`{name}`")), "{d:?}");
    }

    // ── nested, local and anonymous classes ─────────────────────────────────────────────────────

    /// A name written inside a nested class is judged against what that class adds as well: its own field, the
    /// enclosing class's, an inherited one — and a name that is none of them is flagged.
    #[test]
    fn a_name_inside_a_nested_class_is_judged_against_that_class_too() {
        assert!(diags("class Inner { int own; int f() { return own + count + base; } }").is_empty());
        flags_only("class Inner { int own; int f() { return own + ghost; } }", "ghost");
    }

    /// An anonymous class sees the fields of the type it extends.
    #[test]
    fn a_name_inside_an_anonymous_class_is_judged_against_its_supertype() {
        assert!(diags("Object o = new Helper() { int f() { return CONST; } };").is_empty());
        flags_only("Object o = new Helper() { int f() { return ghost; } };", "ghost");
    }

    /// [`diags`] on a complete classpath, where a type name heading a call (`Item.of(1)`) is judged too.
    fn diags_complete(body: &str) -> Vec<String> {
        let source = in_method(body);
        let r = resolver();
        let tree = bennu_java::prelude::parse_java(&source).expect("parses");
        let symbols = extract_symbols(&source);
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        undefined_var_errors_in(tree.root_node(), &nodes, &source, &symbols, &r, true).into_iter().map(|d| d.message).collect()
    }

    /// A member type inherited by a nested or anonymous class is in scope bare — `new Inventory() { … Item.of(…) }` —
    /// while the same name in a class with no such supertype is flagged.
    #[test]
    fn a_member_type_inherited_by_a_nested_class_heads_a_call() {
        assert!(diags_complete("Object o = new Helper() { Object f() { return Item.of(1); } };").is_empty());
        assert!(diags_complete("class Inner extends Helper { Object f() { return Item.of(1); } }").is_empty());
        assert_eq!(diags_complete("class Inner { Object f() { return Item.of(1); } }").len(), 1);
        assert_eq!(diags_complete("Object o = new Base() { Object f() { return Item.of(1); } };").len(), 1);
    }

    /// A supertype nobody indexed may declare any field: nothing is said about the class's names.
    #[test]
    fn a_nested_class_with_an_unknown_supertype_is_not_judged() {
        assert!(diags("class Inner extends Mystery { int f() { return ghost; } }").is_empty());
        assert!(diags("Object o = new Mystery() { int f() { return ghost; } };").is_empty());
    }

    #[test]
    fn a_block_local_used_after_its_block_is_flagged() {
        flags_only("{ int inner = 1; } int r = inner;", "inner");
    }

    #[test]
    fn a_loop_variable_used_after_its_loop_is_flagged() {
        flags_only("for (int i = 0; i < 3; i++) { count++; } int r = i;", "i");
    }

    #[test]
    fn a_catch_parameter_used_after_its_catch_is_flagged() {
        flags_only("try { count++; } catch (RuntimeException ex) { count--; } Object r = ex;", "ex");
    }

    #[test]
    fn a_lambda_local_used_outside_the_lambda_is_flagged() {
        flags_only("Runnable t = () -> { int inside = 1; }; int r = inside;", "inside");
    }

    #[test]
    fn locals_inside_their_own_scope_are_ok() {
        assert!(diags("for (int i = 0; i < 3; i++) { count += i; }").is_empty());
        assert!(diags("try { count++; } catch (RuntimeException ex) { Object r = ex; }").is_empty());
        assert!(diags("{ int inner = 1; count = inner; }").is_empty());
    }

    /// A pattern variable's scope follows flow, not blocks: after an `if` that returns when the
    /// pattern does NOT match, the binding is in scope (JLS §6.3.1).
    #[test]
    fn a_pattern_binding_introduced_by_a_negated_test_stays_in_scope() {
        assert!(diags("Object o = null; if (!(o instanceof String s)) { return; } count = s.length();").is_empty());
    }

    /// Every case group of one `switch` shares the switch block's scope.
    #[test]
    fn a_local_of_an_earlier_case_group_is_in_scope_in_a_later_one() {
        assert!(diags("switch (count) { case 1: int shared = 1; break; case 2: shared = 2; break; }").is_empty());
    }

    #[test]
    fn undefined_in_plain_expression_is_flagged() {
        let d = diags("int y = zzz + 1;");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`zzz`"), "{d:?}");
    }

    // ── NEGATIVES (must NOT flag) ────────────────────────────────────────────────────────────────

    /// Lombok's `@Slf4j` injects a `log` field that exists in no source file. Reporting it was a
    /// page of red on a class that compiles — see `crate::support::nodes::generated_names`.
    #[test]
    fn a_member_generating_annotation_skips_the_file() {
        let src = "package com.acme;\n@Slf4j\nclass C extends Base { void m() { Object o = log; } }";
        assert!(diags_with(src, &resolver()).is_empty());
    }

    /// `@Slf4j` exempts `log` and nothing else: the rest of the class is still judged, or an
    /// undeclared repository field goes unreported in every logging Spring bean.
    #[test]
    fn a_logger_annotation_exempts_only_the_logger_name() {
        let src = "package com.acme;\n@Slf4j\nclass C extends Base { void m() { log.info(\"x\"); Object o = zzz; } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`zzz`"), "{d:?}");
    }

    /// The report, verbatim: a Spring bean with `@RequiredArgsConstructor` passing an argument
    /// declared nowhere. The constructor annotation adds no bare name, so it must not hide one.
    #[test]
    fn a_constructor_generator_does_not_hide_an_undeclared_name() {
        let mut r = resolver();
        r.members.insert(
            "com/acme/PaMsRestClientApi".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        let src = "package com.acme;\n\
                   @RequiredArgsConstructor\n\
                   @Component\n\
                   public class PaMsRestClientApi {\n\
                   \x20   private final RestClient client;\n\
                   \x20   public void do_stuff() {\n\
                   \x20       ciao(voxb);\n\
                   \x20   }\n\
                   \x20   public void ciao(int miao) {\n\
                   \x20   }\n\
                   }\n";
        let d = diags_with(src, &r);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`voxb`"), "{d:?}");
    }

    /// Accessors are methods: a bare undeclared VALUE in a `@Data` class is still an error.
    #[test]
    fn accessor_generators_do_not_hide_an_undeclared_name() {
        let src = "package com.acme;\n@Data\nclass C extends Base { int count; void m() { Object o = mystery; } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`mystery`"), "{d:?}");
    }

    #[test]
    fn local_variable_is_resolved() {
        assert!(diags("String name = \"x\"; System.out.println(name);").is_empty());
    }

    #[test]
    fn parameter_is_resolved() {
        let src = "package com.acme;\nclass C extends Base { int count; void m(String p) { use(p); } void use(String s) {} }";
        assert!(diags_with(src, &resolver()).is_empty());
    }

    #[test]
    fn own_field_is_resolved() {
        assert!(diags("int y = count;").is_empty());
    }

    #[test]
    fn inherited_field_is_resolved() {
        // `base` is declared on `Base` (C's superclass) — the supertype walk must find it.
        assert!(diags("int y = base;").is_empty());
    }

    #[test]
    fn resolvable_type_name_is_not_flagged() {
        // `Helper` heads a static access `Helper.CONST` — a resolvable type, not an undefined var.
        assert!(diags("int y = Helper.CONST;").is_empty());
    }

    #[test]
    fn for_loop_variable_is_resolved() {
        // The classic-`for` variable `i` is a local of the loop scope — used bare, must not flag.
        assert!(diags("for (int i = 0; i < 3; i++) { System.out.println(i); }").is_empty());
    }

    #[test]
    fn enhanced_for_variable_is_resolved() {
        // The enhanced-`for` variable `s` (a `name` field on the statement) — used bare, must not flag.
        assert!(diags("String[] xs = null; for (String s : xs) { System.out.println(s); }").is_empty());
    }

    #[test]
    fn catch_parameter_is_resolved() {
        assert!(diags("try {} catch (Exception e) { System.out.println(e); }").is_empty());
    }

    #[test]
    fn specific_static_import_is_precise_not_a_poison() {
        // A SPECIFIC `import static X.PI;` declares the bare name `PI` (so it isn't undefined), but it
        // no longer poisons the file — a genuinely undefined name is still flagged.
        let src = "package com.acme;\nimport static java.lang.Math.PI;\n\
                   class C extends Base { int count; void m() { double x = PI; System.out.println(totallyUndefined); } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("totallyUndefined"), "{d:?}");
        assert!(!d.iter().any(|m| m.contains("`PI`")), "the imported member PI is resolved: {d:?}");
    }

    #[test]
    fn wildcard_static_import_from_known_owner_is_precise() {
        // `import static Math.*;` supplies Math's members (`PI`) → not undefined; a non-member
        // (`sqrtish`) IS flagged, because Math's hierarchy is fully known.
        let src = "package com.acme;\nimport static java.lang.Math.*;\n\
                   class C extends Base { int count; void m() { double x = PI; System.out.println(sqrtish); } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("sqrtish"), "{d:?}");
        assert!(!d.iter().any(|m| m.contains("`PI`")), "PI is a Math member: {d:?}");
    }

    #[test]
    fn wildcard_static_import_from_unknown_owner_still_skips_file() {
        // A wildcard whose owner isn't indexed could supply ANY bare name → we can't soundly flag
        // anything, so the whole file is skipped (the conservative fallback, now scoped to this case).
        let src = "package com.acme;\nimport static com.unknown.Lib.*;\n\
                   class C extends Base { int count; void m() { System.out.println(whateverName); } }";
        assert!(diags_with(src, &resolver()).is_empty(), "{:?}", diags_with(src, &resolver()));
    }

    #[test]
    fn method_name_is_not_flagged() {
        // A bare call `foo()` — the `name` slot is a method, handled by the members check, not here.
        assert!(diags("foo();").is_empty());
    }

    #[test]
    fn method_reference_name_is_not_flagged() {
        // The name after `::` is a referenced method, not a bare variable — never flag it even though
        // it resolves to nothing in local scope. Regression for `Long::sum` / `Objects::nonNull`.
        assert!(diags("Runnable r = System::gc;").is_empty(), "{:?}", diags("Runnable r = System::gc;"));
        let src = "java.util.List<Long> xs = null; xs.stream().reduce(Long::sum);";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
        let obj = "java.util.List<String> ys = null; ys.stream().filter(java.util.Objects::nonNull);";
        assert!(diags(obj).is_empty(), "{:?}", diags(obj));
    }

    #[test]
    fn field_access_suffix_is_not_flagged() {
        // `obj.foo` — `foo` is a member suffix, not a bare value. (`obj` is a resolved local.)
        assert!(diags("String obj = \"x\"; int n = obj.length();").is_empty());
        // And a genuinely unknown suffix must not be flagged BY THIS check (fields check owns it).
        assert!(diags("String obj = \"x\"; Object z = obj.nonexistentSuffix;").is_empty());
    }

    #[test]
    fn identifier_in_nested_class_is_judged_against_that_class() {
        // A nested class with no supertype adds only its own fields: `mystery` is none of them → flagged.
        let src = "package com.acme;\nclass C extends Base { int count; class Inner { void n() { System.out.println(mystery); } } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`mystery`"), "{d:?}");
    }

    #[test]
    fn identifier_in_anonymous_class_is_skipped() {
        let src = "package com.acme;\nclass C extends Base { int count; void m() { Runnable r = new Runnable() { public void run() { System.out.println(mystery); } }; } }";
        assert!(diags_with(src, &resolver()).is_empty());
    }

    #[test]
    fn identifier_in_lambda_is_flagged() {
        let src = "package com.acme;\nclass C extends Base { int count; void m() { Runnable r = () -> System.out.println(mystery); } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`mystery`"), "{d:?}");
    }

    // ── LAMBDAS ──────────────────────────────────────────────────────────────────────────────────

    /// The report, verbatim: the parameter was renamed `request` → `requestz` and the lambda still
    /// reads `request`. Multi-line parameters with leading commas, `final`, snake_case.
    fn renamed_param_src(param: &str) -> String {
        format!(
            "package com.acme;\n\
             class C extends Base {{\n\
             \x20   private void insert_header_opt(\n\
             \x20           final HttpRequest {param}\n\
             \x20           , final Headers header\n\
             \x20       ) {{\n\
             \x20       RequestInfo.opt_header(header)\n\
             \x20           .ifPresent(h -> request.getHeaders().add(header.header_name(), h));\n\
             \x20   }}\n\
             }}\n"
        )
    }

    #[test]
    fn a_renamed_parameter_still_read_in_a_lambda_is_flagged() {
        let d = diags_with(&renamed_param_src("requestz"), &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`request`"), "{d:?}");
    }

    #[test]
    fn a_parameter_captured_by_a_lambda_is_resolved() {
        let src = renamed_param_src("request");
        assert!(diags_with(&src, &resolver()).is_empty(), "{:?}", diags_with(&src, &resolver()));
    }

    #[test]
    fn lambda_parameters_of_every_shape_are_resolved() {
        let src = "java.util.List<String> xs = null;\n\
                   xs.forEach(h -> h.trim());\n\
                   xs.forEach((h) -> h.trim());\n\
                   xs.forEach((String h) -> h.trim());\n\
                   java.util.Map<String, String> m = null; m.forEach((k, v) -> k.concat(v));";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn a_block_lambda_local_is_resolved() {
        let src = "Runnable r = () -> { String inner = \"x\"; inner.trim(); System.out.println(inner); };";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn nested_lambdas_see_every_enclosing_parameter() {
        let src = "java.util.List<String> xs = null;\n\
                   xs.forEach(a -> xs.forEach(b -> a.concat(b)));";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
        let bad = "java.util.List<String> xs = null;\n\
                   xs.forEach(a -> xs.forEach(b -> a.concat(c)));";
        let d = diags(bad);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`c`"), "{d:?}");
    }

    #[test]
    fn a_method_reference_in_a_lambda_is_not_flagged() {
        let src = "java.util.List<String> xs = null; Runnable r = () -> xs.forEach(System.out::println);";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn a_field_captured_by_a_lambda_is_resolved() {
        assert!(diags("Runnable r = () -> System.out.println(count + base);").is_empty());
    }

    #[test]
    fn a_lambda_under_an_unknown_supertype_is_skipped() {
        let src = in_method("Runnable r = () -> System.out.println(mystery);");
        assert!(diags_with(&src, &resolver_unknown_super()).is_empty());
    }

    #[test]
    fn a_lambda_inside_an_anonymous_class_is_still_skipped() {
        let src = "Runnable r = new Runnable() { public void run() { Runnable q = () -> System.out.println(mystery); } };";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn unknown_supertype_skips_everything() {
        // `Base` isn't indexed → the hierarchy isn't fully known → a field could live there → SKIP.
        assert!(diags_with(&in_method("System.out.println(mystery);"), &resolver_unknown_super()).is_empty());
    }

    #[test]
    fn keywords_are_not_flagged() {
        // `this`/`true`/`null` aren't `identifier` nodes; ensure nothing is produced.
        assert!(diags("Object a = this; boolean b = true; Object c = null;").is_empty());
    }

    #[test]
    fn enum_constant_is_resolved() {
        // A bare enum constant `RED` inside the enum's own method is legal.
        let src = "package com.acme;\nenum Color { RED, GREEN; Color pick() { return RED; } }";
        // The enum type `Color` isn't in the resolver map → hierarchy not fully known → SKIP anyway,
        // which is also a safe (silent) outcome. Add Color to a resolver to exercise the constant path:
        let mut r = resolver();
        r.members.insert(
            "com/acme/Color".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: Vec::new(),
                flags: Default::default(),
            },
        );
        r.simple.insert("Color".to_string(), "com/acme/Color".to_string());
        assert!(diags_with(src, &r).is_empty(), "{:?}", diags_with(src, &r));
    }

    #[test]
    fn two_top_level_types_skip_the_file() {
        // Ambiguous ownership → produce nothing.
        let src = "package com.acme;\nclass C extends Base { int count; void m() { System.out.println(mystery); } }\nclass D {}";
        assert!(diags_with(src, &resolver()).is_empty());
    }

    #[test]
    fn parse_error_skips_the_file() {
        // A broken buffer → `has_error` → skip.
        let src = "package com.acme;\nclass C extends Base { int count; void m() { int x = ; System.out.println(mystery); } }";
        assert!(diags_with(src, &resolver()).is_empty());
    }

    #[test]
    fn qualifier_head_that_is_a_local_is_resolved() {
        // `sb.append(...)` — `sb` is a resolved local; the head must not be flagged.
        assert!(diags("String sb = \"\"; int n = sb.length();").is_empty());
    }

    // ── RECEIVERS ────────────────────────────────────────────────────────────────────────────────

    #[test]
    fn undeclared_call_receiver_is_flagged() {
        // Reduced from a real report: `profile` is declared nowhere — the parameter is `claim`.
        let src = "package com.acme;\nclass C extends Base { int count;\n\
                   Object identify(final String jwt, final String claim) {\n\
                   return read(jwt, profile.name_claim());\n\
                   }\n\
                   Object read(Object a, Object b) { return a; } }";
        let d = diags_with(src, &resolver());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`profile`"), "{d:?}");
    }

    #[test]
    fn undeclared_field_read_receiver_is_flagged() {
        let d = diags("Object v = profile.name;");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`profile`"), "{d:?}");
    }

    #[test]
    fn a_call_on_a_call_still_judges_the_head() {
        // A call's result is never a package, so `profile` is still the whole receiver.
        let d = diags("Object v = profile.name().trim();");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`profile`"), "{d:?}");
    }

    #[test]
    fn local_receiver_is_resolved() {
        assert!(diags("String profile = \"x\"; profile.trim();").is_empty());
    }

    #[test]
    fn parameter_receiver_is_resolved() {
        let src = "package com.acme;\nclass C extends Base { int count; void m(String profile) { profile.trim(); } }";
        assert!(diags_with(src, &resolver()).is_empty(), "{:?}", diags_with(src, &resolver()));
    }

    #[test]
    fn field_receiver_is_resolved() {
        // `count` comes from the resolver; `fresh` only exists in the live buffer.
        assert!(diags("count.toString();").is_empty());
        let src = "package com.acme;\nclass C extends Base { int count; String fresh; void m() { fresh.trim(); } }";
        assert!(diags_with(src, &resolver()).is_empty(), "{:?}", diags_with(src, &resolver()));
    }

    #[test]
    fn inherited_field_receiver_is_resolved() {
        assert!(diags("base.toString(); Object v = base.x;").is_empty());
    }

    #[test]
    fn lambda_parameter_receiver_is_skipped() {
        let src = "java.util.List<String> xs = null; xs.forEach(item -> item.trim());";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn pattern_binding_receivers_are_resolved() {
        let src = "Object o = null; if (o instanceof String s) { s.trim(); }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
        let rec = "Object o = null; if (o instanceof Point(int x, String label)) { label.trim(); }";
        assert!(diags(rec).is_empty(), "{:?}", diags(rec));
        let sw = "Object o = null; switch (o) { case String str -> str.trim(); default -> {} }";
        assert!(diags(sw).is_empty(), "{:?}", diags(sw));
    }

    #[test]
    fn catch_foreach_and_resource_receivers_are_resolved() {
        let src = "try (java.io.StringReader rd = null) { rd.close(); } catch (Exception ex) { ex.printStackTrace(); }\n\
                   String[] xs = null; for (String it : xs) { it.trim(); }";
        assert!(diags(src).is_empty(), "{:?}", diags(src));
    }

    #[test]
    fn a_lowercase_package_chain_is_never_judged() {
        assert!(diags("Object e = java.util.Collections.emptyList();").is_empty());
        assert!(diags("java.lang.System.out.println(1);").is_empty());
        assert!(diags("Object v = com.foo.bar();").is_empty());
        assert!(diags("Object v = com.foo.Bar.BAZ;").is_empty());
    }

    #[test]
    fn a_static_imported_receiver_is_resolved() {
        let src = "package com.acme;\nimport static com.acme.Helper.cfg;\n\
                   class C extends Base { int count; void m() { cfg.run(); } }";
        assert!(diags_with(src, &resolver()).is_empty(), "{:?}", diags_with(src, &resolver()));
    }

    /// On a complete classpath an uppercase head that names no type and no variable is reported —
    /// `Nowhere.VALUE` is javac's `cannot find symbol: variable Nowhere`.
    #[test]
    fn an_uppercase_head_naming_nothing_is_flagged_on_a_complete_classpath() {
        let src = in_method("int y = Nowhere.VALUE;");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        let symbols = extract_symbols(&src);
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        let r = resolver();
        let d: Vec<String> = undefined_var_errors_in(tree.root_node(), &nodes, &src, &symbols, &r, true)
            .into_iter()
            .map(|d| d.message)
            .collect();
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`Nowhere`"), "{d:?}");
    }

    /// `undefined_var_errors_in` on a complete classpath, over `src` — what the editor runs, as opposed to
    /// [`diags`], which keeps uppercase heads out of reach.
    fn on_complete_classpath(src: &str, r: &MapResolver) -> Vec<String> {
        let tree = bennu_java::prelude::parse_java(src).unwrap();
        let symbols = extract_symbols(src);
        let nodes = crate::engine::check::collect_nodes(tree.root_node());
        undefined_var_errors_in(tree.root_node(), &nodes, src, &symbols, r, true).into_iter().map(|d| d.message).collect()
    }

    /// A project class of ANOTHER package, never imported: javac's `cannot find symbol`, though the resolver
    /// (and so go-to) knows the class by its simple name.
    fn resolver_with_other_package_type() -> MapResolver {
        let mut r = resolver();
        r.members.insert(
            "com/other/Util".to_string(),
            ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: vec![field("LIMIT", "int")],
                flags: Default::default(),
            },
        );
        r.simple.insert("Util".to_string(), "com/other/Util".to_string());
        r
    }

    #[test]
    fn a_type_of_another_package_used_without_an_import_is_flagged() {
        let src = "package com.acme;\nclass C extends Base { int count; void m() { int y = Util.LIMIT; } }";
        let d = on_complete_classpath(src, &resolver_with_other_package_type());
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("`Util`"), "{d:?}");
    }

    #[test]
    fn the_same_type_is_fine_once_imported() {
        let src = "package com.acme;\nimport com.other.Util;\nclass C extends Base { int count; void m() { int y = Util.LIMIT; } }";
        assert!(on_complete_classpath(src, &resolver_with_other_package_type()).is_empty());
    }

    #[test]
    fn the_same_type_is_fine_through_an_import_on_demand() {
        let src = "package com.acme;\nimport com.other.*;\nclass C extends Base { int count; void m() { int y = Util.LIMIT; } }";
        assert!(on_complete_classpath(src, &resolver_with_other_package_type()).is_empty());
    }

    #[test]
    fn a_type_of_the_files_own_package_needs_no_import() {
        let src = "package com.acme;\nclass C extends Base { int count; void m() { int y = Helper.CONST; } }";
        assert!(on_complete_classpath(src, &resolver()).is_empty());
    }

    #[test]
    fn a_type_named_receiver_is_not_flagged() {
        // Uppercase heads are left to the type checks; a lowercase nested type declared here is a type.
        assert!(diags("int y = Unknown.max(1);").is_empty());
        let src = "package com.acme;\nclass C extends Base { int count; static class holder { static int V; } void m() { int y = holder.V; } }";
        assert!(diags_with(src, &resolver()).is_empty(), "{:?}", diags_with(src, &resolver()));
    }

    #[test]
    fn qualified_super_and_this_receivers_are_skipped() {
        let src = "package com.acme;\nclass C extends Base { int count; void m() { iface.super.run(); Object o = outer.this; } }";
        assert!(diags_with(src, &resolver()).is_empty(), "{:?}", diags_with(src, &resolver()));
    }

    #[test]
    fn generated_members_skip_receivers_too() {
        let src = "package com.acme;\n@Slf4j\nclass C extends Base { void m() { log.info(\"x\"); } }";
        assert!(diags_with(src, &resolver()).is_empty());
    }
}
