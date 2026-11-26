//! What the objects a page reads off the **session** are — read from the Java that put them there.
//!
//! `#session.currentUser.name` names an object the page never declares. Some action wrote
//! `session.put("currentUser", user)`, and the type of `user` there is the only place the project
//! says what it is. This module finds those writes, types the value with the same inference the
//! checks use, and hands the result to the property walk that already follows `ordine.cliente.nome`
//! through the action — so a path that starts on the session is walked exactly like one that
//! starts on the action.
//!
//! ## The same key is more than one thing
//!
//! `session.put("selected", order)` in one flow and `session.put("selected", customer)` in another
//! is ordinary, and a page reached from both cannot tell which it reads. So a key is typed
//! **automatically only when every write agrees**. Otherwise the candidates are listed (the
//! picker shows each class and the line that writes it, those written by the page's own action
//! first) and the user's pick is stored per page and key. No pick, no guess: the key stays untyped
//! and everything downstream stays quiet, which is the rule the rest of the JSP side follows.
//!
//! ## What is read as a write
//!
//! `X.put("k", v)` and `X.putValue("k", v)` where the receiver's text says *session* (`session`,
//! `getSession()`, `ActionContext.getContext().getSession()`), and `X.setAttribute("k", v)` where
//! it says *session* or *request*. The receiver is judged by its **text**, not its type — a map
//! called `sessionMap` is a session, a `HashMap` called `cache` is not — and the key has to be a
//! string literal: a constant or a computed key names nothing a page could be matched against.
//!
//! The value's type is whatever [`IndexService::expression_type`] settles on, as a class name
//! without generics: `List<Order>` is a `List`, so a path *through* the elements is out of reach,
//! while a path on the list itself is not.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use bennu_core::prelude::BennuState;
use bennu_web::prelude::{attr_refs, line_col, AttrScope};
use serde::{Deserialize, Serialize};

use crate::action_props_nav::{binding_key, class_chain, read_project_source};
use crate::index_service::IndexService;
use crate::session_writes::{resolve_key, scan, Constant, Key};

// ── typing them, project-wide ───────────────────────────────────────────────────────

/// What a candidate is called when its value's type could not be inferred.
const UNTYPED: &str = "(type not inferred)";

/// One write: the class its value is — empty when that could not be inferred, because a write that
/// cannot be typed is still a place the key is written, and *where* is worth a hover and a go-to — and
/// the line that writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Site {
    pub scope: AttrScope,
    pub key: String,
    pub fqcn: String,
    pub file: String,
    pub line: u32,
    /// The key's span in `file`, inside its quotes.
    pub key_span: (usize, usize),
    /// The value as written, shortened — what an untyped write has to say for itself.
    pub value_text: String,
}

/// A write before its key is read: a constant's value is known only once every file has been seen.
#[derive(Debug, Clone)]
struct RawSite {
    scope: AttrScope,
    key: Key,
    owner: String,
    fqcn: String,
    file: String,
    line: u32,
    key_span: (usize, usize),
    value_text: String,
}

/// What one file contributes: its writes (typed) and the string constants it declares.
type FileFacts = (Vec<RawSite>, Vec<Constant>);

/// One class a key may be, with how many writes say so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Candidate {
    pub fqcn: String,
    pub simple: String,
    /// The first write of it, in the order the sites were given.
    pub file: String,
    pub line: u32,
    /// Where the key is spelled in that write — the go-to target. Not for the picker.
    #[serde(skip)]
    pub key_span: (usize, usize),
    /// That write's value as written, shortened. Not for the picker.
    #[serde(skip)]
    pub value_text: String,
    pub writes: usize,
}

