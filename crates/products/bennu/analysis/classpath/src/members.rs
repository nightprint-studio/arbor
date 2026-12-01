//! The **shared-seam** member index: [`TypeRef`] / [`Member`] / [`ClassMembers`] /
//! [`MemberIndex`], decoded from a `.class` byte slice.
//!
//! This is the structured (non-rendering) view that `bennu-java` and `bennu-intel`
//! consume — the counterpart to [`crate::meta`]'s human-readable [`ClassMeta`]
//! (`crate::meta::ClassMeta`). Where `meta` renders each member to a Java-like
//! string for display, this module keeps types **structured**: every return type,
//! field type and parameter is a [`TypeRef`] that carries generics (seam caveat C2 —
//! generics carry-through), so `List<Foo>.iterator()` resolves to `Iterator<Foo>`
//! once the caller substitutes `E := Foo`. Type variables (`TE;`) surface as a
//! [`TypeRef`] whose `binary_name` is the variable's name (`"E"`), which is exactly
//! what the substitution step keys on.
//!
//! Decoding path: `cafebabe::parse_class` → for each member, decode the generic
//! `Signature` attribute via [`crate::sig`] into a [`TypeRef`]; when a member has no
//! `Signature` attribute (non-generic), fall back to the erased descriptor.

use cafebabe::attributes::{AttributeData, AttributeInfo};
use cafebabe::descriptors::{FieldDescriptor, FieldType, ReturnDescriptor};
use cafebabe::{parse_class, ClassFile, FieldInfo, MethodInfo};
use serde::{Deserialize, Serialize};

use crate::sig::{ClassType, TypeArg, TypeSig};

/// A reference to a type, carrying its generic arguments.
///
/// `binary_name` is the internal/binary name with **slashes** (`java/util/List`),
/// so it can be fed straight back into [`MemberIndex::members_of`]. Three shapes the
/// seam relies on:
///
/// - **Class**: `binary_name` is the slash form (`java/util/List`), `type_args` its
///   applied arguments.
/// - **Type variable**: `binary_name` is the bare variable name (`"E"`, `"T"`,
///   `"K"`), `type_args` empty. The consumer substitutes it against the receiver's
///   type arguments (generics carry-through).
/// - **Primitive / void / array**: `binary_name` is a readable token (`"int"`,
///   `"void"`, `"java/util/List[]"`); these are terminal (no members to resolve).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeRef {
    /// Binary name with slashes (`java/util/List`), a type-variable name (`E`), or a
    /// primitive/void token — the ELEMENT type, never carrying brackets. See [`TypeRef::dims`].
    pub binary_name: String,
    /// Applied type arguments, in order. Empty when raw or non-generic.
    pub type_args: Vec<TypeRef>,
    /// Array depth: `0` for `String`, `1` for `String[]`.
    ///
    /// The descriptor always knew this and it used to be spelled into `binary_name`, which made the
    /// name unusable as a lookup key and produced `import java.net.URL[];` wherever a type was
    /// written back into source. `#[serde(default)]` so an index written before this still loads.
    #[serde(default)]
    pub dims: u8,
    /// Whether this stands in for a **captured wildcard** — a `?`, `? extends X` or `? super X`
    /// that [`type_arg_to_ref`] collapsed onto its bound.
    ///
    /// The collapse is what member resolution needs and it stays; the bit is for the other
    /// direction. `Class<? extends Annotation>` decodes to `Class<Annotation>`, which reads members
    /// correctly and cannot be WRITTEN back — the compiler has a capture there, and a capture has
    /// no name. `#[serde(default)]` so an index written before this still loads.
    #[serde(default)]
    pub wildcard: bool,
    /// A `? super X` wildcard; the bound stays in `binary_name`. `#[serde(default)]` for old indexes.
    #[serde(default)]
    pub super_bound: bool,
}

impl TypeRef {
    /// A plain (non-generic, non-array) reference to `binary_name`.
    pub fn plain(binary_name: impl Into<String>) -> Self {
        Self { binary_name: binary_name.into(), type_args: Vec::new(), dims: 0, wildcard: false, super_bound: false }
    }

    /// The same reference, marked as standing in for a captured wildcard.
    pub fn captured(mut self) -> Self {
        self.wildcard = true;
        self
    }

    /// The same reference, `dims` levels of array deep.
    pub fn arrayed(mut self, dims: u8) -> Self {
        self.dims = dims;
        self
    }

    /// Whether this refers to an array.
    ///
    /// One predicate, because a dozen checks used to ask it each in its own words and they did not
    /// agree once the answer moved. The `[]` fallback is for an index PERSISTED before `dims`
    /// existed: `#[serde(default)]` gives those records `dims: 0` while their names still carry the
    /// brackets, and a stale cache must not silently turn every varargs call into an arity error.
    pub fn is_array(&self) -> bool {
        self.dims > 0 || self.binary_name.ends_with("[]")
    }
}

/// Whether a [`Member`] is a method or a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberKind {
    Method,
    Field,
}

/// Java member visibility, decoded from the access flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    Public,
    Protected,
    /// No explicit modifier — package-private.
    Package,
    Private,
}

/// One resolved method or field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The member's simple name (`iterator`, `size`, `MAX_VALUE`).
    pub name: String,
    pub kind: MemberKind,
    /// Return type (methods) or field type (fields). Void methods → [`TypeRef`] with
    /// `binary_name == "void"`.
    pub return_type: TypeRef,
    /// Parameter types, in order. Always empty for fields.
    pub params: Vec<TypeRef>,
    pub is_static: bool,
    /// `ACC_ABSTRACT` — an abstract method (no body). Always `false` for fields. Lets a consumer
    /// tell which supertype methods a concrete class must implement.
    #[serde(default)]
    pub is_abstract: bool,
    /// An interface `default` method (a concrete instance method declared in an interface). `false`
    /// for everything else. Distinguishes a satisfied interface method from an abstract one.
    #[serde(default)]
    pub is_default: bool,
    /// `ACC_FINAL` — a `final` method (can't be overridden) or `final` field (can't be reassigned).
    /// Lets a consumer flag an illegal override / reassignment.
    #[serde(default)]
    pub is_final: bool,
    pub visibility: Visibility,
    /// The raw source string this member was decoded from: the generic `Signature`
    /// attribute when present, else the erased JVM descriptor. Kept verbatim so a
    /// consumer can render a precise detail line or re-decode if needed.
    pub raw_signature: String,
    /// The checked exceptions this method declares it `throws` — binary names with slashes
    /// (`java/io/IOException`). From the `Exceptions` attribute, EXCEPT that a type-variable throws
    /// (`<X extends Throwable> … throws X`, encoded in the generic `Signature`) is dropped — its actual
    /// thrown type is bound by the caller and may be unchecked (see [`signature_throws`]). Empty for
    /// fields and for a method with no `throws` clause. Lets a consumer flag an unhandled/undeclared
    /// checked exception at a call site. `#[serde(default)]` so an index persisted before this field
    /// existed still deserializes (empty).
    #[serde(default)]
    pub throws: Vec<String>,
}

