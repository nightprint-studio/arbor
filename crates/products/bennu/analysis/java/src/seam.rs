//! The resolver seam the type-walk consumes, plus the minimal member shapes it
//! resolves against.
//!
//! These mirror the shared Bennu seam (docs §10): `TypeRef` carries generics
//! (caveat C2, generics carry-through), and [`ClassMembers`]/[`Member`] are the
//! resolved member metadata a class exposes. `bennu-classpath` produces the same
//! shape from bytecode; `bennu-intel` unifies the two at the boundary. We keep a
//! local, minimal copy here so `bennu-java` depends only on the [`TypeResolver`]
//! trait, not on any concrete member-index implementation.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// A resolved type reference carrying its generic arguments (seam caveat C2:
/// generics carry-through). `binary_name` is a slash-separated JVM binary name, e.g.
/// `java/util/ArrayList`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeRef {
    /// The JVM binary name of the ELEMENT type (`java/util/ArrayList`) — never with brackets; see
    /// [`TypeRef::dims`].
    pub binary_name: String,
    /// Actual generic arguments, in declaration order (empty when raw / non-generic).
    pub type_args: Vec<TypeRef>,
    /// Array depth: `0` for `String`, `1` for `String[]`, `2` for `String[][]`.
    ///
    /// Beside the name rather than in it, and that is the whole design. Every member lookup in the
    /// engine asks `members_of(binary_name)`, and an array has none of its own — so the element
    /// type is what those questions need, and keeping it there means none of them had to change.
    /// What the brackets are needed for is the other direction: WRITING a type back into source, at
    /// a declaration or an import, where `String[]` and `String` are different programs.
    ///
    /// Dropping them was worth about forty broken files per run on one library: an extracted
    /// `String[]` came out `String`, and an array's import came out `import java.net.URL[];`, which
    /// does not parse.
    ///
    /// `#[serde(default)]` so an index persisted before this field still loads.
    #[serde(default)]
    pub dims: u8,
    /// Whether this reference stands for a **captured wildcard** — a `?`, `? extends X` or
    /// `? super X` that the decoder collapsed onto its bound.
    ///
    /// The collapse itself is right and stays: every member lookup in the engine needs a concrete
    /// class to ask about, and variance is not a question `members_of` can answer. What was missing
    /// is that the collapse is **lossy in one direction only**. Reading members off `Class<?>` as if
    /// it were `Class<Object>` is harmless; WRITING it back into source is not — `Class<Annotation>
    /// c = a.annotationType();` does not compile, because the compiler has a capture there and a
    /// capture has no name anyone can type.
    ///
    /// So the bound stays where every consumer already reads it, and this bit records that it is
    /// standing in for something unwritable. Twenty-six broken refactorings on commons-lang3 came
    /// down to its absence: a type that looked perfectly ordinary right up to the moment it was
    /// written into a declaration.
    ///
    /// `#[serde(default)]` so an index persisted before this field still loads — as `false`, which
    /// is what an ordinary type is.
    #[serde(default)]
    pub wildcard: bool,
    /// Whether the wildcard is **lower-bounded** (`? super X`). The bound stays in `binary_name`,
    /// which is what a LAMBDA parameter wants (`Consumer<? super Order>` hands the lambda an
    /// `Order`); a READ through it is only an `Object`, because the real argument may be any
    /// supertype of `X`. `#[serde(default)]` so an index persisted before this field still loads.
    #[serde(default)]
    pub super_bound: bool,
}

/// A bare binary name IS a type reference — a raw supertype, a non-generic class.
///
/// So `"java/lang/Object".into()` reads as what it means wherever a `TypeRef` is wanted, which is
/// most of the places one is written by hand.
impl From<&str> for TypeRef {
    fn from(binary_name: &str) -> Self {
        TypeRef::simple(binary_name)
    }
}

impl From<String> for TypeRef {
    fn from(binary_name: String) -> Self {
        TypeRef::simple(binary_name)
    }
}

