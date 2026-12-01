//! Which filters, groupings and measures make sense for what a question is about: `metodi con più di 3 parametri` does,
//! `cartelle che estendono X` does not. A question with one that does not is refused by the reader, never answered by
//! quietly ignoring the filter.

use super::model::{Entity, Facet, Filter, GroupKey, Measure, ProjectQuery};

/// Whether every part of `q` applies to what it is about.
pub fn fits(q: &ProjectQuery) -> bool {
    q.filters.iter().all(|f| filter_fits(f, q.entity))
        && q.group.is_none_or(|g| group_fits(g, q.entity))
        && q.order.is_none_or(|o| o.measure.is_none_or(|m| measure_fits(m, q.entity)))
}

fn code(e: Entity) -> bool {
    matches!(e, Entity::Types | Entity::Methods | Entity::Constructors | Entity::Fields | Entity::Constants | Entity::Endpoints | Entity::Beans)
}

fn members(e: Entity) -> bool {
    matches!(e, Entity::Methods | Entity::Constructors | Entity::Fields | Entity::Constants)
}

pub(super) fn filter_fits(f: &Filter, e: Entity) -> bool {
    match f {
        Filter::Not { filter } => filter_fits(filter, e),
        Filter::Kinds { .. } | Filter::Role { .. } => code(e),
        Filter::Within { .. } | Filter::Folder { .. } | Filter::Module { .. } | Filter::Here { .. } | Filter::Name { .. } => true,
        Filter::Package { .. } => code(e) || e == Entity::Packages,
        Filter::File { .. } => e != Entity::Packages,
        Filter::Owner { .. } => members(e) || matches!(e, Entity::Endpoints | Entity::Types),
        Filter::Annotated { .. } => code(e),
        Filter::Extends { .. } | Filter::Implements { .. } | Filter::Subtype { .. } => matches!(e, Entity::Types | Entity::Beans),
        Filter::Modifier { .. } => matches!(e, Entity::Types | Entity::Methods | Entity::Constructors | Entity::Fields | Entity::Constants),
        Filter::Has { facet } => facet_fits(*facet, e),
        Filter::Extension { .. } => e == Entity::Files,
        Filter::OfType { .. } => matches!(e, Entity::Fields | Entity::Methods | Entity::Constants | Entity::Beans | Entity::Endpoints),
        Filter::Param { .. } => matches!(e, Entity::Methods | Entity::Constructors | Entity::Endpoints),
        Filter::Measure { measure, .. } => measure_fits(*measure, e) && *measure != Measure::Modified,
        Filter::Http { .. } | Filter::Path { .. } => e == Entity::Endpoints,
        Filter::Library => e == Entity::Beans,
    }
}

fn facet_fits(facet: Facet, e: Entity) -> bool {
    match facet {
        Facet::Javadoc => matches!(e, Entity::Types | Entity::Methods | Entity::Constructors | Entity::Fields | Entity::Constants),
        Facet::Constants | Facet::Methods | Facet::Fields | Facet::Tests | Facet::Implementations => e == Entity::Types,
        Facet::Params => matches!(e, Entity::Methods | Entity::Constructors | Entity::Endpoints),
        Facet::Annotations => code(e),
        Facet::Body => e == Entity::Methods,
        Facet::Content => matches!(e, Entity::Types | Entity::Methods | Entity::Constructors | Entity::Folders | Entity::Files),
    }
}

pub(super) fn measure_fits(m: Measure, e: Entity) -> bool {
    match m {
        Measure::Lines => matches!(e, Entity::Types | Entity::Methods | Entity::Constructors | Entity::Files),
        Measure::Methods | Measure::Fields | Measure::Constants => e == Entity::Types,
        Measure::Params => matches!(e, Entity::Methods | Entity::Constructors | Entity::Endpoints),
        Measure::Size | Measure::Modified => matches!(e, Entity::Files | Entity::Folders),
        Measure::Files => e == Entity::Folders,
        Measure::Types => matches!(e, Entity::Packages | Entity::Files | Entity::Folders),
    }
}

fn group_fits(g: GroupKey, e: Entity) -> bool {
    match g {
        GroupKey::Package => code(e),
        GroupKey::Folder | GroupKey::Module => true,
        GroupKey::Kind | GroupKey::Annotation | GroupKey::Role => code(e),
        GroupKey::Extension => e == Entity::Files,
        GroupKey::Owner => members(e) || e == Entity::Endpoints,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_query::model::{Cmp, Op};

    #[test]
    fn what_applies_to_what() {
        let q = |e: Entity, f: Filter| fits(&ProjectQuery::new(e, Op::List).with(f));
        assert!(q(Entity::Methods, Filter::Measure { measure: Measure::Params, cmp: Cmp::Gt, n: 3 }));
        assert!(!q(Entity::Folders, Filter::Extends { name: "X".into() }));
        assert!(q(Entity::Files, Filter::Extension { ext: "jsp".into() }));
        assert!(!q(Entity::Types, Filter::Extension { ext: "jsp".into() }));
        assert!(q(Entity::Types, Filter::Has { facet: Facet::Constants }.not()));
        assert!(!q(Entity::Fields, Filter::Has { facet: Facet::Constants }));
        assert!(q(Entity::Endpoints, Filter::Http { method: "GET".into() }));
        assert!(!q(Entity::Methods, Filter::Http { method: "GET".into() }));
        assert!(!q(Entity::Methods, Filter::Measure { measure: Measure::Modified, cmp: Cmp::Gt, n: 1 }), "a date is an order, not a comparison");
    }
}