/// Class-level access flags a checker needs (extend-final / extend-record / implement-abstract),
/// decoded from `ClassAccessFlags` + the `Record`/`PermittedSubclasses` attributes. A single struct
/// so [`ClassMembers`] grows by one field, not six.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClassFlags {
    pub is_interface: bool,
    pub is_abstract: bool,
    pub is_final: bool,
    pub is_enum: bool,
    pub is_annotation: bool,
    /// A `record` (has a `Record` attribute — records are implicitly final and un-extendable).
    pub is_record: bool,
    /// A `sealed` class/interface (has a `PermittedSubclasses` attribute).
    pub is_sealed: bool,
    /// A top-level type without `ACC_PUBLIC`: usable only from its own package. `false` for a nested
    /// type (its class-file flags do not say what its declaration did) and for an index persisted
    /// before the field existed.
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

/// A class's resolvable surface: its supertypes (for inherited-member walking) and
/// its declared members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassMembers {
    /// The superclass **as declared**, or `None` for `java/lang/Object` / an interface without an
    /// explicit superclass in the file.
    ///
    /// A [`TypeRef`] rather than a name so `AbstractList<E> extends AbstractCollection<E>` keeps its
    /// `E`: the arguments on the extends clause are the only record of how a subtype binds its
    /// supertype's variables, and without them a member inherited from a generic base comes back as
    /// an unresolved variable. Decoded from the class `Signature` attribute where there is one; a
    /// class compiled without it falls back to the erased constant-pool entry, which is a raw
    /// supertype and honest about being one.
    pub superclass: Option<TypeRef>,
    /// Directly-implemented interfaces, as declared — `implements Comparator<Order>` keeps its
    /// `Order`, for the same reason the superclass keeps its arguments.
    pub interfaces: Vec<TypeRef>,
    pub methods: Vec<Member>,
    pub fields: Vec<Member>,
    /// Class-level access flags (interface / abstract / final / record / sealed / …). `#[serde(default)]`
    /// so an index persisted before this field existed still deserializes (flags all `false`).
    #[serde(default)]
    pub flags: ClassFlags,
    /// The class's declared generic type-parameter NAMES, in order (`Map<K,V>` → `["K","V"]`,
    /// `Pair<L,R>` → `["L","R"]`), decoded from the class `Signature` attribute. Empty for a
    /// non-generic class (or one whose signature we couldn't decode). Lets a consumer map a method's
    /// type-variable return (`R`) to the receiver's actual type argument by POSITION, exactly instead
    /// of by naming convention. `#[serde(default)]` so a pre-existing persisted index still loads.
    #[serde(default)]
    pub type_params: Vec<String>,
}

// ── How much a decoded class holds ──────────────────────────────────────────────
//
// For the process monitor's per-backend breakdown. **Estimates**: they add up what each string and
// vector has allocated (`capacity`, not `len` — a vector that grew and shrank still holds its high
// water mark), and the allocator's own rounding is not counted. The struct itself is counted by
// whoever holds it, so each estimate is the heap a value owns *beyond* its own `size_of`.

impl TypeRef {
    /// Heap bytes this type reference owns, recursively through its type arguments.
    pub fn heap_estimate(&self) -> usize {
        self.binary_name.capacity()
            + self.type_args.capacity() * std::mem::size_of::<TypeRef>()
            + self.type_args.iter().map(TypeRef::heap_estimate).sum::<usize>()
    }
}

impl Member {
    /// Heap bytes this member owns: its name, its types, its raw signature, its `throws` list.
    pub fn heap_estimate(&self) -> usize {
        self.name.capacity()
            + self.return_type.heap_estimate()
            + self.params.capacity() * std::mem::size_of::<TypeRef>()
            + self.params.iter().map(TypeRef::heap_estimate).sum::<usize>()
            + self.raw_signature.capacity()
            + self.throws.capacity() * std::mem::size_of::<String>()
            + self.throws.iter().map(String::capacity).sum::<usize>()
    }
}

impl ClassMembers {
    /// Heap bytes this class's decoded surface owns — supertypes, every member, type parameters.
    pub fn heap_estimate(&self) -> usize {
        let members = |list: &Vec<Member>| {
            list.capacity() * std::mem::size_of::<Member>()
                + list.iter().map(Member::heap_estimate).sum::<usize>()
        };
        self.superclass.as_ref().map_or(0, TypeRef::heap_estimate)
            + self.interfaces.capacity() * std::mem::size_of::<TypeRef>()
            + self.interfaces.iter().map(TypeRef::heap_estimate).sum::<usize>()
            + members(&self.methods)
            + members(&self.fields)
            + self.type_params.capacity() * std::mem::size_of::<String>()
            + self.type_params.iter().map(String::capacity).sum::<usize>()
    }
}

/// Look up a class's [`ClassMembers`] by binary name (`java/util/ArrayList`).
pub trait MemberIndex {
    /// The member index for `binary_name`, or `None` when the class is not resolvable
    /// (absent from every source). Never errors on a missing class — that is a
    /// normal, non-fatal state (docs §8).
    fn members_of(&self, binary_name: &str) -> Option<ClassMembers>;

    /// The annotations written on the TYPE itself — `@Repeatable` / `@Target` / `@Retention` on an
    /// annotation type, `@Entity` on a JPA class.
    ///
    /// A SEPARATE lookup rather than a field on [`ClassMembers`], and deliberately so: that struct is
    /// memoized for every class the resolver touches, while this is asked about the handful of types
    /// a check actually names. Default `None` — an index with no class source cannot answer, and
    /// `None` must be read as "not known", never as "has none".
    fn class_annotations(&self, _binary_name: &str) -> Option<crate::annotations::ClassAnnotations> {
        None
    }

