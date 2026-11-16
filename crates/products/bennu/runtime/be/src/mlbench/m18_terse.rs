//! **M18 — less said, and Bennu as the app runs it.** The calls of M16, asked with fewer words each time:
//!
//! 1. *full* — verb, service, field names, values (M16's command);
//! 2. *no verb* — `ordini stato bozza`;
//! 3. *entity* — what the call gives back instead of the service, in the number it gives it (`ordini` for a list, `ordine`
//!    for one), the field names and the values; and the same with the *wrong number*, to see whether the number decides;
//! 4. *values* — the values only (`bozza scaduta`).
//!
//! Each in two modes: **bare** (M16's: the sources only, no habits) and **app** — the project's index open (its jars'
//! types, factories, enums), the habits counted from the other files, the labels, the docs and the user's rules — as the
//! editor answers. Numbers only, unless `BENNU_MLB_SHOW` (public projects): then a sample of what came back.
//!
//! `BENNU_MLB_PROJECTS=a:b:c cargo test --release -p bennu-be m18_terse -- --ignored --nocapture`

use std::path::Path;

use bennu_commands::prelude::{answer_in, Decls, Habits, NoHabits, Outcome, Site, Templates};

use super::common::*;
use super::m16_compare::{class_of, command_for, norm, scan, shape, Rng, Target, Val};

const LEVELS: [&str; 5] = ["full", "no verb", "entity", "entity, wrong number", "values"];

