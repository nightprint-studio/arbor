//! What the user turned down, **line by line**: a suggestion refused again and again is not offered again.
//!
//! `bennu-learn` keeps rates per kind of suggestion and per call site, which is too coarse to stop the one wrong line a layer keeps
//! drawing — its counters say "habits are useful 60% of the time", not "this habit, here, never". This table is the fine-grained
//! half: `(origin, text)` → how often it was taken and how often refused, and a row refused [`threshold`] times more than
//! it was taken is left out. A row that was taken even once comes back as soon as the refusals no longer outnumber it.
//!
//! Fed by the editor's settled events, the same ones `bennu-learn` counts (`learn::bennu_learn_settled`), so it runs only while
//! *Learn from corrections* is on; switching that off or *Forget* empties it, on disk too. Kept beside the learner's counters
//! (`rejections.json`, written with them) as **hashes** of the lines, never their text: what is on disk says "this origin, a line
//! with this hash, taken n times, refused m times" and no code. The quality harness feeds it from the replay (a ghost that was not
//! what was written is a refusal).
//!
//! The replay (`flc_quality`, written in order) measured it on four projects: wrong ghosts down by about a fifth at the same
//! characters saved.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde::{Deserialize, Serialize};

/// Refusals, beyond the times it was taken, after which a row is left out; 0 = never left out.
static THRESHOLD: AtomicU32 = AtomicU32::new(2);
/// Rows kept; past this, a line not seen before is not tracked.
const MAX_ROWS: usize = 20_000;
const FILE: &str = "rejections.json";
const VERSION: u32 = 1;

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
struct Row {
    taken: f32,
    refused: f32,
}

#[derive(Default)]
struct Held {
    rows: HashMap<(String, u64), Row>,
    dirty: bool,
}

#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    rows: Vec<(String, u64, Row)>,
}

fn lock() -> MutexGuard<'static, Held> {
    static HELD: OnceLock<Mutex<Held>> = OnceLock::new();
    HELD.get_or_init(Mutex::default).lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(test)]
pub(crate) fn set_threshold(refusals: u32) {
    THRESHOLD.store(refusals, Ordering::Relaxed);
}

pub(crate) fn threshold() -> u32 {
    THRESHOLD.load(Ordering::Relaxed)
}

/// FNV-1a over the line without its outer blanks: stable from one build to the next, unlike the standard hasher, so a saved
/// table still matches after an update. The same line drawn with other trailing blanks is the same row.
fn line_hash(text: &str) -> u64 {
    text.trim().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn key(origin: &str, text: &str) -> (String, u64) {
    (origin.to_string(), line_hash(text))
}

/// What became of a suggestion: taken (kept, or its start kept) or refused.
pub(crate) fn record(origin: &str, text: &str, taken: bool) {
    if threshold() == 0 {
        return;
    }
    let mut h = lock();
    let k = key(origin, text);
    if h.rows.len() >= MAX_ROWS && !h.rows.contains_key(&k) {
        return;
    }
    let row = h.rows.entry(k).or_default();
    if taken {
        row.taken += 1.0;
    } else {
        row.refused += 1.0;
    }
    h.dirty = true;
}

/// Whether this line has been refused often enough, against the times it was taken, to stay out.
pub(crate) fn turned_down(origin: &str, text: &str) -> bool {
    let n = threshold();
    n > 0 && lock().rows.get(&key(origin, text)).is_some_and(|r| r.refused - r.taken >= n as f32)
}

/// Forgets every row, in memory and in `dir`.
pub(crate) fn clear(dir: &Path) {
    *lock() = Held::default();
    let _ = std::fs::remove_file(dir.join(FILE));
}

/// Puts back what `dir` holds. A file written by another version, or unreadable, is ignored: the table starts empty.
pub(crate) fn load(dir: &Path) {
    let Some(disk) = std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice::<OnDisk>(&b).ok()) else { return };
    if disk.version != VERSION {
        return;
    }
    let mut h = lock();
    h.rows = disk.rows.into_iter().map(|(origin, hash, row)| ((origin, hash), row)).collect();
    h.dirty = false;
}

/// Writes the table to `dir` when it changed since the last write (temp file, then rename).
pub(crate) fn save(dir: &Path) -> std::io::Result<()> {
    let mut h = lock();
    if !h.dirty {
        return Ok(());
    }
    let disk = OnDisk { version: VERSION, rows: h.rows.iter().map(|((o, hash), r)| (o.clone(), *hash, *r)).collect() };
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(&disk).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, dir.join(FILE))?;
    h.dirty = false;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_enough_times_it_stays_out_and_a_taking_brings_it_back() {
        let dir = std::env::temp_dir().join(format!("arbor-rejections-{}", std::process::id()));
        set_threshold(2);
        clear(&dir);
        record("habit", "x.foo();", false);
        assert!(!turned_down("habit", "x.foo();"));
        record("habit", "x.foo(); ", false);
        assert!(turned_down("habit", "x.foo();"));
        assert!(!turned_down("model", "x.foo();"), "another origin is another row");
        record("habit", "x.foo();", true);
        assert!(!turned_down("habit", "x.foo();"));
        // what is saved comes back, as hashes: no line of code in the file
        record("habit", "y.bar();", false);
        record("habit", "y.bar();", false);
        save(&dir).unwrap();
        assert!(!std::fs::read_to_string(dir.join(FILE)).unwrap().contains("bar"));
        *lock() = Held::default();
        load(&dir);
        assert!(turned_down("habit", "y.bar();"));
        clear(&dir);
        assert!(!dir.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