impl TypeRef {
    /// A type reference with no generic arguments and no array depth.
    pub fn simple(binary_name: impl Into<String>) -> Self {
        Self {
            binary_name: binary_name.into(),
            type_args: Vec::new(),
            dims: 0,
            wildcard: false, super_bound: false,
        }
    }

    /// The same type, marked as standing in for a captured wildcard. See [`TypeRef::wildcard`].
    pub fn captured(mut self) -> Self {
        self.wildcard = true;
        self
    }

    /// Whether this type — at any depth, in any argument — stands in for a captured wildcard.
    ///
    /// The recursive form is the one every caller wants: the capture is almost never at the top,
    /// it is an ARGUMENT (`Class<? extends Annotation>`, `Map<String, ? extends Factory>`), and a
    /// declaration carrying one does not compile whatever the outer name is.
    pub fn names_a_wildcard(&self) -> bool {
        self.wildcard || self.type_args.iter().any(TypeRef::names_a_wildcard)
    }

    /// The same type, `dims` levels of array deep.
    pub fn arrayed(mut self, dims: u8) -> Self {
        self.dims = dims;
        self
    }

    /// Whether this refers to an array.
    ///
    /// One predicate, because a dozen checks used to ask it each in its own words — `ends_with("[]")`
    /// — and they did not agree once the answer moved out of the name. Moving it without them cost
    /// twenty-four false "no constructor takes 3 arguments" on varargs calls, measured on
    /// commons-lang3.
    ///
    /// The `[]` fallback is for an index PERSISTED before `dims` existed: `#[serde(default)]` gives
    /// those records `dims: 0` while their names still carry the brackets, and a stale cache must
    /// not turn every varargs call into an arity error.
    pub fn is_array(&self) -> bool {
        self.dims > 0 || self.binary_name.ends_with("[]")
    }

    /// The type as Java writes it, given the element name already rendered: the brackets back on.
    pub fn with_brackets(&self, rendered: &str) -> String {
        format!("{rendered}{}", "[]".repeat(self.dims as usize))
    }
}

/// Whether a member is a method or a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberKind {
    Method,
    Field,
}

/// Member visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Visibility {
    Public,
    Protected,
    Private,
    Package,
}

/// One method or field of a class, with resolved types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub kind: MemberKind,
    /// For a field, its type; for a method, its return type.
    pub return_type: TypeRef,
    /// Parameter types (methods only; empty for fields).
    pub params: Vec<TypeRef>,
    pub is_static: bool,
    /// An abstract method (`ACC_ABSTRACT`) — no body; a concrete subclass must implement it.
    #[serde(default)]
    pub is_abstract: bool,
    /// An interface `default` method — a concrete method that satisfies the interface contract.
    ///
    /// On an **annotation type** the same bit means the element has a `default` clause, so a use
    /// site need not give it a value. One flag, because both say the same thing to every consumer
    /// — *the user of this type need not supply it* — and the two readings cannot collide: an
    /// annotation element is always abstract, so it never satisfies the interface arm.
    #[serde(default)]
    pub is_default: bool,
    /// A `final` method (can't be overridden) or `final` field (can't be reassigned).
    #[serde(default)]
    pub is_final: bool,
    pub visibility: Visibility,
    /// A readable, best-available signature rendering (for completion `detail`).
    pub raw_signature: String,
    /// The checked exceptions a method declares it `throws` (binary names with slashes). Empty for
    /// fields and for methods with no `throws` clause. From bytecode's `Exceptions` attribute (JDK /
    /// library methods) or the source `throws` clause (project methods). `#[serde(default)]` so an
    /// index persisted before this field existed still deserializes (empty).
    #[serde(default)]
    pub throws: Vec<String>,
    /// The member's annotations, as written (`@Bean`, `@Transactional`, `@Value("${a.b}")`).
    ///
    /// Carried through to the persisted index so a question about annotations can be asked of the
    /// PROJECT rather than of one buffer. Everything that needed one used to re-parse the source
    /// and walk it itself, so the framework extensions each kept a second reading of the same file,
    /// blind to what the engine knew and vice versa.
    ///
    /// Empty for a member decoded from bytecode: a `.class` does carry runtime-visible annotations,
    /// but this seam is fed from source. `#[serde(default)]` so an index persisted before this
    /// field existed still loads.
    #[serde(default)]
    pub annotations: Vec<crate::symbols::Annotation>,
}

