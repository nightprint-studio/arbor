//! A filter's builder as slots — its setters, and one level down the setters of a field that has a builder of its own —
//! and the factories a value goes through to fit a wrapper type (`PredicateFilters.exactValue(OrderState.NEW)` for a
//! `PredicateFilter<OrderState>` setter).

use std::collections::HashSet;

use super::binder::{Binder, Binding, SlotDef, WRAPPED};
use super::{silent, Ctx, Mode, Part};
use crate::catalog::render;
use crate::decl::{Class, Decls};
use crate::habits::Habits;
use crate::words::subwords;

/// A builder's setters as slots, and one level down the setters of a field that has a builder of its own.
fn builder_defs(decls: &Decls, habits: &dyn Habits, ty: &str) -> Vec<SlotDef> {
    let aliases = |owner: &str, name: &str| decls.aliases_of(owner, name).to_vec();
    let def = |owner: &str, name: String, t: String, parent: Option<usize>| {
        let (ty, wrap, wrap_not, wrap_like) = unwrapped(decls, habits, &t);
        SlotDef { aliases: aliases(owner, &name), name, ty, parent, wrap, wrap_not, wrap_like }
    };
    let mut slots: Vec<SlotDef> = decls.builder_setters(ty).unwrap_or_default().into_iter().map(|(name, t)| def(ty, name, t, None)).collect();
    let top = slots.len();
    for p in 0..top {
        let inner_ty = slots[p].ty.clone();
        if inner_ty == ty {
            continue;
        }
        if let Some(inner) = decls.builder_setters(&inner_ty) {
            slots.extend(inner.into_iter().map(|(name, t)| def(&inner_ty, name, t, Some(p))));
        }
    }
    slots
}


/// Whether a method returning `ret` gives a `wrapper`: the wrapper itself, or a type that implements or extends it
/// (`ExactFilter<T> implements PredicateFilter<T>`).
pub fn gives_wrapper(decls: &Decls, ret: &str, wrapper: &str) -> bool {
    ret == wrapper || decls.class(ret).is_some_and(|c| c.supertypes.iter().any(|t| crate::decl::simple_type(t) == wrapper))
}