/// The distinct classes among `sites`, each with its first write.
///
/// Those written in one of `prefer` files come first: the action a page is bound to is the likeliest
/// author of what it reads, and when a choice has to be made the likeliest answer should be on top.
/// An ordering and nothing more — it never decides for the user.
pub(crate) fn group(sites: &[Site], prefer: &[String]) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for s in sites {
        match out.iter_mut().find(|c| c.fqcn == s.fqcn) {
            Some(c) => {
                c.writes += 1;
                // A write in a preferred file is the better "first" to show.
                if prefer.contains(&s.file) && !prefer.contains(&c.file) {
                    c.file = s.file.clone();
                    c.line = s.line;
                    c.key_span = s.key_span;
                    c.value_text = s.value_text.clone();
                }
            }
            None => out.push(Candidate {
                fqcn: s.fqcn.clone(),
                simple: if s.fqcn.is_empty() { UNTYPED.to_string() } else { s.fqcn.rsplit(['.', '$']).next().unwrap_or(&s.fqcn).to_string() },
                file: s.file.clone(),
                line: s.line,
                key_span: s.key_span,
                value_text: s.value_text.clone(),
                writes: 1,
            }),
        }
    }
    out.sort_by_key(|c| !prefer.contains(&c.file));
    out
}

/// The class a key is: the user's pick when it is still one of the candidates, else the one every
/// write agrees on, else nothing.
///
/// A write whose value could not be typed is a candidate like any other, and with it beside a typed
/// one the key is **not** settled: the untyped write may be a different class, and a path walked on
/// the wrong one lands in the wrong file. The pick (*Session types*) is how the user says which.
pub(crate) fn settle(chosen: Option<&str>, candidates: &[Candidate]) -> Option<String> {
    if let Some(pick) = chosen.filter(|p| !p.is_empty()) {
        // A stale pick (the write was removed) is ignored, like a stale properties-file pin.
        if candidates.iter().any(|c| c.fqcn == pick) {
            return Some(pick.to_string());
        }
    }
    match candidates {
        [only] if !only.fqcn.is_empty() => Some(only.fqcn.clone()),
        _ => None,
    }
}

type CachedFile = (SystemTime, u64, FileFacts);

/// Per file, keyed by modification time: typing a write costs an inference, and a project has
/// thousands of files of which a handful write to a session.
static FILES: Mutex<Option<HashMap<String, CachedFile>>> = Mutex::new(None);
/// The aggregate, rebuilt at most this often — hover asks on every pause of the mouse.
static ALL: Mutex<Option<(Instant, Vec<Site>)>> = Mutex::new(None);
const FRESH: std::time::Duration = std::time::Duration::from_secs(3);

/// How much of a value's text a card shows.
const VALUE_TEXT_CHARS: usize = 70;