impl Member {
    /// A public, non-static instance **method** with every flag defaulted (`raw_signature` = the
    /// bare name). Chain the fluent setters to adjust. Centralises construction so growing the struct
    /// touches this one spot instead of every call site.
    pub fn method(name: impl Into<String>, return_type: TypeRef, params: Vec<TypeRef>) -> Self {
        let name = name.into();
        let raw_signature = name.clone();
        Self {
            name,
            kind: MemberKind::Method,
            return_type,
            params,
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Public,
            raw_signature,
            throws: Vec::new(),
            annotations: Vec::new(),
        }
    }

    /// A public, non-static **field** of type `ty`, every flag defaulted.
    pub fn field(name: impl Into<String>, ty: TypeRef) -> Self {
        let name = name.into();
        let raw_signature = name.clone();
        Self {
            name,
            kind: MemberKind::Field,
            return_type: ty,
            params: Vec::new(),
            is_static: false,
            is_abstract: false,
            is_default: false,
            is_final: false,
            visibility: Visibility::Public,
            raw_signature,
            throws: Vec::new(),
            annotations: Vec::new(),
        }
    }

    /// Mark `static`.
    pub fn stat(mut self) -> Self {
        self.is_static = true;
        self
    }
    /// Mark `abstract`.
    pub fn abstract_(mut self) -> Self {
        self.is_abstract = true;
        self
    }
    /// Mark an interface `default` method.
    pub fn default_(mut self) -> Self {
        self.is_default = true;
        self
    }
    /// Mark `final`.
    pub fn final_(mut self) -> Self {
        self.is_final = true;
        self
    }
    /// Set the visibility.
    pub fn vis(mut self, visibility: Visibility) -> Self {
        self.visibility = visibility;
        self
    }
    /// Set the rendered signature (completion `detail`).
    pub fn sig(mut self, raw_signature: impl Into<String>) -> Self {
        self.raw_signature = raw_signature.into();
        self
    }
    /// Set the declared checked exceptions (binary names).
    pub fn throws(mut self, throws: Vec<String>) -> Self {
        self.throws = throws;
        self
    }

