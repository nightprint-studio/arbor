//! The query method written from what the command said: its derived name, its parameters, its return type and — when asked,
//! or when no derived name can say it — its `@Query`.

use super::op::Cond;
use crate::catalog::render;
use crate::words::{capital, lower_camel};

#[allow(clippy::too_many_arguments)]
pub(super) fn member(entity: &str, verb: &str, top: Option<u32>, distinct: bool, paged: bool, conds: &[Cond], order: &Option<(String, bool)>, jpql: bool) -> String {
    let mut name = name_head(verb, top, distinct, conds, order);
    let alias = lower_camel(entity).chars().next().unwrap_or('e').to_string();
    let (mut params, wheres) = conditions(&mut name, conds, &alias);
    if let Some((f, desc)) = order {
        name.push_str(&format!("OrderBy{}{}", capital(f), if *desc { "Desc" } else { "Asc" }));
    }
    if paged {
        params.push(("Pageable".into(), "pageable".into()));
    }
    let ret = return_type(entity, verb, top, paged);
    let annotated = jpql && verb != "exists" && verb != "delete";
    let shown: Vec<String> = params
        .iter()
        .map(|(t, n)| render(if annotated && t != "Pageable" { "jpa.param.named" } else { "jpa.param" }, &[("type", t), ("name", n)]))
        .collect();
    let signature = render("jpa.signature", &[("type", &ret), ("name", &name), ("params", &shown.join(", "))]);
    if !annotated {
        return signature;
    }
    let q = query_text(entity, &alias, verb, distinct, &wheres, order);
    render("jpa.query", &[("query", &q), ("signature", &signature)])
}

/// The method's name up to its conditions: the verb, `Distinct`, `First`/`TopN`, `All`, `By`.
fn name_head(verb: &str, top: Option<u32>, distinct: bool, conds: &[Cond], order: &Option<(String, bool)>) -> String {
    let mut name = verb.to_string();
    if distinct {
        name.push_str("Distinct");
    }
    match top {
        Some(1) => name.push_str("First"),
        Some(n) => name.push_str(&format!("Top{n}")),
        None => {}
    }
    // no condition: `findAll`, and with an order Spring wants `findAllByOrderBy…`
    if conds.is_empty() && top.is_none() {
        name.push_str("All");
    }
    if !conds.is_empty() || order.is_some() {
        name.push_str("By");
    }
    name
}

/// Each condition added to the method's `name`: its parameters (`(type, name)`, each name taken once) and its JPQL
/// comparison on `alias`.
fn conditions(name: &mut String, conds: &[Cond], alias: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut params: Vec<(String, String)> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    let mut fresh = |base: &str| {
        let mut n = base.to_string();
        let mut k = 2;
        while taken.contains(&n) {
            n = format!("{base}{k}");
            k += 1;
        }
        taken.push(n.clone());
        n
    };
    let mut wheres: Vec<String> = Vec::new();
    for (i, c) in conds.iter().enumerate() {
        if i > 0 {
            name.push_str(if c.or { "Or" } else { "And" });
        }
        name.push_str(&capital(&c.field));
        name.push_str(c.op.keyword());
        let (mut p1, mut p2) = (String::new(), String::new());
        match c.op.params() {
            1 => {
                p1 = fresh(&if c.op.needs_query() { format!("{}Size", c.field) } else { c.field.clone() });
                params.push((c.op.param_type(&c.ty), p1.clone()));
            }
            2 => {
                p1 = fresh(&format!("{}From", c.field));
                p2 = fresh(&format!("{}To", c.field));
                params.push((c.ty.clone(), p1.clone()));
                params.push((c.ty.clone(), p2.clone()));
            }
            _ => {}
        }
        let join = if i == 0 { "" } else if c.or { " or " } else { " and " };
        wheres.push(format!("{join}{}", c.op.jpql(&format!("{alias}.{}", c.field), &p1, &p2)));
    }
    (params, wheres)
}

fn return_type(entity: &str, verb: &str, top: Option<u32>, paged: bool) -> String {
    match verb {
        "count" => "long".to_string(),
        "exists" => "boolean".to_string(),
        "delete" => "void".to_string(),
        _ if paged => format!("Page<{entity}>"),
        _ if top == Some(1) => format!("Optional<{entity}>"),
        _ => format!("List<{entity}>"),
    }
}

/// The JPQL of the method's `@Query`.
fn query_text(entity: &str, alias: &str, verb: &str, distinct: bool, wheres: &[String], order: &Option<(String, bool)>) -> String {
    let select = if verb == "count" { format!("select count({alias})") } else if distinct { format!("select distinct {alias}") } else { format!("select {alias}") };
    let mut q = format!("{select} from {entity} {alias}");
    if !wheres.is_empty() {
        q.push_str(&format!(" where {}", wheres.concat()));
    }
    if let Some((f, desc)) = order {
        q.push_str(&format!(" order by {alias}.{f}{}", if *desc { " desc" } else { "" }));
    }
    q
}
