//! A command made of several statements, or a whole method; mappings between types; the names of what is computed; the imports
//! and the field the code needs; and how each word was read.

use std::collections::HashSet;

use crate::decl::{subject_of, Decls};
use crate::expr::{self, constants_for, Ctx, Mode, Part, Step};
use crate::catalog::render;
use crate::fuzzy::{fuzzy, vocabulary, Fix};
use crate::grammar::Action;
use crate::habits::Habits;
use crate::outcome::{confidence, reason, shift_slots, Code, Insert, Outcome, Placement, Reason, Silent, Word};
use crate::scope::Scope;
use crate::templates::{Site, Templates};
use crate::words::{self, capital, lower_camel, names, subwords, METHOD_FILLERS, METHOD_WORDS, NEGATIONS, PAGED, THEN_WORDS};

/// `mappa messaggi in dto`: a list in scope of the type the words name (or, with no word for it, the list computed last), mapped by a
/// mapper's method to the type the target word names.
pub fn mapping(decls: &Decls, ctx: &Ctx, words: &[String], habits: &dyn Habits) -> Part {
    let mut why: Vec<Reason> = Vec::new();
    let en: Vec<&String> = words.iter().filter(|w| !words::is_filler(w) && !words::is_verb(w)).collect();
    let lists: Vec<(String, String)> = ctx.vars.iter().filter_map(|(t, n)| Some((t.strip_prefix("List<")?.strip_suffix('>')?.to_string(), n.clone()))).collect();
    let named: Vec<&(String, String)> =
        lists.iter().filter(|(elem, var)| en.iter().any(|w| subwords(elem).iter().any(|e| names(w, e)) || subwords(var).iter().any(|v| names(w, v)))).collect();
    let (elem, var) = match named.as_slice() {
        [one] => (*one).clone(),
        [] => match lists.last() {
            Some(last) if lists.len() == 1 || words.iter().any(|w| w.ends_with("li") || w == "them") => {
                why.push(reason(format!("la lista mappata è «{}»", last.1), 0.9));
                last.clone()
            }
            Some(_) => return Part::Silent(Silent::with_chips("quale lista?", "Nomina la lista:", lists.iter().map(|l| l.1.clone()).collect(), ""), None),
            None => return Part::Silent(Silent::plain("nessuna lista qui da mappare"), None),
        },
        many => {
            // the list named by its own name (`bozze` → `drafts`) settles it
            let by_name: Vec<&&(String, String)> = many.iter().filter(|(_, v)| subwords(v).iter().any(|x| en.iter().any(|w| names(w, x)))).collect();
            match by_name.as_slice() {
                [one] => (**one).clone(),
                _ => return Part::Silent(Silent::with_chips("quale lista?", "Nomina la lista:", many.iter().map(|l| l.1.clone()).collect(), ""), None),
            }
        }
    };
    let target: Vec<&&String> = en.iter().filter(|w| !subwords(&elem).iter().any(|e| names(w, e)) && !subwords(&var).iter().any(|v| names(w, v))).collect();
    let found = decls.all().find_map(|c| {
        c.methods
            .iter()
            .find(|m| m.params.len() == 1 && m.params[0].0 == elem && m.ret != elem && target.iter().any(|t| subwords(&m.ret).iter().any(|r| names(t, r))))
            .map(|m| (c, m))
    });
    let Some((mapper, m)) = found else { return Part::Silent(Silent::plain("nessun metodo lo trasforma in quello che il comando nomina"), None) };
    let (field, held) = match ctx.fields.iter().find(|(t, _)| *t == mapper.name) {
        Some((_, n)) => (n.clone(), true),
        None => (habits.name_for(&mapper.name).unwrap_or_else(|| lower_camel(&mapper.name)), false),
    };
    if !held {
        why.push(reason(format!("{} non è un campo qui: va iniettato", mapper.name), 0.85));
    }
    Part::Code(Step {
        expr: render("list.map", &[("list", &var), ("mapper", &field), ("method", &m.name), ("close", habits.stream_close())]),
        ret: format!("List<{}>", m.ret),
        action: Some(Action::Convert),
        key: "list.map".into(),
        entity: m.ret.clone(),
        understood: vec![format!("mappa {var} in {} con {field}::{}", m.ret, m.name)],
        inject: (!held).then(|| (mapper.name.clone(), field)),
        why,
        ..Default::default()
    })
}

