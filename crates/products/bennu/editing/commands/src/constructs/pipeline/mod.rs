//! A whole request on a list, read as one sentence and written as one pipeline: `clienti attivi con più di 5 ordini ordinati
//! per nome, i primi 10` → `clienti.stream().filter(c -> c.isAttivo() && c.getOrdini().size() > 5)
//! .sorted(Comparator.comparing(Cliente::getNome)).limit(10).toList()`.
//!
//! The sentence is `arbor-phrase`'s frame — subject, conditions (comparisons, states, periods, relations, what the rows did),
//! order, limit, grouping, aggregate — the same one Picus binds to SQL and the repository commands to JPQL; here it is bound
//! to the element's getters. In a new method the list is the class's repository (`findAll()`) or a parameter, and a value said
//! as «un/una» (`di una città`, `dato un cliente`) is a parameter too.
//!
//! It answers only what the simpler readers do not: a sentence with two parts at least (a filter and an order, a limit and a
//! sum), or a condition they cannot write (a comparison, a period, a relation, an alternative). Anything it cannot bind is a
//! refusal that says what — never a pipeline that quietly drops a word.

pub(crate) mod cond;
mod dates;

use arbor_phrase::prelude::{Action as Asked, Cond, Group, Op, OrderBy, Query};

use self::cond::Conditions;
use super::{boxed, element_of, entity, field_named, item_for, list_meant, Here};
use crate::catalog::{render, Catalog};
use crate::decl::{simple_generic, simple_type, Class};
use crate::expr::{silent, Mode, Part, Step};
use crate::grammar::Action;
use crate::outcome::reason;
use crate::sort::{accessor, comparator};
use crate::words::{capital, lower_camel, names, subwords};

/// Words that say a value comes from outside: `di una città`, `dato un cliente`, `per un mittente`.
const GIVEN_LEADS: &[&str] = &["di", "del", "della", "per", "con", "dato", "data", "dati", "date", "of", "for", "with", "given"];
const INDEFINITE: &[&str] = &["un", "una", "uno", "un'", "a", "an", "certo", "certa"];

/// The request on a list, when it is one this reader is for (see the module's doc).
pub(crate) fn read(here: &Here, words: &[String]) -> Option<Part> {
    let (q, given, words) = frame(words)?;
    let (elem, source, mut params) = source(here, &q, &words)?;
    let entity = entity(here.decls, &elem)?;
    Some(match write(here, &q, entity, &source, &given, &mut params) {
        Ok(step) => Part::Code(Step { params, ..step }),
        Err(why) => silent(why),
    })
}

/// The request on a list, read **before** the project's calls: only when the words work on the list itself (`filtra`, `primi`,
/// `raggruppa`, a pronoun) or say what no call can (an alternative, a relation, a comparison). Otherwise the calls are asked
/// first and [`read`] is their fallback (`expr::run`): `conta messaggi falliti` is the service's count, not a stream of a list
/// that happens to be in scope.
pub(crate) fn read_first(here: &Here, words: &[String]) -> Option<Part> {
    let on_the_list = words.iter().any(|w| Catalog::bennu().for_word("stream", w).is_some()) || super::pronoun(words);
    let (q, _, _) = frame(words)?;
    (on_the_list || q.filter.as_ref().is_some_and(beyond_values)).then(|| read(here, words)).flatten()
}

/// Whether the words are a whole request this reader is for — before anything is known of the code around them: the reader of
/// a plain sort (`ordina clienti per nome`) stands aside for `clienti attivi ordinati per nome`, and for `che hanno ordinato`.
pub(crate) fn claims(words: &[String]) -> bool {
    frame(words).is_some()
}

