//! Running the requests of a `.http` file — the engine behind Bennu's HTTP files.
//!
//! Bennu's editor shows the file; this is what it asks: the **outline** (where each request is, for the gutter),
//! the **environments** of the `http-client.env.json` beside the file, the **diagnostics**, and **run** — one
//! request, picked by the caret line, sent through the same sender Hirundo's own requests use. The file's
//! `@name = value` variables, the selected environment, the dynamic variables and the environment's protection
//! (a type that asks before POST / PUT / PATCH / DELETE, guessed from the environment's name like an import
//! does) are all applied here.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use hirundo_core::prelude::HirundoState;
use hirundo_model::prelude::*;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::send::{execute, ResponseOut, IN_FLIGHT};

/// How many folders up from the file the environment files are looked for.
const ENV_SEARCH_DEPTH: usize = 6;
const MAX_BODY_FILE: u64 = 8 * 1024 * 1024;

fn clock() -> (i64, u64) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (now.as_millis() as i64, now.as_nanos() as u64)
}

/// The environments of the nearest `http-client.env.json` at or above `dir`, with its private twin merged in.
fn load_envs(dir: Option<&str>) -> Vec<Environment> {
    let Some(start) = dir.map(PathBuf::from) else { return Vec::new() };
    for folder in start.ancestors().take(ENV_SEARCH_DEPTH) {
        if let Ok(public) = std::fs::read_to_string(folder.join("http-client.env.json")) {
            let private = std::fs::read_to_string(folder.join("http-client.private.env.json")).ok();
            return parse_http_env(&public, private.as_deref()).unwrap_or_default();
        }
    }
    Vec::new()
}

#[derive(Debug, Serialize)]
pub struct OutlineEntry {
    pub title: String,
    pub method: Method,
    pub url: String,
    pub start_line: usize,
    pub request_line: usize,
    pub end_line: usize,
}

/// Where the requests of a text are.
#[arbor_rpc::handler]
fn http_outline(_state: &HirundoState, text: String) -> Result<Vec<OutlineEntry>, String> {
    Ok(parse_http_file(&text)
        .into_iter()
        .map(|e| OutlineEntry { title: e.title, method: e.request.method, url: e.request.url, start_line: e.start_line, request_line: e.request_line, end_line: e.end_line })
        .collect())
}

#[derive(Debug, Serialize)]
pub struct EnvBriefOut {
    pub name: String,
    pub type_id: String,
    /// Asks before POST / PUT / PATCH / DELETE.
    pub protected: bool,
    /// The names of its variables, for completion.
    pub vars: Vec<String>,
}

/// The environments available to a file in `dir`.
#[arbor_rpc::handler]
fn http_envs(_state: &HirundoState, dir: Option<String>) -> Result<Vec<EnvBriefOut>, String> {
    let types = default_types();
    Ok(load_envs(dir.as_deref())
        .into_iter()
        .map(|e| EnvBriefOut { protected: type_of(&types, &e).is_some_and(|t| t.confirm_mutating), vars: e.vars.iter().map(|v| v.key.clone()).collect(), name: e.name, type_id: e.type_id })
        .collect())
}

/// What is wrong in the text, with the variables of the selected environment counted as defined.
#[arbor_rpc::handler]
fn http_check(_state: &HirundoState, text: String, dir: Option<String>, env: Option<String>) -> Result<Vec<HttpDiag>, String> {
    let known: Vec<String> = load_envs(dir.as_deref()).into_iter().filter(|e| env.as_deref().map_or(true, |n| e.name == n)).flat_map(|e| e.vars.into_iter().map(|v| v.key)).collect();
    Ok(diagnose_http(&text, &known))
}

#[derive(Debug, Deserialize)]
pub struct RunArgs {
    /// The whole file: its \`@variables\` apply to every request.
    pub text: String,
    /// The caret line (1-based); the request whose block holds it is run.
    pub line: usize,
    pub dir: Option<String>,
    pub env: Option<String>,
    pub request_id: String,
    #[serde(default)]
    pub confirmed: bool,
}

/// One pass of a `@for` series.
#[derive(Debug, Serialize)]
pub struct SeriesItem {
    /// The loop variables of the pass: `id=2, role=admin`.
    pub label: String,
    pub result: RunResult,
}