/// The name of the variable that holds what `step` returns: `draftMessages`, `sentMessageCount`, `messageDtos`.
pub fn variable_for(step: &Step, habits: &dyn Habits, taken: &[(String, String)]) -> String {
    let values: String = step.values.concat();
    let base = if let Some(n) = step.name.clone() {
        n
    } else if let Some(n) = habits.name_for(&step.ret).filter(|_| values.is_empty()) {
        n
    } else if step.action == Some(Action::Convert) {
        format!("{}s", lower_camel(&step.entity))
    } else if step.ret == "long" || step.ret == "int" {
        lower_camel(&format!("{values}{}Count", step.entity))
    } else if step.ret == "boolean" {
        // a question the method's name asks says the name (`isOrderExpired` → `orderExpired`), else «exists»
        let method = step.key.rsplit('.').next().unwrap_or("");
        let parts = crate::words::subwords(method);
        match parts.split_first() {
            Some((q, rest)) if matches!(q.as_str(), "is" | "has" | "can" | "should" | "are") && !rest.is_empty() => {
                lower_camel(&rest.iter().map(|w| capital(w)).collect::<String>())
            }
            _ => lower_camel(&format!("{values}{}Exists", step.entity)),
        }
    } else if step.ret.starts_with("Page<") {
        lower_camel(&format!("{values}{}Page", step.entity))
    } else if step.ret.starts_with("List<") || step.ret.starts_with("Set<") || step.ret.starts_with("Collection<") {
        lower_camel(&format!("{values}{}s", step.entity))
    } else {
        lower_camel(&format!("{values}{}", step.entity))
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.iter().any(|(_, v)| *v == name) {
        name = format!("{base}{n}");
        n += 1;
    }
    name
}

/// The method's name: the verb, the values, the subject, the fields it takes, and what it maps to.
pub fn method_name(steps: &[Step]) -> String {
    let first = &steps[0];
    let verb = match first.action {
        Some(Action::Count) => "count",
        Some(Action::Delete) => "delete",
        Some(Action::Exists) => "exists",
        _ => "find",
    };
    let by: Vec<String> = first.params.iter().filter(|(t, _)| t != "Pageable").map(|(_, n)| capital(n)).collect();
    // the subject in the plural, the one way every crate makes it (`Messages`, `Clienti`, `Children`) — in the singular for
    // a call that gives one (`findMessageById` for an `Optional<Message>`) or says whether one exists
    let one = matches!(first.action, Some(Action::Exists)) || crate::templates::returns_many(&first.ret) == Some(false) && first.action == Some(Action::Find);
    let subject = if one { first.entity.clone() } else { arbor_phrase::prelude::plural_name(&first.entity) };
    let mut name = format!("{verb}{}{subject}", first.values.concat());
    if !by.is_empty() {
        name.push_str(&format!("By{}", by.join("And")));
    }
    if let Some(last) = steps.last().filter(|s| s.action == Some(Action::Convert) && steps.len() > 1) {
        let suffix = last.entity.strip_prefix(&first.entity).filter(|s| !s.is_empty()).unwrap_or(&last.entity);
        name.push_str(&format!("As{suffix}"));
    }
    name
}

/// Splits a command into the commands of its statements: at «poi», «quindi», «then», and at «e»/«and» before a verb; «come X» /
/// «as X» at the end of a request is a mapping to X.
pub fn statements_of(words: &[String]) -> Vec<Vec<String>> {
    let mut parts: Vec<Vec<String>> = vec![Vec::new()];
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        // a verb, or a word that asks for a construct (`raggruppali`, `filtra`)
        let next_is_verb = words.get(i + 1).is_some_and(|n| words::is_verb(n) || crate::catalog::Catalog::bennu().knows(n));
        if THEN_WORDS.contains(&w) || ((w == "e" || w == "and") && next_is_verb) {
            parts.push(Vec::new());
        } else if (w == "come" || w == "as") && i + 1 < words.len() {
            parts.push(vec!["mappali".to_string(), "in".to_string(), words[i + 1].clone()]);
            i += 1;
        } else {
            parts.last_mut().expect("one part at least").push(words[i].clone());
        }
        i += 1;
    }
    parts.retain(|p| !p.is_empty());
    parts
}

