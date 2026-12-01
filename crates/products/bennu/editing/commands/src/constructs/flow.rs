//! The constructs around a call or a variable: `… o errore` (an absent value fails), `riprova 3 volte …`, `per ogni pagina
//! di …`, `a blocchi di 100`, `controlla che id non sia nullo`.

use super::{element_of, item_for, list_meant, number_in, Here};
use crate::catalog::{render, Catalog};
use crate::expr::{run, silent, Ctx, Part, Step};
use crate::outcome::reason;
use crate::words::{lower_camel, names, subwords};

/// The words that join a fallback to what comes before: `o errore`, `altrimenti eccezione`.
const OR: &[&str] = &["o", "oppure", "altrimenti", "or", "else", "otherwise"];
/// The words that ask to go over everything: `per ogni pagina`, `tutte le pagine`.
const EACH: &[&str] = &["ogni", "tutte", "tutti", "scorri", "ciclo", "itera", "each", "every", "all", "loop", "iterate"];
const TIMES: &[&str] = &["volte", "volta", "times", "tentativi", "attempts"];
pub(super) const CHECK: &[&str] = &["controlla", "verifica", "assicurati", "check", "ensure", "valida", "validate"];

fn asked(words: &[String], id: &str) -> bool {
    let e = Catalog::bennu().get(id);
    words.iter().any(|w| e.words.contains(w))
}

/// The statement the other words describe, read the usual way.
fn inner(here: &Here, ctx: &Ctx, words: &[String]) -> Part {
    run(here.decls, here.templates, ctx, words, here.habits, here.mode, here.site)
}

pub(super) fn absent(here: &Here, words: &[String]) -> Option<Part> {
    let throw = Catalog::bennu().get("absent.throw");
    let at = words.iter().position(|w| throw.words.contains(w))?;
    // `o errore` / `altrimenti eccezione`, or the word last: `on error` in the middle is a name, not a fallback
    let joined = at > 0 && OR.contains(&words[at - 1].as_str());
    if !joined && at + 1 != words.len() {
        return None;
    }
    let from = if joined { at - 1 } else { at };
    let rest: Vec<String> = words[..from].iter().chain(&words[at + 1..]).cloned().collect();
    let mut step = match inner(here, here.ctx, &rest) {
        Part::Code(step) => step,
        other => return Some(other),
    };
    // a method of the project that fails by itself when the value is missing: it is the answer as it is
    if step.key.split_once('.').is_some_and(|(c, m)| here.templates.does(c, m).iter().any(|d| d.starts_with("absent.throw"))) {
        step.why.push(reason(format!("{} lancia già un’eccezione se manca", step.key), 0.9));
        step.key = format!("absent:{}", step.key);
        return Some(Part::Code(step));
    }
    let Some(value) = step.ret.strip_prefix("Optional<").and_then(|r| r.strip_suffix('>')).map(String::from) else {
        return Some(silent(format!("«{}» non restituisce un Optional: non c’è un valore assente da far fallire", step.expr)));
    };
    // a method of the project that already does it: called, not written again
    if let Some(mut helper) = super::reuse::twin_for(here, &step, &value).or_else(|| super::reuse::helper_for(here, "absent.throw", &step, &value)) {
        helper.name = helper.name.take().or_else(|| Some(lower_camel(&value)));
        helper.key = format!("absent:{}", helper.key);
        return Some(Part::Code(helper));
    }
    // the exception the project throws when a value is missing, read from its own `orElseThrow`s; else one named for it
    let exception = here
        .templates
        .project_choice("absent.throw", "exception")
        .or_else(|| here.decls.all().find(|c| c.name.ends_with("Exception") && ["NotFound", "NonTrovat", "Missing", "NoSuch"].iter().any(|k| c.name.contains(k))).map(|c| c.name.clone()));
    step.expr = match &exception {
        Some(e) => render("absent.throw", &[("expr", &step.expr), ("exception", e), ("message", &format!("\"{value} non trovato\""))]),
        None => render("absent.throw.plain", &[("expr", &step.expr)]),
    };
    step.why.push(reason(match &exception {
        Some(e) => format!("se manca: {e}, l’eccezione del progetto"),
        None => "se manca: NoSuchElementException (il progetto non ne ha una sua)".to_string(),
    }, 0.9));
    step.name = step.name.take().or_else(|| Some(lower_camel(&value)));
    step.ret = value;
    step.key = format!("absent:{}", step.key);
    Some(Part::Code(step))
}

