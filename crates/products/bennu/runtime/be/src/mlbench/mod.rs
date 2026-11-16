//! The offline bench behind `docs/bennu-ml-bench.md`: three measures on PUBLIC code, one ignored test each.
//! Test-only — nothing here ships and nothing here changes how Bennu behaves.

mod cache_check;
mod common;
mod m1_cascade;
mod m2_synth;
mod m3_cache;
mod m3_misses;
mod m4_body;
mod m4_fill;
mod m4_methods;
mod m5_ngram;
mod m6_embed;
mod m9_grammar;
mod m9b_expr;
mod m9c_block;
mod m10_templates;
mod m11_templates2;
mod m12_commands;
mod m13_expr_index;
mod m14_decl_commands;
mod m15_sandbox;
mod m16_compare;
mod m17_constructs;
mod m18_terse;
mod m19_fixture;
mod m7_next;
mod m7_prefix;
mod m8_portions;
mod m78_shared;
mod perf_identity;
mod repro;
mod m3_rank;
mod m3_trace;
mod sites;
