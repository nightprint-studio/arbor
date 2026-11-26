//! Which declaration a page variable means, when the page declares it more than once.
//!
//! A legacy page defines the helper it is about to use inside the branch that wants it:
//!
//! ```jsp
//! <s:if test="%{showA}"><s:set var="helper" value="%{#session.dettaglioA}"/></s:if>
//! <s:else><s:set var="helper" value="%{#session.dettaglioB}"/></s:else>
//! ... %{#helper.campo} ...
//! ```
//!
//! `helper` is one name and two classes, and which of them a reference means depends on the request.
//! The answer is, in order:
//!
//! 1. the **user's pick** for that name on that page, stored as the declaration's value expression;
//! 2. among the declarations **the page's action can reach**, the one nearest above the reference —
//!    right inside a branch, where the reference follows the declaration in scope, and right for an
//!    iterator's variable that a page reuses loop after loop;
//! 3. the first, for a reference above every declaration.
//!
//! ## Which branches an action can reach
//!
//! A branch's test is usually a property of the action: `showA`. When the action has no such property,
//! OGNL reads it as `null` — false — and that branch is never taken; when the property is a getter that
//! only ever answers `return true;` (or `false`) the branch is taken (or not) for certain. A declaration
//! under a branch that is certainly not taken is set aside; one under a test that cannot be settled stays.
//! Only a plain `prop`, `!prop` or `not prop` is read — anything with an operator is left undecided.

use bennu_core::prelude::BennuState;
use bennu_web::prelude::{guards_at, parse_jsp_vars, Guard, JspVarDecl};
use serde::{Deserialize, Serialize};

use crate::action_props::find_property_member;
use crate::action_props_nav::{binding_key, bound_chain, decl_class};
use crate::index_service::IndexService;

fn choice_key(file: &str, name: &str) -> String {
    format!("{}#{name}", binding_key(file))
}

fn chosen_expr(file: &str, name: &str) -> Option<String> {
    bennu_core::config::load().jsp_var_choices.get(&choice_key(file, name)).cloned()
}

/// The declaration of `name` a reference at `at` means. See the module doc for the order.
pub(crate) fn pick<'a>(
    svc: &IndexService,
    file: &str,
    source: &str,
    decls: &'a [JspVarDecl],
    name: &str,
    at: Option<usize>,
) -> Option<&'a JspVarDecl> {
    let all: Vec<&JspVarDecl> = decls.iter().filter(|d| d.name == name).collect();
    if all.len() < 2 {
        return all.first().copied();
    }
    let live: Vec<&JspVarDecl> = match bound_chain(svc, file, source) {
        Some(chain) => {
            let reachable: Vec<&JspVarDecl> = all.iter().copied().filter(|d| taken(source, d, &chain)).collect();
            // Everything set aside is no answer: the action is not what decides this page, so nothing is.
            if reachable.is_empty() { all.clone() } else { reachable }
        }
        None => all.clone(),
    };
    pick_among(&all, &live, chosen_expr(file, name).as_deref(), at)
}

