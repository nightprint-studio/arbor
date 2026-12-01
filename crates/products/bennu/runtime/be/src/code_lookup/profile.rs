//! What the last profiler recording says, asked in words: the bottlenecks (a diagnosis first — what stands out —
//! then the evidence), who uses the CPU, who allocates, lock contention, GC pauses, waits off the CPU, and what got
//! slower than in the recording before.
//!
//! Memory here is **allocation** — what the code creates, which is what makes the GC run — not what the heap still
//! holds: a recording samples allocations, it does not take a heap dump. The list says so.

use bennu_commands::prelude::{FoundItem, Outcome, ProfileFocus, Silent};
use bennu_profile::prelude::{compare, Profile};

use super::{absolute, found};
use crate::profiler::store;

pub(super) fn answer(root: &str, focus: ProfileFocus) -> Outcome {
    let Some(latest) = store::latest(root, None) else {
        return Outcome::Silent(Silent::plain("nessuna registrazione del profiler in questo progetto: registrane una dalla finestra Profiler"));
    };
    let profile = match store::load(root, &latest.id) {
        Ok(p) => p,
        Err(e) => return Outcome::Silent(Silent::plain(format!("la registrazione «{}» non si legge: {e}", latest.label))),
    };
    let of = format!(" — {}", latest.label);
    match focus {
        ProfileFocus::Summary => found(format!("Colli di bottiglia{of}"), summary(root, &profile), "osservazione"),
        ProfileFocus::Cpu => found(format!("CPU per metodo{of}"), cpu(root, &profile, 40), "metodo"),
        ProfileFocus::Memory => found(format!("Allocazioni (non heap trattenuto){of}"), memory(&profile, 30), "allocazione"),
        ProfileFocus::Locks => found(format!("Lock contesi{of}"), locks(&profile), "lock"),
        ProfileFocus::Gc => found(format!("Pause del GC{of}"), gc(&profile), "collector"),
        ProfileFocus::Waits => found(format!("Attese fuori dalla CPU{of}"), waits(&profile), "attesa"),
        ProfileFocus::Regressions => regressions(root, &profile, &latest.id),
    }
}

/// How long the recording lasted, as best known: its own duration, else the samples it took.
fn duration_ms(p: &Profile) -> f64 {
    p.duration_ms.unwrap_or(p.tree.total as f64 * p.ms_per_unit).max(1.0)
}

