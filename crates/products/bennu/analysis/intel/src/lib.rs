//! `bennu-intel` — the code-intel provider seam (**Phase-0 skeleton**).
//!
//! The heart of the abstraction (docs §2): the FE speaks **one** protocol for every
//! language via [`IntelProvider`]; Java goes to the native, index-backed engine
//! (rich, custom, fast, no JSON-RPC), and Rust *will* go to rust-analyzer via an
//! LSP-client — the "predisposed LSP" the design requires (docs §2). This crate owns
//! the trait + the two impl slots:
//!
//! - [`NativeJavaProvider`] — the MVP impl, index-backed. **Stub** in Phase 0: every
//!   method returns the empty / unimplemented answer, so the be layer can wire the
//!   seam before the index queries land.
//! - [`LspClientProvider`] — the **predisposed** rust-analyzer slot. Documented and
//!   present, **not** implemented in the MVP (docs §2/§4: tower-lsp deferred). Its
//!   methods return [`IntelError::Unimplemented`] so the seam is complete and the
//!   later LSP wiring is a fill-in, not a new shape.
//!
//! ## Public API: use the [`prelude`]
//!
//! Workspace convention: call sites reach this crate's surface through
//! `bennu_intel::prelude::...`.

// Completions for members that do not exist yet — the accessors a field is missing.
pub mod accessor_completion;
pub mod override_completion;
pub mod type_header;
pub mod annotation_values;
pub mod project_values;
// The types a Create method signature is written with, read from the resolver.
pub mod call_types;
pub mod class_names;
// Where the method a call asks for goes in the OTHER file, and what it says.
pub mod create_in;
pub mod config;
pub mod conflict;
mod constant_value;
pub mod diag_cache;
// The project's semantic model — the one view of the index + sources + type maps that rename,
// find-usages, go-to, hover, inherited members and the hierarchies all answer from.
pub mod engine;
// Internal: which class names a position's expected type asks for — the type-name completion's
// leading key after `return Ra|`. An implementation detail of the provider, so no prelude entry.
mod expected_types;
pub mod hierarchy;
pub mod framework_entry;
pub mod import_census;
pub mod java_index;
// What the engines hold in memory, for a backend's `__memory` answer.
pub mod memory;
// Internal: Lombok generated-member synthesis, an implementation detail of index-building
// (java_index). Not part of the public surface, so it stays a private module (no prelude entry).
mod lombok;
// Postfix templates in the completion list: the receiver typed, handed to `bennu-java`'s catalogue — and the
// site and item shape the backend's user-written postfix templates share with it.
pub mod postfix;
// Add parameter: the declaration, its overrides and every call, planned like a rename.
pub mod add_parameter;
pub mod prelude;
pub mod provider;
pub mod refcache;
pub mod refs;
pub mod rename;
pub mod safe_delete;
// Ghost text for the continuations of a statement that are facts (the next `case` of an enum switch).
pub mod statement_hint;
// Ghost text for the next accessor of an interface that mirrors a class.
pub mod interface_getters;
// Whole-statement templates that read the surrounding code (`iter`).
pub mod statement_templates;
pub mod usage_marks;
// What the project calls, and what it calls after what — the completion ranking's habit signals.
pub mod usage_census;
pub mod spell;
// Bare static member name → the classes declaring it: what the "Import static" intention offers.
pub mod static_members;
// Spring stereotype-bean policy: reads bennu-java's generic annotations and derives the
// annotation-declared beans (`@Service`/`@Component`/…) the config resolver consults as a
// fallback in the C1 chain. Mirrors `lombok` (annotation policy on the java model), but public
// (the be build calls its project-scan collector).
pub mod spring_beans;
pub mod typemap;
