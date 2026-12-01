//! The comparison operators a query method's conditions are written with, and the condition itself.

use crate::catalog::{Catalog, Entry};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Op {
    Is,
    Not,
    Containing,
    StartingWith,
    EndingWith,
    GreaterThan,
    LessThan,
    After,
    Before,
    Between,
    IsNull,
    IsNotNull,
    True,
    False,
    /// A collection with rows in it, or none: `che hanno ordini`, `senza allegati`.
    NotEmpty,
    Empty,
    /// How many rows a collection holds: `con più di 3 ordini` — no derived name says it, so it needs a `@Query`.
    SizeGreater,
    SizeLess,
}

impl Op {
    const ALL: [Op; 18] = [
        Op::Is, Op::Not, Op::Containing, Op::StartingWith, Op::EndingWith, Op::GreaterThan, Op::LessThan, Op::After, Op::Before, Op::Between,
        Op::IsNull, Op::IsNotNull, Op::True, Op::False, Op::NotEmpty, Op::Empty, Op::SizeGreater, Op::SizeLess,
    ];

    /// The operator's entry in the catalog: its words, its part of the method name, its parameters and its JPQL.
    fn entry(self) -> &'static Entry {
        let id = match self {
            Op::Is => "is",
            Op::Not => "not",
            Op::Containing => "containing",
            Op::StartingWith => "starting",
            Op::EndingWith => "ending",
            Op::GreaterThan => "greater",
            Op::LessThan => "less",
            Op::After => "after",
            Op::Before => "before",
            Op::Between => "between",
            Op::IsNull => "null",
            Op::IsNotNull => "notnull",
            Op::True => "true",
            Op::False => "false",
            Op::NotEmpty => "notempty",
            Op::Empty => "empty",
            Op::SizeGreater => "sizegreater",
            Op::SizeLess => "sizeless",
        };
        Catalog::bennu().get(&format!("jpa.op.{id}"))
    }

    pub(super) fn keyword(self) -> &'static str {
        self.entry().key("keyword")
    }

    /// No derived name says it: the method needs its `@Query`.
    pub(super) fn needs_query(self) -> bool {
        matches!(self, Op::SizeGreater | Op::SizeLess)
    }

    /// The type of the parameter compared with a field of type `field_ty`: a count, for a size.
    pub(super) fn param_type(self, field_ty: &str) -> String {
        if self.needs_query() { "int".to_string() } else { field_ty.to_string() }
    }

    pub(super) fn params(self) -> usize {
        self.entry().key("params").parse().unwrap_or(1)
    }

    /// The JPQL comparison, with `:p` (and `:p2` for between) for the parameters.
    pub(super) fn jpql(self, path: &str, p: &str, p2: &str) -> String {
        self.entry().render(&[("path", path), ("p", p), ("p2", p2)])
    }

    /// The operator a word says (`contiene`, `maggiore`, `tra`).
    pub(super) fn said(word: &str) -> Option<Op> {
        let e = Catalog::bennu().for_word("jpa.op", word)?;
        Op::ALL.into_iter().find(|o| o.entry().id == e.id)
    }
}

#[derive(Debug, Clone)]
pub(super) struct Cond {
    pub(super) field: String,
    pub(super) ty: String,
    pub(super) op: Op,
    pub(super) or: bool,
}