    /// Whether any class lives in `package` (slash form) or below it. `None` when this index cannot
    /// enumerate its classes — which must be read as "not known", never as "no such package".
    fn package_exists(&self, _package: &str) -> Option<bool> {
        None
    }

    /// The value of the compile-time constant field `field` of `binary_name`, as a Java literal
    /// (`42`, `30000L`, `"utf-8"`) — see [`crate::constants`]. A separate lookup for the same reason
    /// as [`Self::class_annotations`]. Default `None`: "not known", never "not a constant".
    fn constant_value(&self, _binary_name: &str, _field: &str) -> Option<String> {
        None
    }

    /// Per constant of the enum `binary_name`, the strings it is built with (`A("Alpha", "FS11")`) — see
    /// [`crate::enum_values`]. Default empty: "not known".
    fn enum_values(&self, _binary_name: &str) -> Vec<(String, Vec<String>)> {
        Vec::new()
    }

    /// Whether lookups are narrowed to the dependencies of the module being resolved in right now
    /// (see `bennu_query`'s module scope). Default `false`: an index that does not scope by module.
    fn module_scoped(&self) -> bool {
        false
    }

    /// The dependency jar, by position, that answers for `binary_name` when **no** module is in
    /// scope — the copy a caller memoizing an unscoped answer would have read. `None` for a class
    /// every module sees (the JDK's, a project's, or anything when the index does not scope).
    fn gating_jar(&self, _binary_name: &str) -> Option<usize> {
        None
    }

    /// Whether the module being resolved in sees dependency jar `jar` (a [`Self::gating_jar`]).
    fn sees_jar(&self, _jar: usize) -> bool {
        true
    }
}

/// Adapt any [`ClassSource`](crate::source::ClassSource) into a [`MemberIndex`]: the
/// bridge from [`resolve_jdk_classpath`](crate::jdk::resolve_jdk_classpath) (which
/// yields a `ClassSource`) to the seam trait that `bennu-java`/`bennu-intel`
/// consume. A malformed class or an I/O error resolves to `None` (absent), keeping
/// `members_of` total.
pub struct SourceMemberIndex<S: crate::source::ClassSource> {
    source: S,
    /// Every package the source holds a class in, plus each of their parents — built on the first
    /// [`MemberIndex::package_exists`] question, because enumerating a JVM image costs a walk of
    /// every resource in it and most sessions never ask.
    packages: std::sync::OnceLock<std::collections::HashSet<String>>,
}

impl<S: crate::source::ClassSource> SourceMemberIndex<S> {
    pub fn new(source: S) -> Self {
        Self { source, packages: std::sync::OnceLock::new() }
    }

    /// The wrapped source (e.g. to add more probe modules or chain further).
    pub fn source(&self) -> &S {
        &self.source
    }

    /// The archive `binary_name` came out of — see [`ClassSource::origin`].
    pub fn origin(&self, binary_name: &str) -> Option<std::path::PathBuf> {
        self.source.origin(binary_name)
    }
}

impl<S: crate::source::ClassSource> MemberIndex for SourceMemberIndex<S> {
    fn class_annotations(&self, binary_name: &str) -> Option<crate::annotations::ClassAnnotations> {
        crate::annotations::class_annotations_of(&self.source, binary_name)
    }

    fn constant_value(&self, binary_name: &str, field: &str) -> Option<String> {
        crate::constants::field_constant_of(&self.source, binary_name, field)
    }

    fn enum_values(&self, binary_name: &str) -> Vec<(String, Vec<String>)> {
        crate::enum_values::enum_constant_strings_of(&self.source, binary_name)
    }

    fn members_of(&self, binary_name: &str) -> Option<ClassMembers> {
        match self.source.class_bytes(binary_name) {
            Ok(Some(bytes)) => parse_class_members(&bytes).ok(),
            _ => None,
        }
    }

    fn package_exists(&self, package: &str) -> Option<bool> {
        let packages = self.packages.get_or_init(|| packages_of(self.source.class_names()));
        // A source that lists nothing cannot tell an empty package from one it never enumerated.
        if packages.is_empty() {
            return None;
        }
        Some(packages.contains(package.trim_matches('/')))
    }
}

/// Every package a list of binary class names occupies, and every ancestor of those packages —
/// `java/util/List` puts both `java/util` and `java` in the set.
fn packages_of(class_names: Vec<String>) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for name in class_names {
        let mut package = name.as_str();
        while let Some((parent, _)) = package.rsplit_once('/') {
            if !out.insert(parent.to_string()) {
                break; // its ancestors went in with it the first time
            }
            package = parent;
        }
    }
    out
}

// A boxed `ClassSource` is itself a `ClassSource`, so `SourceMemberIndex<Box<dyn
// ClassSource>>` works directly over the output of `resolve_jdk_classpath`.
impl crate::source::ClassSource for Box<dyn crate::source::ClassSource> {
    fn class_bytes(&self, binary_name: &str) -> Result<Option<Vec<u8>>, String> {
        (**self).class_bytes(binary_name)
    }
    fn class_names(&self) -> Vec<String> {
        (**self).class_names()
    }
    // ⚠️ EVERY method of the trait has to be forwarded here, and a defaulted one is the trap:
    // leaving `origin` out compiles, because the trait supplies a default — so the box silently
    // answers `None` instead of asking what it wraps, and the whole chain behind it goes quiet
    // with nothing to read. The dependency tier is reached through exactly one of these boxes.
    fn origin(&self, binary_name: &str) -> Option<std::path::PathBuf> {
        (**self).origin(binary_name)
    }
}

// ── decode: cafebabe ClassFile → ClassMembers ────────────────────────────────

