//! A command written inside a Spring Data repository: a query method. `messaggi per stato e tipo` → `List<Message>
//! findByStatusAndKind(MessageStatus status, MessageKind kind);`; with `jpql` (or `con query`) the same method carries its
//! `@Query`. Values become parameters (a derived query cannot hold a constant), negations become `Not`, `ordinati per data
//! decrescente` an `OrderBy…Desc`, `primi 10` a `Top10`, `paginati` a `Page` with its `Pageable`.

use crate::catalog::{render, Catalog, Entry};
use crate::decl::{simple_type, Class, Decls};
use crate::expr::constants_for;
use crate::outcome::{confidence, reason, slot, Ask, Code, Opt, Outcome, Placement, Reason, Silent};
use crate::scope::Scope;
use crate::words::{self, capital, lower_camel, names, NEGATIONS, PAGED};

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

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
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
}

impl Op {
    const ALL: [Op; 14] = [
        Op::Is, Op::Not, Op::Containing, Op::StartingWith, Op::EndingWith, Op::GreaterThan, Op::LessThan, Op::After, Op::Before, Op::Between,
        Op::IsNull, Op::IsNotNull, Op::True, Op::False,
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
        };
        Catalog::bennu().get(&format!("jpa.op.{id}"))
    }

    fn keyword(self) -> &'static str {
        self.entry().key("keyword")
    }

    fn params(self) -> usize {
        self.entry().key("params").parse().unwrap_or(1)
    }

    /// The JPQL comparison, with `:p` (and `:p2` for between) for the parameters.
    fn jpql(self, path: &str, p: &str, p2: &str) -> String {
        self.entry().render(&[("path", path), ("p", p), ("p2", p2)])
    }

    /// The operator a word says (`contiene`, `maggiore`, `tra`).
    fn said(word: &str) -> Option<Op> {
        let e = Catalog::bennu().for_word("jpa.op", word)?;
        Op::ALL.into_iter().find(|o| o.entry().id == e.id)
    }
}

#[derive(Debug, Clone)]
struct Cond {
    field: String,
    ty: String,
    op: Op,
    or: bool,
}

