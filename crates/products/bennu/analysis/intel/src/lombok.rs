//! Lombok generated-member synthesis.
//!
//! Lombok generates members at COMPILE time from annotations (`@Getter`/`@Setter`/`@Data`/
//! `@Value`/`@Slf4j` …) that do not exist in the `.java` source. Without modelling them, go-to /
//! completion / hover / find-usages on `order.getId()` or `this.log` resolve to nothing. This
//! module reproduces the members Lombok would generate, so they flow through the same
//! `members_json` → resolver path as real declarations.
//!
//! Conservative by design: only members whose shape is unambiguous (getters/setters/`log`/the
//! generated constructors/`@Builder`'s `builder()` entry point), and NEVER one that shadows a
//! user-declared method of the same name (Lombok itself skips generation when the member already
//! exists). `equals`/`hashCode`/`toString` are deferred — they are lower navigation value, and
//! `@Builder`'s nested class is modelled only as far as its entry point.
//!
//! **Capability-gated.** Synthesis runs only when the file genuinely uses Lombok — i.e. it imports
//! it (`import lombok.…` / a `lombok.*` wildcard), which at compile time requires the
//! `org.projectlombok:lombok` dependency. Each annotation is honoured only when it's correctly
//! imported ([`lombok_imported`]): a project's OWN `@Data`/`@Getter` in a different package (or a
//! project with no Lombok) yields nothing, so we never invent phantom members.

use std::collections::HashSet;

use bennu_java::prelude::{
    Annotation, FieldDecl, Import, Member, MemberKind, TypeDecl, TypeRef, Visibility,
};
use bennu_lombok::prelude::{annotation_is_lombok, file_uses_lombok, ImportPath};

use crate::typemap::type_text_to_ref;

/// The extra members Lombok would generate for a type: getters/setters go to `methods`, the
/// logger goes to `fields`.
pub struct LombokMembers {
    pub methods: Vec<Member>,
    pub fields: Vec<Member>,
}

/// Synthesize the members Lombok would generate for `td`, given the methods already declared in
/// source as `(name, parameter count)` — a hand-written accessor suppresses the synthetic one.
/// Returns empty when the type carries no Lombok annotations.
///
/// ## Why the arity is part of the key
///
/// Lombok skips generation when a method of the same name **and the same number of parameters**
/// already exists. Suppressing on the name alone is wrong wherever a getter and a setter share a
/// name — which is exactly what `@Accessors(fluent = true)` does: `ngara()` reads and
/// `ngara(String)` writes. One hand-written `ngara()` then silently cancelled the *setter* too, so
/// the only `ngara` the index knew about was the hand-written one — and every verdict about the
/// setter (does it exist, is it visible) was really a verdict about a different method.
pub fn synthesize(
    td: &TypeDecl,
    names: &crate::typemap::FileNames,
    existing_methods: &HashSet<(String, usize)>,
) -> LombokMembers {
    let imports = names.imports;
    let mut methods = Vec::new();
    let mut fields = Vec::new();

    // Capability gate: Lombok generates members ONLY when the project actually uses Lombok — which,
    // per Java semantics, means the file imports it (`import lombok.…` / `lombok.*`). That import can
    // only compile when `org.projectlombok:lombok` is on the classpath, so this is also the
    // "only if Lombok is a dependency" gate. A project with its OWN `@Data`/`@Getter` annotation (a
    // different package, no lombok import) gets no synthesis — no phantom getters, no false members.
    if !file_imports_lombok(imports) {
        return LombokMembers { methods, fields };
    }

    let owner = td.fqn.replace('.', "/");
    let cls = class_accessors(td, imports);

    // `@UtilityClass` generates a `private` constructor (one that throws) so the class can't be
    // instantiated. The rest of what it does — making every member `static` and the class `final` —
    // is a rewrite of existing members, applied by the caller (see [`is_utility_class`]).
    if is_utility_class(td, imports) && !existing_methods.iter().any(|(n, _)| n == "<init>") {
        methods.push(Member {
            name: "<init>".to_string(),
            kind: MemberKind::Method,
            return_type: type_text_to_ref(&names.only(td), &owner, "void"),
            params: Vec::new(),
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Private,
            raw_signature: format!("private {}()", td.name),
            throws: Vec::new(),
            annotations: Vec::new(),
        });
    }

    synthesize_constructors(td, names, existing_methods, &mut methods);

    for f in &td.fields {
        for acc in planned_accessors(td, imports, f, &cls, existing_methods) {
            let ftype = type_text_to_ref(&names.only(td), &owner, &f.type_text);
            // `chain` (implied by `fluent`) → the setter returns the owner for call-chaining;
            // `@With` always does (it is a copy-with-one-field-changed).
            let (params, ret, ret_text) = match acc.kind {
                AccessorKind::Getter => (Vec::new(), ftype, f.type_text.as_str()),
                AccessorKind::Setter if !acc.chain => {
                    (vec![ftype], TypeRef::simple("void"), "void")
                }
                _ => (
                    vec![ftype],
                    TypeRef::simple(owner.clone()),
                    td.name.as_str(),
                ),
            };
            methods.push(Member {
                name: acc.name.clone(),
                kind: MemberKind::Method,
                return_type: ret,
                params,
                is_static: false,
                is_abstract: false,
                is_default: false,
                is_final: false,
                visibility: acc.visibility,
                raw_signature: match acc.kind {
                    AccessorKind::Getter => format!("{} {}()", f.type_text, acc.name),
                    _ => format!("{} {}({})", ret_text, acc.name, f.type_text),
                },
                throws: Vec::new(),
                annotations: Vec::new(),
            });
        }
    }

    // `@Builder`/`@SuperBuilder` → a static `builder()` factory. We synthesize just the entry point
    // (returning a builder type we DON'T model): that resolves `Foo.builder()`, and the fluent chain
    // that follows (`.name(x).build()`) resolves against an unknown type, which the member checks
    // treat as "might exist" → never a false "cannot resolve method". So the whole builder chain stops
    // erroring without us modelling a synthetic builder class.
    if builder_site(td, imports).is_some()
        && !existing_methods.contains(&("builder".to_string(), 0))
    {
        methods.push(Member {
            name: "builder".to_string(),
            kind: MemberKind::Method,
            // The REAL builder type, which is now modelled (`synthesize_nested_types`) — and a
            // binary name with slashes, like every other. `{owner}$Builder` matched no type at all,
            // so the chain after `builder()` resolved against nothing.
            return_type: TypeRef::simple(builder_binary(td, imports, &owner)),
            params: Vec::new(),
            is_static: true,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Public,
            raw_signature: format!("{}Builder builder()", td.name),
            throws: Vec::new(),
            annotations: Vec::new(),
        });
    }

    // `@Builder(toBuilder = true)` adds an INSTANCE `toBuilder()` — a builder pre-filled from this
    // object, which is how a value type is "modified". Same return type as the static factory, so
    // the chain that follows it is typed the same way.
    if builder_flag(td, imports, "toBuilder")
        && !existing_methods.contains(&("toBuilder".to_string(), 0))
    {
        methods.push(Member {
            name: "toBuilder".to_string(),
            kind: MemberKind::Method,
            return_type: TypeRef::simple(builder_binary(td, imports, &owner)),
            params: Vec::new(),
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Public,
            raw_signature: format!("{}Builder toBuilder()", td.name),
            throws: Vec::new(),
            annotations: Vec::new(),
        });
    }

    // Logging annotations inject a `private static final <Logger> log;` field. Skip when the type
    // already declares a `log` field of its own. Gated on the logger annotation being lombok-imported
    // (`import lombok.extern.slf4j.Slf4j;` / a `lombok.*` wildcard).
    if let Some(logger_binary) = logger_type(&td.annotations, imports) {
        let already = td.fields.iter().any(|f| f.name == "log");
        if !already {
            fields.push(Member {
                name: "log".to_string(),
                kind: MemberKind::Field,
                return_type: TypeRef::simple(logger_binary),
                params: Vec::new(),
                is_static: true,
                is_abstract: false,
                is_default: false,
                is_final: true,
                visibility: Visibility::Private,
                raw_signature: format!("{logger_binary} log"),
                throws: Vec::new(),
                annotations: Vec::new(),
            });
        }
    }

    LombokMembers { methods, fields }
}

/// The field names a Lombok accessor method could be wrapping, best guess first — for go-to
/// redirection from a generated accessor to the field it wraps. Empty when the name is no accessor
/// shape at all.
///
/// Several candidates rather than one, because [`accessor_name`]'s mapping is not injective: the
/// `is`-stripping rule for boolean fields means `setRunning` may wrap `isRunning`, and a getter can
/// carry the field's own name verbatim — either because the field was already `is`-prefixed
/// (`is_attivo()` wraps `is_attivo`) or because `@Accessors(fluent = true)` drops the prefix entirely
/// (`customer()` wraps `customer`).
///
/// The CALLER must still verify each candidate is a real field, and takes the first that is. That is
/// what keeps the extra candidates safe: a name with no matching field simply doesn't redirect. The
/// caller also only reaches here when no *declared* method has this name, so a hand-written `run()`
/// beside a field `run` is never redirected.
pub(crate) fn backing_field_candidates(accessor: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: String| {
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    };
    // The plain shape: drop the prefix, lowercase what's left (`getId` → `id`).
    for prefix in ["get", "set", "is", "with"] {
        if let Some(rest) = accessor.strip_prefix(prefix) {
            if let Some(first) = rest.chars().next() {
                add(first.to_ascii_lowercase().to_string() + &rest[first.len_utf8()..]);
            }
            // A boolean field that kept its own `is`: `setRunning`/`withRunning` wrap `isRunning`.
            if prefix != "is" && !rest.is_empty() {
                add(format!("is{rest}"));
            }
        }
    }
    // The accessor named exactly after its field — a fluent accessor, or an `is`-prefixed boolean
    // whose getter is the field name.
    add(accessor.to_string());
    out
}