/// Decode a `.class` byte slice into the seam [`ClassMembers`]. Errors (readably,
/// never panics) only on malformed bytecode — a missing/corrupt class is a normal,
/// non-fatal state per docs §8.
pub fn parse_class_members(bytes: &[u8]) -> Result<ClassMembers, String> {
    let parsed: ClassFile =
        parse_class(bytes).map_err(|e| format!("cafebabe parse failed: {e}"))?;

    let flags = decode_class_flags(&parsed);
    // A bridge (or any synthetic method) is the compiler's own plumbing: javac emits one next to a
    // covariant override (`sortBy(Sort)` returning the supertype's type) so that old callers still
    // link. Source never names it, and keeping it makes the member list answer a call with the
    // SUPERTYPE's return type — `query.sortBy(s)` read as `FluentQuery` instead of
    // `FetchableFluentQuery`.
    let methods = parsed
        .methods
        .iter()
        .filter(|m| !m.access_flags.contains(cafebabe::MethodAccessFlags::SYNTHETIC))
        .map(|m| decode_method(m, flags.is_interface))
        .collect();
    let fields = parsed.fields.iter().map(decode_field).collect();
    // The class-level generic signature carries the declared type-parameter names (`<K,V>`) AND the
    // supertypes with their arguments (`extends AbstractList<E>`). Both come from the same decode:
    // reading the parameters here and the supertypes from the erased constant pool would record a
    // class that declares an `E` and inherits from something that has forgotten it.
    let sig = signature_attr(&parsed.attributes).and_then(|raw| crate::sig::parse_class(raw).ok());
    let type_params = sig
        .as_ref()
        .map(|cs| cs.type_params.iter().map(|tp| tp.name.clone()).collect())
        .unwrap_or_default();
    // `java/lang/Object` (and an interface, whose super is implicitly Object) may have no
    // super_class entry; carry `None` so the inherited-walk terminates.
    //
    // The signature's `superclass` is `Object` for an interface too, so the constant-pool entry
    // stays the authority on WHETHER there is one — the signature only says what it looks like.
    let (superclass, interfaces) = match &sig {
        Some(cs) => (
            parsed.super_class.as_ref().map(|_| type_ref_from_sig(&cs.superclass)),
            cs.interfaces.iter().map(type_ref_from_sig).collect(),
        ),
        // Compiled without a generic signature: the erased names are all there is, and a raw
        // supertype is the truthful reading of them.
        None => (
            parsed.super_class.as_ref().map(|c| TypeRef::plain(c.to_string())),
            parsed.interfaces.iter().map(|i| TypeRef::plain(i.to_string())).collect(),
        ),
    };

    Ok(ClassMembers { superclass, interfaces, methods, fields, flags, type_params })
}

/// Just the class-level flags — what kind of type this is — without decoding a single member.
///
/// [`parse_class_members`] allocates a `Member` per method and per field, which is the right cost
/// when the members are the answer and pure waste when the question is only "is this an interface".
/// The library-class navigator asks that of a few hundred classes per keystroke, so it gets its own
/// entry point rather than paying for a member list it throws away.
pub fn parse_class_flags(bytes: &[u8]) -> Result<ClassFlags, String> {
    let parsed: ClassFile =
        parse_class(bytes).map_err(|e| format!("cafebabe parse failed: {e}"))?;
    Ok(decode_class_flags(&parsed))
}

/// Decode the class-level flags a checker needs. `record`/`sealed` come from attributes (there is no
/// `ACC_RECORD`); the rest are access-flag bits.
fn decode_class_flags(parsed: &ClassFile) -> ClassFlags {
    use cafebabe::ClassAccessFlags as F;
    let af = parsed.access_flags;
    let is_record = parsed.attributes.iter().any(|a| matches!(a.data, AttributeData::Record(_)));
    let is_sealed =
        parsed.attributes.iter().any(|a| matches!(a.data, AttributeData::PermittedSubclasses(_)));
    ClassFlags {
        is_interface: af.contains(F::INTERFACE),
        is_abstract: af.contains(F::ABSTRACT),
        is_final: af.contains(F::FINAL),
        is_enum: af.contains(F::ENUM),
        is_annotation: af.contains(F::ANNOTATION),
        is_record,
        is_sealed,
        is_package_private: !af.contains(F::PUBLIC) && !parsed.this_class.contains('$'),
        // A class file lists everything it has: whatever generated it, the members are all there.
        has_hidden_members: false,
    }
}

/// Pull the raw `Signature` attribute string out of a cafebabe attribute list.
/// (`AttributeInfo` carries its own lifetime, so elision can't infer the borrow —
/// the explicit `'a` is required.)
fn signature_attr<'a>(attrs: &'a [AttributeInfo]) -> Option<&'a str> {
    attrs.iter().find_map(|a| match &a.data {
        AttributeData::Signature(s) => Some(s.as_ref()),
        _ => None,
    })
}

/// Whether a method carries an `AnnotationDefault` attribute — i.e. it is an annotation-type
/// element with a `default` clause, so a use site need not give it a value.
fn has_annotation_default(attrs: &[AttributeInfo]) -> bool {
    attrs
        .iter()
        .any(|a| matches!(a.data, AttributeData::AnnotationDefault(_)))
}

/// The declared checked exceptions from a method's `Exceptions` attribute — binary/internal names
/// with slashes (`java/io/IOException`), or empty when the attribute is absent (no `throws` clause).
fn exceptions_attr(attrs: &[AttributeInfo]) -> Vec<String> {
    attrs
        .iter()
        .find_map(|a| match &a.data {
            AttributeData::Exceptions(list) => Some(list.iter().map(|c| c.to_string()).collect()),
            _ => None,
        })
        .unwrap_or_default()
}

fn method_visibility(flags: cafebabe::MethodAccessFlags) -> Visibility {
    if flags.contains(cafebabe::MethodAccessFlags::PUBLIC) {
        Visibility::Public
    } else if flags.contains(cafebabe::MethodAccessFlags::PROTECTED) {
        Visibility::Protected
    } else if flags.contains(cafebabe::MethodAccessFlags::PRIVATE) {
        Visibility::Private
    } else {
        Visibility::Package
    }
}

fn field_visibility(flags: cafebabe::FieldAccessFlags) -> Visibility {
    if flags.contains(cafebabe::FieldAccessFlags::PUBLIC) {
        Visibility::Public
    } else if flags.contains(cafebabe::FieldAccessFlags::PROTECTED) {
        Visibility::Protected
    } else if flags.contains(cafebabe::FieldAccessFlags::PRIVATE) {
        Visibility::Private
    } else {
        Visibility::Package
    }
}

