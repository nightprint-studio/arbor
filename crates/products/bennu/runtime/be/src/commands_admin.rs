//! `commands_admin` — what the *Short commands* window shows and changes: the words (Bennu's dictionary, the user's glossary,
//! what corrections taught, what the documentation defines), the rules in sentences, and the templates (Bennu's catalog and
//! the user's own, in the project or in the profile). Every change is a plain file the user could edit by hand; the next
//! command reads it.

use std::path::Path;

use bennu_commands::prelude::{with_entry, Catalog, Entry, RuleLine};
use bennu_core::prelude::BennuState;
use serde::{Deserialize, Serialize};

use crate::commands::{doc_terms, learned_path, user_path};

fn read(path: &Path) -> String {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default()
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// `word = meaning` lines.
fn glossary_lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('=').map(|(w, m)| (w.trim().to_lowercase(), m.trim().to_string())))
        .filter(|(w, m)| !w.is_empty() && !m.is_empty())
        .collect()
}

#[derive(Deserialize)]
pub struct RootArgs {
    pub root: String,
}

#[derive(Serialize)]
pub struct WordRow {
    pub word: String,
    pub meaning: String,
    /// bennu · project · profile · learned · rules · docs
    pub source: String,
}

/// Every word the commands know, and where it comes from.
#[arbor_rpc::handler]
fn bennu_command_words(_ctx: &BennuState, args: RootArgs) -> Result<Vec<WordRow>, String> {
    let mut out = Vec::new();
    let mut push = |source: &str, text: &str| {
        for (w, m) in glossary_lines(text) {
            out.push(WordRow { word: w, meaning: m, source: source.into() });
        }
    };
    if !args.root.is_empty() {
        push("project", &read(&user_path(&args.root, true, "glossary.txt")));
    }
    push("profile", &read(&user_path(&args.root, false, "glossary.txt")));
    push("learned", &read(&learned_path(&args.root)));
    let rules: Vec<String> = [true, false].iter().filter(|p| !**p || !args.root.is_empty()).map(|p| read(&user_path(&args.root, *p, "rules.txt"))).collect();
    push("rules", &bennu_commands::rules::parse(&rules).glossary.join("\n"));
    push("docs", &doc_terms(&args.root).join("\n"));
    for (w, m) in bennu_commands::words::meanings_table() {
        out.push(WordRow { word: w, meaning: m.join(", "), source: "bennu".into() });
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct WordSaveArgs {
    pub root: String,
    /// In the project's glossary (shared through the repository) or the profile's.
    pub project: bool,
    pub word: String,
    pub meaning: String,
}

/// A word of the user's: added, or its meaning replaced.
#[arbor_rpc::handler]
fn bennu_command_word_save(_ctx: &BennuState, args: WordSaveArgs) -> Result<(), String> {
    let word = args.word.trim().to_lowercase();
    let meaning = args.meaning.trim();
    if word.is_empty() || meaning.is_empty() || word.contains(['=', '\n']) || meaning.contains('\n') {
        return Err("una parola e il suo significato, senza «=»".into());
    }
    let path = user_path(&args.root, args.project, "glossary.txt");
    let mut lines: Vec<String> = read(&path).lines().filter(|l| l.split_once('=').map(|(w, _)| w.trim().to_lowercase()) != Some(word.clone())).map(String::from).collect();
    lines.push(format!("{word} = {meaning}"));
    write(&path, &(lines.join("\n") + "\n"))
}

#[derive(Deserialize)]
pub struct WordForgetArgs {
    pub root: String,
    /// project · profile · learned
    pub source: String,
    pub word: String,
}

/// A word of the user's, or one corrections taught, forgotten.
#[arbor_rpc::handler]
fn bennu_command_word_forget(_ctx: &BennuState, args: WordForgetArgs) -> Result<(), String> {
    let path = match args.source.as_str() {
        "project" => user_path(&args.root, true, "glossary.txt"),
        "profile" => user_path(&args.root, false, "glossary.txt"),
        "learned" => learned_path(&args.root),
        other => return Err(format!("«{other}» non si dimentica da qui")),
    };
    let word = args.word.trim().to_lowercase();
    let lines: Vec<String> = read(&path).lines().filter(|l| l.split_once('=').map(|(w, _)| w.trim().to_lowercase()) != Some(word.clone())).map(String::from).collect();
    write(&path, &(lines.join("\n") + "\n"))
}

#[derive(Serialize)]
pub struct RulesView {
    pub project: String,
    pub profile: String,
    /// What each line of both files was read as, the project's first.
    pub lines: Vec<RuleLine>,
}

/// The rules in sentences, as written, and what each line was read as.
#[arbor_rpc::handler]
fn bennu_command_rules(_ctx: &BennuState, args: RootArgs) -> Result<RulesView, String> {
    let project = if args.root.is_empty() { String::new() } else { read(&user_path(&args.root, true, "rules.txt")) };
    let profile = read(&user_path(&args.root, false, "rules.txt"));
    let lines = bennu_commands::rules::parse(&[project.clone(), profile.clone()]).lines;
    Ok(RulesView { project, profile, lines })
}

#[derive(Deserialize)]
pub struct RulesSaveArgs {
    pub root: String,
    pub project: bool,
    pub text: String,
}

/// The rules of the project or of the profile, saved; what each line is read as.
#[arbor_rpc::handler]
fn bennu_command_rules_save(_ctx: &BennuState, args: RulesSaveArgs) -> Result<Vec<RuleLine>, String> {
    write(&user_path(&args.root, args.project, "rules.txt"), &args.text)?;
    Ok(bennu_commands::rules::parse(&[args.text]).lines)
}

#[derive(Deserialize)]
pub struct RuleAddArgs {
    pub root: String,
    /// The project's rules (true) or the profile's.
    pub project: bool,
    /// One sentence: `comunicazione è singolare`, `per messaggi non usare X.search`, `ignora qui`, `prot è protocollo`.
    pub line: String,
}

/// One rule more, from the *Why* («not this one, because…», «this word is…»): added at the end of the file unless the same
/// line is there already, and in use at once. What it was read as.
#[arbor_rpc::handler]
fn bennu_command_rule_add(_ctx: &BennuState, args: RuleAddArgs) -> Result<RuleLine, String> {
    let line = args.line.trim();
    let read_as = bennu_commands::rules::parse(&[line.to_string()]).lines.pop().ok_or("empty rule")?;
    if read_as.kind == "unknown" || read_as.kind == "comment" {
        return Err(format!("«{line}»: {}", read_as.read));
    }
    let path = user_path(&args.root, args.project, "rules.txt");
    let mut text = read(&path);
    if !text.lines().any(|l| l.trim() == line) {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(line);
        text.push('\n');
        write(&path, &text)?;
    }
    crate::commands::use_user_layers(&args.root);
    Ok(read_as)
}

#[derive(Deserialize)]
pub struct ReasonArgs {
    pub root: String,
    /// The call rejected, `Type.method`, and its code as the *Why* showed it.
    pub label: String,
    pub code: String,
    /// The command it answered.
    pub command: String,
    /// The user's reason, in words (`non ho chiesto le archiviate`).
    pub reason: String,
}

/// «Not this one, because …» in the user's words, read: what each word names of the call, and the rule it teaches — when
/// the call is used, not only that it is not — for the user to save with [`bennu_command_rule_add`].
#[arbor_rpc::handler]
fn bennu_command_reason(_ctx: &BennuState, args: ReasonArgs) -> Result<bennu_commands::prelude::ReasonReading, String> {
    if !args.root.is_empty() {
        ensure_scanned(&args.root);
    }
    crate::commands::use_user_layers(&args.root);
    let decls = decls_for(&args.root);
    Ok(bennu_commands::prelude::read_reason(&decls, &args.label, &args.code, &args.command, &args.reason))
}

/// The templates the project's own calls give, the most written first, with their files relative to the project.
#[arbor_rpc::handler]
fn bennu_command_project_templates(_ctx: &BennuState, args: RootArgs) -> Result<Vec<bennu_commands::prelude::ProjectTemplate>, String> {
    if args.root.is_empty() {
        return Ok(Vec::new());
    }
    ensure_scanned(&args.root);
    let decls = decls_for(&args.root);
    let templates = templates_for(&args.root, &decls);
    let prefix = format!("{}/", args.root.trim_end_matches(['/', '\\']));
    let mut out = bennu_commands::prelude::project_templates(&templates);
    for t in out.iter_mut() {
        for f in t.shape.files.iter_mut() {
            if let Some(rel) = f.strip_prefix(&prefix) {
                *f = rel.replace('\\', "/");
            }
        }
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct TemplateRow {
    pub id: String,
    /// The family it is an alternative of (`sort.helper` for `sort.helper.merge`), empty for one of its own.
    pub family: String,
    pub words: Vec<String>,
    pub keys: Vec<(String, String)>,
    pub text: String,
    /// bennu · project · profile — the one in use; `overrides` says whether it replaces one of Bennu's.
    pub source: String,
    pub overrides: bool,
}

/// Every template in use: the user's (project, then profile) over Bennu's.
#[arbor_rpc::handler]
fn bennu_command_templates(_ctx: &BennuState, args: RootArgs) -> Result<Vec<TemplateRow>, String> {
    let project = if args.root.is_empty() { Catalog::default() } else { Catalog::parse(&read(&user_path(&args.root, true, "templates.java"))) };
    let profile = Catalog::parse(&read(&user_path(&args.root, false, "templates.java")));
    let builtin = Catalog::builtin();
    let mut out: Vec<TemplateRow> = Vec::new();
    let row = |e: &Entry, source: &str| {
        let mut keys: Vec<(String, String)> = e.keys.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        keys.sort();
        // a family is a prefix Bennu has several alternatives under (`sort.helper`, `jpa.op`)
        let family = e.id.rsplit_once('.').map(|(f, _)| f.to_string()).filter(|f| builtin.family(f).count() >= 2).unwrap_or_default();
        TemplateRow { id: e.id.clone(), family, words: e.words.clone(), keys, text: e.text.clone(), source: source.into(), overrides: builtin.entries().iter().any(|b| b.id == e.id) }
    };
    for (cat, source) in [(&project, "project"), (&profile, "profile")] {
        for e in cat.entries().iter().filter(|e| !e.id.is_empty() && !e.text.is_empty()) {
            if !out.iter().any(|r| r.id == e.id) {
                out.push(row(e, source));
            }
        }
    }
    for e in builtin.entries() {
        if !out.iter().any(|r| r.id == e.id) {
            out.push(row(e, "bennu"));
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct TemplateSaveArgs {
    pub root: String,
    pub project: bool,
    pub id: String,
    #[serde(default)]
    pub words: Vec<String>,
    #[serde(default)]
    pub keys: Vec<(String, String)>,
    pub text: String,
}

/// A template of the user's: a new one, or one of Bennu's replaced by the user's version.
#[arbor_rpc::handler]
fn bennu_command_template_save(_ctx: &BennuState, args: TemplateSaveArgs) -> Result<(), String> {
    let id = args.id.trim();
    if id.is_empty() || id.contains(char::is_whitespace) || args.text.trim().is_empty() {
        return Err("un template vuole un id senza spazi e del codice".into());
    }
    let path = user_path(&args.root, args.project, "templates.java");
    let entry = Entry { id: id.to_string(), words: args.words.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect(), keys: args.keys.into_iter().collect(), text: args.text.trim_end().to_string() };
    write(&path, &with_entry(&read(&path), id, Some(&entry)))
}

#[derive(Deserialize)]
pub struct TemplateForgetArgs {
    pub root: String,
    pub project: bool,
    pub id: String,
}

/// A template of the user's removed: Bennu's own of that id, if any, is in use again.
#[arbor_rpc::handler]
fn bennu_command_template_forget(_ctx: &BennuState, args: TemplateForgetArgs) -> Result<(), String> {
    let path = user_path(&args.root, args.project, "templates.java");
    write(&path, &with_entry(&read(&path), &args.id, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glossary_lines_skip_comments_and_empty_sides() {
        assert_eq!(glossary_lines("# x\nprot = protocollo\n= nulla\nsosp=SOSP_TEMP\n"), [("prot".to_string(), "protocollo".to_string()), ("sosp".into(), "SOSP_TEMP".into())]);
    }
}

// ---- reasoning: the ranking's tuning, why a command came out as it did, corrections, measurement -------------------

use bennu_commands::prelude::{correction_in, explain_in, learn_from_project, measure, with_tuning, Explanation, Measure, Site, Tuning, BENNU_WEIGHTS, FEATURES};
use bennu_commands::tuning::learn::{agreement, weights_with_project, Example};
use bennu_commands::tuning::Features;

use crate::commands::{decls_for, decls_with_buffer, ensure_scanned, project_tag, templates_for, BeHabits};

fn tuning_file(root: &str, project: bool) -> Option<Tuning> {
    let text = read(&user_path(root, project, "tuning.json"));
    serde_json::from_str(&text).ok()
}

/// What corrections taught in a project: the examples, the weights they give, and whether they are used.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct LearnedWeights {
    pub enabled: bool,
    /// The user's corrections.
    pub examples: Vec<Example>,
    /// What the project's own calls taught (*Learn from the project*), kept only when it measured better.
    #[serde(default)]
    pub project_examples: Vec<Example>,
}

impl LearnedWeights {
    /// The weights both kinds of example give.
    fn weights(&self) -> Features {
        weights_with_project(&self.examples, &self.project_examples)
    }

    fn is_empty(&self) -> bool {
        self.examples.is_empty() && self.project_examples.is_empty()
    }
}

fn learned_weights_path(root: &str) -> std::path::PathBuf {
    user_path(root, false, &format!("learned-weights/{}.json", project_tag(root)))
}

fn learned_weights(root: &str) -> LearnedWeights {
    serde_json::from_str(&read(&learned_weights_path(root))).unwrap_or_default()
}

/// The tuning a command is read with: the project's, else the profile's, else Bennu's; with no weights set and the
/// learned ones switched on, the learned weights.
pub(crate) fn tuning_in_use(root: &str) -> Tuning {
    let mut t = (!root.is_empty()).then(|| tuning_file(root, true)).flatten().or_else(|| tuning_file(root, false)).unwrap_or_default();
    if t.weights.is_none() {
        let l = learned_weights(root);
        if l.enabled && !l.is_empty() {
            t.weights = Some(l.weights().to_vec());
        }
    }
    t
}

#[derive(Serialize)]
pub struct TuningView {
    pub project: Option<Tuning>,
    pub profile: Option<Tuning>,
    /// What commands are read with now.
    pub effective: Tuning,
    pub features: Vec<String>,
    pub bennu_weights: Vec<f32>,
    pub learned_enabled: bool,
    pub learned_examples: usize,
    /// How many examples the project's own calls taught.
    pub project_examples: usize,
    pub learned_weights: Vec<f32>,
    /// How many corrections the learned weights rank right.
    pub learned_agreement: usize,
}

/// The ranking's tuning: as set in the project and in the profile, what is in use, and what corrections taught.
#[arbor_rpc::handler]
fn bennu_command_tuning(_ctx: &BennuState, args: RootArgs) -> Result<TuningView, String> {
    let l = learned_weights(&args.root);
    let w = l.weights();
    Ok(TuningView {
        project: if args.root.is_empty() { None } else { tuning_file(&args.root, true) },
        profile: tuning_file(&args.root, false),
        effective: tuning_in_use(&args.root),
        features: FEATURES.iter().map(|f| f.to_string()).collect(),
        bennu_weights: BENNU_WEIGHTS.to_vec(),
        learned_enabled: l.enabled,
        learned_examples: l.examples.len(),
        project_examples: l.project_examples.len(),
        learned_weights: w.to_vec(),
        learned_agreement: agreement(&w, &l.examples),
    })
}

#[derive(Deserialize)]
pub struct TuningSaveArgs {
    pub root: String,
    pub project: bool,
    /// `None`: the file goes, and the level above (or Bennu's order) is in use again.
    pub tuning: Option<Tuning>,
}

/// The tuning of the project or of the profile saved, or removed.
#[arbor_rpc::handler]
fn bennu_command_tuning_save(_ctx: &BennuState, args: TuningSaveArgs) -> Result<(), String> {
    let path = user_path(&args.root, args.project, "tuning.json");
    match args.tuning {
        Some(t) => write(&path, &serde_json::to_string_pretty(&t).map_err(|e| e.to_string())?),
        None => {
            let _ = std::fs::remove_file(&path);
            Ok(())
        }
    }
}

#[derive(Deserialize)]
pub struct LearnedWeightsArgs {
    pub root: String,
    /// Switch the learned weights on or off.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Forget every correction.
    #[serde(default)]
    pub reset: bool,
}

/// The learned weights switched on or off, or forgotten.
#[arbor_rpc::handler]
fn bennu_command_learned_weights(_ctx: &BennuState, args: LearnedWeightsArgs) -> Result<(), String> {
    let mut l = learned_weights(&args.root);
    if let Some(on) = args.enabled {
        l.enabled = on;
    }
    if args.reset {
        l.examples.clear();
        l.project_examples.clear();
    }
    write(&learned_weights_path(&args.root), &serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?)
}

#[derive(Deserialize)]
pub struct ExplainArgs {
    pub root: String,
    pub file: String,
    pub source: String,
    pub offset: usize,
    pub text: String,
}

/// «Perché?»: the calls a command could be, with their scores and what each criterion adds, and the ones set aside.
#[arbor_rpc::handler]
fn bennu_command_explain(_ctx: &BennuState, args: ExplainArgs) -> Result<Explanation, String> {
    if !args.root.is_empty() {
        ensure_scanned(&args.root);
    }
    crate::commands::use_user_layers(&args.root);
    let offset = args.offset.min(args.source.len());
    let decls = decls_with_buffer(&args.root, &args.file, &args.source);
    let templates = templates_for(&args.root, &decls_for(&args.root));
    let habits = BeHabits::new(&args.root, &args.file, &args.source, offset);
    Ok(with_tuning(tuning_in_use(&args.root), || explain_in(&decls, &templates, &args.source, offset, &args.text, &habits, Site::at(&args.file))))
}

#[derive(Deserialize)]
pub struct PreferArgs {
    pub root: String,
    pub file: String,
    pub source: String,
    pub offset: usize,
    pub text: String,
    /// The call meant (`Type.method`).
    pub label: String,
}

#[derive(Serialize)]
pub struct Preferred {
    /// A rule that would choose it for these words, for the user to save if they want it always.
    pub rule: String,
    pub examples: usize,
    /// How many corrections the learned weights rank right now.
    pub agreement: usize,
}

/// «It was this one»: a correction kept for the learned weights, and the rule that would say it outright.
#[arbor_rpc::handler]
fn bennu_command_prefer(_ctx: &BennuState, args: PreferArgs) -> Result<Preferred, String> {
    let offset = args.offset.min(args.source.len());
    let decls = decls_with_buffer(&args.root, &args.file, &args.source);
    let templates = templates_for(&args.root, &decls_for(&args.root));
    let habits = BeHabits::new(&args.root, &args.file, &args.source, offset);
    let pair = with_tuning(tuning_in_use(&args.root), || correction_in(&decls, &templates, &args.source, offset, &args.text, &habits, Site::at(&args.file), &args.label));
    let mut l = learned_weights(&args.root);
    if let Some((chosen, first)) = pair.filter(|(c, f)| c != f) {
        l.examples.push(Example { command: args.text.clone(), chosen, ranked_first: first });
        l.examples.truncate(500);
        write(&learned_weights_path(&args.root), &serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?)?;
    }
    let content: Vec<String> = bennu_commands::words::tokens(&args.text).into_iter().filter(|w| !bennu_commands::words::is_filler(w) && bennu_commands::words::verb(w).is_none()).take(3).collect();
    let target = args.label.split('.').next().unwrap_or(&args.label).to_string();
    let w = l.weights();
    Ok(Preferred { rule: format!("per {} usa {}", content.join(" "), if content.is_empty() { args.label.clone() } else { target }), examples: l.examples.len(), agreement: agreement(&w, &l.examples) })
}

#[derive(Deserialize)]
pub struct MeasureArgs {
    pub root: String,
    /// A tuning to compare with the one in use (not saved).
    #[serde(default)]
    pub tuning: Option<Tuning>,
}

#[derive(Serialize)]
pub struct Measured {
    pub current: Measure,
    pub candidate: Option<Measure>,
}

/// How well the commands give back the calls the project writes, with the tuning in use and, if given, with another.
#[arbor_rpc::handler]
fn bennu_command_measure(_ctx: &BennuState, args: MeasureArgs) -> Result<Measured, String> {
    if args.root.is_empty() {
        return Err("apri un progetto".into());
    }
    ensure_scanned(&args.root);
    let decls = decls_for(&args.root);
    let templates = templates_for(&args.root, &decls);
    let current = with_tuning(tuning_in_use(&args.root), || measure(&decls, &templates, 300));
    let candidate = args.tuning.map(|t| with_tuning(t, || measure(&decls, &templates, 300)));
    Ok(Measured { current, candidate })
}

#[derive(Serialize)]
pub struct LearnedFromProject {
    /// Examples the project's calls taught.
    pub examples: usize,
    /// On the calls not learned from: the ranking in use, and with the learned weights.
    pub before: Measure,
    pub after: Measure,
    /// Kept: it measured better, and the learned weights are switched on.
    pub adopted: bool,
    /// Why not, when it was not kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

/// *Learn from the project*: the ranking taught by the project's own calls (half of them; the other half judges), kept
/// only when it measures better there. The user's corrections are learned with them and keep counting double.
#[arbor_rpc::handler]
fn bennu_command_learn_from_project(_ctx: &BennuState, args: RootArgs) -> Result<LearnedFromProject, String> {
    if args.root.is_empty() {
        return Err("apri un progetto".into());
    }
    ensure_scanned(&args.root);
    let decls = decls_for(&args.root);
    let templates = templates_for(&args.root, &decls);
    let in_use = tuning_in_use(&args.root);
    let mut l = learned_weights(&args.root);
    // explicit weights (the project's or the profile's) are what the user set: learned ones are never used over them
    let explicit = tuning_file(&args.root, true).or_else(|| tuning_file(&args.root, false)).is_some_and(|t| t.weights.is_some());
    let learned = with_tuning(in_use, || learn_from_project(&decls, &templates, 300, &l.examples));
    let why_not = if explicit {
        Some("i pesi sono impostati a mano: quelli imparati non li sostituiscono".to_string())
    } else if learned.examples.is_empty() {
        Some("nessuna chiamata del progetto da cui imparare".to_string())
    } else if !learned.improves() {
        Some("non migliora sulle chiamate di prova: tengo l’ordine attuale".to_string())
    } else {
        None
    };
    let adopted = why_not.is_none();
    if adopted {
        l.project_examples = learned.examples.clone();
        l.enabled = true;
        write(&learned_weights_path(&args.root), &serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?)?;
    }
    Ok(LearnedFromProject { examples: learned.examples.len(), before: learned.before, after: learned.after, adopted, why_not })
}

#[cfg(test)]
mod timing {
    /// Times the Why on a project (`BENNU_WHY_ROOT`): numbers only.
    #[test]
    #[ignore]
    fn why_timing() {
        let Ok(root) = std::env::var("BENNU_WHY_ROOT") else { return };
        let t = std::time::Instant::now();
        crate::commands::ensure_scanned(&root);
        eprintln!("scan {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let decls = crate::commands::decls_for(&root);
        eprintln!("decls {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let templates = crate::commands::templates_for(&root, &decls);
        eprintln!("templates {:?} ({} shapes)", t.elapsed(), templates.shapes.len());
        let src = "package probe;\npublic class Try {\n    private java.util.List<String> items;\n    void probe() {\n        \n    }\n}\n";
        let offset = src.find("        \n").unwrap() + 8;
        let file = format!("{root}/Try.java");
        let t = std::time::Instant::now();
        let d = crate::commands::decls_with_buffer(&root, &file, src);
        eprintln!("buffer decls {:?}", t.elapsed());
        let habits = crate::commands::BeHabits::new(&root, &file, src, offset);
        let t = std::time::Instant::now();
        let e = bennu_commands::prelude::explain_in(&d, &templates, src, offset, "cerca comunicazione in stato bozza", &habits, bennu_commands::prelude::Site::at(&file));
        eprintln!("explain {:?}: {} candidates, {} set aside", t.elapsed(), e.candidates.len(), e.rejected.len());
    }
}

// ---- the debugger of one method ------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct InspectArgs {
    pub root: String,
    /// `Type.method`, or `method`.
    pub name: String,
}

#[derive(Serialize)]
pub struct InspectView {
    #[serde(flatten)]
    pub inspection: bennu_commands::prelude::Inspection,
    /// How often the project calls it (in every file).
    pub calls: u32,
    /// The share of its answers the user kept, once enough were seen.
    pub kept: Option<f32>,
}

/// Everything Bennu reads about a method and makes of it, with the commands that should give it back tried now.
#[arbor_rpc::handler]
fn bennu_command_inspect(_ctx: &BennuState, args: InspectArgs) -> Result<Option<InspectView>, String> {
    if !args.root.is_empty() {
        ensure_scanned(&args.root);
    }
    let decls = decls_for(&args.root);
    let templates = templates_for(&args.root, &decls);
    let rules: Vec<String> = [true, false].iter().filter(|p| !**p || !args.root.is_empty()).map(|p| read(&user_path(&args.root, *p, "rules.txt"))).collect();
    let Some(inspection) = with_tuning(tuning_in_use(&args.root), || bennu_commands::prelude::inspect(&decls, &templates, &args.name, &rules)) else { return Ok(None) };
    use bennu_commands::prelude::Habits;
    let habits = BeHabits::new(&args.root, "", "", 0);
    let calls = habits.calls(&inspection.receiver, &inspection.method).1;
    let kept = habits.useful(&format!("{}.{}", inspection.receiver, inspection.method));
    Ok(Some(InspectView { inspection, calls, kept }))
}
