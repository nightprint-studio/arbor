//! A construct the project has already written in a method of its own: the command calls that method instead of writing the
//! construct again (`trova ordine codice abc o errore` → `orderLookup.getByCode("abc")`, when that method is a `findByCode`
//! with its `orElseThrow`).

use super::Here;
use crate::expr::Step;
use crate::outcome::reason;
use crate::recognize::replace_ident;

/// The last call of `expr` (`repo.findByCode("abc")`): its name and its arguments, split at the top-level commas.
pub(super) fn last_call(expr: &str) -> Option<(&str, Vec<String>)> {
    let expr = expr.trim();
    if !expr.ends_with(')') {
        return None;
    }
    // the `(` that the final `)` closes
    let mut depth = 0i32;
    let mut open = None;
    for (i, c) in expr.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    open = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let open = open?;
    let before = &expr[..open];
    let start = before.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
    let name = &before[start..];
    if name.is_empty() {
        return None;
    }
    let inside = &expr[open + 1..expr.len() - 1];
    let mut args = Vec::new();
    let (mut depth, mut from, mut quote) = (0i32, 0usize, None::<char>);
    for (i, c) in inside.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            (None, ',') if depth == 0 => {
                args.push(inside[from..i].trim().to_string());
                from = i + 1;
            }
            _ => {}
        }
    }
    if !inside.trim().is_empty() {
        args.push(inside[from..].trim().to_string());
    }
    Some((name, args))
}

/// From the call's name on, with the classes that qualify a static call or a builder dropped: `Owner.find(Filter.builder()…)`
/// and `find(builder()…)` are the same call for the comparison.
fn comparable(expr: &str, called: &str) -> String {
    let from = expr.rfind(&format!("{called}(")).map_or(expr, |i| &expr[i..]);
    let mut out = String::new();
    let mut rest = from;
    while let Some(dot) = rest.find('.') {
        let before = &rest[..dot];
        let start = before.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
        let word = &before[start..];
        out.push_str(&before[..start]);
        if !word.starts_with(|c: char| c.is_ascii_uppercase()) {
            out.push_str(word);
            out.push('.');
        }
        rest = &rest[dot + 1..];
    }
    out.push_str(rest);
    out
}

/// The project's own method that already does construct `id` over the call `step` makes and returns `ret`, with the
/// arguments its own call takes from its parameters read off the command's call — from here, through a field that holds
/// its class, or statically.
pub(super) fn helper_for(here: &Here, id: &str, step: &Step, ret: &str) -> Option<Step> {
    let (called, _) = last_call(&step.expr)?;
    let mine = comparable(&step.expr, called);
    for (class, method, inner) in here.templates.methods_doing(id, "expr", |e| last_call(e).is_some_and(|(n, _)| n == called)) {
        let Some(c) = here.decls.class(&class) else { continue };
        for m in c.methods.iter().filter(|m| m.name == method && (m.full_ret == ret || m.ret == ret)) {
            // its call, its parameters made placeholders, read against the command's
            let mut template = comparable(&inner, called);
            for (_, p) in &m.params {
                template = replace_ident(&template, p, &format!("⦃{p}⦄"));
            }
            let Some(bound) = crate::recognize::matches(&template, &mine) else { continue };
            let Some(args) = m.params.iter().map(|(_, p)| bound.get(p).cloned()).collect::<Option<Vec<String>>>() else { continue };
            let receiver = if class == here.ctx.class {
                String::new()
            } else if let Some((_, field)) = here.ctx.fields.iter().chain(&here.ctx.vars).find(|(t, _)| *t == class) {
                format!("{field}.")
            } else if m.is_static {
                format!("{class}.")
            } else {
                continue;
            };
            let expr = format!("{receiver}{method}({})", args.join(", "));
            let mut why = step.why.clone();
            why.push(reason(format!("{class}.{method} lo fa già: lo chiama invece di riscriverlo"), 0.9));
            return Some(Step { expr, ret: ret.to_string(), key: format!("{class}.{method}"), why, name: step.name.clone(), entity: step.entity.clone(), values: step.values.clone(), asks: step.asks.clone(), understood: step.understood.clone(), ..Default::default() });
        }
    }
    None
}

/// The twin of the method `step` calls, in its class: the same parameters, the value itself instead of an `Optional`, and a
/// body that throws when it is missing (`findOrder` → `getOrder`).
pub(super) fn twin_for(here: &Here, step: &Step, ret: &str) -> Option<Step> {
    let (class, method) = step.key.split_once('.')?;
    let c = here.decls.class(class)?;
    let m = c.methods.iter().find(|m| m.name == method)?;
    let twin = c.methods.iter().find(|t| {
        t.name != m.name && t.params.iter().map(|p| &p.0).eq(m.params.iter().map(|p| &p.0)) && (t.full_ret == ret || t.ret == ret) && here.templates.does(class, &t.name).iter().any(|d| d.starts_with("absent.throw"))
    })?;
    let at = step.expr.rfind(&format!("{method}("))?;
    let expr = format!("{}{}{}", &step.expr[..at], twin.name, &step.expr[at + method.len()..]);
    let mut why = step.why.clone();
    why.push(reason(format!("{class}.{} fa la stessa ricerca e lancia già un’eccezione se manca", twin.name), 0.9));
    Some(Step { expr, ret: ret.to_string(), key: format!("{class}.{}", twin.name), why, name: step.name.clone(), entity: step.entity.clone(), values: step.values.clone(), asks: step.asks.clone(), understood: step.understood.clone(), inject: step.inject.clone(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::last_call;

    #[test]
    fn the_last_call_of_an_expression() {
        assert_eq!(last_call("repo.findByCode(\"a, b\")"), Some(("findByCode", vec!["\"a, b\"".to_string()])));
        assert_eq!(last_call("a.b(c(1, 2), d).find(x, y)"), Some(("find", vec!["x".to_string(), "y".to_string()])));
        assert_eq!(last_call("list()"), Some(("list", vec![])));
        assert_eq!(last_call("x"), None);
    }

    #[test]
    fn calls_compared_without_the_classes_that_qualify_them() {
        assert_eq!(super::comparable("svc.find(F.builder().code(ExactFilter.exact(c)).build())", "find"), "find(builder().code(exact(c)).build())");
    }
}