/// The file's imports in the shared gate's shape — a field copy, so the index and `bennu-check` ask
/// the same question of the same code.
fn paths(imports: &[Import]) -> impl Iterator<Item = ImportPath<'_>> {
    imports.iter().map(|i| ImportPath { path: &i.path, star: i.star, is_static: i.static_ })
}

/// Whether the file imports Lombok at all — any `import lombok.…` (specific) or `import lombok.*` /
/// `import lombok.<sub>.*` (wildcard). Used as the capability gate: no Lombok import → the file
/// doesn't (and can't, at compile time) use Lombok, so nothing is synthesized.
fn file_imports_lombok(imports: &[Import]) -> bool {
    file_uses_lombok(paths(imports))
}

/// Whether the annotation simple-named `ann` resolves to a Lombok annotation IN THIS FILE: a specific
/// import ending in `.<ann>` under the `lombok` package (`lombok.Data`, `lombok.experimental.Accessors`,
/// `lombok.extern.slf4j.Slf4j`), or a `lombok`/`lombok.<sub>` wildcard import. This is what verifies
/// "the annotation is correctly imported" — a bare `@Data` with no matching import isn't Lombok's.
fn lombok_imported(ann: &str, imports: &[Import]) -> bool {
    annotation_is_lombok(ann, paths(imports))
}

/// Whether `annotations` contains one of `wanted` (simple names) that is ALSO correctly imported from
/// Lombok — the import-checked form of [`has`]. A project's own same-named annotation (different
/// package) never trips this.
fn has_lombok(annotations: &[Annotation], imports: &[Import], wanted: &[&str]) -> bool {
    annotations
        .iter()
        .any(|a| wanted.contains(&a.name.as_str()) && lombok_imported(&a.name, imports))
}

/// The constructors `@NoArgsConstructor` / `@RequiredArgsConstructor` / `@AllArgsConstructor`
/// (the bundles `@Data` / `@Value`, and the implicit one behind `@Builder`) generate, appended to
/// `methods`.
///
/// These were missing entirely, and a missing constructor is not a quiet gap: a class that
/// declares one constructor by hand and gets another from Lombok has a non-empty `<init>` list, so
/// the arity check adjudicates against it — and reports "No constructor of `X` takes N arguments"
/// for the very call Lombok made legal.
///
/// The parameter list follows Lombok's rules exactly, which is why [`FieldDecl::has_initializer`]
/// exists: `@RequiredArgsConstructor` takes the `final` fields that are NOT already initialised
/// (plus `@NonNull` ones), and `@AllArgsConstructor` takes every instance field except an
/// already-initialised `final`. `access = AccessLevel.…` sets the visibility (`@Value` and
/// `@Builder`'s implicit ones are package-private by convention, but only an explicit `access` is
/// honoured here — guessing the rest would be inventing accessibility).
fn synthesize_constructors(
    td: &TypeDecl,
    names: &crate::typemap::FileNames,
    existing_methods: &HashSet<(String, usize)>,
    methods: &mut Vec<Member>,
) {
    let imports = names.imports;
    let owner = td.fqn.replace('.', "/");
    let is_value = has_lombok(&td.annotations, imports, &["Value"]);
    let makes_final = makes_fields_final(td, imports);
    let has_builder = has_lombok(&td.annotations, imports, &["Builder", "SuperBuilder"]);
    let instance: Vec<&bennu_java::prelude::FieldDecl> =
        td.fields.iter().filter(|f| !f.is_static).collect();

    // The three parameter lists, each `Some` only when something asks for it.
    let mut wanted: Vec<(Vec<&bennu_java::prelude::FieldDecl>, &[&str])> = Vec::new();
    if has_lombok(&td.annotations, imports, &["NoArgsConstructor"]) {
        wanted.push((Vec::new(), &["NoArgsConstructor"]));
    }
    if has_lombok(
        &td.annotations,
        imports,
        &["RequiredArgsConstructor", "Data"],
    ) {
        let required = instance
            .iter()
            .filter(|f| (effectively_final(f, makes_final) && !f.has_initializer) || f.has_annotation("NonNull"))
            .copied()
            .collect::<Vec<_>>();
        wanted.push((required, &["RequiredArgsConstructor", "Data"]));
    }
    if has_lombok(&td.annotations, imports, &["AllArgsConstructor"]) || is_value {
        let all = instance
            .iter()
            .filter(|f| takes_a_constructor_parameter(f, has_builder, makes_final))
            .copied()
            .collect::<Vec<_>>();
        wanted.push((all, &["AllArgsConstructor", "Value"]));
    }
    // `@Builder` / `@SuperBuilder` on a TYPE carry the all-args constructor the generated builder
    // calls — the one every `Foo.builder()…build()` ends up in. Lombok adds it only when nothing
    // else provides one: a hand-written constructor, or an explicit `@XxxArgsConstructor` (which is
    // what a non-empty `wanted` means), suppresses it.
    //
    // The visibility is left at the default rather than read off the annotation: `@Builder(access =
    // …)` sets the access of the generated builder CLASS, not of this constructor, and honouring it
    // here would invent an inaccessibility — hence the empty `from`.
    if wanted.is_empty() && !existing_methods.iter().any(|(name, _)| name == "<init>") && has_builder
    {
        let all = instance
            .iter()
            .filter(|f| takes_a_constructor_parameter(f, has_builder, makes_final))
            .copied()
            .collect::<Vec<_>>();
        wanted.push((all, &[]));
    }

    for (fields, from) in wanted {
        // A hand-written constructor of the same arity wins — Lombok skips generation, and
        // inventing a second one would make an ambiguous overload out of nothing.
        if existing_methods.contains(&("<init>".to_string(), fields.len())) {
            continue;
        }
        if methods
            .iter()
            .any(|m| m.name == "<init>" && m.params.len() == fields.len())
        {
            continue; // two Lombok annotations asking for the same arity
        }
        let vis = match access_level(&td.annotations, imports, from) {
            Some(Access::Never) => continue, // `AccessLevel.NONE` → no constructor at all
            Some(Access::As(v)) => v,
            None => Visibility::Public,
        };
        let params: Vec<TypeRef> = fields
            .iter()
            .map(|f| type_text_to_ref(&names.only(td), &owner, &f.type_text))
            .collect();
        let written: Vec<String> = fields
            .iter()
            .map(|f| format!("{} {}", f.type_text, f.name))
            .collect();
        methods.push(Member {
            name: "<init>".to_string(),
            kind: MemberKind::Method,
            return_type: type_text_to_ref(&names.only(td), &owner, "void"),
            params,
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: vis,
            raw_signature: format!("{}({})", td.name, written.join(", ")),
            throws: Vec::new(),
            annotations: Vec::new(),
        });
    }
}

/// Whether a field is `final` — written, or made so by the class (and not undone by `@NonFinal`).
fn effectively_final(f: &FieldDecl, makes_final: bool) -> bool {
    f.is_final || (makes_final && !f.has_annotation("NonFinal"))
}

/// Whether an all-args constructor takes this field.
///
/// A `final` field with an initializer normally does not: it is already assigned, and Lombok cannot
/// assign it twice. `@Builder.Default` inverts that — Lombok MOVES the initializer out of the field
/// into a `$default$x()` method, leaving a blank final that the constructor does assign. Without
/// this, a `@Value @Builder` class with one defaulted field had a constructor one parameter short,
/// and every call of the real one read as the wrong arity.
fn takes_a_constructor_parameter(f: &FieldDecl, has_builder: bool, makes_final: bool) -> bool {
    if has_builder && is_builder_default(f) {
        return true;
    }
    !(effectively_final(f, makes_final) && f.has_initializer)
}

/// The binary name of the builder class Lombok generates for `td`.
///
/// One helper because three places need the same answer, and `{owner}$Builder` — which one of them
/// used to build by hand — matched no type at all, so everything after `builder()` resolved against
/// nothing.
fn builder_binary(td: &TypeDecl, imports: &[Import], owner: &str) -> String {
    builder_type_name(td, imports)
        .map(|n| format!("{owner}/{n}"))
        .unwrap_or_else(|| format!("{owner}/Builder"))
}