pub(super) fn retry(here: &Here, words: &[String]) -> Option<Part> {
    if !asked(words, "flow.retry.call") {
        return None;
    }
    let times = number_in(words).unwrap_or(3).to_string();
    let call = Catalog::bennu().get("flow.retry.call");
    let rest: Vec<String> = words.iter().filter(|w| !call.words.contains(w) && !TIMES.contains(&w.as_str()) && w.parse::<u32>().is_err()).cloned().collect();
    let mut step = match inner(here, here.ctx, &rest) {
        Part::Code(step) => step,
        other => return Some(other),
    };
    if step.block || step.ret.is_empty() || step.ret == "void" {
        return Some(silent("si riprova una chiamata che restituisce un valore"));
    }
    step.expr = render("flow.retry.call", &[("call", &step.expr), ("times", &times)]);
    step.extra_member = Some(Catalog::bennu().get("flow.retry.helper").text.clone());
    step.key = format!("retry:{}", step.key);
    step.why.push(reason(format!("riprovata fino a {times} volte, con un’attesa che raddoppia"), 0.9));
    Some(Part::Code(step))
}

pub(super) fn pages(here: &Here, words: &[String]) -> Option<Part> {
    if !asked(words, "flow.pages") || !words.iter().any(|w| EACH.contains(&w.as_str())) {
        return None;
    }
    let page_words = Catalog::bennu().get("flow.pages");
    let size = number_in(words).unwrap_or(100).to_string();
    let mut rest: Vec<String> = words.iter().filter(|w| !page_words.words.contains(w) && !EACH.contains(&w.as_str()) && w.parse::<u32>().is_err()).cloned().collect();
    rest.push("paginati".into());
    // the call reads the page from a variable the loop declares
    let page = "page".to_string();
    let mut ctx = here.ctx.clone();
    ctx.vars.push(("Pageable".into(), page.clone()));
    let step = match inner(here, &ctx, &rest) {
        Part::Code(step) => step,
        other => return Some(other),
    };
    let entity = step.ret.strip_prefix("Page<").and_then(|r| r.strip_suffix('>')).unwrap_or(&step.entity).to_string();
    let var = format!("{}Page", lower_camel(&entity));
    let item = item_for(here.ctx, &entity);
    let expr = render("flow.pages", &[("page", &page), ("size", &size), ("entity", &entity), ("var", &var), ("call", &step.expr), ("item", &item)]);
    let mut why = step.why;
    why.push(reason(format!("tutte le pagine, {size} per volta"), 0.9));
    Some(Part::Code(Step { key: "flow.pages".into(), expr, block: true, asks: step.asks, entity, inject: step.inject, why, understood: step.understood, ..Default::default() }))
}

pub(super) fn batch(here: &Here, words: &[String]) -> Option<Part> {
    if !asked(words, "flow.batch") {
        return None;
    }
    let (entity, list) = list_meant(here, words).or_else(|| here.ctx.vars.iter().rev().find_map(|(t, n)| Some((element_of(t)?.to_string(), n.clone()))))?;
    let size = number_in(words).unwrap_or(100).to_string();
    let expr = render("flow.batch", &[("list", &list), ("size", &size), ("entity", &entity), ("batch", "batch")]);
    Some(Part::Code(Step { key: "flow.batch".into(), expr, block: true, entity, why: vec![reason(format!("«{list}» a blocchi di {size}"), 0.95)], understood: vec![format!("{list} a blocchi di {size}")], ..Default::default() }))
}

