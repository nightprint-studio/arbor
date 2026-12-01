//! `bennu-query` — the Bennu code-intel **query engine**: the read-only resolver + member-access
//! completion that sits on top of the base crates.
//!
//! [`IndexResolver`](resolver::IndexResolver) is the [`bennu_java`] `TypeResolver` backed by the
//! persisted project index ([`bennu_index`]) with a JDK/library bytecode fall-through
//! ([`bennu_classpath`], wrapped `Send + Sync` in [`jdk::JdkMemberIndex`]). It is the layer the
//! editor's type-aware features resolve against — completion and inherited-members live here;
//! find-usages, rename and hover consume the same resolver from `bennu-intel`.
//!
//! This crate depends only on the four already-clean base crates (`bennu-index`, `bennu-classpath`,
//! `bennu-java`, `bennu-proto`) — the free-crate-split unit `bennu-intel` unified before.
//!
//! ## Public API: use the [`prelude`]
//!
//! Workspace convention: call sites reach this crate's surface through
//! `bennu_query::prelude::...`.

pub mod access;
// How much a candidate's name echoes the name of the thing being filled.
pub mod affinity;
// What the chain to the left of a dot has already called.
pub mod catch_types;
pub mod chain_context;
// Chain completion: members of members that produce the expected type.
pub(crate) mod chain_members;
pub mod classpath_index;
pub mod completion;
pub mod dep_record;
// The types a function slot receives — `opt.map(Re|)` names the Optional's element first.
mod chain_called;
pub mod argument_list;
pub mod array_constructor;
pub mod expected_creation;
pub mod slot_inference;
pub mod argument_locals;
pub mod enum_arguments;
pub mod expected_statics;
pub mod functional_types;
pub mod hints;
// The name of the thing a caret is filling.
pub mod hole;
pub mod inherited;
pub mod jdk;
pub mod member_text;
// Which modules of the build a module may use the types of.
pub mod module_graph;
// The module the file being resolved lives in — which copy of a type two modules both declare.
pub mod module_scope;
// Completion after `::` — the member half of a method reference.
pub mod method_reference;
pub mod overridable;
// What you picked last time — the session-scoped completion memory ("frecency").
pub mod picked;
pub mod prelude;
pub mod rank;
pub mod resolver;
pub mod shared_jars;
// Completion for a bare identifier: what the scope at the caret binds.
pub mod scope_completion;
pub mod source;
// The switches and strength of the smart completion signals (Settings → Completion).
pub mod tuning;