/// The sentence's frame, the values given from outside, and the words it was read from — when it is a whole request.
fn frame(words: &[String]) -> Option<(Query, Vec<String>, Vec<String>)> {
    let (given, words) = given_values(words);
    let words: Vec<String> = words.into_iter().filter(|w| !asks_filter(w)).collect();
    // as typed: a capital is what tells `di Milano` (a value) from `di clienti`
    let q = arbor_phrase::prelude::read(&words.iter().map(|w| crate::words::cased(w)).collect::<Vec<_>>().join(" "));
    (q.unread.is_empty() && q.subject.is_some() && rich(&q, !given.is_empty())).then_some((q, given, words))
}

/// `filtra`, `seleziona`: the verb of a filter says nothing the frame does not.
fn asks_filter(w: &str) -> bool {
    Catalog::bennu().for_word("stream", w).is_some_and(|e| e.id == "stream.filter")
}

/// The values said as «un/una»: `di una città` → `città`, with the words left for the sentence.
fn given_values(words: &[String]) -> (Vec<String>, Vec<String>) {
    let mut given = Vec::new();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let lead = GIVEN_LEADS.contains(&words[i].as_str());
        if lead && words.get(i + 1).is_some_and(|a| INDEFINITE.contains(&a.as_str())) && words.get(i + 2).is_some() {
            given.push(arbor_phrase::prelude::fold(&words[i + 2]));
            i += 3;
            continue;
        }
        rest.push(words[i].clone());
        i += 1;
    }
    (given, rest)
}

/// Two parts at least, or a condition the single-operation readers cannot write.
fn rich(q: &Query, given: bool) -> bool {
    let aggregate = !matches!(q.action, Asked::Find);
    let parts = [q.filter.is_some(), !q.order.is_empty(), q.limit.is_some(), !q.group_by.is_empty(), aggregate, given, !q.fields.is_empty()].iter().filter(|p| **p).count();
    parts >= 2 || q.filter.as_ref().is_some_and(beyond_values)
}

/// A condition the value binder does not write: a comparison, a period, a relation, an alternative, a negated group.
fn beyond_values(c: &Cond) -> bool {
    match c {
        Cond::All { of } => of.iter().any(beyond_values),
        // `ultimi 7 giorni` alone the value binder writes already
        Cond::Time { span, .. } => !matches!(span, arbor_phrase::prelude::TimeSpan::Last { .. }),
        Cond::Any { .. } | Cond::CountOf { .. } | Cond::Did { .. } | Cond::Has { .. } => true,
        Cond::Not { cond } => !matches!(**cond, Cond::Flag { .. }) && beyond_values(cond),
        Cond::Compare { op, .. } => !matches!(op, Op::Eq | Op::Ne),
        Cond::Flag { .. } => false,
    }
}

/// The list and its element: a list in scope (an expression), else — in a new method — the entity the subject names, read
/// from the class's repository when it has a `findAll()` of it, or taken as a parameter.
fn source(here: &Here, q: &Query, words: &[String]) -> Option<(String, String, Vec<(String, String)>)> {
    let head = q.subject.as_ref()?.head().to_string();
    if here.mode == Mode::Expr {
        // the list the sentence is about: its subject (`clienti … con più di 5 ordini` is about `clienti`), else the one meant
        let lists: Vec<(String, String)> = here.ctx.vars.iter().chain(&here.ctx.fields).filter_map(|(t, n)| Some((element_of(t)?.to_string(), n.clone()))).collect();
        let by_subject: Vec<&(String, String)> = lists.iter().filter(|(e, n)| subwords(n).iter().any(|p| names(&head, p)) || subwords(e).last().is_some_and(|l| names(&head, l))).collect();
        let (elem, list) = match by_subject.as_slice() {
            [one] => (*one).clone(),
            _ => list_meant(here, words)?,
        };
        return Some((elem, list, Vec::new()));
    }
    // the class called so in the words' own language first (`clienti` → `Cliente`), through a translation only when none is
    let entities: Vec<&Class> = here.decls.all().filter(|c| entity(here.decls, &c.name).is_some()).collect();
    let last = |c: &Class| subwords(&c.name).last().cloned().unwrap_or_default();
    let same: Vec<&Class> = entities.iter().copied().filter(|c| crate::words::same(&head, &last(c))).collect();
    let named: Vec<&Class> = if same.is_empty() { entities.iter().copied().filter(|c| names(&head, &last(c))).collect() } else { same };
    let [class] = named.as_slice() else { return None };
    let elem = class.name.clone();
    // a field of the class whose type reads every one of them
    let read_all = here.ctx.fields.iter().find_map(|(ty, field)| {
        let holder = here.decls.class(&simple_type(ty))?;
        let m = holder.methods.iter().find(|m| m.params.is_empty() && element_of(&simple_generic(&m.full_ret)) == Some(elem.as_str()) && ["find", "list", "get", "load", "all"].iter().any(|v| m.name.to_lowercase().starts_with(v)))?;
        Some(format!("{field}.{}()", m.name))
    });
    Some(match read_all {
        Some(call) => (elem, call, Vec::new()),
        None => {
            let name = arbor_phrase::prelude::plural_name(&lower_camel(&elem));
            (elem.clone(), name.clone(), vec![(format!("List<{elem}>"), name)])
        }
    })
}