/// [`pick`] with the choice and the reachable ones already settled — the part that is plain logic.
fn pick_among<'a>(all: &[&'a JspVarDecl], live: &[&'a JspVarDecl], chosen: Option<&str>, at: Option<usize>) -> Option<&'a JspVarDecl> {
    if let Some(c) = chosen {
        // A stale pick (no declaration has that expression any more) is ignored, like a stale pin.
        if let Some(d) = all.iter().copied().find(|d| d.source_expr == c) {
            return Some(d);
        }
    }
    let nearest = at.and_then(|at| live.iter().copied().filter(|d| d.start <= at).max_by_key(|d| d.start));
    nearest.or_else(|| live.first().copied())
}

// ── which branches are taken ────────────────────────────────────────────────────────

/// `false` only when the declaration is under a branch that is **certainly** not taken.
fn taken(source: &str, decl: &JspVarDecl, chain: &[(String, String)]) -> bool {
    guards_at(source, decl.start).iter().all(|g| holds(g, chain) != Some(false))
}

/// Whether a branch is taken: its test is true and every earlier branch of its chain is false.
fn holds(guard: &Guard, chain: &[(String, String)]) -> Option<bool> {
    let test = if guard.test.is_empty() { Some(true) } else { eval(&guard.test, chain) };
    let earlier: Vec<Option<bool>> = guard.earlier.iter().map(|t| eval(t, chain)).collect();
    if test == Some(false) || earlier.contains(&Some(true)) {
        return Some(false);
    }
    (test == Some(true) && earlier.iter().all(|e| *e == Some(false))).then_some(true)
}

/// What the action says to `prop` / `!prop` / `not prop`, when it says it for certain.
fn eval(test: &str, chain: &[(String, String)]) -> Option<bool> {
    let t = test.trim();
    let inner = match t.strip_prefix(['$', '%', '#']) {
        Some(rest) if rest.starts_with('{') => rest[1..].trim_end_matches('}'),
        _ => t,
    }
    .trim();
    let (negated, name) = match inner.strip_prefix('!').or_else(|| inner.strip_prefix("not ")) {
        Some(rest) => (true, rest.trim()),
        None => (false, inner),
    };
    if name.is_empty() || !name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let value = property_value(name, chain)?;
    Some(value != negated)
}

/// The value a property is certain to have: `false` when the action has none, a constant when its
/// getter is `return true;` / `return false;`.
fn property_value(name: &str, chain: &[(String, String)]) -> Option<bool> {
    for (_, src) in chain {
        if let Some((_, end)) = find_property_member(src, name) {
            return constant_return(src, end);
        }
    }
    // Not on any class of the chain — which is the whole story only if nothing above the chain can
    // supply it: a framework base class (`ActionSupport` has `hasErrors`, `locale`, …) can.
    (chain_is_closed(chain) && !ACTION_SUPPORT.contains(&name)).then_some(false)
}

/// What `ActionSupport` and its `ValidationAware` / `TextProvider` / `LocaleProvider` bring to a page.
const ACTION_SUPPORT: &[&str] = &[
    "actionErrors", "actionMessages", "fieldErrors", "errors", "errorMessages", "errorMessagesByField", "hasActionErrors", "hasActionMessages",
    "hasErrors", "hasFieldErrors", "locale", "texts", "container", "actionName", "namespace", "session", "parameters", "request", "application",
];

/// Whether the topmost project class of the chain stands on nothing the project cannot read: no
/// superclass, `Object` or `ActionSupport`.
fn chain_is_closed(chain: &[(String, String)]) -> bool {
    let Some((_, top)) = chain.last() else { return false };
    let syms = bennu_java::prelude::extract_symbols(top);
    syms.types
        .first()
        .and_then(|t| t.extends.as_deref())
        .map_or(true, |e| matches!(e.rsplit('.').next().unwrap_or(e), "Object" | "ActionSupport"))
}

/// `Some(true)` / `Some(false)` when the method whose name ends at `name_end` is `{ return true; }` /
/// `{ return false; }` and nothing else.
fn constant_return(src: &str, name_end: usize) -> Option<bool> {
    let rest = src.get(name_end..)?.trim_start();
    let rest = rest.strip_prefix('(')?;
    let after_params = rest[rest.find(')')? + 1..].trim_start();
    // `throws X` between the parameters and the body.
    let body_start = after_params.find('{')?;
    if after_params[..body_start].trim().chars().any(|c| c == ';') {
        return None;
    }
    let body = &after_params[body_start + 1..];
    let body = body[..body.find('}')?].split_whitespace().collect::<String>();
    match body.as_str() {
        "returntrue;" => Some(true),
        "returnfalse;" => Some(false),
        _ => None,
    }
}

// ── the picker ──────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct VarDeclsArgs {
    pub file: String,
    pub source: String,
}

/// One declaration of a name, as the picker lists it.
#[derive(Serialize)]
pub struct VarDeclView {
    /// The value it is declared from, as written — also what a pick is stored as.
    pub source_expr: String,
    /// The declaring tag (`s:set`).
    pub tag: String,
    pub line: u32,
    /// The class the declaration makes the variable, when that could be read.
    pub class: Option<String>,
    /// The page's action certainly does not take the branch it is under.
    pub skipped: bool,
}

