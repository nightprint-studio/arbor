//! The next step of a call chain written one step per line, on the empty line under it.
//!
//! Builders, streams and reactive pipelines are the most repetitive code a project has: after `.filter(…)` this project writes
//! `.map(…)` most of the time, after `.flatMap(…)` it writes `.switchIfEmpty(…)`. The replay of chain steps on four application
//! projects (`bennu-flc/quality_runs/2026-11-14/m11_templates2.txt`) put the next operator right on the first guess 27-44% of the
//! time from the one or two before it, and the whole next line 7-18% — at a position where no other layer answers.
//!
//! For every chain of the project (a line, then lines that start with `.`), each step line is counted after the operators before
//! it: the last two, and the last one as the fallback. On an empty line under such a chain the step most often written there is
//! drawn whole when it holds the majority; when the steps disagree but most of them call the same operator, only that operator
//! is drawn (`.map(`) and the arguments are left to the user. Confidence: the share, discounted for how little was seen
//! (`bennu_flc::evidence`). In memory only, rebuilt from the files at every scan, like the other counting layers.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// Sightings a context needs before it says anything.
const MIN_SIGHTINGS: u32 = 2;
/// The share a whole step line, and an operator alone, must hold to be drawn (× 100); see [`set_shares`].
static STEP_SHARE: AtomicU32 = AtomicU32::new(50);
static OP_SHARE: AtomicU32 = AtomicU32::new(50);

#[cfg(test)]
pub(crate) fn set_shares(step: f32, op: f32) {
    STEP_SHARE.store((step * 100.0).round() as u32, Ordering::Relaxed);
    OP_SHARE.store((op * 100.0).round() as u32, Ordering::Relaxed);
}

fn share_needed(of: &AtomicU32) -> f32 {
    of.load(Ordering::Relaxed) as f32 / 100.0
}
/// A step line longer than this is not counted: it is data, or generated.
const MAX_STEP: usize = 160;
/// Rows kept; past this the next file is not counted.
const MAX_ENTRIES: usize = 200_000;

pub(crate) struct Step {
    pub text: String,
    pub confidence: f32,
}

#[derive(Default)]
struct Held {
    /// Context (`a>b` for the last two operators, `b` for the last one) → step line → count.
    table: HashMap<String, HashMap<String, u32>>,
    /// What each file contributed, to take it back out.
    by_file: HashMap<String, Vec<(String, String)>>,
    entries: usize,
}

fn lock() -> MutexGuard<'static, Held> {
    static HELD: OnceLock<Mutex<Held>> = OnceLock::new();
    HELD.get_or_init(Mutex::default).lock().unwrap_or_else(|p| p.into_inner())
}