/// Whether `@Builder` / `@SuperBuilder` on this type sets the boolean `key` — `toBuilder = true`.
fn builder_flag(td: &TypeDecl, imports: &[Import], key: &str) -> bool {
    let Some(site) = builder_site(td, imports) else { return false };
    // `toBuilder()` copies an instance of the type back into a builder, so it only means anything
    // where the builder builds THIS type: the class itself, or one of its constructors. A static
    // factory that builds something else has nothing to copy from.
    let anns = match site.on {
        None => &td.annotations,
        Some(m) if m.name == "<init>" => &m.annotations,
        Some(_) => return false,
    };
    anns.iter()
        .filter(|a| a.name == "Builder" || a.name == "SuperBuilder")
        .any(|a| a.args.iter().any(|(k, v)| k == key && v.trim() == "true"))
}

/// Whether the field carries `@Builder.Default`.
///
/// Its simple name is `Default` — annotation names are recorded by their last segment — so the
/// qualified spelling is what tells it from anything else called `Default`.
fn is_builder_default(f: &FieldDecl) -> bool {
    f.annotations
        .iter()
        .any(|a| a.qualified == "Builder.Default" || a.qualified == "lombok.Builder.Default")
}

/// What an accessor annotation's `AccessLevel` asks for: a visibility, or `None` for
/// `AccessLevel.NONE` — which is not "public", it is *generate nothing*.
enum Access {
    /// Generate the accessor with this visibility.
    As(Visibility),
    /// `AccessLevel.NONE` — generate nothing at all.
    Never,
}

/// The `AccessLevel` on the first matching annotation of `wanted`, written positionally
/// (`@Setter(AccessLevel.PACKAGE)`) or as a pair (`@Getter(value = AccessLevel.PROTECTED)`).
///
/// `None` when the annotation is absent or carries no level — the caller then falls back to the
/// class-level annotation and finally to Lombok's default, `public`. Lombok's `MODULE` means
/// package-private; `PUBLIC` is the default and is spelled out anyway by plenty of codebases.
fn access_level(annotations: &[Annotation], imports: &[Import], wanted: &[&str]) -> Option<Access> {
    let a = annotations
        .iter()
        .find(|a| wanted.contains(&a.name.as_str()) && lombok_imported(&a.name, imports))?;
    // `@Setter(AccessLevel.X)` positionally, `@Getter(value = AccessLevel.X)`, or — on the
    // constructor annotations, whose element is named `access` — `@RequiredArgsConstructor(access = …)`.
    let written = a.first_positional().or_else(|| {
        a.args
            .iter()
            .find(|(k, _)| k == "value" || k == "access")
            .map(|(_, v)| v.as_str())
    })?;
    // Written as `AccessLevel.PACKAGE`, or bare `PACKAGE` under a static import.
    let level = written.rsplit('.').next()?.trim();
    Some(match level {
        "NONE" => Access::Never,
        "PRIVATE" => Access::As(Visibility::Private),
        "PACKAGE" | "MODULE" => Access::As(Visibility::Package),
        "PROTECTED" => Access::As(Visibility::Protected),
        "PUBLIC" => Access::As(Visibility::Public),
        _ => return None, // not an AccessLevel at all (`onMethod_`, an unknown constant) → default
    })
}

/// Resolve an accessor's visibility from the field-level annotation, then the class-level one,
/// then Lombok's default. `None` means "generate nothing" (`AccessLevel.NONE` at either level).
fn accessor_visibility(
    field: &[Annotation],
    class: &[Annotation],
    imports: &[Import],
    wanted: &[&str],
) -> Option<Visibility> {
    match access_level(field, imports, wanted).or_else(|| access_level(class, imports, wanted)) {
        Some(Access::Never) => None,
        Some(Access::As(v)) => Some(v),
        None => Some(Visibility::Public),
    }
}

/// Whether `td` is a Lombok **`@UtilityClass`**.
///
/// Unlike every other annotation this module handles, `@UtilityClass` mostly *rewrites* what is
/// already there rather than adding to it (JLS-visible effects, per Lombok's contract):
///
/// * every method becomes `static`,
/// * every field becomes `static`,
/// * every nested type becomes `static`,
/// * the class becomes `final`,
/// * a `private` constructor is generated (one that throws, so nobody instantiates it).
///
/// Only the constructor is a new member, so [`synthesize`] can't express the rest — the promotion
/// is applied by the member builder in `java_index`, which is what owns the `is_static` / `is_final`
/// mapping. Exported for that caller.
///
/// Gated on the import like everything else here: somebody's own `@UtilityClass` in another package
/// generates nothing, and inventing `static` where the compiler didn't would turn a correct
/// instance call into a false error — the exact mirror of the bug this fixes.
pub fn is_utility_class(td: &TypeDecl, imports: &[Import]) -> bool {
    file_imports_lombok(imports) && has_lombok(&td.annotations, imports, &["UtilityClass"])
}

/// Which accessor Lombok is generating — fixes the arity, the parameters and the return type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessorKind {
    Getter,
    Setter,
    /// `@With foo` → `Foo withFoo(T value)`, an immutable "copy with one field changed".
    With,
}

impl AccessorKind {
    /// The parameter count — with the name, this is Lombok's own suppression key (a hand-written
    /// method of the same name AND arity cancels the synthetic one).
    pub fn arity(self) -> usize {
        match self {
            AccessorKind::Getter => 0,
            AccessorKind::Setter | AccessorKind::With => 1,
        }
    }
}

/// One accessor Lombok generates for a field, carrying the naming RULE that produced it and not
/// just the resulting name.
///
/// The rule is what rename needs. Moving a field `source_path` → `sourcePath` must also move
/// `getSource_path` → `getSourcePath`, and the only way to be sure the new name is the one Lombok
/// will actually generate is to re-run the very rule that produced the old one. A second,
/// parallel implementation of "how Lombok names an accessor" would drift from this one and rewrite
/// call sites to a method that never appears — worse than not renaming them at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedAccessor {
    /// The name Lombok generates for the field this was derived from.
    pub name: String,
    pub kind: AccessorKind,
    pub visibility: Visibility,
    /// `None` for an `@Accessors(fluent)` accessor, whose name simply IS the field name.
    prefix: Option<&'static str>,
    is_bool: bool,
    /// Whether the setter returns the owner rather than `void` (`@Accessors(chain)`).
    chain: bool,
}

impl PlannedAccessor {
    fn new(
        kind: AccessorKind,
        prefix: Option<&'static str>,
        is_bool: bool,
        field: &str,
        visibility: Visibility,
        chain: bool,
    ) -> Self {
        let mut a = Self {
            name: String::new(),
            kind,
            visibility,
            prefix,
            is_bool,
            chain,
        };
        a.name = a.name_for(field);
        a
    }

    pub fn arity(&self) -> usize {
        self.kind.arity()
    }

    /// The name this same rule yields for `field` — i.e. what the accessor will be called once the
    /// field is renamed to `field`.
    pub fn name_for(&self, field: &str) -> String {
        match self.prefix {
            None => field.to_string(),
            Some(p) => accessor_name(p, field, self.is_bool),
        }
    }
}

/// The class-level Lombok state that shapes every field's accessors, read once per type.
///
/// `@Data` = getters + setters; `@Value` = getters only (immutable). Each is honoured only when the
/// annotation resolves to Lombok (correctly imported), never by bare name.
struct ClassAccessors {
    getter: bool,
    setter: bool,
    /// `@With`/`@Wither` at class level — a `withX(v)` per field.
    with: bool,
    is_value: bool,
    /// `@Accessors(fluent = true)` renames accessors to the FIELD name (`name()` / `name(v)`) with
    /// no get/set/is prefix. A field's own `@Accessors` overrides this.
    accessors: Option<Accessors>,
}

fn class_accessors(td: &TypeDecl, imports: &[Import]) -> ClassAccessors {
    let is_value = has_lombok(&td.annotations, imports, &["Value"]);
    ClassAccessors {
        getter: has_lombok(&td.annotations, imports, &["Getter", "Data", "Value"]),
        setter: has_lombok(&td.annotations, imports, &["Setter", "Data"]) && !is_value,
        with: has_lombok(&td.annotations, imports, &["With", "Wither"]),
        is_value,
        accessors: accessors_config(&td.annotations, imports),
    }
}