fn write(here: &Here, q: &Query, entity: &Class, source: &str, given: &[String], params: &mut Vec<(String, String)>) -> Result<Step, String> {
    let elem = entity.name.clone();
    let item = item_for(here.ctx, &elem);
    let c = Conditions { decls: here.decls, entity, item: item.clone() };
    let mut why = vec![reason(format!("letto come una richiesta su una lista di {elem}"), 0.85)];
    let mut understood: Vec<String> = Vec::new();

    // the conditions: the sentence's, and one per value given from outside
    let mut conds: Vec<String> = Vec::new();
    if let Some(f) = &q.filter {
        conds.push(c.cond(f)?);
        understood.push("filtrati".to_string());
    }
    for word in given {
        let field = field_named(entity, word).ok_or_else(|| format!("«{word}»: {elem} non ha un campo che si chiami così"))?;
        let value = given_value(here, field, params)?;
        let get = c.get(field)?;
        let ty = simple_type(&field.0);
        let primitive_or_enum = boxed(&ty) != ty || here.decls.class(&ty).is_some_and(|k| k.is_enum());
        conds.push(if primitive_or_enum { render("cond.equals", &[("get", &get), ("value", &value)]) } else { render("cond.param", &[("name", &value), ("get", &get)]) });
        why.push(reason(format!("«un/una {word}» diventa {value}"), 0.85));
    }
    let cond = (!conds.is_empty()).then(|| conds.join(&render("cond.and", &[])));

    let mut expr = render("pipeline.stream", &[("list", source)]);
    let exists = q.action == Asked::Exists && q.group_by.is_empty();
    if let (Some(cond), false) = (&cond, exists) {
        expr.push_str(&render("pipeline.filter", &[("item", &item), ("cond", cond)]));
    }
    if q.distinct {
        expr.push_str(&render("pipeline.distinct", &[]));
    }
    if let Some(o) = q.order.first() {
        let key = match &o.by {
            OrderBy::Field { field } => c.field_for(field).ok_or_else(|| format!("ordinati per «{}»: {elem} non ha quel campo", field.text))?,
            OrderBy::Time => c.date_field().ok_or_else(|| format!("{elem} non ha una data per cui ordinare, o ne ha più d'una: nominala"))?,
            OrderBy::Name => ["nome", "name", "descrizione", "description", "ragioneSociale"].iter().find_map(|n| field_named(entity, n)).ok_or_else(|| format!("{elem} non ha un nome per cui ordinare"))?,
            OrderBy::Measure => return Err("ordinare per un totale calcolato: scrivilo a mano".into()),
        };
        // `i 5 clienti con più ordini`: a collection orders by how many it holds
        let cmp = if element_of(&key.0).is_some() {
            let by_size = render("pipeline.order.size", &[("type", &elem), ("item", &item), ("get", &c.get(key)?)]);
            if o.descending { format!("{by_size}{}", render("pipeline.reversed", &[])) } else { by_size }
        } else {
            comparator(entity, std::slice::from_ref(key), o.descending)?
        };
        expr.push_str(&render("stream.sorted", &[("comparator", &cmp)]));
        understood.push(format!("ordinati per {}{}", key.1, if o.descending { " decrescente" } else { "" }));
    }
    let first_only = q.limit == Some(1) && q.action == Asked::Find && q.group_by.is_empty();
    if let (Some(n), false) = (q.limit, first_only) {
        expr.push_str(&render("pipeline.limit", &[("n", &n.to_string())]));
        understood.push(format!("i primi {n}"));
    }
    // `nome dei clienti attivi` → their names; `ordini dei clienti attivi` → the orders they hold, as one list
    let mut out = elem.clone();
    if q.action == Asked::Find && q.group_by.is_empty() && !q.fields.is_empty() {
        let [field] = q.fields.as_slice() else {
            return Err(format!("più campi insieme ({}): Java non ha tuple — crea un DTO e chiedi la mappatura", q.fields.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join(", ")));
        };
        let f = c.field_for(field).ok_or_else(|| format!("«{}»: {elem} non ha quel campo", field.text))?;
        if let Some(inner) = element_of(&f.0) {
            expr.push_str(&render("pipeline.flatmap", &[("item", &item), ("get", &c.get(f)?)]));
            out = inner.to_string();
        } else {
            let (reference, _) = accessor(entity, &f.1, &f.0).ok_or_else(|| format!("{elem} non ha un getter per «{}»", f.1))?;
            expr.push_str(&render("pipeline.map", &[("ref", &reference)]));
            out = boxed(&simple_type(&f.0));
        }
        understood.push(format!("solo {}", f.1));
    }

    let (end, ret, action) = terminal(here, q, &c, cond.as_deref(), first_only, &out)?;
    let values = flags_said(&c, q.filter.as_ref());
    expr.push_str(&end);
    understood.insert(0, format!("{} di {elem}", match q.action {
        Asked::Count => "quanti",
        Asked::Exists => "se esiste",
        Asked::Sum => "somma",
        Asked::Avg => "media",
        Asked::Min => "minimo",
        Asked::Max => "massimo",
        Asked::Find => "lista",
    }));
    Ok(Step {
        expr,
        ret,
        action,
        entity: elem,
        name: Some(variable_name(q, &c, &values)),
        values,
        key: "pipeline".into(),
        why,
        understood: vec![understood.join(", ")],
        ..Default::default()
    })
}

