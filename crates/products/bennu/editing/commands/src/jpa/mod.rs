//! A command written inside a Spring Data repository: a query method. `messaggi per stato e tipo` → `List<Message>
//! findByStatusAndKind(MessageStatus status, MessageKind kind);`; with `jpql` (or `con query`) the same method carries its
//! `@Query`. Values become parameters (a derived query cannot hold a constant), negations become `Not`, `ordinati per data
//! decrescente` an `OrderBy…Desc`, `primi 10` a `Top10`, `paginati` a `Page` with its `Pageable`.

// The comparison operators of a condition.
mod op;
// The phrases a condition is said with beyond a field and a value: relations, spans of time, recency.
mod phrases;
// The command's words read into what the method says.
mod read;
// The method written from it.
mod method;
#[cfg(test)]
mod tests;

use crate::decl::{simple_type, Class, Decls};
use crate::outcome::{confidence, reason, slot, Ask, Code, Opt, Outcome, Placement, Silent};
use crate::scope::Scope;
use method::member;
use op::{Cond, Op};
use read::{read_words, Said};

const REPOSITORIES: &[&str] = &[
    "JpaRepository", "CrudRepository", "PagingAndSortingRepository", "ListCrudRepository", "ListPagingAndSortingRepository", "Repository", "MongoRepository",
    "JpaSpecificationExecutor", "R2dbcRepository",
];

/// The entity a repository serves: the first type argument of its Spring Data supertype.
pub fn repository_entity(scope: &Scope) -> Option<String> {
    scope.supertypes.iter().find_map(|s| {
        let (base, args) = s.split_once('<')?;
        if !REPOSITORIES.contains(&simple_type(base).as_str()) {
            return None;
        }
        Some(simple_type(args.split(',').next()?.trim().trim_end_matches('>')))
    })
}

/// Fields of the entity, its mapped superclass's included.
fn entity_fields(decls: &Decls, entity: &Class) -> Vec<(String, String)> {
    let mut f = entity.fields.clone();
    for s in &entity.supertypes {
        if let Some(sup) = decls.class(&simple_type(s)) {
            f.extend(sup.fields.iter().cloned());
        }
    }
    f
}

pub fn query(decls: &Decls, scope: &Scope, tokens: &[String]) -> Option<Outcome> {
    let entity_name = repository_entity(scope)?;
    let Some(entity) = decls.class(&entity_name) else {
        return Some(Outcome::Silent(Silent::plain(format!("l’entità {entity_name} non è fra i sorgenti del progetto: non ne conosco i campi"))));
    };
    let fields = entity_fields(decls, entity);
    let jpql = tokens.iter().any(|w| w == "jpql" || w == "hql") || tokens.windows(2).any(|p| p[0] == "con" && p[1] == "query");
    let said = match read_words(decls, entity, &fields, tokens) {
        Ok(said) => said,
        Err(refusal) => return Some(refusal),
    };
    if said.negate {
        return Some(Outcome::Silent(Silent::plain("una negazione che non esclude niente")));
    }
    Some(written(decls, scope, entity, said, jpql))
}

/// The method the words said, written where the caret is — a question between fields when a value fits several.
fn written(decls: &Decls, scope: &Scope, entity: &Class, said: Said, jpql: bool) -> Outcome {
    let Said { mut why, verb, top, distinct, paged, conds, order, ambiguous, .. } = said;
    // a size has no derived name: the method carries its query whatever was asked
    let jpql = jpql || conds.iter().any(|c| c.op.needs_query());
    let build = |conds: &[Cond]| member(&entity.name, verb, top, distinct, paged, conds, &order, jpql);
    let (template, asks) = match ambiguous {
        Some((at, many)) => {
            let options: Vec<Opt> = many
                .iter()
                .map(|(t, n)| {
                    let mut c = conds.clone();
                    c[at].field = n.clone();
                    c[at].ty = t.clone();
                    Opt { label: n.clone(), detail: t.clone(), fragment: build(&c) }
                })
                .collect();
            why.push(reason("scelta tua fra due campi", 0.9));
            (slot(0), vec![Ask { key: format!("jpa-field@{}", entity.name), question: "quale campo?".into(), remember: format!("Ricorda: questo valore è {}", options[0].label), options, preselect: 0 }])
        }
        None => (build(&conds), Vec::new()),
    };
    let danger = verb == "delete" && conds.is_empty();
    if danger {
        why.push(reason("elimina TUTTO: nessuna condizione", 0.5));
    }
    if conds.is_empty() && verb == "find" && top.is_none() {
        why.push(reason("nessuna condizione: è findAll, che il repository ha già", 0.6));
    }
    let filled = format!("{template} {}", asks.iter().flat_map(|a| a.options.iter().map(|o| o.fragment.clone())).collect::<Vec<_>>().join(" "));
    let imports = crate::compose::imports_for(&filled, decls, scope);
    let understood = format!(
        "{verb} di {} {}",
        entity.name,
        conds.iter().map(|c| format!("{}{}", c.field, if c.op == Op::Is { String::new() } else { format!(" {}", c.op.keyword()) })).collect::<Vec<_>>().join(", ")
    );
    Outcome::Code(Code {
        template,
        asks,
        placement: Placement::Member,
        member_at: scope.member_at,
        extra_member: None,
        extra_edits: Vec::new(),
        inject: None,
        inject_at: scope.field_at,
        imports,
        import_at: scope.import_at,
        danger,
        understood,
        confidence: confidence(&why),
        why,
        learn_key: "jpa.query".into(),
    })
}