/// A statement read as written; when a word stops it, the word it most likely is, at most three times — each correction said and
/// paid for. Returns the step and the corrections made `(from, to)`.
#[allow(clippy::too_many_arguments)]
fn part_with_fixes(decls: &Decls, templates: &Templates, ctx: &Ctx, words: &[String], habits: &dyn Habits, mode: Mode, vocab: &HashSet<String>, site: Site) -> (Part, Vec<(String, String)>) {
    let mut words = words.to_vec();
    let mut fixes: Vec<(String, String)> = Vec::new();
    let mut why: Vec<Reason> = Vec::new();
    loop {
        match expr::run(decls, templates, ctx, &words, habits, mode, site) {
            Part::Silent(s, Some(at)) if fixes.len() < 3 => match fuzzy(vocab, &words[at]) {
                Fix::One(to, d) => {
                    why.push(reason(format!("«{}» letto come «{to}»", words[at]), if d == 1 { 0.8 } else { 0.65 }));
                    fixes.push((words[at].clone(), to.clone()));
                    words[at] = to;
                }
                Fix::Many(options) => {
                    return (Part::Silent(Silent::with_chips(format!("«{}» potrebbe essere più parole", words[at]), "Intendevi?", options, words[at].clone()), None), fixes);
                }
                Fix::Code(options) => {
                    let why = format!("«{}» non è un valore conosciuto. I codici non si correggono: potrebbe essere un codice nuovo", words[at]);
                    return (Part::Silent(Silent::with_chips(why, "Intendevi?", options, words[at].clone()), None), fixes);
                }
                // no project word is near it: one may be another form of the same word (`uomini` for `uomo`)
                Fix::None => match crate::fuzzy::by_lemma(decls, &words[at]) {
                    Some(to) => {
                        why.push(reason(format!("«{}» letto come «{to}», la stessa parola", words[at]), 0.85));
                        fixes.push((words[at].clone(), to.clone()));
                        words[at] = to;
                    }
                    None => return (Part::Silent(s, None), fixes),
                },
            },
            Part::Code(mut step) => {
                why.append(&mut step.why);
                step.why = why;
                return (Part::Code(step), fixes);
            }
            other => return (other, fixes),
        }
    }
}

/// Known JDK and Spring types the generated code may name, for imports.
const KNOWN_TYPES: &[(&str, &str)] = &[
    ("List", "java.util.List"),
    ("Set", "java.util.Set"),
    ("Collectors", "java.util.stream.Collectors"),
    ("Page", "org.springframework.data.domain.Page"),
    ("Pageable", "org.springframework.data.domain.Pageable"),
    ("Query", "org.springframework.data.jpa.repository.Query"),
    ("Param", "org.springframework.data.repository.query.Param"),
    ("Optional", "java.util.Optional"),
    ("ArrayList", "java.util.ArrayList"),
    ("Comparator", "java.util.Comparator"),
    ("Map", "java.util.Map"),
    ("LinkedHashMap", "java.util.LinkedHashMap"),
    ("Collection", "java.util.Collection"),
    ("Function", "java.util.function.Function"),
    ("Supplier", "java.util.function.Supplier"),
    ("Objects", "java.util.Objects"),
    ("BigDecimal", "java.math.BigDecimal"),
    ("LocalDate", "java.time.LocalDate"),
    ("YearMonth", "java.time.YearMonth"),
    ("DayOfWeek", "java.time.DayOfWeek"),
    ("LocalDateTime", "java.time.LocalDateTime"),
    ("PageRequest", "org.springframework.data.domain.PageRequest"),
];