/// The command for `t` at `level` (see the module docs); `None` when the level has nothing to say for it.
fn command_at(t: &Target, level: usize, rng: &mut Rng) -> Option<String> {
    let full = command_for(t, true, rng);
    match level {
        0 => Some(full),
        1 => Some(full.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")),
        2 | 3 => {
            let plural = bennu_commands::prelude::returns_many(&t.ret)?;
            let plural = if level == 3 { !plural } else { plural };
            let element = t.ret.rsplit('<').next().unwrap_or(&t.ret).trim_end_matches(['>', ']', '[']).trim();
            let subject = bennu_commands::decl::subject_of(element);
            // the word a person says for the thing: the one the service's name shares with it (`comunicazioni` of a
            // `ComunicazioniService` giving `VwComunicazioneFull`), else the thing's first word
            let service = bennu_commands::decl::subject_of(&t.receiver_type);
            let noun = subject
                .iter()
                .find(|w| service.iter().any(|s| bennu_commands::words::names(s, w)))
                .or_else(|| subject.iter().find(|w| w.chars().count() > 3))?;
            let noun = if plural { bennu_commands::words::plural_of(noun) } else { noun.clone() };
            let mut out = vec![noun];
            out.extend(said_values(t, true));
            Some(out.join(" "))
        }
        _ => {
            let v = said_values(t, false);
            (!v.is_empty()).then(|| v.join(" "))
        }
    }
}

/// What the values say, with their fields' names or without.
fn said_values(t: &Target, named: bool) -> Vec<String> {
    let mut out = Vec::new();
    for v in &t.values {
        match v {
            Val::Const { name, value } => {
                if named {
                    out.extend(name.iter().cloned());
                }
                out.push(value.clone());
            }
            Val::Str { name, text } => {
                if named {
                    out.extend(name.iter().cloned());
                }
                out.push(text.clone());
            }
            Val::Flag { name, on } => {
                if !on {
                    out.push("non".into());
                }
                out.extend(name.iter().cloned());
            }
        }
    }
    out
}

#[derive(Default, Clone)]
struct Counts {
    /// right · asked · silent · wrong
    by: [usize; 4],
    /// Why it said nothing, reduced to the engine's words without names or values: kind → count.
    silent_why: std::collections::BTreeMap<String, usize>,
    /// With the wrong number: how often the answer was the same call as with the right one.
    same_as_right_number: usize,
}

impl Counts {
    fn n(&self) -> usize {
        self.by.iter().sum()
    }
    fn print(&self, label: &str) {
        let n = self.n().max(1) as f32;
        let p = |x: usize| 100.0 * x as f32 / n;
        eprintln!("  {label:<22} n {:>4}  right {:5.1}%  asked {:5.1}%  silent {:5.1}%  WRONG {:5.1}%", self.n(), p(self.by[0]), p(self.by[1]), p(self.by[2]), p(self.by[3]));
    }
}

/// [mode][level]
type Table = [[Counts; 5]; 2];

fn evaluate(root: &str, show: bool, app: bool, table: &mut Table) {
    let (decls, targets, _, sources) = scan(root);
    let templates = Templates::from_sources(&decls, sources.iter().map(|(a, b)| (a.as_str(), b.as_str())));
    // the app's own view of the project: index open, the commands' store filled, the user's files read
    let app_side: Option<(std::sync::Arc<Decls>, std::sync::Arc<Templates>)> = app.then(|| {
        open_and_wait(Path::new(root));
        crate::commands::ensure_scanned(root);
        crate::commands::use_user_layers(root);
        let d = crate::commands::decls_for(root);
        let t = crate::commands::templates_for(root, &d);
        (d, t)
    });
    let cap = env_num("BENNU_MLB_N", 1500);
    let targets: Vec<&Target> = targets.iter().filter(|t| t.domain).collect();
    let stride = (targets.len() / cap.max(1)).max(1);
    let mut shown = 0usize;
    for t in targets.iter().step_by(stride).take(cap) {
        let (path, src) = (&sources[t.file].0, &sources[t.file].1);
        let without = format!("{}{}", &src[..t.start], &src[t.end..]);
        let want = shape(&t.call);
        for mode in 0..if app { 2 } else { 1 } {
            let mut rng = Rng(18);
            let mut right_number: Option<String> = None;
            for level in 0..LEVELS.len() {
                let Some(command) = command_at(t, level, &mut rng) else { continue };
                let got = if mode == 0 {
                    answer_in(&decls, &templates, &without, t.start, &command, &[], &NoHabits, Site::held_out(path))
                } else {
                    let (d, tm) = app_side.as_ref().expect("app mode");
                    let habits = crate::commands::BeHabits::without(root, path, &without, t.start, Some(path));
                    answer_in(d, tm, &without, t.start, &command, &[], &habits as &dyn Habits, Site::held_out(path))
                }
                .map(|r| r.outcome);
                let class = class_of(&got, &want);
                let code = match &got {
                    Some(Outcome::Code(c)) if c.asks.is_empty() => Some(norm(&bennu_commands::prelude::fill(&c.template, &c.asks, &[]))),
                    _ => None,
                };
                if level == 2 {
                    right_number = code.clone();
                }
                let cell = &mut table[mode][level];
                cell.by[class] += 1;
                if let Some(Outcome::Silent(sl)) = &got {
                    // the words outside «…», the names and values inside left out
                    let kind: String = sl.why.split('«').map(|p| p.split_once('»').map_or(p, |(_, rest)| rest)).collect::<Vec<_>>().join("…");
                    // and every name of the code outside «…» too (`Type.method`, `CONSTANT`): numbers only, never the project's names
                    let kind: String = kind
                        .split(' ')
                        .map(|w| if w.chars().any(|c| c.is_ascii_uppercase() || c == '_' || c == '.') && w.chars().any(char::is_alphabetic) { "X" } else { w })
                        .collect::<Vec<_>>()
                        .join(" ");
                    *cell.silent_why.entry(kind.chars().take(70).collect()).or_default() += 1;
                }
                if level == 3 && code.is_some() && code == right_number {
                    cell.same_as_right_number += 1;
                }
                if show && shown < 60 && (class != 0 || level >= 2) {
                    shown += 1;
                    let what = ["RIGHT", "ASKED", "SILENT", "WRONG"][class];
                    let got = match &got {
                        Some(Outcome::Code(c)) => bennu_commands::prelude::fill(&c.template, &c.asks, &[]),
                        Some(Outcome::Silent(s)) => format!("silent: {}", s.why),
                        _ => "nothing".into(),
                    };
                    eprintln!("[{}·{}] {what} «{command}»\n   want {}\n   got  {got}", ["bare", "app"][mode], LEVELS[level], norm(&t.call));
                }
            }
        }
    }
}

#[test]
#[ignore = "needs projects: see the module docs"]
fn m18_terse() {
    let Some(projects) = env("BENNU_MLB_PROJECTS") else {
        eprintln!("BENNU_MLB_PROJECTS not set: skipping");
        return;
    };
    let show = env("BENNU_MLB_SHOW").is_some();
    let app = env("BENNU_MLB_BARE_ONLY").is_none();
    let mut table: Table = Default::default();
    for root in projects.split(':').filter(|r| !r.is_empty()) {
        evaluate(root, show, app, &mut table);
    }
    for (mode, rows) in table.iter().enumerate().take(if app { 2 } else { 1 }) {
        eprintln!("\n== {} (calls the project makes, in the domain)", ["BARE: sources only, no habits", "APP: index, habits, labels, rules"][mode]);
        for (level, c) in rows.iter().enumerate() {
            c.print(LEVELS[level]);
        }
        for level in [2, 4] {
            let mut why: Vec<(&String, &usize)> = rows[level].silent_why.iter().collect();
            why.sort_by(|a, b| b.1.cmp(a.1));
            eprintln!("  silent at «{}», by why:", LEVELS[level]);
            for (w, n) in why.into_iter().take(6) {
                eprintln!("    {n:>4}  {w}");
            }
        }
        let wrong = &rows[3];
        eprintln!("  number decides: with the wrong number the same call came back {} times of {}", wrong.same_as_right_number, wrong.n());
    }
}
