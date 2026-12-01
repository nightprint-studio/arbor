//! Control flow: returns, reachability, final reassignment, break/continue, data flow, expression lints.

pub mod branches;
pub mod dataflow;
pub mod dead_branch;
pub mod definite;
pub mod expr_lint;
pub mod finals;
pub mod infinite_loop;
pub(crate) mod locals;
pub mod possible_null;
pub mod qualified_finals;
pub mod reachable;
pub mod returns;