/// The imports `code` needs here: every type it names that the project (or the JDK list) declares and the file does not see.
pub fn imports_for(code: &str, decls: &Decls, scope: &Scope) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for tok in code.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if !tok.starts_with(|c: char| c.is_ascii_uppercase()) || tok.chars().all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit()) || !seen.insert(tok) {
            continue;
        }
        if tok == scope.class {
            continue;
        }
        let fq = decls.class(tok).filter(|c| c.outer.is_none()).map(|c| c.fqcn.clone()).or_else(|| KNOWN_TYPES.iter().find(|(s, _)| *s == tok).map(|(_, f)| f.to_string()));
        if let Some(fq) = fq.filter(|f| f.contains('.') && !scope.sees(f)) {
            out.push(fq);
        }
    }
    // a static method called bare (`exact_value(…)`): its static import, unless the file has it (or the owner's `*`)
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if !(c.is_ascii_alphabetic() || c == b'_') || (i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'.')) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
            i += 1;
        }
        let name = &code[start..i];
        if !code[i..].starts_with('(') || !name.starts_with(|c: char| c.is_ascii_lowercase()) {
            continue;
        }
        if decls.class(&scope.class).is_some_and(|c| c.methods.iter().any(|m| m.name == name)) {
            continue;
        }
        let owners: Vec<&crate::decl::Class> = decls.all().filter(|c| c.methods.iter().any(|m| m.is_static && m.name == name && !m.params.is_empty())).collect();
        if let [owner] = owners.as_slice() {
            let fq = if owner.fqcn.is_empty() { owner.name.clone() } else { owner.fqcn.clone() };
            let line = format!("static {fq}.{name}");
            // the scope keeps a static import without its `static`
            let seen = scope.imports.iter().any(|i| *i == format!("{fq}.{name}") || *i == format!("{fq}.*"));
            if !seen && !out.contains(&line) {
                out.push(line);
            }
        }
    }
    out.sort();
    out
}

/// How each word was read, for the field to colour it.
pub fn annotate(decls: &Decls, ctx: &Ctx, words: &[String], fixes: &[(String, String)]) -> Vec<Word> {
    let classes: Vec<&crate::decl::Class> = decls.all().collect();
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if let Some((_, to)) = fixes.iter().find(|(from, _)| from == w) {
                return Word::new(w, "fixed", format!("→ {to}"));
            }
            let w = w.as_str();
            if words::is_verb(w) || METHOD_WORDS.contains(&w) {
                return Word::new(w, "verb", "");
            }
            if NEGATIONS.contains(&w) {
                return Word::new(w, "neg", "esclude");
            }
            if THEN_WORDS.contains(&w) || w == "come" || w == "as" {
                return Word::new(w, "sep", "");
            }
            if PAGED.contains(&w) {
                return Word::new(w, "field", "pagina");
            }
            if ctx.vars.iter().any(|(_, n)| n.eq_ignore_ascii_case(w)) {
                return Word::new(w, "var", "");
            }
            // a word that only glues the sentence (`in`, `e`) is that, even when some enum has a constant `IN`
            if words::is_filler(w) && w.chars().count() <= 3 {
                return Word::new(w, "filler", "");
            }
            // a field's own name is the field, before a constant whose javadoc happens to say the word
            if classes.iter().any(|c| c.fields.iter().any(|(_, n)| n.eq_ignore_ascii_case(w) || crate::words::subwords(n).first().is_some_and(|f| f == w))) && !crate::expr::constants_for(decls, words, i).1.iter().any(|h| h.1.eq_ignore_ascii_case(w)) {
                return Word::new(w, "field", "");
            }
            let (len, hits) = constants_for(decls, words, i);
            if len == 1 && !hits.is_empty() {
                let (c, k, _, _) = &hits[0];
                return Word::new(w, "value", if hits.len() == 1 { format!("{}.{k}", c.name) } else { "?".to_string() });
            }
            if words::is_filler(w) || METHOD_FILLERS.contains(&w) {
                return Word::new(w, "filler", "");
            }
            if crate::rules::is_filler(w) && !crate::rules::names_something(decls, w) {
                return Word::new(w, "filler", "ignorata da una tua regola");
            }
            // the project's own type first, a top-level one first: a jar's builder is no subject
            let entity = |c: &&&crate::decl::Class| !c.is_enum() && subject_of(&c.name).iter().any(|s| names(w, s));
            if let Some(c) = classes.iter().filter(|c| !c.library && c.outer.is_none()).find(entity).or_else(|| classes.iter().find(entity)) {
                return Word::new(w, "entity", c.name.clone()).numbered();
            }
            if classes.iter().any(|c| c.fields.iter().any(|(_, n)| names(w, n))) {
                return Word::new(w, "field", "");
            }
            // a field said roughly, as the reading of the code takes it: a synonym or the start of one of its words (`tipo`
            // for `tipologiaComunicazione`), or the starts of its words run together (`tipocomunicazione`, `tipcom`)
            let rough = |n: &String| {
                crate::words::subwords(n).iter().any(|p| crate::words::names_roughly(w, p))
                    || (w.chars().count() >= 5 && arbor_phrase::prelude::names_identifier(w, n))
            };
            if w.chars().count() >= 3 && !w.chars().any(|c| c.is_ascii_digit()) {
                if let Some((_, n)) = classes.iter().flat_map(|c| c.fields.iter()).find(|(_, n)| rough(n)) {
                    return Word::new(w, "field", n.clone());
                }
            }
            if len == 2 {
                return Word::new(w, "value", "");
            }
            if i > 0 && words[i - 1].chars().all(|c| c.is_alphabetic()) && classes.iter().any(|c| c.fields.iter().any(|(t, n)| t == "String" && names(&words[i - 1], n))) {
                return Word::new(w, "text", "");
            }
            Word::new(w, "unknown", "")
        })
        .collect()
}