fn facts_of_file(svc: &IndexService, file: &str) -> FileFacts {
    let Ok(meta) = std::fs::metadata(file) else { return FileFacts::default() };
    let stamp = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
    {
        let guard = FILES.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((m, l, facts)) = guard.as_ref().and_then(|m| m.get(file)) {
            if (*m, *l) == stamp {
                return facts.clone();
            }
        }
    }
    let facts = match read_project_source(svc, file) {
        Some(src) => {
            let found = scan(&src);
            let writes = found
                .writes
                .into_iter()
                .map(|w| {
                    let (line, _) = line_col(&src, w.value.0);
                    let value = src.get(w.value.0..w.value.1).unwrap_or("");
                    // A write whose value cannot be typed is kept, untyped: where the key is written is
                    // still worth a hover and a go-to. `BENNU_GOTO_LOG` says which and why.
                    let fqcn = svc.expression_type(file, &src, w.value.0, w.value.1).unwrap_or_else(|| {
                        crate::action_props_nav::goto_log(format_args!(
                            "session_types: {file}:{line} writes a session key but its value's type could not be inferred ({value:?})"
                        ));
                        String::new()
                    });
                    RawSite {
                        scope: w.scope,
                        key: w.key,
                        owner: w.owner,
                        fqcn,
                        file: file.to_string(),
                        line: line as u32,
                        key_span: w.key_span,
                        value_text: value.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(VALUE_TEXT_CHARS).collect(),
                    }
                })
                .collect();
            (writes, found.constants)
        }
        None => FileFacts::default(),
    };
    let mut guard = FILES.lock().unwrap_or_else(|p| p.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(file.to_string(), (stamp.0, stamp.1, facts.clone()));
    facts
}

/// Every write in the project, with its key read — a constant's value comes from whichever file
/// declares it, which is why the files are all read before any key is.
fn all_sites(svc: &IndexService) -> Vec<Site> {
    {
        let guard = ALL.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((at, sites)) = guard.as_ref() {
            if at.elapsed() < FRESH {
                return sites.clone();
            }
        }
    }
    let mut files: Vec<String> = svc.all_project_classes().into_iter().map(|c| c.file).collect();
    files.sort();
    files.dedup();
    let per_file: Vec<FileFacts> = files.iter().map(|f| facts_of_file(svc, f)).collect();
    let constants: Vec<Constant> = per_file.iter().flat_map(|(_, c)| c.iter().cloned()).collect();
    let sites: Vec<Site> = per_file
        .into_iter()
        .flat_map(|(writes, _)| writes)
        .filter_map(|w| {
            let key = resolve_key(&w.key, &w.owner, &constants);
            if key.is_none() {
                crate::action_props_nav::goto_log(format_args!(
                    "session_types: {}:{} writes under a key that is not a literal and names no constant it could read ({:?})",
                    w.file, w.line, w.key
                ));
            }
            Some(Site {
                scope: w.scope,
                key: key?,
                fqcn: w.fqcn,
                file: w.file,
                line: w.line,
                key_span: w.key_span,
                value_text: w.value_text,
            })
        })
        .collect();
    *ALL.lock().unwrap_or_else(|p| p.into_inner()) = Some((Instant::now(), sites.clone()));
    sites
}

fn candidates_for(svc: &IndexService, scope: AttrScope, key: &str, prefer: &[String]) -> Vec<Candidate> {
    let sites: Vec<Site> = all_sites(svc).into_iter().filter(|s| s.scope == scope && s.key == key).collect();
    group(&sites, prefer)
}

/// The stored pick for `key` on `jsp`.
fn choice_key(jsp: &str, scope: AttrScope, key: &str) -> String {
    format!("{}#{}.{}", binding_key(jsp), scope.as_str(), key)
}

fn chosen(jsp: &str, scope: AttrScope, key: &str) -> Option<String> {
    bennu_core::config::load().jsp_session_choices.get(&choice_key(jsp, scope, key)).cloned()
}

// ── resolving a path that starts on the session ─────────────────────────────────────

/// The property under the caret on a path that starts on the session or the request, as the same
/// `(property, class simple name, class chain)` the action walk answers with.
///
/// `None` when the path does not start on a scope, the caret is on the root or the key itself (they
/// are not properties of anything), the key has no settled class, or the class is not a project
/// class — each of which is "I cannot say", never "there is no such property".
pub(crate) fn property_at(
    svc: &IndexService,
    file: &str,
    source: &str,
    path: &bennu_web::prelude::OgnlPath,
    prefer: &dyn Fn() -> Vec<String>,
) -> Option<(String, String, Vec<(String, String)>)> {
    let root = path.root().start;
    let read = attr_refs(source).into_iter().find(|r| r.root_start == root)?;
    // `#session.user.name` is root, key, property; `#session['user'].name` is root, property.
    let dotted = source.as_bytes().get(read.key_start.wrapping_sub(1)) == Some(&b'.');
    let first_property = if dotted { 2 } else { 1 };
    if path.at < first_property {
        return None;
    }
    let candidates = candidates_for(svc, read.scope, &read.key, &prefer());
    let fqcn = settle(chosen(file, read.scope, &read.key).as_deref(), &candidates)?;
    let chain = class_chain(svc, &fqcn);
    if chain.is_empty() {
        return None;
    }
    let simple = fqcn.rsplit(['.', '$']).next().unwrap_or(&fqcn).to_string();
    let before: Vec<&str> =
        path.segments[first_property..path.at].iter().map(|s| s.name.as_str()).collect();
    let (simple, chain) = crate::action_props_nav::descend_path(svc, chain, simple, &before)?;
    Some((path.segment().name.clone(), simple, chain))
}

/// An expression that is nothing but a scope, a key and a dotted path after it: the read, and the
/// property names that follow the key. Delimiters (`%{ }`, `${ }`) are optional.
fn scope_expr(expr: &str) -> Option<(bennu_web::prelude::AttrRef, Vec<String>)> {
    let t = expr.trim();
    let inner = match t.strip_prefix(['$', '%', '#']) {
        Some(rest) if rest.starts_with('{') => rest[1..].trim_end_matches('}'),
        _ => t,
    }
    .trim();
    let read = attr_refs(inner).into_iter().next()?;
    // The scope word is the start of the expression (after the `#` of `#session`), not something
    // inside a call or an operand.
    if read.root_start > 1 {
        return None;
    }
    let props: Vec<String> = match &inner[read.props_from..] {
        "" => Vec::new(),
        rest if rest.starts_with('.') => rest[1..].split('.').map(str::to_string).collect(),
        _ => return None,
    };
    let plain = |p: &String| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'));
    props.iter().all(plain).then_some((read, props))
}

/// Whether `expr` is a session / request attribute, optionally with a path on it.
pub(crate) fn is_session_expr(expr: &str) -> bool {
    scope_expr(expr).is_some()
}

/// The class an **expression** that starts on the session or the request is — `%{#session.cart}`,
/// `#session.user.address`, `${sessionScope.cart}` — as `(simple name, class chain)`.
///
/// What types a page variable declared by it: `<s:set var="helper" value="%{#session.cart}"/>` says
/// `helper` is whatever `cart` is, and without reading that the variable is a name nothing can
/// follow. Properties after the key are walked like any other path, so the answer is the class of
/// the **last** one. `None` for an expression that does not start on a scope, has anything in it but
/// a dotted path, or whose key has no settled class.
pub(crate) fn chain_for_expr(
    svc: &IndexService,
    file: &str,
    expr: &str,
    prefer: &dyn Fn() -> Vec<String>,
) -> Option<(String, Vec<(String, String)>)> {
    let (read, props) = scope_expr(expr)?;
    let props: Vec<&str> = props.iter().map(String::as_str).collect();
    let candidates = candidates_for(svc, read.scope, &read.key, &prefer());
    let fqcn = settle(chosen(file, read.scope, &read.key).as_deref(), &candidates)?;
    let chain = class_chain(svc, &fqcn);
    if chain.is_empty() {
        return None;
    }
    let simple = fqcn.rsplit(['.', '$']).next().unwrap_or(&fqcn).to_string();
    crate::action_props_nav::descend_path(svc, chain, simple, &props)
}

/// The hover card of a session / request **key** under the caret — `dettElenchiRiservati` in
/// `#session.dettElenchiRiservati`: the class it is, and the line that writes it.
///
/// A key written as more than one class says so and names them, which is also the nudge to pick one
/// in the *Session types* menu. `None` when nothing in the project writes the key (it may live in a
/// jar or a filter nobody scanned), which is silence and not "no such attribute".
pub(crate) fn key_hover(
    svc: &IndexService,
    file: &str,
    source: &str,
    offset: usize,
    prefer: &dyn Fn() -> Vec<String>,
) -> Option<bennu_proto::prelude::HoverInfo> {
    let read = attr_refs(source).into_iter().find(|r| offset >= r.key_start && offset <= r.key_end)?;
    let candidates = candidates_for(svc, read.scope, &read.key, &prefer());
    if candidates.is_empty() {
        return None;
    }
    Some(key_card(&candidates, chosen(file, read.scope, &read.key).as_deref(), read.scope, &read.key, None))
}

/// The hover card of a **page variable** declared from a session / request key — `helper` in
/// `<s:set var="helper" value="%{#session.cart}"/>` — when the variable is not typed through a class
/// chain: it says what the variable is made of and where that is written, which is what there is to
/// say when the type could not be read.
pub(crate) fn var_card(
    svc: &IndexService,
    file: &str,
    name: &str,
    source_expr: &str,
    prefer: &dyn Fn() -> Vec<String>,
) -> Option<bennu_proto::prelude::HoverInfo> {
    let (read, props) = scope_expr(source_expr)?;
    // A path on the key is the property walk's to answer; only the key itself is described here.
    if !props.is_empty() {
        return None;
    }
    let candidates = candidates_for(svc, read.scope, &read.key, &prefer());
    if candidates.is_empty() {
        return None;
    }
    Some(key_card(&candidates, chosen(file, read.scope, &read.key).as_deref(), read.scope, &read.key, Some(name)))
}

/// The card for a key's candidates. `subject` is the page variable it is shown for, when it is shown
/// for one.
fn key_card(
    candidates: &[Candidate],
    chosen: Option<&str>,
    scope: AttrScope,
    key: &str,
    subject: Option<&str>,
) -> bennu_proto::prelude::HoverInfo {
    let scope = scope.as_str();
    let base = |f: &str| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string();
    let name = subject.unwrap_or(key);
    let what = match subject {
        Some(_) => format!("page variable — the {scope} attribute `{key}`"),
        None => format!("{scope} attribute"),
    };
    let (signature, kind, doc) = match (settle(chosen, candidates), candidates) {
        (Some(fqcn), _) => {
            let site = candidates.iter().find(|c| c.fqcn == fqcn);
            (format!("{fqcn} {name}"), what, site.map(|c| format!("Written in {}:{}", base(&c.file), c.line)))
        }
        // One write, and its value is something the inference could not read.
        (None, [only]) => (
            name.to_string(),
            format!("{what} — type not inferred"),
            Some(format!("Written in {}:{}\n= {}", base(&only.file), only.line, only.value_text)),
        ),
        (None, many) => (
            format!("{name} : {}", many.iter().map(|c| c.simple.as_str()).collect::<Vec<_>>().join(" | ")),
            format!("{what} — written as several classes, pick one in Session types"),
            Some(many.iter().map(|c| format!("{} — {}:{}", c.simple, base(&c.file), c.line)).collect::<Vec<_>>().join("\n")),
        ),
    };
    bennu_proto::prelude::HoverInfo { signature, kind, container: None, doc, artifact: None, doc_format: Default::default() }
}

/// Go-to on a session / request **key** — `dettElenchiRiservati` in `#session.dettElenchiRiservati` —
/// to the Java that writes it: the key's own spelling in `session.put("…", …)`.
///
/// A key written as one class goes to that write; written as several, to the pick if there is one and
/// else to the first (the page's own action's, when it has one), and the label says it was one of
/// several — the Session types menu is where to choose. `None` when nothing in the project writes it.
pub(crate) fn key_target(
    svc: &IndexService,
    file: &str,
    source: &str,
    offset: usize,
    prefer: &dyn Fn() -> Vec<String>,
) -> Option<bennu_proto::prelude::DeclarationTarget> {
    let read = attr_refs(source).into_iter().find(|r| offset >= r.key_start && offset <= r.key_end)?;
    let candidates = candidates_for(svc, read.scope, &read.key, &prefer());
    let settled = settle(chosen(file, read.scope, &read.key).as_deref(), &candidates);
    let site = settled
        .as_ref()
        .and_then(|f| candidates.iter().find(|c| &c.fqcn == f))
        .or_else(|| candidates.first())?;
    let text = read_project_source(svc, &site.file)?;
    let (line, col) = line_col(&text, site.key_span.0);
    let scope = read.scope.as_str();
    let label = match (&settled, candidates.len()) {
        (None, n) if n > 1 => format!("{scope} attribute `{}` — one of {n} classes written under it", read.key),
        _ => format!("{scope} attribute `{}` written as {}", read.key, site.simple),
    };
    Some(bennu_proto::prelude::DeclarationTarget {
        file: site.file.clone(),
        start: site.key_span.0,
        end: site.key_span.1,
        line: line as u32,
        col: col as u32,
        label,
    })
}

// ── the picker ──────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct SessionKeysArgs {
    pub file: String,
    pub source: String,
}