/// A name the page declares more than once **as different classes** — the only ones there is anything to
/// choose between.
#[derive(Serialize)]
pub struct VarChoice {
    pub name: String,
    /// The `source_expr` picked, if any.
    pub chosen: Option<String>,
    pub declarations: Vec<VarDeclView>,
}

#[arbor_rpc::handler]
fn bennu_jsp_var_decls(_ctx: &BennuState, args: VarDeclsArgs) -> Result<Vec<VarChoice>, String> {
    let svc = IndexService::global();
    let vars = parse_jsp_vars(&args.source);
    let mut names: Vec<&str> = Vec::new();
    for d in &vars.decls {
        if !names.contains(&d.name.as_str()) && vars.decls.iter().filter(|o| o.name == d.name).count() > 1 {
            names.push(&d.name);
        }
    }
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let chain = bound_chain(svc, &args.file, &args.source);
    let mut out = Vec::new();
    for name in names {
        let declarations: Vec<VarDeclView> = vars
            .decls
            .iter()
            .filter(|d| d.name == name)
            .map(|d| VarDeclView {
                source_expr: d.source_expr.clone(),
                tag: d.tag.clone(),
                line: bennu_web::prelude::line_col(&args.source, d.start).0 as u32,
                class: decl_class(svc, &args.file, &args.source, d),
                skipped: chain.as_ref().is_some_and(|c| !taken(&args.source, d, c)),
            })
            .collect();
        // Several declarations of one class are one answer written twice.
        let mut classes: Vec<&str> = declarations.iter().filter_map(|d| d.class.as_deref()).collect();
        classes.sort_unstable();
        classes.dedup();
        if classes.len() > 1 {
            out.push(VarChoice { name: name.to_string(), chosen: chosen_expr(&args.file, name), declarations });
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct SetVarDeclArgs {
    pub file: String,
    pub name: String,
    /// The declaration's value expression to pin, or `None`/empty to clear the pick.
    pub source_expr: Option<String>,
}

/// Pin (or clear) which declaration of a page variable a reference means, on one page.
#[arbor_rpc::handler]
fn bennu_set_jsp_var_decl(_ctx: &BennuState, args: SetVarDeclArgs) -> Result<bool, String> {
    let mut cfg = bennu_core::config::load();
    let key = choice_key(&args.file, &args.name);
    match args.source_expr {
        Some(e) if !e.is_empty() => {
            cfg.jsp_var_choices.insert(key, e);
        }
        _ => {
            cfg.jsp_var_choices.remove(&key);
        }
    }
    bennu_core::config::save(&cfg)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(name: &str, expr: &str, start: usize) -> JspVarDecl {
        JspVarDecl { name: name.into(), tag: "s:set".into(), start, end: start + name.len(), source_expr: expr.into() }
    }

    fn action(src: &str) -> Vec<(String, String)> {
        vec![("/p/A.java".to_string(), src.to_string())]
    }

    #[test]
    fn a_pick_wins_then_the_nearest_declaration_above_then_the_first() {
        let (a, b) = (decl("helper", "%{#session.a}", 100), decl("helper", "%{#session.b}", 300));
        let all = [&a, &b];
        // Inside the second branch the second declaration is the one in scope; inside the first, the first.
        assert_eq!(pick_among(&all, &all, None, Some(350)).map(|d| d.start), Some(300));
        assert_eq!(pick_among(&all, &all, None, Some(200)).map(|d| d.start), Some(100));
        // Above every declaration: the first.
        assert_eq!(pick_among(&all, &all, None, Some(10)).map(|d| d.start), Some(100));
        assert_eq!(pick_among(&all, &all, None, None).map(|d| d.start), Some(100));
        // The pick decides wherever the reference is, the one after both branches included.
        assert_eq!(pick_among(&all, &all, Some("%{#session.a}"), Some(900)).map(|d| d.start), Some(100));
        // A pick no declaration has any more is no pick.
        assert_eq!(pick_among(&all, &all, Some("%{#session.gone}"), Some(900)).map(|d| d.start), Some(300));
        // Set aside what the action does not reach: after both branches, only the live one is near.
        assert_eq!(pick_among(&all, &[&a], None, Some(900)).map(|d| d.start), Some(100));
        assert!(pick_among(&[], &[], None, Some(1)).is_none());
    }

    #[test]
    fn a_test_is_what_the_action_says_to_it() {
        let chain = action(
            "class A { public boolean isShowA() { return true; } public boolean isShowB() { return false; } public boolean isDynamic() { return compute(); } }",
        );
        assert_eq!(eval("%{showA}", &chain), Some(true));
        assert_eq!(eval("${showA}", &chain), Some(true));
        assert_eq!(eval("%{!showA}", &chain), Some(false));
        assert_eq!(eval("not showB", &chain), Some(true));
        assert_eq!(eval("showB", &chain), Some(false));
        // A getter that computes, and anything with an operator, is undecided.
        assert_eq!(eval("dynamic", &chain), None);
        assert_eq!(eval("showA && showB", &chain), None);
        assert_eq!(eval("count > 0", &chain), None);
        assert_eq!(eval("", &chain), None);
    }

    #[test]
    fn a_property_the_action_does_not_have_is_false_unless_a_base_class_could_supply_it() {
        let closed = action("class A { public boolean isShowA() { return true; } }");
        assert_eq!(eval("missing", &closed), Some(false));
        assert_eq!(eval("!missing", &closed), Some(true));
        // `hasErrors` is `ActionSupport`'s, whether or not the class writes it.
        assert_eq!(eval("hasErrors", &closed), None);
        // A class that stands on something the project cannot read has an unknown set of properties.
        let open = action("class A extends BaseFromAJar { public boolean isShowA() { return true; } }");
        assert_eq!(eval("missing", &open), None);
        assert_eq!(eval("showA", &open), Some(true));
        assert_eq!(eval("missing", &action("class A extends ActionSupport {}")), Some(false));
        assert_eq!(eval("anything", &[]), None, "no action, no answer");
    }

    #[test]
    fn a_branch_is_taken_when_its_test_holds_and_the_chain_above_it_does_not() {
        let chain = action("class A { public boolean isShowA() { return true; } }");
        let g = |test: &str, earlier: &[&str]| Guard { test: test.into(), earlier: earlier.iter().map(|s| s.to_string()).collect() };
        assert_eq!(holds(&g("showA", &[]), &chain), Some(true));
        assert_eq!(holds(&g("missing", &[]), &chain), Some(false));
        // The else of a chain whose first branch is taken is not.
        assert_eq!(holds(&g("", &["showA"]), &chain), Some(false));
        // …and the else of one whose branch is not taken is.
        assert_eq!(holds(&g("", &["missing"]), &chain), Some(true));
        // An undecided test above makes the else undecided too, unless something above is certainly true.
        assert_eq!(holds(&g("", &["a > 1"]), &chain), None);
        assert_eq!(holds(&g("", &["a > 1", "showA"]), &chain), Some(false));
    }

    #[test]
    fn the_user_s_case_the_branch_whose_method_does_not_exist_is_not_taken() {
        let page = concat!(
            "<%@ taglib prefix=\"s\" uri=\"/struts-tags\"%>\n",
            "<s:if test=\"%{showA}\"><s:set var=\"helper\" value=\"%{#session.a}\"/></s:if>\n",
            "<s:else><s:set var=\"helper\" value=\"%{#session.b}\"/></s:else>\n",
        );
        let vars = parse_jsp_vars(page);
        assert_eq!(vars.decls.len(), 2);
        // An action that has `showA` answering true: only the first declaration is taken.
        let with = action("class A { public boolean isShowA() { return true; } }");
        assert!(taken(page, &vars.decls[0], &with));
        assert!(!taken(page, &vars.decls[1], &with));
        // An action with no such method: the first is never taken, the second is.
        let without = action("class B { }");
        assert!(!taken(page, &vars.decls[0], &without));
        assert!(taken(page, &vars.decls[1], &without));
    }
}
