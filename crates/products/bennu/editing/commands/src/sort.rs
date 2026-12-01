//! Sorting: `ordina i messaggi per data decrescente`, `metodo di merge sort che ordina la lista di messaggi per id`.
//!
//! The order is a `Comparator` built from the entity's accessors (a record's component, a getter, Lombok's), one key after the
//! other (`per stato e data`), reversed on `decrescente`. Without an algorithm named, the list sorts the standard way; with one
//! (merge, quick, insertion, bubble), a generic helper `mergeSort(List<T>, Comparator<? super T>)` is written once in the class —
//! not a sort bound to one field — and called with the comparator. A helper the class already has is reused.

use crate::catalog::{render, Catalog, Entry};
use crate::compose::imports_for;
use crate::decl::{Class, Decls, Kind};
use crate::expr::Ctx;
use crate::habits::Habits;
use crate::outcome::{confidence, reason, Code, Outcome, Placement, Reason, Silent};
use crate::scope::Scope;
use crate::words::{self, capital, names, subwords};

const SORT_WORDS: &[&str] = &["ordina", "ordinare", "ordinati", "ordinate", "ordinata", "ordinato", "ordinamento", "ordinali", "ordinale", "sort", "sorts", "sorted", "sorting", "riordina"];
/// Words around an algorithm's name: never a key.
const HOW_WORDS: &[&str] = &["sort", "usando", "using", "algoritmo", "algorithm", "tramite", "via"];
const DESCENDING: &[&str] = &["decrescente", "discendente", "desc", "descending", "inverso", "contrario", "reversed", "reverse"];

/// The sorting helper the words name (`merge`, `quicksort`, `bolle`): an entry of the catalog's `sort.helper` family.
fn algorithm(tokens: &[String]) -> Option<&'static Entry> {
    Catalog::bennu().said("sort.helper", tokens)
}

/// A word that names how to sort, not by what: an algorithm's own word, or one around it.
fn names_how(t: &str) -> bool {
    HOW_WORDS.contains(&t) || Catalog::bennu().for_word("sort.helper", t).is_some()
}

pub fn asks_for_sorting(tokens: &[String]) -> bool {
    tokens.iter().any(|t| SORT_WORDS.contains(&t.as_str())) || algorithm(tokens).is_some()
}

/// Where the words that ask for an order start (`ordinati` in `lista messaggi bozza ordinati per data`).
pub(crate) fn sorting_at(tokens: &[String]) -> Option<usize> {
    tokens.iter().position(|t| SORT_WORDS.contains(&t.as_str()))
}

/// `Message::getCreatedAt` — the accessor of `field` on `entity`, and the comparator family its type needs.
pub(crate) fn accessor(entity: &Class, field: &str, ty: &str) -> Option<(String, &'static str)> {
    let kind = match ty {
        "long" => "Long",
        "int" | "short" | "byte" | "char" => "Int",
        "double" | "float" => "Double",
        _ => "",
    };
    let lombok = entity.annotations.iter().any(|a| matches!(a.as_str(), "Getter" | "Data" | "Value"));
    let getter = format!("{}{}", if ty == "boolean" { "is" } else { "get" }, capital(field));
    let reference = if entity.kind == Kind::Record {
        format!("{}::{field}", entity.name)
    } else if lombok || entity.methods.iter().any(|m| m.name == getter && m.params.is_empty()) {
        format!("{}::{getter}", entity.name)
    } else {
        return None;
    };
    Some((reference, kind))
}