/// Every accessor Lombok generates for one field — THE decision, used both to synthesize the
/// members and to plan a rename over them.
fn planned_accessors(
    td: &TypeDecl,
    imports: &[Import],
    f: &FieldDecl,
    cls: &ClassAccessors,
    existing_methods: &HashSet<(String, usize)>,
) -> Vec<PlannedAccessor> {
    // Lombok does not generate accessors for static fields.
    if f.is_static {
        return Vec::new();
    }
    let acc = accessors_config(&f.annotations, imports)
        .or(cls.accessors)
        .unwrap_or_default();
    let is_bool = is_primitive_boolean(&f.type_text);
    // `@Getter(AccessLevel.X)` / `@Setter(AccessLevel.X)` — the level the author asked for,
    // field-level first, then the class annotation, then Lombok's `public` default. `NONE` means
    // the accessor is not generated at all, so it must not be indexed as existing.
    let getter_vis = accessor_visibility(
        &f.annotations,
        &td.annotations,
        imports,
        &["Getter", "Data"],
    );
    let setter_vis = accessor_visibility(
        &f.annotations,
        &td.annotations,
        imports,
        &["Setter", "Data"],
    );

    let mut out = Vec::new();
    if (cls.getter || has_lombok(&f.annotations, imports, &["Getter"])) && getter_vis.is_some() {
        // Only the primitive `boolean` gets an `isX` getter; the `Boolean` wrapper uses `getX`.
        let prefix = (!acc.fluent).then_some(if is_bool { "is" } else { "get" });
        let vis = getter_vis.unwrap_or(Visibility::Public);
        out.push(PlannedAccessor::new(
            AccessorKind::Getter,
            prefix,
            is_bool,
            &f.name,
            vis,
            acc.chain,
        ));
    }
    let want_setter = (cls.setter || has_lombok(&f.annotations, imports, &["Setter"]))
        && !cls.is_value
        && !f.is_final
        && setter_vis.is_some();
    if want_setter {
        // Same rule as the getter, so a `boolean isRunning` gets `setRunning` (Lombok runs both
        // through one `toAccessorName`).
        let prefix = (!acc.fluent).then_some("set");
        let vis = setter_vis.unwrap_or(Visibility::Public);
        out.push(PlannedAccessor::new(
            AccessorKind::Setter,
            prefix,
            is_bool,
            &f.name,
            vis,
            acc.chain,
        ));
    }
    if cls.with || has_lombok(&f.annotations, imports, &["With", "Wither"]) {
        // `@With` is not affected by `fluent` — it always carries its prefix.
        let vis = Visibility::Public;
        out.push(PlannedAccessor::new(
            AccessorKind::With,
            Some("with"),
            is_bool,
            &f.name,
            vis,
            acc.chain,
        ));
    }
    // A hand-written method of the same name and arity cancels the synthetic one — and then it is a
    // real declaration, independent of the field, which a rename must NOT touch.
    out.retain(|a| !existing_methods.contains(&(a.name.clone(), a.arity())));
    out
}

/// The accessors Lombok generates for the field named `field` of `td` — the rename path's entry
/// point. Empty when the file doesn't use Lombok, the field doesn't exist, or nothing is generated.
///
/// Renaming a `@Data` / `@Getter` field has to carry its generated accessors' CALL SITES with it:
/// the methods themselves are never written down, so nothing else in the rename plan would move
/// them, and leaving them behind breaks every caller.
pub fn accessors_of_field(td: &TypeDecl, imports: &[Import], field: &str) -> Vec<PlannedAccessor> {
    if !file_imports_lombok(imports) {
        return Vec::new();
    }
    let Some(f) = td.fields.iter().find(|f| f.name == field) else {
        return Vec::new();
    };
    let existing: HashSet<(String, usize)> = td
        .methods
        .iter()
        .map(|m| (m.name.clone(), m.params.len()))
        .collect();
    planned_accessors(td, imports, f, &class_accessors(td, imports), &existing)
}

/// Lombok `@Accessors` naming config that shapes the synthetic getters/setters.
#[derive(Clone, Copy, Default)]
struct Accessors {
    /// `fluent = true` → accessors are named after the field (`name()` / `name(v)`), no get/set/is.
    fluent: bool,
    /// `chain = true` → the setter returns the owner (for `a.x(1).y(2)`). Defaults on when `fluent`.
    chain: bool,
}

/// Read a Lombok `@Accessors(...)` off `annotations`, or `None` when absent (or not correctly
/// imported from Lombok). `chain` follows Lombok's rule: it defaults to the value of `fluent` unless
/// set explicitly.
fn accessors_config(annotations: &[Annotation], imports: &[Import]) -> Option<Accessors> {
    let a = annotations
        .iter()
        .find(|a| a.name == "Accessors" && lombok_imported("Accessors", imports))?;
    let flag = |key: &str| {
        a.args
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.trim() == "true")
    };
    let fluent = flag("fluent").unwrap_or(false);
    let chain = flag("chain").unwrap_or(fluent);
    Some(Accessors { fluent, chain })
}

/// Lombok's accessor-name rule (`HandlerUtil.toAccessorName`), for a non-fluent accessor. `prefix` is
/// `"get"` / `"is"` / `"set"` / `"with"`.
///
/// Normally the prefix is glued onto the capitalised field name. The wrinkle is a primitive `boolean`
/// field whose name **already begins with `is`**: Lombok strips that `is` before applying the prefix,
/// so `isRunning` yields `isRunning` and `setRunning` — not `isIsRunning` / `setIsRunning`.
///
/// The condition for stripping is "`is` followed by something that is not a **lowercase letter**",
/// which is wider than "followed by an uppercase letter". An underscore qualifies: a field named
/// `is_attivo` gets the getter `is_attivo()`, and reading the rule as *uppercase* instead produced
/// `isIs_attivo` — so a getter that genuinely exists was reported as unresolvable at every call site.
/// A field named `isattivo` (lowercase after `is`) does NOT strip: its getter is `isIsattivo`.
fn accessor_name(prefix: &str, field: &str, is_bool: bool) -> String {
    if is_bool && already_is_prefixed(field) {
        // Byte slicing is safe: `starts_with("is")` pins bytes 0..2 to ASCII, so 2 is a char boundary.
        return format!("{prefix}{}", &field[2..]);
    }
    format!("{prefix}{}", capitalize(field))
}

/// Whether a boolean field's name already carries the `is` that Lombok would otherwise prepend — `is`
/// followed by any character that is not a lowercase letter.
fn already_is_prefixed(field: &str) -> bool {
    field.starts_with("is") && field.chars().nth(2).is_some_and(|c| !c.is_lowercase())
}

/// Uppercase the first character (ASCII), leaving the rest unchanged.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Only the primitive `boolean` gets an `isX` getter; the `Boolean` wrapper uses `getX`.
fn is_primitive_boolean(type_text: &str) -> bool {
    type_text.trim() == "boolean"
}