pub(super) fn guard(here: &Here, words: &[String]) -> Option<Part> {
    if !words.iter().any(|w| CHECK.contains(&w.as_str())) {
        return None;
    }
    let null = asked(words, "guard.null");
    let empty = asked(words, "guard.empty");
    if !null && !empty {
        return None;
    }
    let said = |n: &str| subwords(n).iter().all(|p| words.iter().any(|w| names(w, p)));
    // the variable whose whole name is said, the longest one (`project dep` is projectDep, not project)
    let candidates: Vec<&(String, String)> = here.ctx.vars.iter().chain(&here.ctx.fields).filter(|(_, n)| said(n)).collect();
    // equal lengths: the first in scope (`max_by_key` keeps the last of equals, so the list is read backwards)
    let (ty, var) = candidates.into_iter().rev().max_by_key(|(_, n)| subwords(n).len())?;
    let mut why = vec![reason(format!("il controllo è su «{var}»"), 0.95)];
    let mut imports = Vec::new();
    // the exception the project's guards throw, read from its own; else the JDK's for a bad argument
    let thrown = here.templates.project_tally(&["guard.null.if", "guard.null.if.bare", "guard.empty", "guard.blank"], "exception").into_iter().next().map(|(e, _)| e);
    let exception = thrown.clone().unwrap_or_else(|| "IllegalArgumentException".into());
    let (id, expr) = match (empty, ty.as_str()) {
        (true, "String") => ("guard.blank", render("guard.blank", &[("var", var), ("exception", &exception), ("message", &format!("\"{var} è vuoto\""))])),
        (true, _) => ("guard.empty", render("guard.empty", &[("var", var), ("exception", &exception), ("message", &format!("\"{var} è vuoto\""))])),
        _ => match null_guard_way(here) {
            NullGuard::Call(check) => {
                imports.extend(here.templates.project_fill_beside("guard.null.call", "check", &check, "check.import"));
                why.push(reason(format!("con {check}, come il progetto"), 0.9));
                ("guard.null.call", render("guard.null.call", &[("check", &check), ("var", var), ("message", &format!("\"{var} è nullo\""))]))
            }
            NullGuard::If => ("guard.null.if", render("guard.null.if", &[("var", var), ("exception", &exception), ("message", &format!("\"{var} è nullo\""))])),
            NullGuard::Objects => ("guard.null", render("guard.null", &[("var", var)])),
        },
    };
    if let (Some(e), true) = (&thrown, expr.contains("throw new")) {
        why.push(reason(format!("lancia {e}, come i controlli del progetto"), 0.9));
    }
    Some(Part::Code(Step { key: id.into(), expr, block: true, why, imports, understood: vec![format!("controlla {var}")], ..Default::default() }))
}

/// How the project checks that a value is there.
enum NullGuard {
    /// With a check method of its own or a library's (`Assert.notNull`): the one it calls most.
    Call(String),
    /// With an `if` that throws.
    If,
    /// It has no habit: `Objects.requireNonNull`, the JDK's.
    Objects,
}

/// The way the project writes its null checks most often, read from its methods.
fn null_guard_way(here: &Here) -> NullGuard {
    let calls = here.templates.project_tally(&["guard.null.call"], "check");
    let ifs: usize = here.templates.project_tally(&["guard.null.if", "guard.null.if.bare"], "exception").iter().map(|(_, n)| n).sum();
    let objects = calls.iter().filter(|(c, _)| c == "Objects.requireNonNull").map(|(_, n)| n).sum::<usize>();
    let other = calls.into_iter().find(|(c, _)| c != "Objects.requireNonNull");
    let other_n = other.as_ref().map_or(0, |o| o.1);
    if ifs > other_n && ifs > objects {
        NullGuard::If
    } else if other_n > objects {
        NullGuard::Call(other.map(|o| o.0).unwrap_or_default())
    } else {
        NullGuard::Objects
    }
}

/// The JDK's exceptions a command names in words, with the words that name them beside their own.
const JDK_EXCEPTIONS: &[(&str, &[&str])] = &[
    ("IllegalArgumentException", &["argomento", "argomenti", "parametro", "input", "argument"]),
    ("IllegalStateException", &["stato", "state", "illegale"]),
    ("UnsupportedOperationException", &["supportato", "supportata", "supported", "unsupported", "operazione", "implementato"]),
    ("NoSuchElementException", &["trovato", "trovata", "manca", "mancante", "missing", "found"]),
    ("RuntimeException", &["runtime", "generica", "generic"]),
    ("NullPointerException", &["nullo", "nulla", "null"]),
    ("ArithmeticException", &["aritmetica", "arithmetic", "divisione"]),
    ("IndexOutOfBoundsException", &["indice", "index", "bounds", "limiti"]),
];
/// Words that only say «an exception» or lead to its message.
const EXCEPTION_WORDS: &[&str] = &["eccezione", "eccezioni", "exception", "errore", "error", "un", "una", "uno", "l", "la", "il", "di", "tipo", "type", "a", "an", "the", "new", "nuova"];
const MESSAGE_WORDS: &[&str] = &["messaggio", "message", "dicendo", "con", "testo", "text", "che", "dice", "says"];