/// What went on the wire, as the panel shows it next to the answer: headers (with the `Authorization` that was added)
/// and body, after every variable was filled in.
#[derive(Debug, Serialize)]
pub struct SentRequest {
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RunResult {
    Sent { name: String, method: Method, url: String, response: ResponseOut, tests: String, warnings: Vec<String>, attempts: u32, sent: SentRequest },
    Unresolved { name: String, names: Vec<String> },
    NeedsConfirmation { name: String, env: String, method: Method, url: String },
    /// An \`@if\` / \`@unless\` said no.
    Skipped { name: String, reason: String },
    /// An expression of the request is wrong (an unknown filter, a value of the wrong type).
    Invalid { name: String, errors: Vec<String> },
    /// A pass of a series that could not be sent.
    Failed { name: String, error: String },
    /// \`@for\`: one result per pass.
    Series { name: String, items: Vec<SeriesItem> },
}

/// The most passes a \`@for\` may make: a typo in a range must not fire a hundred thousand requests.
const MAX_PASSES: usize = 500;

/// The answers of the requests already run, by folder of the file and then by request name: what
/// \`{{login.response.body.id}}\` reads. Kept for the life of the process.
static ANSWERS: LazyLock<Mutex<HashMap<String, BTreeMap<String, StoredResponse>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn answers_of(key: &str) -> BTreeMap<String, StoredResponse> {
    ANSWERS.lock().unwrap_or_else(|p| p.into_inner()).get(key).cloned().unwrap_or_default()
}

fn keep_answer(key: &str, name: &str, response: &ResponseOut) {
    let stored = StoredResponse { status: response.status, time_ms: response.time_ms, headers: response.headers.clone(), body: response.body.clone() };
    ANSWERS.lock().unwrap_or_else(|p| p.into_inner()).entry(key.to_string()).or_default().insert(name.to_string(), stored);
}

/// Which request a caret line belongs to: the block that holds it, else the nearest one above.
fn pick(entries: &[HttpEntry], line: usize) -> Option<&HttpEntry> {
    entries.iter().find(|e| e.start_line <= line && line <= e.end_line).or_else(|| entries.iter().rev().find(|e| e.request_line <= line))
}

/// \`{{…}}\` as written, or an expression to put between the braces (\`$uuid\`, \`name | upper\`).
fn as_template(expr: &str) -> String {
    if expr.contains("{{") {
        expr.to_string()
    } else {
        format!("{{{{ {expr} }}}}")
    }
}

/// The values of one \`@for\`: \`1,2,3\`, \`1..5\`, \`@users.csv\` (one value per line) or \`{{ids}}\`.
fn expand_source(source: &str, dir: Option<&str>, vars: &ResolvedVars) -> Result<Vec<String>, String> {
    let source = source.trim();
    let values: Vec<String> = if let Some(file) = source.strip_prefix('@') {
        let dir = dir.ok_or("a file of values needs the .http file saved in a folder")?;
        let text = std::fs::read_to_string(Path::new(dir).join(file.trim())).map_err(|e| format!("could not read {file}: {e}"))?;
        text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
    } else if let Some((from, to)) = source.split_once("..").and_then(|(a, b)| Some((a.trim().parse::<i64>().ok()?, b.trim().parse::<i64>().ok()?))) {
        if to.saturating_sub(from) >= MAX_PASSES as i64 {
            return Err(format!("the range {from}..{to} makes more than {MAX_PASSES} passes"));
        }
        (from..=to).map(|n| n.to_string()).collect()
    } else {
        let rendered = render_template(source, vars);
        if let Some(missing) = rendered.unresolved.first() {
            return Err(format!("the values of @for use {missing}, which has no value"));
        }
        parse_list(&rendered.text)
    };
    if values.len() > MAX_PASSES {
        return Err(format!("@for would make {} passes; the most is {MAX_PASSES}", values.len()));
    }
    Ok(values)
}

/// Every combination of the loops of a request, as \`(variable, value)\` rows (several \`@for\` lines multiply).
fn passes(entry: &HttpEntry, dir: Option<&str>, vars: &ResolvedVars) -> Result<Vec<Vec<(String, String)>>, String> {
    let mut passes: Vec<Vec<(String, String)>> = vec![Vec::new()];
    for l in &entry.directives.loops {
        let values = expand_source(&l.source, dir, vars)?;
        passes = passes.into_iter().flat_map(|p| values.iter().map(move |v| p.iter().cloned().chain([(l.var.clone(), v.clone())]).collect::<Vec<_>>())).collect();
        if passes.len() > MAX_PASSES {
            return Err(format!("the loops of @for make more than {MAX_PASSES} passes"));
        }
    }
    Ok(passes)
}

fn label_of(pass: &[(String, String)]) -> String {
    pass.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
}

/// Whether the request would be tried again after this answer.
fn worth_retrying(retry: &Retry, outcome: &Result<ResponseOut, String>) -> bool {
    match outcome {
        Err(e) => e != "cancelled",
        Ok(r) if retry.statuses.is_empty() => r.status >= 500,
        Ok(r) => retry.statuses.contains(&r.status),
    }
}

/// Send, and again as \`@retry\` says.
async fn send_with_retry(prepared: &Prepared, retry: Option<&Retry>, request_id: &str) -> (Result<ResponseOut, String>, u32) {
    let tries = retry.map_or(1, |r| r.times.saturating_add(1));
    let mut attempt = 0;
    loop {
        attempt += 1;
        let cancel = Arc::new(Notify::new());
        IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner()).insert(request_id.to_string(), Arc::clone(&cancel));
        let outcome = tokio::select! {
            r = execute(prepared) => r,
            _ = cancel.notified() => Err("cancelled".to_string()),
        };
        IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner()).remove(request_id);
        match retry {
            Some(r) if attempt < tries && worth_retrying(r, &outcome) => tokio::time::sleep(std::time::Duration::from_millis(r.backoff_ms.saturating_mul(u64::from(attempt)))).await,
            _ => return (outcome, attempt),
        }
    }
}