/// The comparator for `keys`, `reversed` on the whole.
pub(crate) fn comparator(entity: &Class, keys: &[(String, String)], reversed: bool) -> Result<String, String> {
    let mut out = String::new();
    for (i, (ty, field)) in keys.iter().enumerate() {
        let (r, kind) = match field.split_once('.') {
            // through the field that holds it: `o -> o.getId().getIdcom()`
            Some((outer, inner)) => {
                let outer_ty = entity.fields.iter().find(|(_, n)| n == outer).map(|(t, _)| t.clone()).unwrap_or_default();
                accessor(entity, outer, &outer_ty).ok_or_else(|| format!("{} non ha un getter per «{outer}»", entity.name))?;
                let get = |f: &str, t: &str| format!("{}{}()", if t == "boolean" { "is" } else { "get" }, capital(f));
                let kind = accessor(&Class { kind: Kind::Record, name: String::new(), ..Default::default() }, inner, ty).map_or("", |a| a.1);
                // typed: `.reversed()` and `thenComparing` leave Java nothing to infer an untyped lambda's parameter from
                (format!("({} o) -> o.{}.{}", entity.name, get(outer, &outer_ty), get(inner, ty)), kind)
            }
            None => accessor(entity, field, ty).ok_or_else(|| format!("{} non ha un getter per «{field}»", entity.name))?,
        };
        out.push_str(&render(if i == 0 { "sort.comparator.first" } else { "sort.comparator.next" }, &[("kind", kind), ("ref", &r)]));
    }
    if reversed {
        out.push_str(&render("sort.comparator.reversed", &[]));
    }
    Ok(out)
}

/// The entity the command sorts: a class with fields whose name the words say, the one a list in scope holds first.
pub(crate) fn entity_named<'a>(decls: &'a Decls, ctx: &Ctx, tokens: &[String]) -> Option<&'a Class> {
    // a list at hand the words name (`ordina comunicazioni` and a `List<WInvComEntity> comunicazioni`): its element, whatever
    // the class is called
    let lists: Vec<(&str, &str)> = ctx
        .vars
        .iter()
        .chain(&ctx.fields)
        .filter_map(|(t, n)| t.strip_prefix("List<").and_then(|r| r.strip_suffix('>')).map(|e| (e, n.as_str())))
        .collect();
    // a part of the name said as it is (`com` of `lista_com`), or a longer part in another form
    let said_name = |n: &str| tokens.iter().any(|t| names(t, n) || subwords(n).iter().any(|s| t == s || (s.chars().count() > 3 && names(t, s))));
    let filled = |n: &str| ctx.var_words.iter().any(|(v, ws)| v == n && ws.iter().any(|w| w.chars().count() > 3 && tokens.iter().any(|t| names(t, w))));
    if let Some(c) = lists.iter().find(|(_, n)| said_name(n) || filled(n)).and_then(|(e, _)| decls.class(e)) {
        return Some(c);
    }
    let mut named: Vec<&Class> = decls
        .all()
        .filter(|c| !c.is_enum() && !c.fields.is_empty() && c.kind != Kind::Interface)
        .filter(|c| {
            // every word of its name said, or its last one (`dto` for `MessageDto`) when a list of it is at hand
            let sw = subwords(&c.name);
            let said = |s: &String| tokens.iter().any(|t| names(t, s));
            !sw.is_empty() && (sw.iter().all(said) || (sw.last().is_some_and(said) && ctx.vars.iter().any(|(t, _)| *t == format!("List<{}>", c.name))))
        })
        .collect();
    // a DTO or a filter that also matches (`MessageDto`, `MessageFilter`) loses to the plain name
    named.sort_by_key(|c| (std::cmp::Reverse(ctx.vars.iter().any(|(t, _)| *t == format!("List<{}>", c.name))), subwords(&c.name).len()));
    // nothing named: the one list at hand
    named.first().copied().or_else(|| match lists.as_slice() {
        [(e, _)] => decls.class(e),
        _ => None,
    })
}