/// A setter's type that takes its value through a factory: `PredicateFilter<OrderState>` with a static
/// `<T> PredicateFilter<T> exactValue(T)` somewhere in the declarations (the project's or a jar's) is a slot of `OrderState`,
/// written `PredicateFilters.exactValue(OrderState.NEW)`. Of several factories, the one whose name says *equal*; with none
/// that does, the only one unless it says something else (`like`, `not`, `in`). Otherwise the type stays as it is.
#[allow(clippy::type_complexity)]
fn unwrapped(decls: &Decls, habits: &dyn Habits, ty: &str) -> (String, Option<String>, Option<String>, Option<String>) {
    let plain = || (ty.to_string(), None, None, None);
    let Some((outer, inner)) = ty.strip_suffix('>').and_then(|t| t.split_once('<')) else { return plain() };
    let inner = inner.trim();
    if inner.contains([',', '<', '?']) || inner.is_empty() {
        return plain();
    }
    // a type variable: a name no class has, short and upper case
    let generic = |t: &str| t.len() <= 2 && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && decls.class(t).is_none();
    let takes = |m: &crate::decl::Method| m.params.len() == 1 && (m.params[0].0 == inner || generic(&m.params[0].0));
    let written = |c: &Class| c.outer.as_ref().map_or(c.name.clone(), |o| format!("{o}.{}", c.name));
    // a static that gives one (`PredicateFilters.exactValue(v)`, `ExactFilter.exact_value(v)`): named by the method
    let factories: Vec<(String, String)> = decls
        .all()
        .flat_map(|c| c.methods.iter().map(move |m| (c, m)))
        .filter(|(_, m)| m.is_static && !m.name.starts_with('<') && gives_wrapper(decls, &m.ret, outer) && takes(m))
        .map(|(c, m)| (format!("{}.{}", written(c), m.name), m.name.clone()))
        .collect();
    // else a class that is one, made with its constructor of the value (`new ExactFilter<>(v)`): named by the class
    let constructors: Vec<(String, String)> = decls
        .all()
        .filter(|c| c.supertypes.iter().any(|t| crate::decl::simple_type(t) == outer))
        .flat_map(|c| c.methods.iter().filter(|m| m.name == "<init>" && takes(m)).map(move |m| (c, m)))
        .map(|(c, m)| (format!("new {}{}", written(c), if generic(&m.params[0].0) { "<>" } else { "" }), c.name.clone()))
        .collect();
    const EQUAL: &[&str] = &["exact", "eq", "equal", "equals", "is"];
    const OTHER: &[&str] = &["like", "not", "ne", "in", "gt", "lt", "ge", "le", "contains", "starts", "ends", "between", "null"];
    let says = |name: &str, list: &[&str]| subwords(name).iter().any(|w| list.contains(&w.as_str()));
    let pick = |ways: &[(String, String)]| {
        let equal: Vec<&(String, String)> = ways.iter().filter(|(_, n)| says(n, EQUAL)).collect();
        match (equal.as_slice(), ways) {
            ([one], _) => Some(one.0.clone()),
            ([], [only]) if !says(&only.1, OTHER) => Some(only.0.clone()),
            _ => None,
        }
    };
    // the way the project writes most, when it writes one; else by the names, a static first
    // how often the project writes a way: a constructor, or a static bare (`exact_value(`) and qualified (`ExactFilter.exact_value(`)
    let bare_and_qualified = |way: &str| {
        let (owner, name) = way.rsplit_once('.').unwrap_or(("", way));
        let owner = owner.rsplit('.').next().unwrap_or(owner);
        (habits.writes(name), habits.writes(&format!("{owner}.{name}")))
    };
    let used = |way: &(String, String)| match way.0.strip_prefix("new ") {
        Some(class) => habits.writes(&format!("new {}", class.trim_end_matches("<>").rsplit('.').next().unwrap_or(class))),
        None => {
            let (b, q) = bare_and_qualified(&way.0);
            b + q
        }
    };
    // a habit only among the ways that mean «equal»: the project writing `not_value` often is no reason to invert a value
    let habit = factories.iter().chain(&constructors).filter(|w| !says(&w.1, OTHER)).map(|w| (used(w), w)).filter(|(n, _)| *n > 0).max_by_key(|(n, _)| *n).map(|(_, w)| w.0.clone());
    let chosen = habit.or_else(|| pick(&factories)).or_else(|| pick(&constructors));
    // written as the project writes it: bare (with its static import) when it calls it bare more than qualified
    let form = |w: String| match w.rsplit_once('.') {
        Some((_, name)) if !w.starts_with("new ") => {
            let (b, q) = bare_and_qualified(&w);
            if b > q { name.to_string() } else { w }
        }
        _ => w,
    };
    let chosen = chosen.map(form);
    // and the one that excludes, for a value said with «non»
    const NOT: &[&str] = &["not", "ne", "neq", "different", "diverso"];
    let not = factories.iter().chain(&constructors).find(|w| says(&w.1, NOT)).map(|w| form(w.0.clone()));
    let like = factories.iter().chain(&constructors).find(|w| says(&w.1, &["like", "contains", "containing"])).map(|w| form(w.0.clone()));
    match chosen {
        Some(f) => (inner.to_string(), Some(f), not, like),
        None => plain(),
    }
}

/// The words on the setters of `ty`'s builder, written as the argument the catalog builds (`MessageFilter.builder()
/// .status(MessageStatus.DRAFT).build()`): an object whose own fields were given becomes its builder, in its place.
pub(crate) fn bind_builder(decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, ty: &str, words: &[String], subject: &HashSet<String>) -> Result<(String, Binding), Part> {
    let slots = builder_defs(decls, habits, ty);
    let binder = Binder { decls, ctx, habits, mode, owner: ty, builder: true, hints: &[], negatable: false };
    let mut b = binder.bind(&slots, words, subject)?;
    for (k, v) in b.set.iter_mut() {
        if let Some(done) = v.strip_prefix(WRAPPED) {
            *v = done.to_string();
        } else if let (Some(f), false) = (&slots[*k].wrap, v.starts_with('\u{0}')) {
            *v = format!("{f}({v})");
        }
    }
    let mut chain = String::new();
    for k in (0..slots.len()).filter(|&k| slots[k].parent.is_none()) {
        let inner: String = b.set.iter().filter(|(n, _)| slots[**n].parent == Some(k)).map(|(n, v)| render("call.setter", &[("name", &slots[*n].name), ("value", v)])).collect();
        match (b.set.get(&k), inner.is_empty()) {
            (Some(v), true) => chain.push_str(&match v.strip_prefix('\u{0}') {
                Some(whole) => format!(".{whole}"),
                None => render("call.setter", &[("name", &slots[k].name), ("value", v)]),
            }),
            (None, false) => chain.push_str(&render("call.setter", &[("name", &slots[k].name), ("value", &render("call.builder", &[("type", &slots[k].ty), ("setters", &inner)]))])),
            (Some(_), false) => return Err(silent(format!("«{}» ha già un valore: i suoi campi non si possono dare anche uno per uno", slots[k].name))),
            (None, true) => {}
        }
    }
    Ok((render("call.builder", &[("type", ty), ("setters", &chain)]), Binding::from(b)))
}