    /// The method's OWN type parameters, by name — `<T> T[] toArray(T[] a)` → `["T"]`.
    ///
    /// Read off [`Self::raw_signature`], which already holds them in both of its spellings: a class
    /// file's generic signature (`<T:Ljava/lang/Object;>([TT;)[TT;`) and the source rendering the
    /// index writes (`<T> T[] toArray(T[] a)`). A parameter typed `T` stands for the enclosing
    /// class's `T` only when the method does not declare its own — substituting the receiver's type
    /// argument into a shadowed one is how `<T> void put(T t)` on a `Box<String>` would come to
    /// refuse an `Integer` that compiles.
    /// What type parameter `name` of this method is bounded by, as written — `ParserXml<X, Z>` for `<T extends ParserXml<X, Z>, X, Z>`.
    /// Only for the source spelling the index writes for project methods; a class file's signature gives `None`.
    pub fn method_type_param_bound(&self, name: &str) -> Option<String> {
        let rest = self.raw_signature.trim_start().strip_prefix('<')?;
        let mut depth = 1usize;
        let (mut start, mut end) = (0usize, None);
        let mut parts: Vec<&str> = Vec::new();
        for (i, c) in rest.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        parts.push(&rest[start..i]);
                        end = Some(i);
                        break;
                    }
                }
                ',' if depth == 1 => {
                    parts.push(&rest[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        end?;
        let part = parts.into_iter().map(str::trim).find(|p| p.split_whitespace().next() == Some(name))?;
        let bound = part.split_once(" extends ")?.1;
        Some(bound.split('&').next()?.trim().to_string())
    }

    pub fn method_type_params(&self) -> Vec<String> {
        let raw = self.raw_signature.trim_start();
        let Some(rest) = raw.strip_prefix('<') else { return Vec::new() };
        let mut depth = 1usize;
        let mut end = None;
        for (i, c) in rest.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else { return Vec::new() };
        let inner = &rest[..end];
        match rest[end + 1..].starts_with('(') {
            true => bytecode_type_param_names(inner),
            false => source_type_param_names(inner),
        }
    }
}

/// `T:Ljava/lang/Object;U::Ljava/lang/Comparable<TU;>;` → `["T", "U"]`.
fn bytecode_type_param_names(inner: &str) -> Vec<String> {
    let mut names = Vec::new();
    let bytes = inner.as_bytes();
    let (mut i, mut depth) = (0usize, 0usize);
    while i < bytes.len() {
        // A name runs to its first `:`.
        let start = i;
        while i < bytes.len() && bytes[i] != b':' {
            i += 1;
        }
        names.push(inner[start..i].to_string());
        // Its bounds: each introduced by `:`, each ending at a `;` outside any `<…>`.
        while i < bytes.len() && bytes[i] == b':' {
            i += 1;
            while i < bytes.len() {
                match bytes[i] {
                    b'<' => depth += 1,
                    b'>' => depth = depth.saturating_sub(1),
                    b';' if depth == 0 => {
                        i += 1;
                        break;
                    }
                    _ => {}
                }
                i += 1;
            }
        }
    }
    names.retain(|n| !n.is_empty());
    names
}

/// `T, R extends Comparable<R>` → `["T", "R"]`.
fn source_type_param_names(inner: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut push = |part: &str| {
        if let Some(name) = part.split_whitespace().next() {
            names.push(name.to_string());
        }
    };
    for (i, c) in inner.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    push(&inner[start..]);
    names
}

/// Class-level access flags the checks need (extend-final / extend-record / implement-abstract).
/// Mirrors `bennu_classpath::ClassFlags`; `bennu-intel` copies it across the seam boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClassFlags {
    pub is_interface: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    pub is_enum: bool,
    pub is_annotation: bool,
    pub is_record: bool,
    pub is_sealed: bool,
    /// A top-level type that is not `public`: usable only from its own package. `false` for a nested
    /// type, for a library the index could not read this from, and for an index persisted before the
    /// field existed — never "package-private" by default.
    #[serde(default)]
    pub is_package_private: bool,
    /// Whether this type has members that exist at compile time but are NOT in this list — so
    /// "no such member" cannot be concluded from its absence here.
    ///
    /// Two Lombok shapes set it, and both are cases where the generated members depend on a type
    /// this index cannot read while it is being built: `@Delegate` on a field copies every public
    /// method of the field's type onto the owner, and a `@SuperBuilder` builder carries the setters
    /// of its parent's builder. Reporting the difference would be reporting correct code — and
    /// modelling half of it is worse than modelling none, because the half that IS modelled makes
    /// the rest look deliberate.
    ///
    /// Consulted by every check that concludes a member does not exist. `#[serde(default)]` so an
    /// index persisted before this field still loads (as `false` — the honest default for a type
    /// that was written before anything could set it).
    #[serde(default)]
    pub has_hidden_members: bool,
}