/// The words of a command, without the ones that only open a request for a method. Whether it asks for a method.
pub fn method_request(words: &[String]) -> (bool, Vec<String>) {
    let mut words = words.to_vec();
    // `metodo …`, or `fai un metodo …`: the request opens the command, after words that only lead to it
    let method = words.iter().find(|w| !METHOD_FILLERS.contains(&w.as_str()) && !words::is_filler(w)).is_some_and(|w| METHOD_WORDS.contains(&w.as_str()));
    if method {
        while words.first().is_some_and(|w| METHOD_WORDS.contains(&w.as_str()) || METHOD_FILLERS.contains(&w.as_str())) {
            words.remove(0);
        }
    }
    (method, words)
}

/// The field of type `t` named `n` the way this class takes its dependencies: a final field its generated constructor fills,
/// an `@Autowired` one like the others, or — with neither — a final field the one constructor that only stores its
/// parameters takes as a new parameter too. Anything else (several constructors, none, one that does more) is only said.
pub(crate) fn injection(scope: &Scope, t: &str, n: &str) -> (String, Vec<Insert>, Vec<Reason>) {
    let lombok = scope.annotations.iter().any(|a| a == "RequiredArgsConstructor" || a == "AllArgsConstructor");
    let line = match scope.field_injection.as_deref().filter(|_| !lombok) {
        Some(ann) => render("inject.annotated", &[("annotation", ann), ("type", t), ("name", n)]),
        None => render("inject.final", &[("type", t), ("name", n)]),
    };
    let mut edits: Vec<Insert> = Vec::new();
    let mut why: Vec<Reason> = Vec::new();
    if !lombok && scope.field_injection.is_none() {
        match scope.constructors.as_slice() {
            [c] if c.assigns_params => {
                let typed = format!("{}{t}", scope.style.final_keyword());
                let param = render("inject.constructor.param", &[("type", &typed), ("name", n)]);
                edits.push(Insert { at: c.params_close, text: format!("{}{param}", if c.has_params { ", " } else { "" }) });
                edits.push(Insert { at: c.body_end, text: format!("\n{}{}", c.statement_indent, render("inject.constructor.assign", &[("name", n)])) });
                why.push(reason(format!("{n} aggiunto anche al costruttore, come gli altri"), 0.95));
            }
            [] => why.push(reason("la classe non ha un costruttore: il campo nuovo va iniettato a mano", 0.9)),
            [_] => why.push(reason("il costruttore non si limita ad assegnare i parametri ai campi: il campo nuovo va aggiunto a mano", 0.9)),
            many => why.push(reason(format!("ci sono {} costruttori: il campo nuovo va aggiunto a mano a quello giusto", many.len()), 0.9)),
        }
    }
    (line, edits, why)
}