fn pct(part: f64, whole: f64) -> f64 {
    if whole <= 0.0 { 0.0 } else { part * 100.0 / whole }
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The numbers a diagnosis is drawn from, apart from the recording — so the rules are testable on their own.
#[derive(Debug, Default, Clone)]
pub(super) struct Facts {
    pub duration_ms: f64,
    /// The method with the most self time, and its share of the CPU (%).
    pub top_method: Option<(String, f64)>,
    pub gc_pause_ms: f64,
    pub gc_cause: String,
    pub lock_ms: f64,
    pub top_lock: String,
    /// Waits by kind (`socket`, `file`, …), ms, with the target of the longest.
    pub waits: Vec<(String, f64, String)>,
    /// The type with the most bytes allocated, and its share (%).
    pub top_alloc: Option<(String, f64)>,
}

fn facts(p: &Profile) -> Facts {
    let total = p.tree.total.max(1) as f64;
    let top_method = p.methods.iter().max_by_key(|m| m.self_w).map(|m| (format!("{}.{}", simple(&m.class), m.method), pct(m.self_w as f64, total)));
    let gc_pause_ms = p.gc.iter().map(|g| g.total_pause_ms).sum();
    let gc_cause = p.gc.iter().max_by(|a, b| a.total_pause_ms.total_cmp(&b.total_pause_ms)).map(|g| g.top_cause.clone()).unwrap_or_default();
    let lock_ms = p.locks.iter().map(|l| l.total_ms).sum();
    let top_lock = p.locks.iter().max_by(|a, b| a.total_ms.total_cmp(&b.total_ms)).map(|l| format!("{} in {}", simple(&l.monitor), l.site)).unwrap_or_default();
    let mut waits: Vec<(String, f64, String)> = Vec::new();
    for w in &p.waits {
        match waits.iter_mut().find(|(k, ..)| *k == w.kind) {
            Some(entry) => {
                entry.1 += w.total_ms;
            }
            None => waits.push((w.kind.clone(), w.total_ms, w.target.clone())),
        }
    }
    let bytes: u64 = p.alloc_types.iter().map(|a| a.bytes).sum();
    let top_alloc = p.alloc_types.iter().max_by_key(|a| a.bytes).map(|a| (simple(&a.name).to_string(), pct(a.bytes as f64, bytes as f64)));
    Facts { duration_ms: duration_ms(p), top_method, gc_pause_ms, gc_cause, lock_ms, top_lock, waits, top_alloc }
}

/// What stands out, in words, most serious first. Thresholds are the ones a person would look at twice.
pub(super) fn diagnose(f: &Facts) -> Vec<String> {
    let mut out: Vec<(f64, String)> = Vec::new();
    if let Some((method, share)) = &f.top_method {
        if *share >= 20.0 {
            out.push((*share, format!("{method} da solo usa il {share:.0}% della CPU: è il collo di bottiglia")));
        }
    }
    let gc = pct(f.gc_pause_ms, f.duration_ms);
    if gc >= 5.0 {
        let cause = if f.gc_cause.is_empty() { String::new() } else { format!(" (causa più frequente: {})", f.gc_cause) };
        out.push((gc * 2.0, format!("il GC ferma l’applicazione per il {gc:.1}% del tempo{cause}: troppe allocazioni o heap piccolo")));
    }
    let locks = pct(f.lock_ms, f.duration_ms);
    if locks >= 5.0 {
        out.push((locks * 2.0, format!("{locks:.0}% del tempo perso in attesa di lock — soprattutto {}", f.top_lock)));
    }
    for (kind, ms, target) in &f.waits {
        let share = pct(*ms, f.duration_ms);
        if share >= 10.0 {
            let what = match kind.as_str() {
                "socket" => "in rete (database, servizi)",
                "file" => "su file",
                "park" => "parcheggiato (pool, code)",
                _ => "in attesa",
            };
            out.push((share, format!("{share:.0}% del tempo {what}, soprattutto su {target}")));
        }
    }
    if let Some((ty, share)) = &f.top_alloc {
        if *share >= 30.0 {
            out.push((*share / 2.0, format!("{ty} è il {share:.0}% di tutta la memoria allocata")));
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, s)| s).collect()
}

fn simple(name: &str) -> &str {
    name.rsplit(['.', '/']).next().unwrap_or(name)
}

fn method_item(root: &str, p: &Profile, m: &bennu_profile::prelude::MethodStat) -> FoundItem {
    let total = p.tree.total.max(1) as f64;
    let hot = m.hot_lines.iter().max_by_key(|(_, w)| *w).map(|(l, _)| *l);
    let hot_list: Vec<String> = m.hot_lines.iter().take(3).map(|(l, _)| l.to_string()).collect();
    FoundItem {
        label: format!("{}.{}", simple(&m.class), m.method),
        detail: format!(
            "self {:.1}% · {:.0} ms · totale {:.1}%{}",
            pct(m.self_w as f64, total),
            m.self_w as f64 * p.ms_per_unit,
            pct(m.total_w as f64, total),
            if hot_list.is_empty() { String::new() } else { format!(" · righe calde {}", hot_list.join(", ")) }
        ),
        file: m.file.as_deref().map(|f| absolute(root, f)).unwrap_or_default(),
        line: hot.or(m.decl_line),
    }
}

fn summary(root: &str, p: &Profile) -> Vec<FoundItem> {
    let mut out: Vec<FoundItem> = diagnose(&facts(p)).into_iter().map(|d| FoundItem { label: format!("⚠ {d}"), detail: "diagnosi".into(), file: String::new(), line: None }).collect();
    out.extend(cpu(root, p, 8));
    out.extend(memory(p, 4));
    out
}

fn cpu(root: &str, p: &Profile, limit: usize) -> Vec<FoundItem> {
    let mut methods: Vec<_> = p.methods.iter().collect();
    methods.sort_by(|a, b| b.self_w.cmp(&a.self_w));
    methods.into_iter().take(limit).map(|m| method_item(root, p, m)).collect()
}

fn memory(p: &Profile, limit: usize) -> Vec<FoundItem> {
    let bytes: u64 = p.alloc_types.iter().map(|a| a.bytes).sum::<u64>().max(1);
    let mut types: Vec<_> = p.alloc_types.iter().collect();
    types.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    let mut sites: Vec<_> = p.alloc_sites.iter().collect();
    sites.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    let item = |label: String, a: &bennu_profile::prelude::AllocStat| FoundItem {
        label,
        detail: format!("{} · {} oggetti · {:.1}%", mb(a.bytes), a.count, pct(a.bytes as f64, bytes as f64)),
        file: String::new(),
        line: None,
    };
    types
        .into_iter()
        .take(limit)
        .map(|a| item(format!("tipo {}", simple(&a.name)), a))
        .chain(sites.into_iter().take(limit).map(|a| item(format!("in {}", a.name), a)))
        .collect()
}

fn locks(p: &Profile) -> Vec<FoundItem> {
    let mut rows: Vec<_> = p.locks.iter().collect();
    rows.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    rows.into_iter().map(|l| FoundItem { label: simple(&l.monitor).to_string(), detail: format!("{:.0} ms in {} attese (max {:.0} ms) · {}", l.total_ms, l.count, l.max_ms, l.site), file: String::new(), line: None }).collect()
}

fn gc(p: &Profile) -> Vec<FoundItem> {
    let duration = duration_ms(p);
    p.gc.iter()
        .map(|g| FoundItem {
            label: g.collector.clone(),
            detail: format!("{} pause · {:.0} ms ({:.1}% del tempo) · max {:.0} ms · {}", g.count, g.total_pause_ms, pct(g.total_pause_ms, duration), g.max_pause_ms, g.top_cause),
            file: String::new(),
            line: None,
        })
        .collect()
}

fn waits(p: &Profile) -> Vec<FoundItem> {
    let mut rows: Vec<_> = p.waits.iter().collect();
    rows.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    rows.into_iter().map(|w| FoundItem { label: format!("{} · {}", w.kind, w.target), detail: format!("{:.0} ms in {} attese · {}", w.total_ms, w.count, w.site), file: String::new(), line: None }).collect()
}

/// The methods whose share of the CPU grew since the recording before (of the same language).
fn regressions(root: &str, latest: &Profile, latest_id: &str) -> Outcome {
    let mut metas: Vec<_> = store::list(root).into_iter().filter(|m| m.lang == latest.lang && m.id != latest_id).collect();
    metas.sort_by_key(|m| std::cmp::Reverse(m.created_ms));
    let Some(previous) = metas.first() else {
        return Outcome::Silent(Silent::plain("serve una seconda registrazione per confrontare"));
    };
    let Ok(old) = store::load(root, &previous.id) else { return Outcome::Silent(Silent::plain("la registrazione precedente non si legge")) };
    let items: Vec<FoundItem> = compare(&old, latest, 60)
        .into_iter()
        .filter(|d| d.delta_pp > 0.5)
        .map(|d| FoundItem {
            label: format!("{}.{}", simple(&d.class), d.method),
            detail: format!("+{:.1} punti: {:.1}% → {:.1}% · {:.0} → {:.0} ms", d.delta_pp, d.old_self_pct, d.new_self_pct, d.old_self_ms, d.new_self_ms),
            file: String::new(),
            line: None,
        })
        .collect();
    found(format!("Peggiorati rispetto a «{}»", previous.label), items, "metodo peggiorato")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_out_most_serious_first() {
        let f = Facts {
            duration_ms: 10_000.0,
            top_method: Some(("OrdineService.calcola".into(), 35.0)),
            gc_pause_ms: 1_200.0,
            gc_cause: "Allocation Failure".into(),
            lock_ms: 100.0,
            waits: vec![("socket".into(), 3_000.0, "db:5432".into())],
            top_alloc: Some(("byte[]".into(), 60.0)),
            ..Default::default()
        };
        let d = diagnose(&f);
        assert_eq!(d.len(), 4, "{d:?}");
        assert!(d[0].contains("calcola"), "35% of the CPU first: {d:?}");
        assert!(d.iter().any(|s| s.contains("GC") && s.contains("12.0%")));
        assert!(d.iter().any(|s| s.contains("in rete") && s.contains("db:5432")));
        assert!(!d.iter().any(|s| s.contains("lock")), "1% on locks is not news");
    }

    #[test]
    fn a_quiet_recording_says_nothing() {
        let f = Facts { duration_ms: 10_000.0, top_method: Some(("A.b".into(), 8.0)), ..Default::default() };
        assert!(diagnose(&f).is_empty());
    }
}