/// The variables of one pass: the file's, the environment's, then the loop variables, the dynamic ones and the \`@let\`s in order.
fn layers_for(entry: &HttpEntry, args: &RunArgs, pass: &[(String, String)], env_name: Option<&str>) -> (Vec<VarLayer>, Option<EnvType>, Option<Environment>) {
    let envs = load_envs(args.dir.as_deref());
    let env = env_name.and_then(|n| envs.into_iter().find(|e| e.name == n));
    let ty = env.as_ref().and_then(|e| type_of(&default_types(), e).cloned());

    let (now_ms, entropy) = clock();
    let mut runtime: Vec<KeyValue> = pass.iter().map(|(k, v)| KeyValue::new(k, v)).collect();
    runtime.extend(dynamic_vars(&entry.request, now_ms, entropy));
    // Dynamic values can be asked for from the request, an `@let`, a file variable (`@claims = {iat: {{ $timestamp }}}`)
    // or a function body: all of them get their value, whichever request ends up using the variable.
    let file_vars = file_variables(&args.text);
    let mut let_texts: Vec<String> = entry.directives.lets.iter().map(|(_, e)| as_template(e)).collect();
    for v in &file_vars {
        match v.key.strip_prefix(FUNCTION_KEY) {
            Some(_) => let_texts.push(as_template(v.value.split_once('=').map_or("", |(_, body)| body))),
            None => let_texts.push(v.value.clone()),
        }
    }
    let refs: Vec<&str> = let_texts.iter().map(String::as_str).collect();
    for (i, name) in dynamic_names_in(&refs).into_iter().enumerate() {
        if let Some(v) = dynamic_value(&name, now_ms, entropy.wrapping_add(0x9E37_79B9 * (i as u64 + 1))) {
            runtime.push(KeyValue::new(&name, &v));
        }
    }

    let file_layer = VarLayer { source: VarSource::new(VarScope::Collection, "file"), vars: file_vars };
    let key = args.dir.clone().unwrap_or_default();
    for (name, expr) in &entry.directives.lets {
        let mut vars = resolve_vars(&env_layers(vec![file_layer.clone()], ty.as_ref(), env.as_ref(), &[], &runtime), &|_, _| None);
        vars.responses = answers_of(&key);
        let rendered = render_template(&as_template(expr), &vars);
        runtime.retain(|r| &r.key != name);
        runtime.push(KeyValue::new(name, &rendered.text));
    }
    (env_layers(vec![file_layer], ty.as_ref(), env.as_ref(), &[], &runtime), ty, env)
}