/// A code command: one expression, several statements, or a whole method.
pub fn code(decls: &Decls, templates: &Templates, scope: &Scope, text_words: &[String], habits: &dyn Habits, statement: bool, site: Site) -> (Outcome, Vec<(String, String)>) {
    let ctx = Ctx::of(&scope);
    let (asked, words) = method_request(text_words);
    if asked && words.is_empty() {
        return (Outcome::Silent(Silent::plain("un metodo, ma niente dice cosa fa")), Vec::new());
    }
    // between members a statement has nowhere to go: what it computes becomes a method, written where the caret is
    let method = asked || !scope.in_body;
    let mode = if method { Mode::Method } else { Mode::Expr };
    let vocab = vocabulary(decls);
    let parts = statements_of(&words);
    let mut scope_ctx = ctx.clone();
    let (mut steps, mut why, mut lines, mut understood, mut asks, mut all_fixes) = (Vec::<Step>::new(), Vec::<Reason>::new(), Vec::<String>::new(), Vec::<String>::new(), Vec::new(), Vec::new());
    let many = parts.len() > 1;
    for (n, part) in parts.iter().enumerate() {
        let label = |what: String| if many { format!("istruzione {} («{}»): {what}", n + 1, part.join(" ")) } else { what };
        // the type the caret's place wants is the last statement's, and only where the code is written at the caret
        let wants = n + 1 == parts.len() && !method;
        let part_ctx = if wants { scope_ctx.clone() } else { Ctx { expected: None, ..scope_ctx.clone() } };
        let (got, fixes) = part_with_fixes(decls, templates, &part_ctx, part, habits, mode, vocab, site);
        all_fixes.extend(fixes);
        let mut step = match got {
            Part::Code(step) => step,
            Part::Silent(mut s, _) => {
                s.why = label(s.why);
                return (Outcome::Silent(s), all_fixes);
            }
        };
        why.append(&mut step.why);
        understood.push(step.understood.join(", "));
        let expr = shift_slots(&step.expr, asks.len());
        asks.append(&mut step.asks);
        let last = n + 1 == parts.len();
        if step.block {
            // whole statements: as they are, wherever they go
            if !method && !many && !statement {
                return (Outcome::Silent(Silent::plain(label("sono istruzioni intere: scrivi il comando su una riga sua".into()))), all_fixes);
            }
            lines.extend(expr.lines().map(String::from));
            // an object made field by field is a variable the next statement can use
            if let (Some(name), false) = (&step.name, step.ret.is_empty()) {
                scope_ctx.vars.push((step.ret.clone(), name.clone()));
            }
        } else if last && method {
            lines.push(render(if step.ret == "void" { "statement.expr" } else { "statement.return" }, &[("expr", &expr)]));
        } else if last && !many && !statement {
            lines.push(expr);
        } else if step.ret == "void" || step.ret.is_empty() {
            lines.push(render("statement.expr", &[("expr", &expr)]));
        } else {
            // a field's name is taken too: a local of that name would hide it
            let taken: Vec<(String, String)> = scope_ctx.vars.iter().chain(&scope_ctx.fields).cloned().collect();
            let name = variable_for(&step, habits, &taken);
            lines.push(render("statement.declare", &[("type", &ctx.local(&step.ret)), ("name", &name), ("expr", &expr)]));
            scope_ctx.vars.push((step.ret.clone(), name));
        }
        steps.push(step);
    }
    let danger = steps.iter().any(|s| s.danger);
    // a helper a step needs, unless the class has it already
    let extra_member = steps.iter().find_map(|s| s.extra_member.clone()).filter(|m| {
        let name = m.split('(').next().and_then(|h| h.split_whitespace().last()).unwrap_or("");
        !decls.class(&scope.class).is_some_and(|c| c.methods.iter().any(|x| x.name == name))
    });
    let inject = steps.iter().find_map(|s| s.inject.clone());
    let template = if method {
        let mut params: Vec<(String, String)> = Vec::new();
        for p in steps.iter().flat_map(|s| s.params.iter()) {
            if !params.iter().any(|q| q.1 == p.1) {
                params.push(p.clone());
            }
        }
        let ret = steps.last().map_or(String::new(), |s| if s.ret.is_empty() { "void".into() } else { s.ret.clone() });
        let params: Vec<String> = params.iter().map(|(t, n)| render("member.param", &[("type", &ctx.param_type(t)), ("name", n)])).collect();
        let body: Vec<String> = lines.iter().map(|l| format!("    {l}")).collect();
        render("member.method", &[("type", &ret), ("name", &method_name(&steps)), ("params", &params.join(", ")), ("body", &body.join("\n"))])
    } else {
        lines.join("\n")
    };
    let filled_all = format!("{template} {}", asks.iter().flat_map(|a| a.options.iter().map(|o| o.fragment.as_str())).collect::<Vec<_>>().join(" "));
    // the field the way this class takes its dependencies: a final field its generated constructor fills, an `@Autowired` one,
    // or — with neither — a final field the constructor still has to take, which the reasons say
    let (inject_line, extra_edits) = match inject.as_ref() {
        Some((t, n)) => {
            let (line, edits, mut said) = injection(scope, t, n);
            why.append(&mut said);
            (Some(line), edits)
        }
        None => (None, Vec::new()),
    };
    let mut imports = imports_for(&format!("{filled_all} {}", inject_line.clone().unwrap_or_default()), decls, scope);
    for i in steps.iter().flat_map(|s| s.imports.iter()) {
        if !scope.sees(i) && !imports.contains(i) {
            imports.push(i.clone());
        }
    }
    let confidence = confidence(&why);
    (
        Outcome::Code(Code {
            template,
            asks,
            placement: if method && scope.in_body { Placement::Member } else { Placement::Here },
            member_at: scope.member_at,
            extra_member,
            extra_edits,
            inject: inject_line,
            inject_at: scope.field_at,
            imports,
            import_at: scope.import_at,
            danger,
            understood: understood.join(" · "),
            why,
            confidence,
            learn_key: steps.iter().map(|s| s.key.as_str()).find(|k| !k.is_empty()).unwrap_or("").to_string(),
        }),
        all_fixes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_split_at_then_and_before_a_verb() {
        let w: Vec<String> = "lista messaggi bozza e mappali in dto".split(' ').map(String::from).collect();
        assert_eq!(statements_of(&w).len(), 2);
        let w: Vec<String> = "messaggi bozza e a11".split(' ').map(String::from).collect();
        assert_eq!(statements_of(&w).len(), 1, "«e» before a value joins");
        let w: Vec<String> = "lista messaggi come dto".split(' ').map(String::from).collect();
        assert_eq!(statements_of(&w), vec![vec!["lista".to_string(), "messaggi".into()], vec!["mappali".into(), "in".into(), "dto".into()]]);
    }

    #[test]
    fn method_names_say_verb_values_subject_and_parameters() {
        let s = Step { action: Some(Action::Find), entity: "Message".into(), values: vec!["Draft".into()], ..Default::default() };
        assert_eq!(method_name(&[s]), "findDraftMessages");
        let s = Step { action: Some(Action::Count), entity: "Message".into(), params: vec![("MessageStatus".into(), "status".into())], ..Default::default() };
        assert_eq!(method_name(&[s]), "countMessagesByStatus");
    }

    #[test]
    fn variable_names_avoid_the_ones_taken() {
        let s = Step { action: Some(Action::Find), entity: "Message".into(), values: vec!["Draft".into()], ret: "List<Message>".into(), ..Default::default() };
        let taken = vec![("List<Message>".to_string(), "draftMessages".to_string())];
        assert_eq!(variable_for(&s, &crate::habits::NoHabits, &taken), "draftMessages2");
        let c = Step { action: Some(Action::Count), entity: "Message".into(), ret: "long".into(), ..Default::default() };
        assert_eq!(variable_for(&c, &crate::habits::NoHabits, &[]), "messageCount");
    }

    #[test]
    fn the_project_name_for_a_type_wins_when_no_value_names_it() {
        let mut h = crate::habits::Learned::default();
        h.names.insert("List<Message>".into(), "inbox".into());
        let s = Step { action: Some(Action::Find), entity: "Message".into(), ret: "List<Message>".into(), ..Default::default() };
        assert_eq!(variable_for(&s, &h, &[]), "inbox");
    }
}
