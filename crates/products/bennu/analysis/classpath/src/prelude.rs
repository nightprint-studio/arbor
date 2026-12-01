//! Canonical entry point for `bennu-classpath`'s public API.
//!
//! Workspace convention: call sites reach this crate's surface through
//! `bennu_classpath::prelude::...`. The submodules stay `pub` for rustdoc
//! navigation, but the prelude is the canonical call-site path.

// The human-readable rendering of a class (one string per member).
pub use crate::meta::{parse_class_meta, ClassMeta, MemberMeta};

// Runtime-visible annotations off a `.class` — the framework metadata a library carries
// when the only thing on disk is its jar. A separate, opt-in decode: it is deliberately
// NOT part of `ClassMembers`, which is memoized for every class the resolver touches.
pub use crate::annotations::{
    class_annotations_of, parse_class_annotations, Annotation, AnnotationValue, ClassAnnotations,
    MemberAnnotations,
};

// The value of a compile-time constant field (`ConstantValue`), as a Java literal — asked once per
// hover, so a separate lookup like the annotations above.
pub use crate::constants::{field_constant, field_constant_of};
// The strings an enum's constants are built with (`A("Alpha", "FS11")`), read off its static initializer.
pub use crate::enum_values::{enum_constant_strings, enum_constant_strings_of};

// The shared-seam structured member index: TypeRef / Member / ClassMembers /
// MemberIndex, plus the ClassSource→MemberIndex adapter.
pub use crate::members::{
    parse_class_flags, parse_class_members, ClassFlags, ClassMembers, Member, MemberIndex, MemberKind,
    SourceMemberIndex, TypeRef, Visibility,
};

// JDK bootclasspath resolution by language level, the chained multi-source, the JDK-home
// locator (JAVA_HOME for the build/run shell-out), the resolution-status probe (FE JDK
// diagnostics), the user-configured extra-JDK-homes setter, and the user-home lookup shared
// with the Maven-launcher discovery.
pub use crate::jdk::{
    find_jdk_home, jdk_status, resolve_jdk_classpath, resolve_jdk_sources, set_extra_jdk_homes,
    user_home, JdkStatus, MultiSource,
};

// Java SOURCE containers (`.java` text with bodies) for the "go to source" view — the JDK's
// `src.zip` and a dependency's `-sources.jar`, distinct from the bytecode `ClassSource`.
pub use crate::sources::JavaSourceZip;

// Dependency-jar sourcing from ~/.m2 via Maven's build-classpath (cached by pom
// mtime), layered behind the JDK through the same MultiSource.
pub use crate::maven::{
    resolve_maven_classpath, run_bounded, source_from_jars, MavenClasspath, MavenClasspathCache, MavenModuleClasspath, MavenResolveOpts,
    IGNORE_REPO_ORIGIN_ARG,
};

// NON-class jar entries — the descriptor files a library ships about itself (Spring Boot's
// `spring-configuration-metadata.json` and anything shaped like it), plus the by-name listing
// and single-entry read behind "go to a class or file in a dependency".
pub use crate::resources::{
    jar_entry_names, read_jar_entries, read_jar_entries_matching, read_jar_entries_bytes, read_jar_entry_bytes,
    JarResource,
};

// The container abstraction + its three impls.
pub use crate::source::{ClassSource, DirSource, JarSource, JimageSource};

// A decoded signature written back as Java — the one rendering every consumer shows a person.
pub use crate::render::{
    field_type as render_field_type, is_bytecode_field, is_bytecode_method,
    method_core as render_method_core, method_core_of as render_method_core_of, placeholder_names,
    type_arg as render_type_arg, type_param as render_type_param, type_sig as render_type_sig,
};

// The homegrown JVMS §4.7.9.1 Signature decoder (types + entry points).
pub use crate::sig::{
    parse_class as parse_class_signature, parse_field as parse_field_signature,
    parse_method as parse_method_signature, ClassSig, ClassType, MethodSig, SigParser, TypeArg,
    TypeParam, TypeSig,
};
