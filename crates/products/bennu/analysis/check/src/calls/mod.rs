//! Calls and member access: unknown members and fields, argument count and types, unresolved names, lambdas and captures.

pub mod arguments;
pub mod arity;
pub mod capture;
pub mod fields;
pub mod functional;
pub mod generic_args;
pub mod lambda_body;
pub mod lambdas;
pub mod pattern_scope;
pub mod equals_mismatch;
pub mod flat_map;
pub mod members;
pub mod stream_joining;
pub mod undefined_var;
pub mod unresolved_call;