fn field_named<'a>(fields: &'a [(String, String)], w: &str) -> Option<&'a (String, String)> {
    fields
        .iter()
        .find(|(_, n)| names(w, n) || words::subwords(n).last().is_some_and(|last| names(w, last) && words::subwords(n).len() <= 2))
        // «data» → the field whose type is a date
        .or_else(|| fields.iter().find(|(t, _)| t != "String" && words::subwords(t).iter().any(|s| names(w, s))))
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
    let mut why: Vec<Reason> = Vec::new();
    let mut verb = "find";
    let mut top: Option<u32> = None;
    let mut distinct = false;
    let mut paged = false;
    let mut conds: Vec<Cond> = Vec::new();
    let mut order: Option<(String, bool)> = None;
    // a value word that fits several fields: one alternative per field
    let mut ambiguous: Option<(usize, Vec<(String, String)>)> = None;
    let mut next_or = false;
    let mut negate = false;
    let mut i = 0;
    let skip_words = ["metodo", "method", "query", "jpql", "hql", "che", "con", "un", "una", "repository", "per", "by", "dove", "where", "quelli", "quelle", "il", "cui"];
    while i < tokens.len() {
        let w = tokens[i].as_str();
        if let Some(a) = words::verb(w) {
            verb = match a {
                crate::grammar::Action::Count => "count",
                crate::grammar::Action::Exists => "exists",
                crate::grammar::Action::Delete => "delete",
                _ => verb,
            };
            i += 1;
            continue;
        }
        if NEGATIONS.contains(&w) {
            negate = true;
            i += 1;
            continue;
        }
        if words::DISJUNCTIONS.contains(&w) {
            next_or = true;
            i += 1;
            continue;
        }
        if PAGED.contains(&w) {
            paged = true;
            i += 1;
            continue;
        }
        if matches!(w, "distinti" | "distinte" | "distinct" | "diversi") {
            distinct = true;
            i += 1;
            continue;
        }
        if matches!(w, "primi" | "prime" | "primo" | "prima" | "top" | "first") && tokens.get(i + 1).is_some_and(|n| n.parse::<u32>().is_ok()) {
            top = tokens[i + 1].parse().ok();
            i += 2;
            continue;
        }
        if matches!(w, "primo" | "first") {
            top = Some(1);
            i += 1;
            continue;
        }
        if matches!(w, "ordinati" | "ordinate" | "ordinato" | "ordinata" | "ordina" | "order" | "sorted" | "ordered") {
            // the field after «per»/«by»; «decrescente», «desc» after it
            let mut j = i + 1;
            while j < tokens.len() && matches!(tokens[j].as_str(), "per" | "by" | "in" | "base" | "a") {
                j += 1;
            }
            let Some(f) = tokens.get(j).and_then(|t| field_named(&fields, t)) else {
                return Some(Outcome::Silent(Silent::with_chips("ordinati per quale campo?", "Campi:", fields.iter().map(|f| f.1.clone()).collect(), "")));
            };
            let desc = tokens.get(j + 1).is_some_and(|d| matches!(d.as_str(), "decrescente" | "discendente" | "desc" | "descending" | "recenti" | "ultimi"));
            order = Some((f.1.clone(), desc));
            i = j + 1 + usize::from(desc);
            continue;
        }
        if skip_words.contains(&w) || words::is_filler(w) || words::subwords(&entity.name).iter().any(|s| names(w, s)) {
            i += 1;
            continue;
        }
        // a field, maybe followed by an operator
        if let Some(f) = field_named(&fields, w) {
            let mut op = if negate { Op::Not } else { Op::Is };
            let mut j = i + 1;
            if let Some(o) = tokens.get(j).and_then(|t| Op::said(t)) {
                op = o;
                j += 1;
                // «maggiore di», «non nullo»
                while j < tokens.len() && matches!(tokens[j].as_str(), "di" | "than" | "a" | "con" | "with" | "da") {
                    j += 1;
                }
            }
            if negate && op == Op::IsNull {
                op = Op::IsNotNull;
            }
            if f.0 == "boolean" || f.0 == "Boolean" {
                op = if negate { Op::False } else { Op::True };
            }
            conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op, or: std::mem::take(&mut next_or) });
            negate = false;
            i = j;
            continue;
        }
        // a value: the field is the one of its type
        let (len, hits) = constants_for(decls, tokens, i);
        if len > 0 {
            let fits: Vec<(String, String)> = fields.iter().filter(|(t, _)| hits.iter().any(|(_, _, ty, _)| ty == t)).cloned().collect();
            match fits.as_slice() {
                [] => return Some(Outcome::Silent(Silent::plain(format!("«{}» non è un valore di nessun campo di {}", tokens[i..i + len].join(" "), entity.name)))),
                [one] => {
                    why.push(reason(format!("«{}» diventa il parametro {} (una query derivata non tiene costanti)", tokens[i..i + len].join(" "), one.1), 0.95));
                    conds.push(Cond { field: one.1.clone(), ty: one.0.clone(), op: if negate { Op::Not } else { Op::Is }, or: std::mem::take(&mut next_or) });
                }
                many => {
                    ambiguous = Some((conds.len(), many.to_vec()));
                    conds.push(Cond { field: many[0].1.clone(), ty: many[0].0.clone(), op: if negate { Op::Not } else { Op::Is }, or: std::mem::take(&mut next_or) });
                }
            }
            negate = false;
            i += len;
            continue;
        }
        // a boolean field by its adjective
        if let Some(f) = fields.iter().find(|(t, n)| (t == "boolean" || t == "Boolean") && names(w, n)) {
            conds.push(Cond { field: f.1.clone(), ty: f.0.clone(), op: if negate { Op::False } else { Op::True }, or: std::mem::take(&mut next_or) });
            negate = false;
            i += 1;
            continue;
        }
        if w.parse::<u32>().is_ok() {
            i += 1;
            continue;
        }
        return Some(Outcome::Silent(Silent::with_chips(format!("non capito: «{w}»"), format!("Campi di {}:", entity.name), fields.iter().map(|f| f.1.clone()).collect(), w)));
    }
    if negate {
        return Some(Outcome::Silent(Silent::plain("una negazione che non esclude niente")));
    }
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
    Some(Outcome::Code(Code {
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
    }))
}