/// `lancia eccezione stato non valido messaggio ordine chiuso`, `throw BusinessException`: a `throw new …(…)` statement. The
/// exception is the one whose name the words say — the project's (or a library's it knows) before the JDK's — and the words
/// after `messaggio` are its message; with none named, `IllegalStateException`.
pub(super) fn throw(here: &Here, words: &[String]) -> Option<Part> {
    let entry = Catalog::bennu().get("flow.throw");
    let first = words.iter().position(|w| !crate::words::is_filler(w))?;
    if !entry.words.contains(&words[first]) {
        return None;
    }
    let rest = &words[first + 1..];
    let cut = rest.iter().position(|w| matches!(w.as_str(), "messaggio" | "message" | "dicendo"));
    let (naming, message) = match cut {
        Some(i) => (&rest[..i], rest[i + 1..].iter().filter(|w| !MESSAGE_WORDS.contains(&w.as_str())).cloned().collect::<Vec<_>>()),
        None => (rest, Vec::new()),
    };
    let naming: Vec<&String> = naming.iter().filter(|w| !EXCEPTION_WORDS.contains(&w.as_str()) && !crate::words::is_filler(w)).collect();
    // every exception known: the declarations' (named …Exception or …Error), then the JDK's
    let mut known: Vec<(String, Vec<String>, bool)> = here
        .decls
        .all()
        .filter(|c| c.name.ends_with("Exception") || c.name.ends_with("Error"))
        .map(|c| (c.name.clone(), subwords(&c.name).into_iter().filter(|w| w != "exception" && w != "error").collect(), true))
        .collect();
    known.extend(JDK_EXCEPTIONS.iter().map(|(n, ws)| (n.to_string(), subwords(n).into_iter().filter(|w| w != "exception").chain(ws.iter().map(|w| w.to_string())).collect(), false)));
    let score = |parts: &[String]| naming.iter().filter(|w| parts.iter().any(|p| names(w, p))).count();
    let best = known.iter().map(|k| (score(&k.1), k.2, k)).filter(|(s, _, _)| *s > 0).max_by_key(|(s, own, _)| (*s, *own));
    let (exception, why) = match best {
        Some((_, own, k)) => (k.0.clone(), format!("l’eccezione è {}{}", k.0, if own { ", del progetto" } else { "" })),
        None if naming.is_empty() => ("IllegalStateException".to_string(), "nessuna eccezione nominata: IllegalStateException".to_string()),
        None => {
            let said: Vec<&str> = naming.iter().map(|w| w.as_str()).collect();
            return Some(silent(format!("nessuna eccezione nota si chiama «{}»: nominane una del progetto, o una come «stato non valido», «argomento non valido»", said.join(" "))));
        }
    };
    let mut text = message.join(" ");
    // a class whose constructors all want a message gets one: the words that named it (`ordine chiuso` → «Ordine chiuso»)
    if text.is_empty() {
        let needs_message = here.decls.class(&exception).is_some_and(|c| {
            let ctors: Vec<&crate::decl::Method> = c.methods.iter().filter(|m| m.name == "<init>").collect();
            !ctors.is_empty() && !ctors.iter().any(|m| m.params.is_empty())
        });
        if needs_message {
            text = naming.iter().filter(|w| !matches!(w.as_str(), "exception" | "eccezione")).map(|w| w.as_str()).collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                text = crate::words::subwords(&exception).into_iter().filter(|w| w != "exception").collect::<Vec<_>>().join(" ");
            }
        }
    }
    let expr = if text.is_empty() {
        render("flow.throw.plain", &[("exception", &exception)])
    } else {
        let mut t = text.clone();
        if let Some(c) = t.get(..1) {
            t = format!("{}{}", c.to_uppercase(), &t[1..]);
        }
        render("flow.throw", &[("exception", &exception), ("message", &format!("\"{t}\""))])
    };
    let mut why = vec![reason(why, 0.9)];
    if !text.is_empty() {
        why.push(reason(format!("il messaggio è «{text}»"), 0.9));
    }
    Some(Part::Code(Step { key: "flow.throw".into(), expr, block: true, why, understood: vec![format!("lancia {exception}")], ..Default::default() }))
}