/// A key this page reads that more than one write types, and what the user picked.
#[derive(Serialize)]
pub struct SessionKeyChoice {
    pub scope: &'static str,
    pub key: String,
    /// The pinned class, when there is one.
    pub chosen: Option<String>,
    pub candidates: Vec<Candidate>,
}

/// The keys this page reads whose class has to be chosen: more than one candidate. A key every
/// write agrees on needs nothing from the user, and one nobody writes has nothing to offer.
#[arbor_rpc::handler]
fn bennu_jsp_session_keys(_ctx: &BennuState, args: SessionKeysArgs) -> Result<Vec<SessionKeyChoice>, String> {
    let svc = IndexService::global();
    // Asked after every typing pause on every JSP, and most pages read nothing off a session: finding the
    // page's action is not free, so it waits until there is a key to order candidates for.
    let refs = attr_refs(&args.source);
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let prefer = crate::action_props_nav::bound_action_files(svc, &args.file, &args.source);
    let mut seen: Vec<(AttrScope, String)> = Vec::new();
    let mut out = Vec::new();
    for r in refs {
        if seen.iter().any(|(s, k)| *s == r.scope && *k == r.key) {
            continue;
        }
        seen.push((r.scope, r.key.clone()));
        let candidates = candidates_for(svc, r.scope, &r.key, &prefer);
        if candidates.len() > 1 {
            out.push(SessionKeyChoice {
                scope: r.scope.as_str(),
                chosen: chosen(&args.file, r.scope, &r.key),
                key: r.key,
                candidates,
            });
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct SetSessionTypeArgs {
    pub file: String,
    pub scope: String,
    pub key: String,
    /// The class to pin, or `None`/empty to clear the pick.
    pub fqcn: Option<String>,
}

/// Pin (or clear) which class a session / request key is on one page.
#[arbor_rpc::handler]
fn bennu_set_jsp_session_type(_ctx: &BennuState, args: SetSessionTypeArgs) -> Result<bool, String> {
    let scope = match args.scope.as_str() {
        "session" => AttrScope::Session,
        "request" => AttrScope::Request,
        other => return Err(format!("unknown scope `{other}`")),
    };
    let mut cfg = bennu_core::config::load();
    let key = choice_key(&args.file, scope, &args.key);
    match args.fqcn {
        Some(f) if !f.is_empty() => {
            cfg.jsp_session_choices.insert(key, f);
        }
        _ => {
            cfg.jsp_session_choices.remove(&key);
        }
    }
    bennu_core::config::save(&cfg)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_variable_declared_from_the_session_is_read_as_a_key_and_a_path() {
        let of = |e: &str| scope_expr(e).map(|(r, p)| (r.scope, r.key, p));
        let key = |k: &str, p: &[&str]| Some((AttrScope::Session, k.to_string(), p.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
        // The page's own spelling of the declaration the user wrote.
        assert_eq!(of("%{#session.dettElenchiRiservati}"), key("dettElenchiRiservati", &[]));
        assert_eq!(of("#session.cart.address.city"), key("cart", &["address", "city"]));
        assert_eq!(of("${sessionScope['cart'].total}"), key("cart", &["total"]));
        // Anything but a path from a scope is not typed from the session.
        assert_eq!(of("%{#session.cart.size() > 0}"), None);
        assert_eq!(of("%{foo(#session.cart)}"), None);
        assert_eq!(of("%{items}"), None);
        assert_eq!(of(""), None);
    }

    fn site(fqcn: &str, file: &str, line: u32) -> Site {
        Site { scope: AttrScope::Session, key: "k".into(), fqcn: fqcn.into(), file: file.into(), line, key_span: (10 * line as usize, 10 * line as usize + 1), value_text: String::new() }
    }

    #[test]
    fn a_write_that_could_not_be_typed_is_still_a_candidate_and_keeps_the_key_unsettled() {
        let untyped = group(&[site("", "A.java", 3)], &[]);
        assert_eq!(untyped[0].simple, UNTYPED);
        assert_eq!(settle(None, &untyped), None, "nothing to walk a path on");
        // Beside a typed write it is a second possibility, not nothing: the pick decides.
        let mixed = group(&[site("a.Order", "A.java", 3), site("", "B.java", 9)], &[]);
        assert_eq!(settle(None, &mixed), None);
        assert_eq!(settle(Some("a.Order"), &mixed).as_deref(), Some("a.Order"));
        // An empty pick (the untyped candidate chosen) names no class.
        assert_eq!(settle(Some(""), &mixed), None);
    }

    #[test]
    fn the_card_of_a_key_says_what_is_known_of_it_and_where() {
        let mut untyped = site("", "/p/OrderAction.java", 42);
        untyped.value_text = "svc.load(id)".into();
        let c = group(&[untyped], &[]);
        let key = key_card(&c, None, AttrScope::Session, "dett", None);
        assert_eq!(key.signature, "dett");
        assert!(key.kind.contains("type not inferred"), "{}", key.kind);
        let doc = key.doc.unwrap();
        assert!(doc.contains("OrderAction.java:42") && doc.contains("svc.load(id)"), "{doc}");
        // The same key as a page variable's card names the variable.
        let var = key_card(&c, None, AttrScope::Session, "dett", Some("helper"));
        assert_eq!(var.signature, "helper");
        assert!(var.kind.contains("page variable") && var.kind.contains("`dett`"), "{}", var.kind);
        // Typed: the class, with the key or the variable as the name.
        let typed = group(&[site("a.Order", "/p/A.java", 3)], &[]);
        assert_eq!(key_card(&typed, None, AttrScope::Session, "dett", None).signature, "a.Order dett");
        assert_eq!(key_card(&typed, None, AttrScope::Session, "dett", Some("helper")).signature, "a.Order helper");
        // Several classes: all named, and the way to choose is said.
        let several = group(&[site("a.Order", "/p/A.java", 3), site("a.Customer", "/p/B.java", 9)], &[]);
        let card = key_card(&several, None, AttrScope::Session, "dett", None);
        assert_eq!(card.signature, "dett : Order | Customer");
        assert!(card.kind.contains("Session types"));
    }

    #[test]
    fn a_key_every_write_agrees_on_is_typed_and_a_split_one_is_not() {
        let same = group(&[site("a.Order", "A.java", 3), site("a.Order", "B.java", 9)], &[]);
        assert_eq!(same.len(), 1);
        assert_eq!(same[0].writes, 2);
        assert_eq!(settle(None, &same).as_deref(), Some("a.Order"));

        let split = group(&[site("a.Order", "A.java", 3), site("a.Customer", "B.java", 9)], &[]);
        assert_eq!(settle(None, &split), None);
    }

    #[test]
    fn a_pick_decides_between_candidates_and_a_stale_pick_is_ignored() {
        let split = group(&[site("a.Order", "A.java", 3), site("a.Customer", "B.java", 9)], &[]);
        assert_eq!(settle(Some("a.Customer"), &split).as_deref(), Some("a.Customer"));
        // The write that justified the pick is gone: back to "undecided", not to a wrong class.
        assert_eq!(settle(Some("a.Gone"), &split), None);
        // …and to the sole candidate when only one is left.
        let one = group(&[site("a.Order", "A.java", 3)], &[]);
        assert_eq!(settle(Some("a.Gone"), &one).as_deref(), Some("a.Order"));
    }

    #[test]
    fn the_pages_own_action_is_offered_first_but_never_chosen_for_the_user() {
        let sites = [site("a.Order", "Other.java", 3), site("a.Customer", "MyAction.java", 9)];
        let ordered = group(&sites, &["MyAction.java".to_string()]);
        assert_eq!(ordered[0].fqcn, "a.Customer");
        assert_eq!(ordered[0].simple, "Customer");
        assert_eq!(settle(None, &ordered), None);
    }
}