#[allow(clippy::too_many_arguments)]
fn member(entity: &str, verb: &str, top: Option<u32>, distinct: bool, paged: bool, conds: &[Cond], order: &Option<(String, bool)>, jpql: bool) -> String {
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
    let alias = lower_camel(entity).chars().next().unwrap_or('e').to_string();
    for (i, c) in conds.iter().enumerate() {
        if i > 0 {
            name.push_str(if c.or { "Or" } else { "And" });
        }
        name.push_str(&capital(&c.field));
        name.push_str(c.op.keyword());
        let (mut p1, mut p2) = (String::new(), String::new());
        match c.op.params() {
            1 => {
                p1 = fresh(&c.field);
                params.push((c.ty.clone(), p1.clone()));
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
    if let Some((f, desc)) = order {
        name.push_str(&format!("OrderBy{}{}", capital(f), if *desc { "Desc" } else { "Asc" }));
    }
    if paged {
        params.push(("Pageable".into(), "pageable".into()));
    }
    let ret = match verb {
        "count" => "long".to_string(),
        "exists" => "boolean".to_string(),
        "delete" => "void".to_string(),
        _ if paged => format!("Page<{entity}>"),
        _ if top == Some(1) => format!("Optional<{entity}>"),
        _ => format!("List<{entity}>"),
    };
    let annotated = jpql && verb != "exists" && verb != "delete";
    let shown: Vec<String> = params
        .iter()
        .map(|(t, n)| render(if annotated && t != "Pageable" { "jpa.param.named" } else { "jpa.param" }, &[("type", t), ("name", n)]))
        .collect();
    let signature = render("jpa.signature", &[("type", &ret), ("name", &name), ("params", &shown.join(", "))]);
    if !annotated {
        return signature;
    }
    let select = if verb == "count" { format!("select count({alias})") } else if distinct { format!("select distinct {alias}") } else { format!("select {alias}") };
    let mut q = format!("{select} from {entity} {alias}");
    if !wheres.is_empty() {
        q.push_str(&format!(" where {}", wheres.concat()));
    }
    if let Some((f, desc)) = order {
        q.push_str(&format!(" order by {alias}.{f}{}", if *desc { " desc" } else { "" }));
    }
    render("jpa.query", &[("query", &q), ("signature", &signature)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;
    use crate::outcome::fill;
    use crate::scope::scope_at;

    const REPO: &str = "package demo;\nimport org.springframework.data.jpa.repository.JpaRepository;\npublic interface MessageRepository extends JpaRepository<Message, Long> {\n    \n}\n";

    fn ask(cmd: &str) -> Outcome {
        let scope = scope_at(REPO, REPO.find("{\n").unwrap() + 3);
        query(&sandbox(), &scope, &words::tokens(cmd)).expect("a repository")
    }

    fn code(cmd: &str) -> String {
        match ask(cmd) {
            Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
            other => panic!("{cmd}: {other:?}"),
        }
    }

    #[test]
    fn the_entity_is_the_first_type_argument() {
        let scope = scope_at(REPO, REPO.find("{\n").unwrap() + 3);
        assert_eq!(repository_entity(&scope).as_deref(), Some("Message"));
    }

    #[test]
    fn fields_named_become_parameters() {
        assert_eq!(code("messaggi per stato e tipo"), "List<Message> findByStatusAndKind(MessageStatus status, MessageKind kind);");
    }

    #[test]
    fn a_value_names_its_field_and_becomes_a_parameter() {
        assert_eq!(code("lista messaggi in bozza"), "List<Message> findByStatus(MessageStatus status);");
    }

    #[test]
    fn negation_is_not() {
        assert_eq!(code("messaggi non in bozza"), "List<Message> findByStatusNot(MessageStatus status);");
    }

    #[test]
    fn counting_existence_and_deleting() {
        assert_eq!(code("conta messaggi per stato"), "long countByStatus(MessageStatus status);");
        assert_eq!(code("esistono messaggi per mittente"), "boolean existsBySender(String sender);");
        assert_eq!(code("elimina messaggi per stato"), "void deleteByStatus(MessageStatus status);");
        assert!(matches!(ask("elimina messaggi"), Outcome::Code(c) if c.danger));
    }

    #[test]
    fn operators_order_top_and_paging() {
        assert_eq!(code("messaggi mittente contiene"), "List<Message> findBySenderContaining(String sender);");
        assert_eq!(code("messaggi per stato ordinati per data decrescente"), "List<Message> findByStatusOrderByCreatedAtDesc(MessageStatus status);");
        assert_eq!(code("primi 10 messaggi per priorità"), "List<Message> findTop10ByPriority(Priority priority);");
        assert_eq!(code("primo messaggio per mittente"), "Optional<Message> findFirstBySender(String sender);");
        assert_eq!(code("messaggi per stato paginati"), "Page<Message> findByStatus(MessageStatus status, Pageable pageable);");
        assert_eq!(code("messaggi data tra"), "List<Message> findByCreatedAtBetween(LocalDate createdAtFrom, LocalDate createdAtTo);");
        assert_eq!(code("messaggi ordinati per data"), "List<Message> findAllByOrderByCreatedAtAsc();");
        assert_eq!(code("messaggi per stato o tipo"), "List<Message> findByStatusOrKind(MessageStatus status, MessageKind kind);");
    }

    #[test]
    fn jpql_writes_the_query_too() {
        assert_eq!(
            code("query jpql messaggi per stato ordinati per data decrescente"),
            "@Query(\"select m from Message m where m.status = :status order by m.createdAt desc\")\nList<Message> findByStatusOrderByCreatedAtDesc(@Param(\"status\") MessageStatus status);"
        );
        assert_eq!(code("conta messaggi mittente contiene con query"), "@Query(\"select count(m) from Message m where m.sender like concat('%', :sender, '%')\")\nlong countBySenderContaining(@Param(\"sender\") String sender);");
    }

    #[test]
    fn imports_are_asked_for_what_the_file_does_not_see() {
        match ask("query jpql messaggi per stato paginati") {
            Outcome::Code(c) => {
                assert!(c.imports.contains(&"org.springframework.data.jpa.repository.Query".to_string()));
                assert!(c.imports.contains(&"org.springframework.data.repository.query.Param".to_string()));
                assert!(!c.imports.iter().any(|i| i.ends_with(".Page")), "the sandbox declares its own Page in the same package");
                assert!(!c.imports.iter().any(|i| i.ends_with("MessageStatus")), "same package");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unknown_words_name_the_fields_instead() {
        match ask("messaggi per astronave") {
            Outcome::Silent(s) => assert!(s.chips.contains(&"status".to_string())),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn not_a_repository_is_none() {
        let src = "package demo;\npublic class X {\n  \n}\n";
        assert!(query(&sandbox(), &scope_at(src, 28), &words::tokens("messaggi per stato")).is_none());
    }
}