/// How the pipeline ends, the type it gives, and the action it is (for the method's name).
/// `out` is what a list holds once the fields asked for are taken (`String` for `nome dei clienti`).
fn terminal(here: &Here, q: &Query, c: &Conditions, cond: Option<&str>, first_only: bool, out: &str) -> Result<(String, String, Option<Action>), String> {
    let elem = &c.entity.name;
    if let Some(g) = q.group_by.first() {
        let (key, key_ty) = match g {
            Group::Field { field } => {
                let f = c.field_for(field).ok_or_else(|| format!("raggruppati per «{}»: {elem} non ha quel campo", field.text))?;
                let (reference, _) = accessor(c.entity, &f.1, &f.0).ok_or_else(|| format!("{elem} non ha un getter per «{}»", f.1))?;
                (reference, boxed(&simple_type(&f.0)))
            }
            Group::Time { unit } => {
                let f = c.date_field().ok_or_else(|| format!("{elem} non ha una data per cui raggruppare"))?;
                let d = dates::as_date(&c.get(f)?, &f.0).ok_or_else(|| format!("{} è di tipo {}: raggruppalo a mano", f.1, f.0))?;
                let (key, ty) = dates::period_key(&d, *unit)?;
                (format!("{} -> {key}", c.item), ty.to_string())
            }
        };
        return match q.action {
            Asked::Find => Ok((render("pipeline.group", &[("key", &key)]), format!("Map<{key_ty}, List<{elem}>>"), Some(Action::Find))),
            Asked::Count => Ok((render("pipeline.countby", &[("key", &key)]), format!("Map<{key_ty}, Long>"), Some(Action::Count))),
            // `somma importo degli ordini per cliente`: a total per group
            Asked::Sum | Asked::Avg => {
                let (reference, kind, ty) = measure_of(q, c)?;
                Ok(match (q.action, ty.as_str()) {
                    (Asked::Avg, _) => (render("pipeline.group.average", &[("key", &key), ("ref", &reference)]), format!("Map<{key_ty}, Double>"), None),
                    (_, "BigDecimal") => (render("pipeline.group.sum.decimal", &[("key", &key), ("ref", &reference)]), format!("Map<{key_ty}, BigDecimal>"), None),
                    _ => {
                        let summing = if kind == "Int" { "Int" } else { kind };
                        (render("pipeline.group.sum", &[("key", &key), ("kind", summing), ("ref", &reference)]), format!("Map<{key_ty}, {}>", if kind == "Int" { "Integer" } else { kind }), None)
                    }
                })
            }
            _ => Err("il massimo o il minimo per gruppo: scrivilo a mano".into()),
        };
    }
    Ok(match q.action {
        Asked::Find if first_only => (render("pipeline.first", &[]), format!("Optional<{out}>"), Some(Action::Find)),
        Asked::Find => (here.habits.stream_close().to_string(), format!("List<{out}>"), Some(Action::Find)),
        Asked::Count => (render("pipeline.count", &[]), "long".into(), Some(Action::Count)),
        Asked::Exists => match cond {
            Some(cond) => (render("pipeline.any", &[("item", &c.item), ("cond", cond)]), "boolean".into(), Some(Action::Exists)),
            None => return Err("esiste… con quale condizione?".into()),
        },
        Asked::Sum | Asked::Avg | Asked::Min | Asked::Max => {
            let (reference, kind, ty) = measure_of(q, c)?;
            match q.action {
                Asked::Sum if ty == "BigDecimal" => (render("pipeline.sum.decimal", &[("ref", &reference)]), "BigDecimal".into(), None),
                Asked::Sum => (render("pipeline.sum", &[("kind", kind), ("ref", &reference)]), kind.to_lowercase(), None),
                Asked::Avg => (render("pipeline.average", &[("kind", kind), ("ref", &reference)]), "double".into(), None),
                Asked::Max => (render("pipeline.max", &[("ref", &reference)]), format!("Optional<{}>", boxed(&ty)), None),
                _ => (render("pipeline.min", &[("ref", &reference)]), format!("Optional<{}>", boxed(&ty)), None),
            }
        }
    })
}