/// The declared checked exceptions for a method whose generic `Signature` is present. The JVM only
/// encodes a `throws` clause in the Signature when at least one thrown type is a **type variable** or
/// a parameterized type (JVMS §4.7.9.1); a plain non-generic `throws` lives ONLY in the `Exceptions`
/// attribute. So:
///   * `ms.throws` empty → the throws clause (if any) is non-generic → use the erased `Exceptions`
///     list verbatim (`Thread.sleep() throws InterruptedException` is kept);
///   * `ms.throws` non-empty → keep only the CONCRETE class throws and DROP every type-variable one
///     (`<X extends Throwable> T orElseThrow(Supplier<? extends X>) throws X`, as `Optional`): a
///     type-variable throws is bound to whatever the CALLER supplies — often an *unchecked* exception
///     (`orElseThrow(() -> new SomeRuntimeException())`) — so we can't soundly assert it's a checked
///     exception. Dropping it yields at worst a false negative; keeping it (as the erased `Throwable`)
///     produced the false "unhandled checked exception" this fixes. A concrete `throws IOException`
///     alongside a type-variable one is still kept.
fn signature_throws(ms: &crate::sig::MethodSig, erased: &[String]) -> Vec<String> {
    if ms.throws.is_empty() {
        return erased.to_vec();
    }
    ms.throws
        .iter()
        .filter(|t| !matches!(t, crate::sig::TypeSig::TypeVar(_)))
        .map(|t| type_ref_from_sig(t).binary_name)
        .collect()
}

fn decode_method(m: &MethodInfo, class_is_interface: bool) -> Member {
    use cafebabe::MethodAccessFlags as MF;
    let is_static = m.access_flags.contains(MF::STATIC);
    let is_abstract = m.access_flags.contains(MF::ABSTRACT);
    let is_final = m.access_flags.contains(MF::FINAL);
    let visibility = method_visibility(m.access_flags);
    // A concrete instance method inside an interface is a `default` method (JLS §9.4). `<clinit>`
    // (the static initialiser) is neither, but it's static so already excluded.
    //
    // An annotation-type element with a `default` clause sets the SAME bit, and the two readings
    // cannot collide: an element is always abstract, so it never satisfies the interface arm. Both
    // say the one thing every consumer asks — *the user of this type need not supply it* — which
    // is why this is one flag and not two.
    let is_default =
        (class_is_interface && !is_abstract && !is_static) || has_annotation_default(&m.attributes);
    // Declared checked exceptions (`Exceptions` attribute) — independent of the Signature/erased path.
    let throws = exceptions_attr(&m.attributes);

    // Prefer the generic Signature; fall back to the erased descriptor.
    if let Some(raw) = signature_attr(&m.attributes) {
        if let Ok(ms) = crate::sig::parse_method(raw) {
            return Member {
                name: m.name.to_string(),
                kind: MemberKind::Method,
                return_type: type_ref_from_sig(&ms.result),
                params: ms.params.iter().map(type_ref_from_sig).collect(),
                is_static,
                is_abstract,
                is_default,
                is_final,
                visibility,
                raw_signature: raw.to_string(),
                throws: signature_throws(&ms, &throws),
            };
        }
    }
    // Erased fallback: build TypeRefs from the plain descriptor.
    let (return_type, params, raw) = erased_method(m);
    Member {
        name: m.name.to_string(),
        kind: MemberKind::Method,
        return_type,
        params,
        is_static,
        is_abstract,
        is_default,
        is_final,
        visibility,
        raw_signature: raw,
        throws,
    }
}

fn decode_field(f: &FieldInfo) -> Member {
    let is_static = f.access_flags.contains(cafebabe::FieldAccessFlags::STATIC);
    let is_final = f.access_flags.contains(cafebabe::FieldAccessFlags::FINAL);
    let visibility = field_visibility(f.access_flags);

    if let Some(raw) = signature_attr(&f.attributes) {
        if let Ok(ts) = crate::sig::parse_field(raw) {
            return Member {
                name: f.name.to_string(),
                kind: MemberKind::Field,
                return_type: type_ref_from_sig(&ts),
                params: Vec::new(),
                is_static,
                is_abstract: false,
                is_default: false,
                is_final,
                visibility,
                raw_signature: raw.to_string(),
                throws: Vec::new(),
            };
        }
    }
    let raw = f.descriptor.to_string();
    Member {
        name: f.name.to_string(),
        kind: MemberKind::Field,
        return_type: type_ref_from_descriptor(&f.descriptor),
        params: Vec::new(),
        is_static,
        is_abstract: false,
        is_default: false,
        is_final,
        visibility,
        raw_signature: raw,
        throws: Vec::new(),
    }
}

// ── TypeSig (generic) → TypeRef ──────────────────────────────────────────────

/// Convert a decoded generic [`TypeSig`](crate::sig::TypeSig) into a seam [`TypeRef`].
///
/// - Class types keep their binary name (with slashes restored) and recurse into
///   type arguments; wildcards (`?`, `? extends X`, `? super X`) collapse to their
///   bound (`X`) or to `java/lang/Object` when unbounded — Phase-1 completion needs
///   a concrete class to look members up on, not variance.
/// - Type variables become a bare-name [`TypeRef`] (`E`) for later substitution.
/// - Arrays keep the ELEMENT type and record their depth in [`TypeRef::dims`] (arrays expose only
///   `length` + `Object` methods; Phase 1 does not walk into them, and the element name is what a
///   member lookup and an import both need).
/// - Primitives/void become readable terminal tokens.
fn type_ref_from_sig(t: &TypeSig) -> TypeRef {
    match t {
        TypeSig::Base(c) => TypeRef::plain(base_name(*c)),
        TypeSig::Void => TypeRef::plain("void"),
        TypeSig::TypeVar(name) => TypeRef::plain(name.clone()),
        TypeSig::Array(inner) => {
            let element = type_ref_from_sig(inner);
            let depth = element.dims.saturating_add(1);
            element.arrayed(depth)
        }
        TypeSig::Class(ct) => class_type_to_ref(ct),
    }
}