/// The operators called along `chain`, outside any parentheses: `repo.find(a.b()).map(x)` → `find`, `map`.
fn operators(chain: &str) -> Vec<String> {
    let toks = crate::flc_ngram::tokens(chain);
    let mut depth = 0i32;
    let mut out = Vec::new();
    for i in 0..toks.len() {
        match toks[i] {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            "." if depth == 0 => {
                if let (Some(name), Some(&"(")) = (toks.get(i + 1), toks.get(i + 2)) {
                    if name.as_bytes()[0].is_ascii_alphabetic() {
                        out.push(name.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The context keys of a position, longest first.
fn keys(ops: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(last) = ops.last() {
        let before = if ops.len() >= 2 { ops[ops.len() - 2].as_str() } else { "^" };
        out.push(format!("{before}>{last}"));
        out.push(last.clone());
    }
    out
}

/// Whether a trimmed line is a step of a chain: it starts with `.name(`.
fn is_step(t: &str) -> bool {
    t.starts_with('.') && t[1..].starts_with(|c: char| c.is_ascii_alphabetic()) && t.contains('(')
}

/// Every (context, step line) of `source`: each step line after the operators of the lines above it in its chain.
fn scan(source: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !is_step(line) || line.len() > MAX_STEP || i == 0 {
            continue;
        }
        // the chain above: the step lines right above, and the line that starts it
        let mut top = i;
        while top > 0 && is_step(lines[top - 1]) {
            top -= 1;
        }
        if top == 0 || lines[top - 1].is_empty() {
            continue;
        }
        let ops = operators(&lines[top - 1..i].concat());
        for key in keys(&ops) {
            out.push((key, line.to_string()));
        }
    }
    out
}

pub(crate) fn add_file(file: &str, source: &str) {
    let pairs = scan(source);
    let mut h = lock();
    remove_locked(&mut h, file);
    let mut mine = Vec::new();
    for (key, step) in pairs {
        if h.entries >= MAX_ENTRIES {
            break;
        }
        *h.table.entry(key.clone()).or_default().entry(step.clone()).or_default() += 1;
        h.entries += 1;
        mine.push((key, step));
    }
    h.by_file.insert(file.to_string(), mine);
}

fn remove_locked(h: &mut Held, file: &str) {
    for (key, step) in h.by_file.remove(file).unwrap_or_default() {
        if let Some(row) = h.table.get_mut(&key) {
            if let Some(n) = row.get_mut(&step) {
                *n -= 1;
                if *n == 0 {
                    row.remove(&step);
                }
            }
            if row.is_empty() {
                h.table.remove(&key);
            }
        }
        h.entries = h.entries.saturating_sub(1);
    }
}

pub(crate) fn remove_file(file: &str) {
    remove_locked(&mut lock(), file);
}

/// Forgets everything counted, for *Forget what Bennu learned*.
pub(crate) fn clear() {
    *lock() = Held::default();
}

pub(crate) fn sizes() -> crate::flc_memory::Sizes {
    use crate::flc_memory::{text, two_level, Sizes};
    let h = lock();
    let mut s = Sizes::default();
    for (k, v) in &h.by_file {
        s.add_file(k, v.iter().map(|(a, b)| text(a) + text(b)).sum());
    }
    s.shared = two_level(&h.table, |k| text(k));
    s.shared_entries = h.entries;
    s
}

/// The step to draw on the empty line at `offset`, when the line above ends a step of a chain.
pub(crate) fn suggest(source: &str, offset: usize) -> Option<Step> {
    let line_start = source[..offset].rfind('\n').map_or(0, |p| p + 1);
    if !source[line_start..offset].trim().is_empty() {
        return None;
    }
    let above: Vec<&str> = source[..line_start].lines().map(str::trim).collect();
    let mut top = above.len();
    while top > 0 && is_step(above[top - 1]) {
        top -= 1;
    }
    // at least one line of the chain above: its start, or a step under it
    if top == 0 || top == above.len() && above.last().is_none_or(|l| !l.ends_with(')')) {
        return None;
    }
    let ops = operators(&above[top - 1..].concat());
    let h = lock();
    for key in keys(&ops) {
        let Some(row) = h.table.get(&key) else { continue };
        let total: u32 = row.values().sum();
        if total < MIN_SIGHTINGS {
            continue;
        }
        let (step, count) = row.iter().max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))?;
        let share = *count as f32 / total as f32;
        if share >= share_needed(&STEP_SHARE) {
            return Some(Step { text: step.clone(), confidence: bennu_flc::prelude::confidence(share, *count) });
        }
        // the lines disagree: the operator most of them call, without its arguments
        let mut by_op: HashMap<String, u32> = HashMap::new();
        for (s, n) in row {
            if let Some(op) = operators(&format!("x{s}")).first() {
                *by_op.entry(op.clone()).or_default() += n;
            }
        }
        let (op, n) = by_op.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))?;
        let share = n as f32 / total as f32;
        return (share >= share_needed(&OP_SHARE)).then(|| Step { text: format!(".{op}("), confidence: bennu_flc::prelude::confidence(share, n) });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is process-wide, so the tests that fill it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn chain(steps: &[&str]) -> String {
        format!("class A {{\n    Result f() {{\n        return source.items()\n{}\n    }}\n}}\n", steps.iter().map(|s| format!("                {s}")).collect::<Vec<_>>().join("\n"))
    }

    #[test]
    fn the_operators_of_a_chain_are_read_outside_the_parentheses() {
        assert_eq!(operators("repo.find(a.b()).map(x -> x.y()).toList()"), vec!["find", "map", "toList"]);
    }

    #[test]
    fn the_step_written_most_after_the_same_operators_is_drawn_whole() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        clear();
        for i in 0..3 {
            add_file(&format!("/c/F{i}.java"), &chain(&[".filter(Item::isActive)", ".map(Item::name)"]));
        }
        let src = "class B {\n    void g() {\n        var x = source.items()\n                .filter(Item::isActive)\n                ";
        let got = suggest(src, src.len()).expect("seen three times");
        assert_eq!(got.text, ".map(Item::name)");
        clear();
    }

    #[test]
    fn when_the_lines_disagree_the_common_operator_alone_is_drawn() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        clear();
        for (i, last) in [".map(Item::name)", ".map(Item::code)", ".map(Item::id)"].iter().enumerate() {
            add_file(&format!("/c/G{i}.java"), &chain(&[".filter(Item::isActive)", last]));
        }
        let src = "class B {\n    void g() {\n        var x = source.items()\n                .filter(Item::isActive)\n                ";
        assert_eq!(suggest(src, src.len()).expect("one operator, three arguments").text, ".map(");
        remove_file("/c/G0.java");
        remove_file("/c/G1.java");
        remove_file("/c/G2.java");
        assert!(suggest(src, src.len()).is_none(), "forgotten with its files");
        clear();
    }
}