/// The numeric field a total, an average, a maximum is of: its getter's reference, the stream's kind (`Long`, `Int`, `Double`)
/// and its simple type.
fn measure_of(q: &Query, c: &Conditions) -> Result<(String, &'static str, String), String> {
    let elem = &c.entity.name;
    let m = q.measure.as_ref().ok_or("la somma, la media… di quale campo?")?;
    let f = c.field_for(m).filter(|f| cond::numeric(&f.0)).ok_or_else(|| format!("«{}» non è un campo numerico di {elem}", m.text))?;
    let (reference, kind) = accessor(c.entity, &f.1, &f.0).ok_or_else(|| format!("{elem} non ha un getter per «{}»", f.1))?;
    let ty = simple_type(&f.0);
    let kind = if kind.is_empty() { boxed_kind(&ty) } else { kind };
    Ok((reference, kind, ty))
}

fn boxed_kind(ty: &str) -> &'static str {
    match ty {
        "Long" => "Long",
        "Integer" | "Short" => "Int",
        _ => "Double",
    }
}

/// A value given from outside: in a new method a parameter named after the field; in an expression the variable in scope that
/// holds one (by its name, else the only one of its type).
fn given_value(here: &Here, field: &(String, String), params: &mut Vec<(String, String)>) -> Result<String, String> {
    if here.mode == Mode::Method {
        if !params.iter().any(|(_, n)| *n == field.1) {
            params.push((field.0.clone(), field.1.clone()));
        }
        return Ok(field.1.clone());
    }
    let scope: Vec<&(String, String)> = here.ctx.vars.iter().chain(&here.ctx.fields).collect();
    if let Some((_, n)) = scope.iter().find(|(_, n)| *n == field.1) {
        return Ok(n.clone());
    }
    let typed: Vec<&&(String, String)> = scope.iter().filter(|(t, _)| simple_type(t) == simple_type(&field.0)).collect();
    match typed.as_slice() {
        [one] => Ok(one.1.clone()),
        [] => Err(format!("quale {}? nessuna variabile qui lo tiene", field.1)),
        _ => Err(format!("quale {}? più variabili qui sono del suo tipo", field.1)),
    }
}