fn class_type_to_ref(ct: &ClassType) -> TypeRef {
    // `sig` normalises the package separator to '.'; the seam wants slashes so the
    // name feeds straight back into `members_of`. Inner classes decoded via '.' in
    // the signature (rare) are joined with '$' (the binary form).
    let mut binary_name = ct.name.replace('.', "/");
    for (iname, _) in &ct.inners {
        binary_name.push('$');
        binary_name.push_str(iname);
    }
    // Type args: take the outermost application. Inner-class args are uncommon in
    // Phase-1 targets; if present we still surface the outer args, which is what the
    // element-type carry-through uses.
    let type_args = ct.args.iter().map(type_arg_to_ref).collect();
    TypeRef { binary_name, type_args, dims: 0, wildcard: false, super_bound: false }
}

fn type_arg_to_ref(a: &TypeArg) -> TypeRef {
    match a {
        TypeArg::Exact(t) => type_ref_from_sig(t),
        // A bounded wildcard collapses onto its bound, which is what a member lookup needs — and is
        // marked, because it is NOT what a declaration may be written with. See [`TypeRef::wildcard`].
        TypeArg::Extends(t) => type_ref_from_sig(t).captured(),
        TypeArg::Super(t) => {
            let mut bound = type_ref_from_sig(t).captured();
            bound.super_bound = true;
            bound
        }
        // Unbounded `?` has no usable element type; Object is the safe upper bound.
        TypeArg::Unbounded => TypeRef::plain("java/lang/Object").captured(),
    }
}

// ── FieldDescriptor (erased) → TypeRef ───────────────────────────────────────

fn type_ref_from_descriptor(d: &FieldDescriptor) -> TypeRef {
    // The depth goes in `dims`, never into the name. Everything that asks "is this an array" asks
    // `TypeRef::is_array`, which is the only place that knows.
    TypeRef::plain(field_type_name(&d.field_type)).arrayed(d.dimensions)
}

fn field_type_name(t: &FieldType) -> String {
    match t {
        FieldType::Byte => "byte".to_string(),
        FieldType::Char => "char".to_string(),
        FieldType::Double => "double".to_string(),
        FieldType::Float => "float".to_string(),
        FieldType::Integer => "int".to_string(),
        FieldType::Long => "long".to_string(),
        FieldType::Short => "short".to_string(),
        FieldType::Boolean => "boolean".to_string(),
        // ClassName Derefs to the binary (slash) name already.
        FieldType::Object(c) => c.to_string(),
    }
}

fn erased_method(m: &MethodInfo) -> (TypeRef, Vec<TypeRef>, String) {
    let ret = match &m.descriptor.return_type {
        ReturnDescriptor::Void => TypeRef::plain("void"),
        ReturnDescriptor::Return(d) => type_ref_from_descriptor(d),
    };
    let params = m.descriptor.parameters.iter().map(type_ref_from_descriptor).collect();
    let raw = m.descriptor.to_string();
    (ret, params, raw)
}

