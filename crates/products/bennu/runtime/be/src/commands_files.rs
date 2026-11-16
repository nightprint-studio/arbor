//! The project's text files the short commands read beside the code — label files, documentation — kept with their
//! modification times, so an edit is read at the next command and not at the next start. A file added later is found when
//! the folders are walked again, at most every few minutes.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// How long a list of files is trusted before the folders are walked again for new ones.
const REWALK: Duration = Duration::from_secs(300);

pub(crate) struct Watched {
    files: Vec<(PathBuf, Option<SystemTime>)>,
    walked: Instant,
    /// Bumped every time the files are read again: what was built from them is older than this.
    pub(crate) version: u64,
}

fn modified(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl Watched {
    pub(crate) fn new(files: Vec<PathBuf>, version: u64) -> Self {
        Watched { files: files.into_iter().map(|p| (modified(&p), p)).map(|(m, p)| (p, m)).collect(), walked: Instant::now(), version }
    }

    /// Whether a file changed or went away, or the list is old enough to look for new ones.
    pub(crate) fn stale(&self) -> bool {
        self.walked.elapsed() > REWALK || self.files.iter().any(|(p, m)| modified(p) != *m)
    }

    pub(crate) fn texts(&self) -> Vec<String> {
        self.files.iter().filter_map(|(p, _)| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).to_string()).collect()
    }
}

/// The `Watched` for `key`, walked again with `walk` when it is missing or stale; whether it was.
pub(crate) fn refresh(slot: &mut Option<Watched>, walk: impl FnOnce() -> Vec<PathBuf>) -> bool {
    if slot.as_ref().is_some_and(|w| !w.stale()) {
        return false;
    }
    let version = slot.as_ref().map_or(1, |w| w.version + 1);
    *slot = Some(Watched::new(walk(), version));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_makes_the_files_stale() {
        let dir = std::env::temp_dir().join(format!("bennu-watched-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("messages.properties");
        std::fs::write(&f, "a=b").unwrap();
        let mut slot = None;
        assert!(refresh(&mut slot, || vec![f.clone()]));
        assert!(!refresh(&mut slot, || vec![f.clone()]));
        assert_eq!(slot.as_ref().unwrap().texts(), ["a=b"]);
        // a later modification time, as an editor's save gives
        let later = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(later).unwrap();
        assert!(refresh(&mut slot, || vec![f.clone()]));
        assert_eq!(slot.as_ref().unwrap().version, 2);
        std::fs::remove_dir_all(&dir).ok();
    }
}
