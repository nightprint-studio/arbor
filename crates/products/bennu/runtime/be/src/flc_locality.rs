//! How much a sighting near the caret counts, against one anywhere else in the project.
//!
//! The project layers count every file the same, so a habit of the class being written weighs no more than one of a module
//! nobody touches, and what was typed five minutes ago counts only once the file is saved and read again. Code is local:
//! the file being written and its package repeat themselves far more than the project does ("cache" language models over
//! code rest on exactly this). A layer that honours locality adds, on top of its project-wide count:
//!
//! * [`file_weight`] for every sighting in the **live buffer** of the file being written, saved or not;
//! * [`dir_weight`] for every sighting in another file of the **same directory** (the Java package).
//!
//! The weights were chosen on the replay (`flc_quality`, written in order, four projects): together with the evidence bound and
//! the per-line refusals, the shown suggestions went from 58-83% right to 81-93% at the editor's default threshold. Process-wide so
//! the harness can switch them off and compare on one build.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

static FILE_CENTI: AtomicU32 = AtomicU32::new(300);
static DIR_CENTI: AtomicU32 = AtomicU32::new(100);

#[cfg(test)]
pub(crate) fn set_weights(file: f32, dir: f32) {
    FILE_CENTI.store((file.max(0.0) * 100.0).round() as u32, Ordering::Relaxed);
    DIR_CENTI.store((dir.max(0.0) * 100.0).round() as u32, Ordering::Relaxed);
}

/// What one sighting in the buffer being written adds.
pub(crate) fn file_weight() -> f32 {
    FILE_CENTI.load(Ordering::Relaxed) as f32 / 100.0
}

/// What one sighting in a sibling file adds, on top of the one it already counts for in the project.
pub(crate) fn dir_weight() -> f32 {
    DIR_CENTI.load(Ordering::Relaxed) as f32 / 100.0
}

/// Whether `other` lives in the same directory as `file`, and is not `file` itself.
pub(crate) fn sibling(file: &str, other: &str) -> bool {
    other != file && Path::new(file).parent().is_some_and(|d| Path::new(other).parent() == Some(d))
}

/// The buffer without the line the caret is on: what was written around it, but not the start being completed, which
/// would otherwise "continue itself".
pub(crate) fn without_caret_line(source: &str, offset: usize) -> String {
    let start = source[..offset].rfind('\n').map_or(0, |p| p + 1);
    let end = source[offset..].find('\n').map_or(source.len(), |p| offset + p);
    format!("{}{}", &source[..start], &source[end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sibling_is_another_file_of_the_same_directory() {
        assert!(sibling("/p/a/X.java", "/p/a/Y.java"));
        assert!(!sibling("/p/a/X.java", "/p/a/X.java"));
        assert!(!sibling("/p/a/X.java", "/p/b/Y.java"));
    }

    #[test]
    fn the_caret_line_is_left_out() {
        let src = "one\ntwo|x\nthree";
        let at = src.find('|').unwrap();
        assert_eq!(without_caret_line(src, at), "one\n\nthree");
    }
}