/// The states said, as the code names them — for the variable's and the method's name: an enum constant camel-cased
/// (`falliti` → `Failed` for `FAILED`), a yes/no field by its name (`attivi` → `Active` for `active`).
fn flags_said(c: &Conditions, filter: Option<&Cond>) -> Vec<String> {
    fn walk(c: &Conditions, cond: &Cond, out: &mut Vec<String>) {
        match cond {
            Cond::All { of } => of.iter().for_each(|x| walk(c, x, out)),
            Cond::Flag { word } => out.push(c.named_state(word.head()).unwrap_or_else(|| capital(word.head()))),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(f) = filter {
        walk(c, f, &mut out);
    }
    out
}

/// The variable a result is held in, the way the single-operation readers name theirs: `top5Messages`, `failedMessageCount`,
/// `activeClientes`, `firstMessage`, `totalAmount`.
fn variable_name(q: &Query, c: &Conditions, values: &[String]) -> String {
    let elem = &c.entity.name;
    let many = arbor_phrase::prelude::plural_name(elem);
    let measure = || q.measure.as_ref().and_then(|m| c.field_for(m)).map(|f| capital(&f.1)).unwrap_or_default();
    let name = match q.action {
        _ if !q.group_by.is_empty() => {
            let by = match &q.group_by[0] {
                Group::Field { field } => c.field_for(field).map(|f| capital(&f.1)).unwrap_or_default(),
                Group::Time { unit } => format!("{unit:?}"),
            };
            format!("{}By{by}", if q.action == Asked::Count { format!("{elem}Count") } else { many.clone() })
        }
        Asked::Count => format!("{}{elem}Count", values.concat()),
        Asked::Exists => format!("any{}{elem}", values.concat()),
        Asked::Sum => format!("total{}", measure()),
        Asked::Avg => format!("average{}", measure()),
        Asked::Max => format!("max{}", measure()),
        Asked::Min => format!("min{}", measure()),
        // the fields taken: `nomi`, `ordini`
        Asked::Find if q.group_by.is_empty() && q.fields.len() == 1 => match c.field_for(&q.fields[0]) {
            Some(f) if element_of(&f.0).is_some() => f.1.clone(),
            Some(f) => arbor_phrase::prelude::plural_name(&f.1),
            None => many.clone(),
        },
        Asked::Find if q.limit == Some(1) => format!("first{elem}"),
        Asked::Find => match q.limit {
            Some(n) if values.is_empty() => format!("top{n}{many}"),
            _ => format!("{}{many}", values.concat()),
        },
    };
    lower_camel(&name)
}

#[cfg(test)]
pub(crate) mod tests;