/// The resolved members of a class, plus its supertype links so the walk can pick up
/// inherited members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassMembers {
    /// The superclass **as written**, if any (`java/lang/Object` for most).
    ///
    /// A `TypeRef` and not a name, because the type ARGUMENTS on the extends clause are the only
    /// record of how a subtype binds its supertype's variables. `NumberRange<N> extends Range<N>`
    /// stored as `"…/Range"` loses the one fact that lets `Range<T>.fit` answer `Double` for a
    /// `DoubleRange`: with the name alone the walk arrives at `Range` knowing it has a `T` and not
    /// knowing what `T` is, so every inherited generic member comes back unresolved.
    pub superclass: Option<TypeRef>,
    /// The directly-implemented interfaces, as written — `implements Comparator<Order>` keeps its
    /// `Order` for the same reason the superclass keeps its arguments.
    pub interfaces: Vec<TypeRef>,
    pub methods: Vec<Member>,
    pub fields: Vec<Member>,
    /// Class-level access flags. `#[serde(default)]` so a pre-existing persisted index still loads.
    #[serde(default)]
    pub flags: ClassFlags,
    /// The class's declared generic type-parameter NAMES, in order (`Map<K,V>` → `["K","V"]`,
    /// `Pair<L,R>` → `["L","R"]`). From the source `<…>` clause (project types) or the bytecode class
    /// `Signature` (library types). Empty for a non-generic / unknown class. Lets the inference walk
    /// substitute a method's type-variable return (`R`) with the receiver's actual type argument by
    /// POSITION — exact, not by naming convention. `#[serde(default)]` so an older index still loads.
    #[serde(default)]
    pub type_params: Vec<String>,
}

/// The resolver the inference walk consumes. Provided by the caller — in the real
/// build, backed by `bennu-classpath` (JDK + jars) plus the project source index.
pub trait TypeResolver {
    /// Members of a class by binary name (`java/util/ArrayList`). `None` when the
    /// class isn't on the resolvable classpath (a normal, non-fatal state).
    ///
    /// Returns an `Arc` so a memoizing resolver can hand back a shared handle on a cache
    /// hit — the whole-project reference walk asks for the same hot types (services, DTOs)
    /// tens of thousands of times, and deep-cloning their member lists on each hit is the
    /// dominant cost of the walk; an `Arc` clone is a refcount bump.
    fn members_of(&self, binary_name: &str) -> Option<Arc<ClassMembers>>;

    /// The annotations written on the TYPE `binary_name` itself — `@Repeatable` / `@Target` /
    /// `@Retention` on an annotation type, `@Entity` on a JPA class.
    ///
    /// Kept OUT of [`ClassMembers`] on purpose. That struct is memoized for every class the resolver
    /// touches, and most of them are never asked this; carrying the metadata there would grow the
    /// cache for every consumer to serve a handful of call sites.
    ///
    /// The default is empty, which every resolver that cannot answer inherits. So empty means
    /// **"none, or not read"** — a caller concluding something from an absence has to treat it as
    /// unknown and stay silent, exactly as it would for an unresolved type.
    fn class_annotations(&self, _binary_name: &str) -> Vec<crate::symbols::Annotation> {
        Vec::new()
    }

    /// The types declared DIRECTLY inside `binary_name`, as binary names (`p/Outer/Inner`).
    ///
    /// A nested type is a member of its outer, reachable as `Outer.Inner` with no import — so
    /// anything that lists what `Outer.` offers has to ask for these as well as for its fields and
    /// methods. Completion did not, and a project's own `Outer.Inner` could not be completed at all.
    ///
    /// The default is empty, and — like [`Self::class_annotations`] — empty means **"none, or not
    /// read"**. A caller must not conclude from it that a type declares none.
    fn nested_types(&self, _binary_name: &str) -> Vec<String> {
        Vec::new()
    }