/// Run the request once, for one pass of its loops.
async fn run_once(entry: &HttpEntry, args: &RunArgs, pass: &[(String, String)]) -> Result<RunResult, String> {
    let mut entry = entry.clone();
    let name = entry.title.clone();

    // A body taken from a file (\`< ./body.json\`), beside the .http file.
    if let (Some(file), Some(dir)) = (entry.body_file.clone(), args.dir.as_deref()) {
        let path = Path::new(dir).join(&file);
        if path.is_file() && path.metadata().map(|m| m.len() <= MAX_BODY_FILE).unwrap_or(false) {
            entry.request.body.text = std::fs::read_to_string(&path).map_err(|e| format!("could not read the body file {file}: {e}"))?;
            if entry.request.body.kind == BodyKind::Empty {
                entry.request.body.kind = BodyKind::Text;
            }
        } else {
            entry.warnings.push(format!("The body file {file} was not found beside the .http file."));
        }
    }

    let env_name = entry.directives.env.clone().or_else(|| args.env.clone());
    let (layers, ty, env) = layers_for(&entry, args, pass, env_name.as_deref());
    let key = args.dir.clone().unwrap_or_default();
    let mut resolved = resolve_vars(&layers, &|_, _| None);
    resolved.responses = answers_of(&key);

    if let Some(when) = &entry.directives.when {
        let holds = evaluate_condition(&when.expr, &resolved).map_err(|e| format!("the condition of {name} is not valid: {e}"))?;
        if holds == when.negate {
            return Ok(RunResult::Skipped { name, reason: format!("{}{}", if when.negate { "@unless " } else { "@if " }, when.expr) });
        }
    }
    // A line with its own \`@if\` that does not hold is not sent.
    for row in &entry.directives.rows {
        let holds = evaluate_condition(&row.condition.expr, &resolved).map_err(|e| format!("the condition of {} is not valid: {e}", row.key))?;
        if holds == row.condition.negate {
            let rows = if row.target == RowTarget::Param { &mut entry.request.params } else { &mut entry.request.headers };
            rows.retain(|r| r.key.trim() != row.key);
        }
    }

    let prepared = prepare(&entry.request, &Inherited::default(), &resolved);
    if !prepared.invalid.is_empty() {
        return Ok(RunResult::Invalid { name, errors: prepared.invalid });
    }
    if !prepared.unresolved.is_empty() {
        return Ok(RunResult::Unresolved { name, names: prepared.unresolved });
    }
    if needs_confirmation(ty.as_ref(), prepared.method) && !args.confirmed {
        return Ok(RunResult::NeedsConfirmation { name, env: env.map(|e| e.name).unwrap_or_default(), method: prepared.method, url: prepared.url });
    }

    let (outcome, attempts) = send_with_retry(&prepared, entry.directives.retry.as_ref(), &args.request_id).await;
    let response = outcome?;
    keep_answer(&key, &name, &response);
    Ok(RunResult::Sent { name, method: prepared.method, url: prepared.url, response, tests: entry.request.tests, warnings: entry.warnings, attempts, sent: SentRequest { headers: prepared.headers, body: prepared.body } })
}

#[arbor_rpc::handler]
async fn http_run(_state: &HirundoState, args: RunArgs) -> Result<RunResult, String> {
    let entries = parse_http_file(&args.text);
    let entry = pick(&entries, args.line).cloned().ok_or("put the caret in a request")?;
    if entry.directives.loops.is_empty() {
        return run_once(&entry, &args, &[]).await;
    }

    // The loops may name a variable of the environment (\`@for id in {{ids}}\`), so they are read with the file's own layers.
    let env_name = entry.directives.env.clone().or_else(|| args.env.clone());
    let (layers, _, _) = layers_for(&entry, &args, &[], env_name.as_deref());
    let vars = resolve_vars(&layers, &|_, _| None);
    let name = entry.title.clone();
    let mut items = Vec::new();
    for pass in passes(&entry, args.dir.as_deref(), &vars)? {
        let label = label_of(&pass);
        match run_once(&entry, &args, &pass).await {
            Ok(result) => items.push(SeriesItem { label, result }),
            Err(e) if e == "cancelled" => return Err(e),
            Err(error) => items.push(SeriesItem { label, result: RunResult::Failed { name: name.clone(), error } }),
        }
    }
    Ok(RunResult::Series { name, items })
}

/// The pipe filters, for completion and hover.
#[arbor_rpc::handler]
fn http_filters(_state: &HirundoState) -> Result<Vec<FilterInfo>, String> {
    Ok(FILTER_CATALOG.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "@host = http://x\n\n### One\nGET {{host}}/a\n\n### Two\nPOST {{host}}/b\n";

    #[test]
    fn the_caret_picks_the_block_that_holds_it_or_the_nearest_above() {
        let entries = parse_http_file(FILE);
        assert_eq!(pick(&entries, 4).unwrap().title, "One");
        assert_eq!(pick(&entries, 5).unwrap().title, "One", "the blank line after a request is still its block");
        assert_eq!(pick(&entries, 8).unwrap().title, "Two");
        assert!(pick(&entries, 1).is_none(), "above the first request there is nothing to run");
    }

    #[test]
    fn no_env_files_means_no_environments() {
        assert!(load_envs(None).is_empty());
        assert!(load_envs(Some("/definitely/not/a/folder")).is_empty());
    }
}