pub fn sort(decls: &Decls, scope: &Scope, tokens: &[String], method: bool, habits: &dyn Habits, statement: bool) -> Outcome {
    let ctx = Ctx::of(&scope);
    let Some(entity) = entity_named(decls, &ctx, tokens) else {
        return Outcome::Silent(Silent::plain("ordinare cosa? Nessuna classe del progetto ha il nome che il comando dice"));
    };
    // the keys: the fields named after «per» / «by», in order
    let mut keys: Vec<(String, String)> = Vec::new();
    let start = tokens.iter().position(|t| matches!(t.as_str(), "per" | "by" | "for" | "secondo" | "su" | "on")).map_or(tokens.len(), |i| i + 1);
    for t in &tokens[start..] {
        if words::is_filler(t) || DESCENDING.contains(&t.as_str()) || names_how(t) || matches!(t.as_str(), "crescente" | "ascending" | "asc") {
            continue;
        }
        let field = entity
            .fields
            .iter()
            .find(|(_, n)| names(t, n) || subwords(n).last().is_some_and(|l| names(t, l) && subwords(n).len() <= 2))
            .or_else(|| entity.fields.iter().find(|(ty, _)| ty != "String" && subwords(ty).iter().any(|s| names(t, s))))
            .cloned()
            // a field of a field (`idcom` inside an embedded `id`): the path to it
            .or_else(|| {
                entity.fields.iter().find_map(|(ty, outer)| {
                    let inner = decls.class(ty).filter(|c| !c.is_enum())?;
                    inner.fields.iter().find(|(_, n)| names(t, n)).map(|(ity, n)| (ity.clone(), format!("{outer}.{n}")))
                })
            });
        let field = field.as_ref();
        match field {
            Some(f) if !keys.contains(f) => keys.push(f.clone()),
            Some(_) => {}
            None => {
                let chips = entity.fields.iter().map(|f| f.1.clone()).collect();
                return Outcome::Silent(Silent::with_chips(format!("«{t}» non è un campo di {}", entity.name), format!("Campi di {}:", entity.name), chips, t.clone()));
            }
        }
    }
    if keys.is_empty() {
        let chips = entity.fields.iter().map(|f| f.1.clone()).collect();
        return Outcome::Silent(Silent::with_chips(format!("ordinare {} per cosa?", entity.name), "Aggiungi «per» e un campo:", chips, ""));
    }
    let reversed = tokens.iter().any(|t| DESCENDING.contains(&t.as_str()));
    let cmp = match comparator(entity, &keys, reversed) {
        Ok(c) => c,
        Err(why) => return Outcome::Silent(Silent::plain(why)),
    };
    let algo = algorithm(tokens);
    let mut why: Vec<Reason> = Vec::new();
    let list_type = format!("List<{}>", entity.name);
    let by: String = keys.iter().map(|(_, f)| capital(f)).collect::<Vec<_>>().join("And");
    let suffix = if reversed { "Desc" } else { "" };
    // the helper: written unless the class already has one of that name
    let has_helper = |name: &str| decls.class(&scope.class).is_some_and(|c| c.methods.iter().any(|m| m.name == name));
    let extra_member = algo.filter(|a| !has_helper(a.key("name"))).map(|a| a.text.clone());
    if let Some(a) = algo {
        if has_helper(a.key("name")) {
            why.push(reason(format!("{} c’è già nella classe: lo riuso", a.key("name")), 0.95));
        }
    }
    let sorted_of = |list: &str| match algo {
        Some(a) => render("sort.call", &[("helper", a.key("name")), ("list", list), ("comparator", &cmp)]),
        None => render("sort.stream", &[("list", list), ("comparator", &cmp), ("close", habits.stream_close())]),
    };
    let (template, placement) = if method {
        let param = format!("{}s", words::lower_camel(&entity.name));
        let name = format!("sort{}sBy{by}{suffix}", entity.name);
        let body = format!("    {}", render("statement.return", &[("expr", &sorted_of(&param))]));
        let params = render("member.param", &[("type", &ctx.param_type(&list_type)), ("name", &param)]);
        // between members it goes where the caret is; inside a method, after it
        (render("member.method", &[("type", &list_type), ("name", &name), ("params", &params), ("body", &body)]), if scope.in_body { Placement::Member } else { Placement::Here })
    } else {
        if !scope.in_body {
            return Outcome::Silent(Silent::plain("qui non si scrive un’istruzione: per un metodo nuovo, comincia con «metodo»"));
        }
        let lists: Vec<&(String, String)> = ctx.vars.iter().chain(&ctx.fields).filter(|(t, _)| *t == list_type).collect();
        let list = match lists.as_slice() {
            [one] => one.1.clone(),
            [] => return Outcome::Silent(Silent::plain(format!("nessuna lista di {} qui da ordinare", entity.name))),
            many => {
                // by its name, else by the words of the call that filled it
                let filled = |n: &str| ctx.var_words.iter().any(|(v, ws)| v == n && ws.iter().any(|w| w.chars().count() > 3 && tokens.iter().any(|t| names(t, w))));
                let by_name = many.iter().find(|(_, n)| tokens.iter().any(|t| subwords(n).iter().any(|s| names(t, s)))).or_else(|| many.iter().find(|(_, n)| filled(n)));
                match by_name {
                    Some((_, n)) => n.clone(),
                    None => return Outcome::Silent(Silent::with_chips("quale lista?", "Nomina la lista:", many.iter().map(|l| l.1.clone()).collect(), "")),
                }
            }
        };
        let code = match (algo, statement) {
            // in place, the plain way, when it is a statement of its own
            (None, true) => render("sort.in_place", &[("list", &list), ("comparator", &cmp)]),
            (_, true) => render("statement.declare", &[("type", &ctx.local(&list_type)), ("name", &format!("sorted{}", capital(&list))), ("expr", &sorted_of(&list))]),
            (_, false) => sorted_of(&list),
        };
        (code, Placement::Here)
    };
    if keys.len() > 1 {
        why.push(reason(format!("a parità di {} decide {}", keys[0].1, keys[1..].iter().map(|k| k.1.as_str()).collect::<Vec<_>>().join(", poi ")), 1.0));
    }
    let filled = format!("{template} {}", extra_member.clone().unwrap_or_default());
    let imports = imports_for(&filled, decls, scope);
    let understood = format!(
        "ordina {} per {}{}{}",
        entity.name,
        keys.iter().map(|k| k.1.as_str()).collect::<Vec<_>>().join(", "),
        if reversed { " decrescente" } else { "" },
        algo.map_or(String::new(), |a| format!(" con {}", a.key("name")))
    );
    Outcome::Code(Code {
        template,
        asks: Vec::new(),
        placement,
        member_at: scope.member_at,
        extra_member,
        extra_edits: Vec::new(),
        inject: None,
        inject_at: scope.field_at,
        imports,
        import_at: scope.import_at,
        danger: false,
        understood,
        confidence: confidence(&why),
        why,
        learn_key: "sort".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;
    use crate::habits::NoHabits;
    use crate::scope::scope_at;

    fn decls() -> Decls {
        let mut d = sandbox();
        d.add_source("Ticket.java", "package demo;\nimport lombok.Data;\n@Data\npublic class Ticket { private long id; private String title; private java.time.LocalDate dueDate; }");
        d.add_source("Note.java", "package demo;\npublic class Note { private String text; }");
        d
    }

    const SRC: &str = "package demo;\n\npublic class Desk {\n    void show(List<Ticket> tickets, List<MessageDto> dtos) {\n        CARET\n    }\n}\n";

    fn run(src: &str, cmd: &str) -> Outcome {
        let offset = src.find("CARET").unwrap();
        let src = src.replace("CARET", "");
        let tokens = words::tokens(cmd);
        let (method, rest) = crate::compose::method_request(&tokens);
        let statement = src[..offset].ends_with("        ");
        sort(&decls(), &scope_at(&src, offset), &rest, method, &NoHabits, statement)
    }

    fn code(src: &str, cmd: &str) -> Code {
        match run(src, cmd) {
            Outcome::Code(c) => c,
            other => panic!("«{cmd}»: {other:?}"),
        }
    }

    #[test]
    fn a_merge_sort_method_writes_the_generic_helper_beside_it() {
        let c = code(SRC, "fai un metodo di merge sort che ordina la lista di ticket x id");
        assert_eq!(c.placement, Placement::Member);
        assert_eq!(c.template, "public List<Ticket> sortTicketsById(List<Ticket> tickets) {\n    return mergeSort(tickets, Comparator.comparingLong(Ticket::getId));\n}");
        assert!(c.extra_member.as_deref().unwrap().starts_with("private static <T> List<T> mergeSort(List<T> items, Comparator<? super T> order) {"));
        assert!(c.imports.contains(&"java.util.ArrayList".to_string()) && c.imports.contains(&"java.util.Comparator".to_string()));
    }

    #[test]
    fn every_algorithm_has_its_helper() {
        for (word, helper) in [("quicksort", "quickSort"), ("insertion sort", "insertionSort"), ("bubble sort", "bubbleSort")] {
            let c = code(SRC, &format!("metodo {word} dei ticket per titolo"));
            assert!(c.template.contains(&format!("{helper}(tickets, Comparator.comparing(Ticket::getTitle))")), "{word}: {}", c.template);
            assert!(c.extra_member.unwrap().contains(&format!("List<T> {helper}(")));
        }
    }

    #[test]
    fn without_an_algorithm_the_standard_sort() {
        assert_eq!(code(SRC, "ordina i ticket per titolo").template, "tickets.sort(Comparator.comparing(Ticket::getTitle));");
        let m = code(SRC, "metodo che ordina i ticket per titolo");
        assert!(m.template.contains("return tickets.stream().sorted(Comparator.comparing(Ticket::getTitle)).toList();"));
        assert!(m.extra_member.is_none());
    }

    #[test]
    fn several_keys_and_descending() {
        let c = code(SRC, "ordina i ticket per data e titolo decrescente");
        assert_eq!(c.template, "tickets.sort(Comparator.comparing(Ticket::getDueDate).thenComparing(Ticket::getTitle).reversed());");
        assert!(c.why.iter().any(|w| w.text.contains("a parità di dueDate")));
    }

    #[test]
    fn records_use_their_components() {
        let c = code(SRC, "ordina i dto x id");
        assert_eq!(c.template, "dtos.sort(Comparator.comparing(MessageDto::id));");
    }

    #[test]
    fn a_field_without_getter_is_said() {
        let src = "package demo;\npublic class Desk {\n    void show(List<Note> notes) {\n        CARET\n    }\n}\n";
        assert!(matches!(run(src, "ordina le note per testo"), Outcome::Silent(s) if s.why.contains("getter")));
    }

    #[test]
    fn an_unknown_key_offers_the_fields() {
        assert!(matches!(run(SRC, "ordina i ticket per colore"), Outcome::Silent(s) if s.chips.contains(&"title".to_string())));
        assert!(matches!(run(SRC, "ordina i ticket"), Outcome::Silent(s) if s.why.contains("per cosa")));
    }

    #[test]
    fn an_algorithm_in_an_expression_still_writes_its_helper() {
        let c = code(SRC, "ordina i ticket per id con merge sort");
        assert_eq!(c.placement, Placement::Here);
        assert_eq!(c.template, "List<Ticket> sortedTickets = mergeSort(tickets, Comparator.comparingLong(Ticket::getId));");
        assert!(c.extra_member.is_some());
    }

    #[test]
    fn a_helper_the_class_has_is_reused() {
        let src = "package demo;\npublic class Desk {\n    void show(List<Ticket> tickets) {\n        CARET\n    }\n    private static <T> List<T> mergeSort(List<T> items, Comparator<? super T> order) { return items; }\n}\n";
        let offset = src.find("CARET").unwrap();
        let clean = src.replace("CARET", "");
        let mut d = decls();
        d.add_source("Desk.java", &clean);
        let Outcome::Code(c) = sort(&d, &scope_at(&clean, offset), &words::tokens("ordina i ticket per id con merge sort"), false, &NoHabits, true) else { panic!() };
        assert!(c.extra_member.is_none());
        assert!(c.why.iter().any(|w| w.text.contains("riuso")));
    }
}