    /// The value of the compile-time constant field `field` declared by `owner`, as a Java literal
    /// (`42`, `30000L`, `"utf-8"`) — what a hover card shows beside a constant.
    ///
    /// Answered from a **library** class file's `ConstantValue` attribute; a project field's value is
    /// its initializer, which the caller reads from the source it already holds. Kept out of
    /// [`ClassMembers`] for the reason [`Self::class_annotations`] is: asked once per hover, it has no
    /// business in a struct memoized for every class. Default `None` — "not known".
    fn constant_value(&self, _owner: &str, _field: &str) -> Option<String> {
        None
    }

    /// Per constant of a **library** enum, the strings it is built with (`A("Alpha", "FS11")`), read off its class file
    /// — what lets a command find a constant by the code it carries. A project enum's come from its source. Default
    /// empty — "not known".
    fn enum_values(&self, _owner: &str) -> Vec<(String, Vec<String>)> {
        Vec::new()
    }

    /// Whether any type lives in `package` (slash form, `java/util`) or in a package below it.
    ///
    /// `Some(false)` is a definitive "nothing is there" — `import com.nowhere.*;` and
    /// `com.nowhere.Thing` are then javac's `package … does not exist`. `None` means the resolver
    /// cannot enumerate what it holds, and a caller must stay silent. A package that only has
    /// subpackages answers `Some(true)`: saying it exists is the direction that cannot invent an
    /// error.
    ///
    /// The answer covers what THIS resolver can see. Whether that is the whole classpath is the
    /// caller's question (`classpath_complete`), exactly as it is for an unresolved import.
    fn package_exists(&self, _package: &str) -> Option<bool> {
        None
    }

    /// Resolve a simple type name (`ArrayList`) to a binary name, using the file's
    /// imports for disambiguation. `None` when unresolvable.
    fn resolve_simple_name(&self, name: &str, imports: &[crate::symbols::Import])
        -> Option<String>;

    /// Whether `binary_name` names a type declared in the PROJECT'S OWN sources (not the JDK and not
    /// a dependency jar). Defaults to `true` — a resolver that can't tell provenance (a test mock)
    /// treats every type as project. The real index overrides it. Used by accessibility checks
    /// (`visibility`) to police member visibility ONLY on the user's own code: a library type's true
    /// accessibility (compiler-generated accessors, split-package legacy frameworks, module rules) is
    /// as unmodellable from bytecode as the JDK's, so a package-private-looking dependency member is
    /// routinely reachable in ways an AST + member index can't see — flagging it would be a false
    /// positive. (Dependency indexing newly surfaced these; before it, such types didn't resolve.)
    fn is_project_type(&self, _binary_name: &str) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_signature(raw: &str) -> Member {
        Member::method("m", TypeRef::simple("void"), Vec::new()).sig(raw)
    }

    #[test]
    fn a_class_file_signature_names_the_methods_own_type_parameters() {
        assert_eq!(with_signature("<T:Ljava/lang/Object;>([TT;)[TT;").method_type_params(), ["T"]);
        assert_eq!(
            with_signature("<K::Ljava/lang/Comparable<-TK;>;V:Ljava/lang/Object;>(TK;TV;)V").method_type_params(),
            ["K", "V"]
        );
        assert!(with_signature("(Ljava/lang/Object;)Z").method_type_params().is_empty());
    }

    #[test]
    fn a_source_rendering_names_them_too() {
        assert_eq!(with_signature("<T> T[] toArray(T[] a)").method_type_params(), ["T"]);
        let bounded = with_signature("<T extends ParserXml<X, Z>, X, Z> Z parse(Class<T> p, X in)");
        assert_eq!(bounded.method_type_param_bound("T").as_deref(), Some("ParserXml<X, Z>"));
        assert_eq!(bounded.method_type_param_bound("X"), None);
        assert_eq!(with_signature("<T extends A & B> T pick()").method_type_param_bound("T").as_deref(), Some("A"));
        assert_eq!(
            with_signature("<R extends Comparable<R>, S> R pick(S s)").method_type_params(),
            ["R", "S"]
        );
        assert!(with_signature("boolean add(E e)").method_type_params().is_empty());
    }
}