fn base_name(c: char) -> &'static str {
    match c {
        'B' => "byte",
        'C' => "char",
        'D' => "double",
        'F' => "float",
        'I' => "int",
        'J' => "long",
        'S' => "short",
        'Z' => "boolean",
        _ => "?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jdk::resolve_jdk_classpath;

    // ── Pure decode helpers (no JDK needed) ──────────────────────────────────

    #[test]
    fn typevar_becomes_bare_name_ref() {
        // `TE;` → TypeRef { binary_name: "E", type_args: [] }.
        let sig = crate::sig::parse_field("TE;").unwrap();
        let r = type_ref_from_sig(&sig);
        assert_eq!(r.binary_name, "E");
        assert!(r.type_args.is_empty());
    }

    #[test]
    fn class_type_restores_slashes_and_carries_args() {
        // `Ljava/util/Iterator<TE;>;` → java/util/Iterator<E>.
        let sig = crate::sig::parse_field("Ljava/util/Iterator<TE;>;").unwrap();
        let r = type_ref_from_sig(&sig);
        assert_eq!(r.binary_name, "java/util/Iterator");
        assert_eq!(r.type_args.len(), 1);
        assert_eq!(r.type_args[0].binary_name, "E");
    }

    #[test]
    fn unbounded_wildcard_collapses_to_object() {
        // `Ljava/lang/Class<*>;` → Class<Object>.
        let sig = crate::sig::parse_field("Ljava/lang/Class<*>;").unwrap();
        let r = type_ref_from_sig(&sig);
        assert_eq!(r.binary_name, "java/lang/Class");
        assert_eq!(r.type_args[0].binary_name, "java/lang/Object");
        // …and says it is standing in for a capture, which `Class<Object>` alone cannot express.
        assert!(r.type_args[0].wildcard);
        assert!(!r.wildcard, "the outer type is not itself a wildcard");
    }

    /// A BOUNDED wildcard is the case that reads as an ordinary type right up to the moment someone
    /// writes it down: `Class<? extends Annotation>` collapses onto `Annotation`, which is a real
    /// name, and `Class<Annotation> c = a.annotationType();` does not compile.
    #[test]
    fn a_bounded_wildcard_keeps_its_bound_and_is_marked() {
        for sig_text in [
            "Ljava/lang/Class<+Ljava/lang/annotation/Annotation;>;",
            "Ljava/lang/Class<-Ljava/lang/annotation/Annotation;>;",
        ] {
            let sig = crate::sig::parse_field(sig_text).unwrap();
            let r = type_ref_from_sig(&sig);
            assert_eq!(r.type_args[0].binary_name, "java/lang/annotation/Annotation", "{sig_text}");
            assert!(r.type_args[0].wildcard, "{sig_text}");
        }
        // An exact argument is not a wildcard and must stay writable.
        let sig = crate::sig::parse_field("Ljava/lang/Class<Ljava/lang/String;>;").unwrap();
        let r = type_ref_from_sig(&sig);
        assert!(!r.type_args[0].wildcard);
    }

    /// `[TT;` is `T[]`: the ELEMENT in the name, the depth beside it.
    ///
    /// The name used to read `T[]`, which made it useless as a lookup key and, once written back
    /// into source, produced imports that did not parse. The split is the contract now.
    /// `[TT;` is `T[]`: the ELEMENT in the name, the depth beside it, and `TypeRef::is_array` the
    /// only thing that reads it.
    #[test]
    fn an_array_keeps_its_element_name_and_records_its_depth() {
        let sig = crate::sig::parse_field("[TT;").unwrap();
        let r = type_ref_from_sig(&sig);
        assert_eq!(r.binary_name, "T");
        assert_eq!(r.dims, 1);
        assert!(r.type_args.is_empty());
    }

    /// …and it nests: `[[Ljava/lang/String;` is `String[][]`.
    #[test]
    fn a_two_dimensional_array_counts_both() {
        let sig = crate::sig::parse_field("[[Ljava/lang/String;").unwrap();
        let r = type_ref_from_sig(&sig);
        assert_eq!(r.binary_name, "java/lang/String");
        assert_eq!(r.dims, 2);
    }

    // ── JDK-backed integration (skip when the level isn't installed) ─────────

    fn method<'a>(cm: &'a ClassMembers, name: &str) -> Option<&'a Member> {
        cm.methods.iter().find(|m| m.name == name)
    }

    /// Assert the members-of shape shared by every JDK (structure, not container).
    fn assert_common_shape(idx: &dyn MemberIndex, label: &str) {
        // java/util/List: iterator() -> Iterator<E>, get(int) -> E.
        let list = idx.members_of("java/util/List").unwrap_or_else(|| panic!("{label}: List"));
        let it = method(&list, "iterator").unwrap();
        assert_eq!(it.return_type.binary_name, "java/util/Iterator", "{label}: List.iterator ret");
        assert_eq!(it.return_type.type_args[0].binary_name, "E", "{label}: List.iterator elem");
        assert_eq!(method(&list, "get").unwrap().return_type.binary_name, "E", "{label}: List.get");
        // The class-level generic signature yields the declared type-parameter name(s).
        assert_eq!(list.type_params, vec!["E".to_string()], "{label}: List<E> type_params");

        // java/util/ArrayList: superclass populated for inherited-member walking.
        let al =
            idx.members_of("java/util/ArrayList").unwrap_or_else(|| panic!("{label}: ArrayList"));
        let al_super = al.superclass.as_ref().unwrap_or_else(|| panic!("{label}: AL super"));
        assert_eq!(al_super.binary_name, "java/util/AbstractList", "{label}: AL super");
        // And the ARGUMENT it passes up. `ArrayList<E> extends AbstractList<E>` is where every
        // inherited generic member gets its binding from: recorded as the bare name, the walk
        // arrives at `AbstractList` knowing it declares an `E` and not knowing what `E` is, and
        // `list.get(0)` comes back as an unresolved variable instead of the element type.
        assert_eq!(
            al_super.type_args.iter().map(|a| a.binary_name.as_str()).collect::<Vec<_>>(),
            vec!["E"],
            "{label}: AL passes its E up to AbstractList"
        );
        let al_list = al
            .interfaces
            .iter()
            .find(|i| i.binary_name == "java/util/List")
            .unwrap_or_else(|| panic!("{label}: AL impl List"));
        assert_eq!(al_list.type_args.len(), 1, "{label}: AL implements List<E>, not raw List");

        // java/util/Map: get(Object) -> V, declared as Map<K,V>.
        let map = idx.members_of("java/util/Map").unwrap_or_else(|| panic!("{label}: Map"));
        assert_eq!(method(&map, "get").unwrap().return_type.binary_name, "V", "{label}: Map.get");
        assert_eq!(
            map.type_params,
            vec!["K".to_string(), "V".to_string()],
            "{label}: Map<K,V> type_params in order"
        );

        // java/util/Optional: get() -> T, map(...) -> Optional<U>.
        let opt = idx.members_of("java/util/Optional").unwrap_or_else(|| panic!("{label}: Optional"));
        assert_eq!(method(&opt, "get").unwrap().return_type.binary_name, "T", "{label}: Opt.get");
        let omap = method(&opt, "map").unwrap();
        assert_eq!(omap.return_type.binary_name, "java/util/Optional", "{label}: Opt.map ret");
        assert_eq!(omap.return_type.type_args[0].binary_name, "U", "{label}: Opt.map<U>");
        assert!(omap.raw_signature.contains("Optional<TU;>"), "{label}: raw carries generics");

        // java/lang/String: erased-primitive path + supertypes.
        let s = idx.members_of("java/lang/String").unwrap_or_else(|| panic!("{label}: String"));
        assert_eq!(
            s.superclass.as_ref().map(|c| c.binary_name.as_str()),
            Some("java/lang/Object"),
            "{label}: String super"
        );
        assert!(
            s.interfaces.iter().any(|i| i.binary_name == "java/lang/CharSequence"),
            "{label}: String impl CharSequence"
        );
        assert_eq!(
            method(&s, "charAt").unwrap().return_type.binary_name,
            "char",
            "{label}: String.charAt -> char"
        );

        // java/lang/Object terminates the walk.
        let obj = idx.members_of("java/lang/Object").unwrap_or_else(|| panic!("{label}: Object"));
        assert!(obj.superclass.is_none(), "{label}: Object has no super");
        // Declared checked exceptions come off the `Exceptions` attribute: every `Object.wait(…)`
        // overload throws InterruptedException. A regression guard that `throws` is decoded (it feeds
        // the checked-exception checks and the decompiled-stub `throws` clause).
        assert!(
            method(&obj, "wait").is_some_and(|w| w.throws.iter().any(|t| t == "java/lang/InterruptedException")),
            "{label}: Object.wait() must declare `throws InterruptedException`"
        );

        // javax.crypto is part of the platform: `jce.jar` on JDK 8, module `java.base` on JDK 9+.
        // A regression guard that the JDK-8 boot-jar set (not just rt.jar) is loaded.
        assert!(
            idx.members_of("javax/crypto/Cipher").is_some(),
            "{label}: javax.crypto.Cipher must resolve (jce.jar on 8 / java.base on 9+)"
        );
    }

    #[test]
    fn jdk8_members() {
        let Ok(src) = resolve_jdk_classpath("1.8") else {
            eprintln!("SKIP jdk8_members: no JDK 8 installed");
            return;
        };
        assert_common_shape(&SourceMemberIndex::new(src), "JDK8");
    }

    #[test]
    fn jdk21_members() {
        let Ok(src) = resolve_jdk_classpath("21") else {
            eprintln!("SKIP jdk21_members: no JDK 21 installed");
            return;
        };
        assert_common_shape(&SourceMemberIndex::new(src), "JDK21");
    }

    #[test]
    fn static_and_visibility_flags() {
        let src = resolve_jdk_classpath("1.8")
            .or_else(|_| resolve_jdk_classpath("21"))
            .ok();
        let Some(src) = src else {
            eprintln!("SKIP static_and_visibility_flags: no JDK installed");
            return;
        };
        let idx = SourceMemberIndex::new(src);

        // Optional.of is a public static factory.
        let opt = idx.members_of("java/util/Optional").unwrap();
        let of = opt.methods.iter().find(|m| m.name == "of").unwrap();
        assert!(of.is_static, "Optional.of static");
        assert_eq!(of.visibility, Visibility::Public);

        // Integer.MAX_VALUE is a public static int field.
        let integer = idx.members_of("java/lang/Integer").unwrap();
        let max = integer.fields.iter().find(|f| f.name == "MAX_VALUE").unwrap();
        assert!(max.is_static, "Integer.MAX_VALUE static");
        assert_eq!(max.visibility, Visibility::Public);
        assert_eq!(max.return_type.binary_name, "int");
        assert_eq!(max.kind, MemberKind::Field);
    }

    #[test]
    fn a_covariant_overrides_bridge_method_is_not_a_member() {
        let Ok(src) = resolve_jdk_classpath("21").or_else(|_| resolve_jdk_classpath("1.8")) else {
            eprintln!("SKIP a_covariant_overrides_bridge_method_is_not_a_member: no JDK installed");
            return;
        };
        let idx = SourceMemberIndex::new(src);
        let sb = idx.members_of("java/lang/StringBuilder").unwrap();
        // javac emits `Appendable append(CharSequence)` as a bridge next to the covariant
        // `StringBuilder append(CharSequence)`; only the latter is something source can call.
        let bridged: Vec<_> = sb
            .methods
            .iter()
            .filter(|m| m.name == "append" && m.return_type.binary_name == "java/lang/Appendable")
            .collect();
        assert!(bridged.is_empty(), "bridge methods leaked into the member list");
    }

    #[test]
    fn throws_clause_is_decoded() {
        let src = resolve_jdk_classpath("1.8")
            .or_else(|_| resolve_jdk_classpath("21"))
            .ok();
        let Some(src) = src else {
            eprintln!("SKIP throws_clause_is_decoded: no JDK installed");
            return;
        };
        let idx = SourceMemberIndex::new(src);

        // `Thread.sleep(long)` declares `throws InterruptedException` (Exceptions attribute).
        let thread = idx.members_of("java/lang/Thread").unwrap();
        let sleep = thread
            .methods
            .iter()
            .find(|m| m.name == "sleep" && m.params.len() == 1)
            .expect("Thread.sleep(long)");
        assert!(
            sleep.throws.iter().any(|t| t == "java/lang/InterruptedException"),
            "Thread.sleep should declare InterruptedException, got {:?}",
            sleep.throws
        );

        // A method with no `throws` clause has an empty list (e.g. String.length()).
        let string = idx.members_of("java/lang/String").unwrap();
        let length = string.methods.iter().find(|m| m.name == "length").unwrap();
        assert!(length.throws.is_empty(), "String.length throws nothing, got {:?}", length.throws);
    }

    #[test]
    fn signature_throws_drops_type_variables_keeps_concrete() {
        use crate::sig::{ClassType, MethodSig, TypeSig};
        let ioe = || {
            TypeSig::Class(ClassType { name: "java.io.IOException".into(), args: vec![], inners: vec![] })
        };
        let ms = |throws| MethodSig {
            type_params: vec![],
            params: vec![],
            result: TypeSig::Void,
            throws,
        };

        // `<X extends Throwable> … throws X` (Optional.orElseThrow): the erased `Exceptions` attribute
        // is `Throwable`, but the Signature marks it a type variable → dropped (no false "unhandled").
        assert!(
            signature_throws(&ms(vec![TypeSig::TypeVar("X".into())]), &["java/lang/Throwable".into()])
                .is_empty(),
            "a type-variable throws must be dropped"
        );
        // A concrete throws alongside a type-variable one is kept.
        assert_eq!(
            signature_throws(
                &ms(vec![TypeSig::TypeVar("X".into()), ioe()]),
                &["java/lang/Throwable".into(), "java/io/IOException".into()],
            ),
            vec!["java/io/IOException".to_string()],
        );
        // No throws in the Signature (non-generic throws) → fall back to the erased `Exceptions` list.
        assert_eq!(
            signature_throws(&ms(vec![]), &["java/io/IOException".into()]),
            vec!["java/io/IOException".to_string()],
        );
    }
    // ── the boxed source has to forward EVERY method, defaults included ────────────────────────

    /// A source that knows where one class lives — the only thing the test is about.
    struct Located;

    impl crate::source::ClassSource for Located {
        fn class_bytes(&self, _binary_name: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(None)
        }
        fn origin(&self, binary_name: &str) -> Option<std::path::PathBuf> {
            (binary_name == "org/acme/Thing").then(|| std::path::PathBuf::from("/m2/acme/thing.jar"))
        }
    }

    /// The failure this locks is silent by construction: `origin` has a default on the trait, so a
    /// `Box` forwarding impl that omits it **compiles** and answers `None` — and every caller
    /// behind the box (the whole dependency tier is reached through one) goes quiet with no error
    /// to read anywhere. A compiler that cannot warn about it is a test's job.
    #[test]
    fn a_boxed_source_forwards_origin_and_does_not_take_the_default() {
        use crate::source::ClassSource;
        let boxed: Box<dyn ClassSource> = Box::new(Located);
        assert_eq!(
            boxed.origin("org/acme/Thing"),
            Some(std::path::PathBuf::from("/m2/acme/thing.jar")),
            "the box answered for itself instead of asking what it wraps"
        );
        assert_eq!(boxed.origin("org/acme/Other"), None);
    }

    #[test]
    fn a_source_member_index_asks_the_source_it_wraps() {
        let idx = SourceMemberIndex::new(Box::new(Located) as Box<dyn crate::source::ClassSource>);
        assert_eq!(idx.origin("org/acme/Thing"), Some(std::path::PathBuf::from("/m2/acme/thing.jar")));
    }

}