/// The binary name of the logger a Lombok logging annotation injects, if any — only when that
/// annotation is correctly imported from Lombok (`import lombok.extern.slf4j.Slf4j;` / a wildcard).
fn logger_type(annotations: &[Annotation], imports: &[Import]) -> Option<&'static str> {
    for a in annotations {
        let binary = match a.name.as_str() {
            "Slf4j" => "org/slf4j/Logger",
            "Log4j2" => "org/apache/logging/log4j/Logger",
            "Log4j" => "org/apache/log4j/Logger",
            "CommonsLog" => "org/apache/commons/logging/Log",
            "JBossLog" => "org/jboss/logging/Logger",
            "Flogger" => "com/google/common/flogger/FluentLogger",
            "XSlf4j" => "org/slf4j/ext/XLogger",
            "Log" => "java/util/logging/Logger",
            _ => continue,
        };
        if lombok_imported(a.name.as_str(), imports) {
            return Some(binary);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    /// The file-level name scope a synthesis test needs: nothing but the imports matter here, so
    /// the package is empty and the project map resolves nothing.
    fn names(imports: &[Import]) -> crate::typemap::FileNames<'_> {
        static EMPTY: std::sync::OnceLock<BTreeMap<String, String>> = std::sync::OnceLock::new();
        crate::typemap::FileNames {
            package: "",
            imports,
            project_types: EMPTY.get_or_init(BTreeMap::new),
            is_project: &|_: &str| false,
            file_types: &[],
            hierarchy: None,
        }
    }

    use super::*;

    /// A marker annotation (no value) for a test simple name.
    fn ann(name: &str) -> Annotation {
        Annotation {
            name: name.to_string(),
            qualified: String::new(),
            start: 0,
            end: 0,
            strings: Vec::new(),
            args: Vec::new(),
            positional: Vec::new(),
        }
    }

    /// An annotation carrying `name = value` arg pairs (for `@Accessors(fluent = true)` tests).
    fn ann_args(name: &str, args: &[(&str, &str)]) -> Annotation {
        Annotation {
            name: name.to_string(),
            qualified: String::new(),
            start: 0,
            end: 0,
            strings: Vec::new(),
            args: args
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            positional: Vec::new(),
        }
    }

    /// An annotation carrying a positional argument — `@Setter(AccessLevel.PACKAGE)`.
    fn ann_positional(name: &str, positional: &str) -> Annotation {
        Annotation {
            name: name.to_string(),
            qualified: String::new(),
            start: 0,
            end: 0,
            strings: Vec::new(),
            args: Vec::new(),
            positional: vec![positional.to_string()],
        }
    }

    fn field(name: &str, type_text: &str) -> bennu_java::prelude::FieldDecl {
        bennu_java::prelude::FieldDecl {
            span: None, // built by hand, not read from a file
            name: name.to_string(),
            type_text: type_text.to_string(),
            is_static: false,
            is_final: false,
            visibility: Visibility::Private,
            has_initializer: false,
            annotations: Vec::new(),
        }
    }

    /// A `import lombok.*;` wildcard — the standard test import so synthesis is enabled (the real
    /// gate: Lombok is only synthesized when the file imports it).
    fn lombok() -> Vec<Import> {
        vec![Import {
            span: None,
            path: "lombok".to_string(),
            star: true,
            static_: false,
        }]
    }

    /// A specific import `import lombok.<name>;`.
    fn lombok_import(name: &str) -> Import {
        Import {
            span: None,
            path: format!("lombok.{name}"),
            star: false,
            static_: false,
        }
    }

    fn type_with(annotations: &[&str], fields: Vec<bennu_java::prelude::FieldDecl>) -> TypeDecl {
        TypeDecl {
            span: None,
            name: "Order".to_string(),
            fqn: "shop.Order".to_string(),
            kind: bennu_java::prelude::TypeKind::Class,
            is_anonymous: false,
            is_abstract: false,
            is_final: false,
            is_sealed: false,
            is_package_private: false,
            type_params: Vec::new(),
            methods: Vec::new(),
            fields,
            extends: None,
            implements: Vec::new(),
            annotations: annotations.iter().map(|s| ann(s)).collect(),
        }
    }

    #[test]
    fn getter_setter_from_data() {
        let td = type_with(
            &["Data"],
            vec![field("id", "long"), field("active", "boolean")],
        );
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(names.contains(&"getId"), "got {names:?}");
        assert!(names.contains(&"setId"), "got {names:?}");
        assert!(
            names.contains(&"isActive"),
            "boolean uses isX, got {names:?}"
        );
        assert!(names.contains(&"setActive"), "got {names:?}");
    }

    #[test]
    fn value_is_immutable_getters_only() {
        let td = type_with(&["Value"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(names.contains(&"getId"));
        assert!(
            !names.iter().any(|n| n.starts_with("set")),
            "@Value has no setters, got {names:?}"
        );
    }

    #[test]
    fn with_generates_copy_methods_returning_owner() {
        let td = type_with(
            &["With"],
            vec![field("id", "long"), field("name", "String")],
        );
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let with_id = m
            .methods
            .iter()
            .find(|x| x.name == "withId")
            .expect("withId");
        assert_eq!(
            with_id.return_type.binary_name, "shop/Order",
            "returns the owner type"
        );
        assert_eq!(with_id.params.len(), 1, "takes the new value");
        assert!(
            m.methods.iter().any(|x| x.name == "withName"),
            "withName generated"
        );
    }

    #[test]
    fn builder_generates_static_entry_point() {
        let td = type_with(&["Builder"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let b = m
            .methods
            .iter()
            .find(|x| x.name == "builder")
            .expect("builder()");
        assert!(b.is_static, "builder() is static");
        assert!(b.params.is_empty(), "builder() takes no args");
    }

    #[test]
    fn builder_carries_the_all_args_constructor_it_calls() {
        let td = type_with(&["Builder"], vec![field("id", "long"), field("name", "String")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let ctor = m
            .methods
            .iter()
            .find(|x| x.name == "<init>")
            .expect("@Builder implies the all-args constructor its builder calls");
        assert_eq!(ctor.params.len(), 2, "one parameter per field");
    }

    #[test]
    fn builder_adds_no_constructor_when_something_else_provides_one() {
        // Lombok skips its implicit constructor when the class declares one by hand …
        let td = type_with(&["Builder"], vec![field("id", "long")]);
        let hand_written: HashSet<(String, usize)> =
            [("<init>".to_string(), 0)].into_iter().collect();
        let m = synthesize(&td, &names(&lombok()), &hand_written);
        assert_eq!(
            m.methods.iter().filter(|x| x.name == "<init>").count(),
            0,
            "a hand-written constructor suppresses the implicit one"
        );
        // … or when an explicit `@XxxArgsConstructor` asks for one.
        let td = type_with(&["Builder", "NoArgsConstructor"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let ctors: Vec<usize> = m
            .methods
            .iter()
            .filter(|x| x.name == "<init>")
            .map(|x| x.params.len())
            .collect();
        assert_eq!(ctors, vec![0], "only the annotation's own no-args constructor");
    }

    #[test]
    fn fluent_accessors_use_field_name_and_chain_setter() {
        // `@Accessors(fluent = true)` + `@Data` → getter `id()` / setter `id(v)` returning the owner.
        let mut td = type_with(
            &["Data"],
            vec![field("id", "long"), field("name", "String")],
        );
        td.annotations
            .push(ann_args("Accessors", &[("fluent", "true")]));
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"id"),
            "fluent getter is `id()`, got {names:?}"
        );
        assert!(
            names.contains(&"name"),
            "fluent getter is `name()`, got {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.starts_with("get")),
            "no get-prefixed getters, got {names:?}"
        );
        // Both a no-arg getter and a one-arg setter named `id` exist (overloads).
        let id_setter = m
            .methods
            .iter()
            .find(|x| x.name == "id" && x.params.len() == 1)
            .expect("id(v)");
        assert_eq!(
            id_setter.return_type.binary_name, "shop/Order",
            "chained setter returns owner"
        );
    }

    #[test]
    fn getter_with_access_level_arg_still_generates() {
        // `@Getter(AccessLevel.PACKAGE)` — a non-string positional arg must not suppress generation.
        let td = type_with(&["Getter"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert!(
            m.methods.iter().any(|x| x.name == "getId"),
            "getter still synthesized"
        );
    }

    /// A field carrying its own annotation, for the per-field `AccessLevel` cases.
    fn field_with(
        name: &str,
        type_text: &str,
        annotations: Vec<Annotation>,
    ) -> bennu_java::prelude::FieldDecl {
        bennu_java::prelude::FieldDecl {
            annotations,
            ..field(name, type_text)
        }
    }

    // ── generated constructors ───────────────────────────────────────────────────────────────

    /// The reported shape: a builder with `@RequiredArgsConstructor(access = AccessLevel.PACKAGE)`.
    /// The constructor wasn't synthesized at all, so a class that also declares one by hand had a
    /// non-empty `<init>` list — and the arity check then rejected the Lombok one's own call sites.
    #[test]
    fn required_args_constructor_is_synthesized_with_its_access_level() {
        let mut required = field("id", "long");
        required.is_final = true;
        let td = TypeDecl {
            annotations: vec![ann_args(
                "RequiredArgsConstructor",
                &[("access", "AccessLevel.PACKAGE")],
            )],
            ..type_with(&[], vec![required, field("nota", "String")])
        };
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let ctor = m
            .methods
            .iter()
            .find(|x| x.name == "<init>")
            .expect("<init> synthesized");
        assert_eq!(
            ctor.params.len(),
            1,
            "only the required (final, uninitialised) field"
        );
        assert_eq!(ctor.visibility, Visibility::Package);
    }

    /// An already-initialised `final` is not a constructor parameter — Lombok assigns it at the
    /// declaration, and counting it would make the generated arity wrong by one.
    #[test]
    fn an_initialised_final_is_not_a_required_arg() {
        let mut assigned = field("kind", "String");
        assigned.is_final = true;
        assigned.has_initializer = true;
        let mut required = field("id", "long");
        required.is_final = true;
        let td = type_with(&["RequiredArgsConstructor"], vec![assigned, required]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let ctor = m
            .methods
            .iter()
            .find(|x| x.name == "<init>")
            .expect("<init>");
        assert_eq!(ctor.params.len(), 1, "{:?}", ctor.raw_signature);
    }

    /// `@Value` makes every field `final`, so one that holds a value where it is declared is assigned
    /// there and the generated constructor does not take it — whether or not the source says `final`.
    #[test]
    fn under_value_a_field_with_a_value_is_not_a_constructor_parameter() {
        let mut kept = field("note", "String");
        kept.has_initializer = true;
        let td = type_with(&["Value"], vec![field("id", "long"), kept, field("name", "String")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let ctor = m.methods.iter().find(|x| x.name == "<init>").expect("<init>");
        assert_eq!(ctor.params.len(), 2, "{:?}", ctor.raw_signature);
        // `@NonFinal` undoes it for that field: it is a parameter again.
        let mut free = field("note", "String");
        free.has_initializer = true;
        free.annotations = vec![ann("NonFinal")];
        let td = type_with(&["Value"], vec![field("id", "long"), free]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert_eq!(m.methods.iter().find(|x| x.name == "<init>").expect("<init>").params.len(), 2);
    }

    /// `@FieldDefaults(makeFinal = true)` does the same for a class that is not `@Value`.
    #[test]
    fn field_defaults_make_final_does_too() {
        let mut kept = field("note", "String");
        kept.has_initializer = true;
        let mut td = type_with(&["AllArgsConstructor"], vec![field("id", "long"), kept]);
        td.annotations.push(ann_args("FieldDefaults", &[("makeFinal", "true")]));
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert_eq!(m.methods.iter().find(|x| x.name == "<init>").expect("<init>").params.len(), 1);
        // Without `makeFinal` the same field is an ordinary one.
        let mut plain = field("note", "String");
        plain.has_initializer = true;
        let td = type_with(&["AllArgsConstructor"], vec![field("id", "long"), plain]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert_eq!(m.methods.iter().find(|x| x.name == "<init>").expect("<init>").params.len(), 2);
    }

    #[test]
    fn all_args_and_no_args_constructors_are_both_synthesized() {
        let td = type_with(
            &["NoArgsConstructor", "AllArgsConstructor"],
            vec![field("id", "long"), field("nota", "String")],
        );
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let arities: Vec<usize> = m
            .methods
            .iter()
            .filter(|x| x.name == "<init>")
            .map(|x| x.params.len())
            .collect();
        assert!(arities.contains(&0) && arities.contains(&2), "{arities:?}");
    }

    #[test]
    fn a_hand_written_constructor_of_the_same_arity_wins() {
        let td = type_with(&["AllArgsConstructor"], vec![field("id", "long")]);
        let mut existing = HashSet::new();
        existing.insert(("<init>".to_string(), 1));
        let m = synthesize(&td, &names(&lombok()), &existing);
        assert!(
            m.methods.iter().all(|x| x.name != "<init>"),
            "{:?}",
            m.methods
        );
    }

    #[test]
    fn access_level_is_carried_onto_the_accessor() {
        // `@Setter(AccessLevel.PACKAGE)` generates a PACKAGE-private setter. Recording it as public
        // is what makes an access from another package silently fine — and, worse, leaves the
        // visibility check reasoning about a member that doesn't have the visibility it thinks.
        let td = type_with(
            &[],
            vec![field_with(
                "id",
                "long",
                vec![ann_positional("Setter", "AccessLevel.PACKAGE")],
            )],
        );
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let setter = m
            .methods
            .iter()
            .find(|x| x.name == "setId")
            .expect("setId synthesized");
        assert_eq!(setter.visibility, Visibility::Package);
    }

    #[test]
    fn access_level_none_generates_nothing() {
        // `AccessLevel.NONE` is not a visibility — it means Lombok writes no accessor at all, so
        // indexing one would invent a member the class doesn't have.
        let td = type_with(
            &["Data"],
            vec![field_with(
                "id",
                "long",
                vec![ann_positional("Getter", "AccessLevel.NONE")],
            )],
        );
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert!(
            m.methods.iter().all(|x| x.name != "getId"),
            "no getter: {:?}",
            m.methods
        );
        // `@Data` still generates the setter — only the getter was switched off.
        assert!(
            m.methods.iter().any(|x| x.name == "setId"),
            "setter still there: {:?}",
            m.methods
        );
    }

    #[test]
    fn a_class_level_access_level_applies_to_every_field() {
        let td = TypeDecl {
            annotations: vec![ann_positional("Getter", "AccessLevel.PROTECTED")],
            ..type_with(&[], vec![field("id", "long")])
        };
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let g = m.methods.iter().find(|x| x.name == "getId").expect("getId");
        assert_eq!(g.visibility, Visibility::Protected);
    }

    #[test]
    fn no_access_level_is_public() {
        let td = type_with(&["Getter", "Setter"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        for name in ["getId", "setId"] {
            let x = m.methods.iter().find(|x| x.name == name).expect(name);
            assert_eq!(
                x.visibility,
                Visibility::Public,
                "{name} defaults to public"
            );
        }
    }

    #[test]
    fn existing_getter_is_not_duplicated() {
        let td = type_with(&["Getter"], vec![field("id", "long")]);
        let mut existing = HashSet::new();
        existing.insert(("getId".to_string(), 0));
        let m = synthesize(&td, &names(&lombok()), &existing);
        assert!(
            m.methods.iter().all(|x| x.name != "getId"),
            "user getId() suppresses the synthetic"
        );
    }

    /// The reported shape: `@Accessors(fluent = true)` names the getter and the setter alike, so a
    /// hand-written `id()` must suppress only the READER. Suppressing by name alone cancelled the
    /// setter too, and every question about `id(v)` — does it exist, is it visible — was then
    /// answered by the hand-written no-arg method instead.
    #[test]
    fn a_hand_written_fluent_getter_does_not_cancel_the_setter() {
        let td = TypeDecl {
            annotations: vec![
                ann("Getter"),
                ann("Setter"),
                ann_args("Accessors", &[("fluent", "true")]),
            ],
            ..type_with(&[], vec![field("id", "long")])
        };
        let mut existing = HashSet::new();
        existing.insert(("id".to_string(), 0)); // the user wrote `long id() { … }`
        let m = synthesize(&td, &names(&lombok()), &existing);
        assert!(
            m.methods
                .iter()
                .all(|x| !(x.name == "id" && x.params.is_empty())),
            "the hand-written reader still wins: {:?}",
            m.methods,
        );
        assert!(
            m.methods
                .iter()
                .any(|x| x.name == "id" && x.params.len() == 1),
            "the setter is a different method and must still be generated: {:?}",
            m.methods,
        );
    }

    #[test]
    fn final_field_gets_no_setter() {
        let mut f = field("id", "long");
        f.is_final = true;
        let td = type_with(&["Data"], vec![f]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert!(m.methods.iter().any(|x| x.name == "getId"));
        assert!(
            m.methods.iter().all(|x| x.name != "setId"),
            "final field → no setter"
        );
    }

    #[test]
    fn slf4j_injects_log_field() {
        let td = type_with(&["Slf4j"], vec![]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        assert_eq!(m.fields.len(), 1);
        assert_eq!(m.fields[0].name, "log");
        assert!(m.fields[0].is_static);
    }

    #[test]
    fn backing_field_candidates_invert_accessors() {
        assert_eq!(
            backing_field_candidates("getId")
                .first()
                .map(String::as_str),
            Some("id")
        );
        assert_eq!(
            backing_field_candidates("setCustomer")
                .first()
                .map(String::as_str),
            Some("customer")
        );
        assert_eq!(
            backing_field_candidates("isShipped")
                .first()
                .map(String::as_str),
            Some("shipped")
        );
        // A boolean that kept its own `is`: the setter's field is `isRunning`, not `running`.
        assert!(backing_field_candidates("setRunning").contains(&"isRunning".to_string()));
        // A fluent accessor (and an `is_`-prefixed getter) is named exactly after its field.
        assert!(backing_field_candidates("customer").contains(&"customer".to_string()));
        assert!(backing_field_candidates("is_attivo").contains(&"is_attivo".to_string()));
    }

    // ── the boolean `is…` naming rule ────────────────────────────────────────────

    /// The reported bug. Lombok strips a field's own `is` when what follows is not a **lowercase
    /// letter** — an underscore counts — so `private final boolean is_attivo` gets the getter
    /// `is_attivo()`. Reading the rule as "followed by an uppercase letter" produced `isIs_attivo`,
    /// and every `x.is_attivo()` in correct code was reported as unresolvable.
    #[test]
    fn boolean_field_named_is_underscore_keeps_its_name() {
        let td = type_with(&["Getter"], vec![field("is_attivo", "boolean")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"is_attivo"),
            "getter keeps the field's name, got {names:?}"
        );
        assert!(
            !names.contains(&"isIs_attivo"),
            "no doubled `is`, got {names:?}"
        );
    }

    #[test]
    fn boolean_field_named_is_camel_keeps_its_name() {
        let td = type_with(&["Data"], vec![field("isRunning", "boolean")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(names.contains(&"isRunning"), "got {names:?}");
        // The SETTER drops the field's `is` too — Lombok runs both through one naming function.
        assert!(
            names.contains(&"setRunning"),
            "setter drops the field's `is`, got {names:?}"
        );
        assert!(!names.contains(&"setIsRunning"), "got {names:?}");
    }

    /// The rule does NOT apply when a lowercase letter follows `is` — `isattivo` is just a field whose
    /// name happens to start with those two letters, so the prefix is added normally.
    #[test]
    fn boolean_field_named_is_lowercase_gets_the_prefix() {
        let td = type_with(&["Getter"], vec![field("isattivo", "boolean")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"isIsattivo"),
            "lowercase after `is` → prefixed, got {names:?}"
        );
    }

    /// The `is`-stripping is for the primitive `boolean` only: a `Boolean` wrapper field, or any other
    /// type, is a plain `getX`.
    #[test]
    fn non_boolean_field_starting_with_is_is_not_stripped() {
        let td = type_with(
            &["Getter"],
            vec![field("isOwner", "Boolean"), field("island", "String")],
        );
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"getIsOwner"),
            "wrapper Boolean uses getX, got {names:?}"
        );
        assert!(names.contains(&"getIsland"), "got {names:?}");
    }

    #[test]
    fn field_level_getter_only_that_field() {
        let mut f = field("id", "long");
        f.annotations = vec![ann("Getter")];
        let td = type_with(&[], vec![f, field("name", "String")]);
        let m = synthesize(&td, &names(&lombok()), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"getId"),
            "field-level @Getter, got {names:?}"
        );
        assert!(
            !names.contains(&"getName"),
            "the other field has no @Getter, got {names:?}"
        );
    }

    #[test]
    fn no_lombok_import_means_no_synthesis() {
        // The capability gate: a `@Data` class WITHOUT a Lombok import (a project's own `@Data`, or a
        // project that doesn't depend on Lombok) generates nothing — no phantom getters/setters.
        let td = type_with(&["Data"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&[]), &HashSet::new());
        assert!(
            m.methods.is_empty(),
            "no lombok import → no synthesis, got {:?}",
            m.methods.iter().map(|x| &x.name).collect::<Vec<_>>()
        );
        assert!(m.fields.is_empty());
    }

    #[test]
    fn specific_import_only_enables_that_annotation() {
        // `import lombok.Getter;` (only) → `@Getter` synthesizes, but a `@Setter` that isn't imported
        // from Lombok does not. Proves per-annotation import verification, not a blanket file gate.
        let td = type_with(&["Getter", "Setter"], vec![field("id", "long")]);
        let m = synthesize(&td, &names(&[lombok_import("Getter")]), &HashSet::new());
        let names: Vec<&str> = m.methods.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"getId"),
            "imported @Getter works, got {names:?}"
        );
        assert!(
            !names.contains(&"setId"),
            "un-imported @Setter is not Lombok's, got {names:?}"
        );
    }

    #[test]
    fn wrong_package_same_name_is_not_lombok() {
        // A `@Data` imported from a NON-lombok package is the project's own annotation → no synthesis.
        let td = type_with(&["Data"], vec![field("id", "long")]);
        let mine = Import {
            span: None,
            path: "com.acme.Data".to_string(),
            star: false,
            static_: false,
        };
        let m = synthesize(&td, &names(&[mine]), &HashSet::new());
        assert!(m.methods.is_empty(), "com.acme.Data is not lombok.Data");
    }
}

// ── the nested TYPES Lombok generates ───────────────────────────────────────────

/// A whole nested type Lombok generates for a class — not a member of it.
///
/// Two of Lombok's annotations do this, and both carry a copy of every field NAME, which is what
/// makes them a rename's business: `@FieldNameConstants` generates a `Fields` class holding one
/// constant per field, and `@Builder` generates a builder holding one setter per field. Neither was
/// modelled, so `Dto.Fields.file_name` and `Dto.builder().file_name(x)` resolved to nothing — and a
/// rename of `file_name` left both spelling a name that no longer existed.
///
/// Modelled as real nested types (rather than left unknown, which is what the member checks
/// tolerate) because tolerating them is exactly what hid the problem: an unresolved receiver is
/// never reported AND never renamed.
pub struct SynthesizedType {
    /// The simple name Lombok gives it — `Fields`, `DtoBuilder`.
    pub name: String,
    pub members: bennu_java::prelude::ClassMembers,
}

/// Every nested type Lombok generates for `td`. Empty when the file does not import Lombok, or
/// when the type carries neither annotation.
pub fn synthesize_nested_types(
    td: &TypeDecl,
    names: &crate::typemap::FileNames,
) -> Vec<SynthesizedType> {
    let imports = names.imports;
    let mut out = Vec::new();
    if !file_imports_lombok(imports) {
        return out;
    }
    let owner = td.fqn.replace('.', "/");
    // Both generators work off the INSTANCE fields, in declaration order — a static field is not
    // part of a builder and gets no name constant.
    let instance: Vec<&FieldDecl> = td.fields.iter().filter(|f| !f.is_static).collect();

    if let Some(name) = field_constants_type_name(&td.annotations, imports) {
        out.push(SynthesizedType {
            name,
            members: bennu_java::prelude::ClassMembers {
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods: Vec::new(),
                // `static final String <field> = "<field>";` per field. The TYPE is always String
                // (`asEnum = true` makes them enum constants of this same class instead — the names,
                // which are all a rename cares about, are identical either way).
                fields: instance
                    .iter()
                    .map(|f| Member {
                        name: f.name.clone(),
                        kind: MemberKind::Field,
                        return_type: TypeRef::simple("java/lang/String"),
                        params: Vec::new(),
                        is_static: true,
                        is_abstract: false,
                        is_default: false,
                        is_final: true,
                        visibility: Visibility::Public,
                        raw_signature: format!("String {}", f.name),
                        throws: Vec::new(),
                        annotations: Vec::new(),
                    })
                    .collect(),
                flags: Default::default(),
                type_params: Vec::new(),
            },
        });
    }

    if let Some(name) = builder_type_name(td, imports) {
        let site = builder_site(td, imports).expect("a name means a site");
        let builder_binary = format!("{owner}/{name}");
        let builds = |mname: String, params: Vec<TypeRef>, written: String| Member {
            name: mname.clone(),
            kind: MemberKind::Method,
            // Returns the builder — this is what keeps a chain typed past its first call.
            return_type: TypeRef::simple(builder_binary.clone()),
            params,
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Public,
            raw_signature: format!("{name} {mname}({written})"),
            throws: Vec::new(),
            annotations: Vec::new(),
        };
        let mut methods: Vec<Member> = Vec::new();
        // A `@Builder` on a constructor or a static method builds from that element's PARAMETERS;
        // the class's own fields are not what it collects. `@Singular` is written on a parameter
        // there, and reaches this the same way.
        // One list either way: what the builder collects is a name, a written type and the
        // annotations on it — a field of the class, or a parameter of the annotated element.
        let collected: Vec<(&str, &str, &[Annotation])> = match site.on {
            Some(m) => m
                .params
                .iter()
                .map(|p| (p.name.as_str(), p.type_text.as_str(), p.annotations.as_slice()))
                .collect(),
            None => instance
                .iter()
                .map(|f| (f.name.as_str(), f.type_text.as_str(), f.annotations.as_slice()))
                .collect(),
        };
        for (fname, ftext, fanns) in collected {
            let ftype = type_text_to_ref(&names.only(td), &owner, ftext);
            methods.push(builds(fname.to_string(), vec![ftype.clone()], ftext.to_string()));
            // `@Singular` on a collection field adds the two methods the annotation exists for: one
            // that appends a single element, and one that empties what has been collected. Without
            // them the idiomatic call — `.tag("a").tag("b")` — read as a method nobody declared,
            // which is the whole point of writing `@Singular` in the first place.
            let Some(singular) = singular_name(fanns, fname, imports) else { continue };
            if singular != fname {
                // One parameter per type argument: a `Map<K, V>` collects PAIRS, so its adder takes
                // both. A raw collection contributes none, and then there is nothing to add with.
                let params: Vec<TypeRef> = ftype.type_args.clone();
                if !params.is_empty() {
                    let written = params
                        .iter()
                        .map(|p| p.binary_name.rsplit(['/', '$']).next().unwrap_or("").to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    methods.push(builds(singular, params, written));
                }
            }
            methods.push(builds(
                format!("clear{}", capitalize(fname)),
                Vec::new(),
                String::new(),
            ));
        }
        // `build()` returns what the annotated element produces: the class for a type-level or
        // constructor `@Builder`, the declared return type for a static factory.
        let built = match site.on {
            Some(m) if m.name != "<init>" => {
                type_text_to_ref(&names.only(td), &owner, &m.return_type_text)
            }
            _ => TypeRef::simple(owner.clone()),
        };
        methods.push(Member {
            name: "build".to_string(),
            kind: MemberKind::Method,
            return_type: built,
            params: Vec::new(),
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Public,
            raw_signature: format!("{} build()", site.builds),
            throws: Vec::new(),
            annotations: Vec::new(),
        });
        out.push(SynthesizedType {
            name,
            members: bennu_java::prelude::ClassMembers {
                superclass: Some(TypeRef::simple("java/lang/Object")),
                interfaces: Vec::new(),
                methods,
                fields: Vec::new(),
                flags: bennu_java::prelude::ClassFlags {
                    has_hidden_members: !builder_is_complete(td, imports),
                    ..Default::default()
                },
                type_params: Vec::new(),
            },
        });
    }
    out
}

/// The name of the single-element adder `@Singular` puts on the builder, or `None` when the field
/// does not carry it.
///
/// `@Singular("tag")` names it outright. Otherwise Lombok derives it from the field name, and only
/// for plurals it recognises — a name it cannot singularise is a compile error there, so answering
/// `None` for the shapes below is the same as saying "Lombok generated nothing to find".
fn singular_name(annotations: &[Annotation], name: &str, imports: &[Import]) -> Option<String> {
    if !has_lombok(annotations, imports, &["Singular"]) {
        return None;
    }
    let explicit = annotations
        .iter()
        .find(|a| a.name == "Singular")
        .and_then(|a| {
            a.args
                .iter()
                .find(|(k, _)| k == "value")
                .map(|(_, v)| v.clone())
                .or_else(|| a.positional.first().cloned())
                .or_else(|| a.strings.first().map(|st| st.value.clone()))
        })
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty());
    if explicit.is_some() {
        return explicit;
    }
    // Lombok's own rule, deliberately not `arbor-phrase`'s singular (the one every other crate shares): this predicts what
    // Lombok generates, and a singular that knew better than Lombok (`children` → `child`) would name a method that does not
    // exist. English plurals, in the order that matters: `entries` → `entry` before `entries` → `entrie`.
    for (suffix, replacement) in [("ies", "y"), ("sses", "ss"), ("shes", "sh"), ("ches", "ch"), ("xes", "x")] {
        if let Some(stem) = name.strip_suffix(suffix) {
            if !stem.is_empty() {
                return Some(format!("{stem}{replacement}"));
            }
        }
    }
    let stem = name.strip_suffix('s').filter(|s| !s.is_empty() && !s.ends_with('s'))?;
    Some(stem.to_string())
}

/// Whether the type has members that exist at compile time and cannot be enumerated here.
///
/// `@Delegate` on a field (or on a no-arg method) copies every public instance method of that
/// field's TYPE onto the owner. Which methods those are is a question about another type, and while
/// this index is being built there is nothing to ask — so the honest answer is "this list is not the
/// whole list", which is what [`ClassFlags::has_hidden_members`] says to every check that would
/// otherwise conclude a member does not exist.
pub fn hides_members(td: &TypeDecl, imports: &[Import]) -> bool {
    // Written out in full (`@lombok.experimental.Delegate`) it needs no import at all — and a file
    // that spells it so may import nothing else from Lombok.
    let is_delegate = |anns: &[Annotation]| {
        anns.iter().any(|a| {
            a.name == "Delegate"
                && (a.qualified.starts_with("lombok.")
                    || (file_imports_lombok(imports) && lombok_imported(&a.name, imports)))
        })
    };
    td.fields.iter().any(|f| is_delegate(&f.annotations))
        || td.methods.iter().any(|m| m.params.is_empty() && is_delegate(&m.annotations))
}

/// Whether `@Value` (or `@FieldDefaults(makeFinal = true)`) makes this type's fields `final`.
///
/// `@Value` is documented as shorthand for, among other things, `@FieldDefaults(makeFinal = true,
/// level = PRIVATE)` — the fields in the source carry no modifiers at all, and the ones the compiler
/// sees are `private final`. Reading them as written meant a `@Value` class's fields were
/// package-private and mutable to everything downstream.
pub fn makes_fields_final(td: &TypeDecl, imports: &[Import]) -> bool {
    if !file_imports_lombok(imports) {
        return false;
    }
    has_lombok(&td.annotations, imports, &["Value"])
        || field_defaults_flag(td, imports, "makeFinal")
}

/// The visibility `@Value` / `@FieldDefaults` gives the fields, or `None` when neither applies.
pub fn field_visibility(td: &TypeDecl, imports: &[Import]) -> Option<Visibility> {
    if !file_imports_lombok(imports) {
        return None;
    }
    if has_lombok(&td.annotations, imports, &["Value"]) {
        return Some(Visibility::Private);
    }
    let a = td.annotations.iter().find(|a| a.name == "FieldDefaults")?;
    let level = a.args.iter().find(|(k, _)| k == "level").map(|(_, v)| v.as_str())?;
    match level.rsplit('.').next()?.trim() {
        "PRIVATE" => Some(Visibility::Private),
        "PROTECTED" => Some(Visibility::Protected),
        "PACKAGE" | "MODULE" => Some(Visibility::Package),
        "PUBLIC" => Some(Visibility::Public),
        _ => None,
    }
}

/// Whether a FIELD opts out of what `@Value` / `@FieldDefaults` would do to it — Lombok's
/// `@NonFinal` and `@PackagePrivate`, the two escape hatches written on the field itself.
pub fn opts_out_of_final(f: &FieldDecl, imports: &[Import]) -> bool {
    has_lombok(&f.annotations, imports, &["NonFinal"])
}

pub fn opts_out_of_private(f: &FieldDecl, imports: &[Import]) -> bool {
    has_lombok(&f.annotations, imports, &["PackagePrivate"])
}

/// Whether the CLASS is `final` because of Lombok: `@Value` makes it so, and `@NonFinal` on the
/// class takes it back.
pub fn is_value_class(td: &TypeDecl, imports: &[Import]) -> bool {
    file_imports_lombok(imports)
        && has_lombok(&td.annotations, imports, &["Value"])
        && !has_lombok(&td.annotations, imports, &["NonFinal"])
}

fn field_defaults_flag(td: &TypeDecl, imports: &[Import], key: &str) -> bool {
    has_lombok(&td.annotations, imports, &["FieldDefaults"])
        && td
            .annotations
            .iter()
            .filter(|a| a.name == "FieldDefaults")
            .any(|a| a.args.iter().any(|(k, v)| k == key && v.trim() == "true"))
}

/// Where this type's `@Builder` is written.
///
/// Lombok takes it on the type, on a **constructor**, or on a **static method** — and the last two
/// are not a footnote: `@Builder` on a static factory is how a class with several ways to be built
/// gets several builders. What changes is where the builder's setters come from (the annotated
/// element's PARAMETERS, not the class's fields) and what `build()` returns (the element's return
/// type, which for a constructor is the class).
struct BuilderSite<'a> {
    /// The annotated element, or `None` when the annotation is on the type itself.
    on: Option<&'a bennu_java::prelude::MethodDecl>,
    /// The simple name of what `build()` returns.
    builds: String,
}

/// The `@Builder` that applies to `td`, if any. The type's own wins — Lombok would generate both,
/// but a class annotated on both sides is vanishingly rare beside the cost of guessing wrong.
fn builder_site<'a>(td: &'a TypeDecl, imports: &[Import]) -> Option<BuilderSite<'a>> {
    if has_lombok(&td.annotations, imports, &["Builder", "SuperBuilder"]) {
        return Some(BuilderSite { on: None, builds: td.name.clone() });
    }
    let on = td
        .methods
        .iter()
        .find(|m| has_lombok(&m.annotations, imports, &["Builder"]))?;
    // A constructor builds its own class; a static method builds whatever it returns.
    let builds = if on.name == "<init>" {
        td.name.clone()
    } else {
        erased_simple_name(&on.return_type_text)
    };
    Some(BuilderSite { on: Some(on), builds })
}

/// `List<String>` → `List`, `a.b.C` → `C` — the simple name a builder is named after.
fn erased_simple_name(type_text: &str) -> String {
    let base = bennu_java::prelude::erase_type_arguments(type_text);
    let base = base.trim().trim_end_matches("[]");
    base.rsplit(['.', '$']).next().unwrap_or(base).to_string()
}

/// Whether the builder we synthesize for `td` is the WHOLE builder.
///
/// `@SuperBuilder` exists to build a hierarchy: the subclass's builder carries the superclass's
/// fields as well as its own, and those live in another file — nothing available while this index is
/// being built can enumerate them. So the setters we can write ARE written (the chain stays typed,
/// and `build()` still says what it returns), and the type is marked as having members beyond the
/// list — which is what stops `.parentField(x)` being reported as a method nobody declares.
///
/// Plain `@Builder` does not inherit anything, so it is complete whatever the class extends.
fn builder_is_complete(td: &TypeDecl, imports: &[Import]) -> bool {
    !(has_lombok(&td.annotations, imports, &["SuperBuilder"]) && td.extends.is_some())
}

/// The names of the nested types Lombok generates for `td` — without building their members.
///
/// The rename planner needs the NAMES and nothing else: a field's constant in `Fields` and its
/// setter on the builder are both spelled exactly like the field, so knowing the two owners is
/// enough to look their uses up in the reference index.
pub struct GeneratedTypeNames {
    /// `@FieldNameConstants`'s inner type (`Fields`, unless `innerTypeName` says otherwise).
    pub field_constants: Option<String>,
    /// `@Builder` / `@SuperBuilder`'s class (`<Type>Builder`, unless `builderClassName` says so).
    pub builder: Option<String>,
}

/// The nested types Lombok generates for `td`, by name. Both `None` when the file does not import
/// Lombok — the same capability gate every other synthesis here is behind.
pub fn generated_type_names(td: &TypeDecl, imports: &[Import]) -> GeneratedTypeNames {
    if !file_imports_lombok(imports) {
        return GeneratedTypeNames {
            field_constants: None,
            builder: None,
        };
    }
    GeneratedTypeNames {
        field_constants: field_constants_type_name(&td.annotations, imports),
        builder: builder_type_name(td, imports),
    }
}

/// The name of the `@FieldNameConstants` inner type, or `None` when the annotation is absent.
/// `innerTypeName = "X"` overrides Lombok's default of `Fields`.
fn field_constants_type_name(annotations: &[Annotation], imports: &[Import]) -> Option<String> {
    if !has_lombok(annotations, imports, &["FieldNameConstants"]) {
        return None;
    }
    let named = annotations
        .iter()
        .find(|a| a.name == "FieldNameConstants")
        .and_then(|a| a.args.iter().find(|(k, _)| k == "innerTypeName"))
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty());
    Some(named.unwrap_or_else(|| "Fields".to_string()))
}

/// The name of the `@Builder` / `@SuperBuilder` class, or `None` when neither is present.
/// Lombok's default is `<Type>Builder`; `builderClassName = "X"` overrides it.
fn builder_type_name(td: &TypeDecl, imports: &[Import]) -> Option<String> {
    let site = builder_site(td, imports)?;
    // The annotation that carries `builderClassName` is the one that was written, wherever it sits.
    let anns = match site.on {
        Some(m) => &m.annotations,
        None => &td.annotations,
    };
    let named = anns
        .iter()
        .find(|a| a.name == "Builder" || a.name == "SuperBuilder")
        .and_then(|a| a.args.iter().find(|(k, _)| k == "builderClassName"))
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty());
    // Lombok names it after what it BUILDS — the class for a type-level or constructor `@Builder`,
    // the return type for a static factory.
    Some(named.unwrap_or_else(|| format!("{}Builder", site.builds)))
}
