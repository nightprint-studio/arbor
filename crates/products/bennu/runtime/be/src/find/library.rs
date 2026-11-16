//! The **classes** of a dependency jar, as text a search can read.
//!
//! A jar's bytecode is most of what it holds and none of it is text, so the resource half of the
//! dependency scan ([`super::scan_jars`]) skips it. The classes still have a text form a person can
//! read, and it is the one go-to opens: the jar's `-sources.jar` when one is on disk, else the
//! signatures-only stub decompiled from the `.class`. This module searches exactly that text.
//!
//! A class with a match is written to the same `decompiled/` view cache go-to writes to, and the hit
//! names that file — so a click opens the tab go-to would have opened, read-only and with library
//! navigation (find usages, go to implementation) working from it. A class without a match is read,
//! searched and dropped: nothing is written and nothing stays in memory, the resolver's caches
//! included (the stub is rendered from the bytes, see `bennu_intel::prelude::class_stub`).

use std::path::Path;

use super::{line_hits, BatchSink, Matcher};

/// Cap on the classes (or source files) read from any ONE jar. A real artifact is far under it; a
/// shaded jar carrying half of Maven Central is not, and must not turn a search into minutes.
const MAX_CLASSES_PER_JAR: usize = 20_000;

/// Search the classes of `jar`: its `-sources.jar` when on disk, else its decompiled stubs.
pub(super) fn scan_classes(jar: &Path, matcher: &Matcher, sink: &mut BatchSink) {
    // The artifact a hit is badged with is the jar on the classpath, also when its text came out of
    // the `-sources.jar` beside it: that is the dependency the project declares.
    let artifact = jar.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    match crate::sources_download::sources_jar_for(jar) {
        Some(sources) => scan_sources(&sources, &artifact, matcher, sink),
        None => scan_stubs(jar, &artifact, matcher, sink),
    }
}

/// The real `.java` of a dependency, out of its sources jar.
fn scan_sources(sources: &Path, artifact: &str, matcher: &Matcher, sink: &mut BatchSink) {
    let entries = bennu_classpath::prelude::read_jar_entries_matching(
        std::slice::from_ref(&sources.to_path_buf()),
        |name| binary_of(name, ".java").is_some(),
        MAX_CLASSES_PER_JAR,
    );
    for entry in entries {
        if sink.is_full() {
            return;
        }
        let Some(binary) = binary_of(&entry.entry, ".java") else { continue };
        let text = crate::dep_classpath::jar_entry_text(&entry.bytes);
        // `binary` is already the outer type: a source file is named after it.
        emit_class(binary, &text, artifact, matcher, sink);
    }
}

/// The decompiled stubs of a dependency with no sources on disk.
fn scan_stubs(jar: &Path, artifact: &str, matcher: &Matcher, sink: &mut BatchSink) {
    let entries = bennu_classpath::prelude::read_jar_entries_matching(
        std::slice::from_ref(&jar.to_path_buf()),
        |name| binary_of(name, ".class").is_some(),
        MAX_CLASSES_PER_JAR,
    );
    for entry in entries {
        if sink.is_full() {
            return;
        }
        let Some(binary) = binary_of(&entry.entry, ".class") else { continue };
        let Some(text) = bennu_intel::prelude::class_stub(binary, &entry.bytes) else { continue };
        emit_class(binary, &text, artifact, matcher, sink);
    }
}

/// Search one class's text; when it matches, write its view and stream the hits under that path.
fn emit_class(binary: &str, text: &str, artifact: &str, matcher: &Matcher, sink: &mut BatchSink) {
    let hits = line_hits(text, matcher);
    if hits.is_empty() {
        return;
    }
    let Some(path) = crate::index_service::write_view(binary, text) else { return };
    for (line, col, preview) in hits {
        if sink.is_full() {
            break;
        }
        sink.push(bennu_proto::prelude::FindHit {
            file: path.clone(),
            line,
            col,
            preview,
            artifact: Some(artifact.to_string()),
        });
    }
    sink.flush_file();
}

/// The binary name of a TOP-LEVEL type a jar entry holds (`lib/Filter.class` → `lib/Filter`), or
/// `None` for anything else.
///
/// Nested and anonymous classes (`$`) are left out: a sources jar has none — they live in their
/// outer type's file — and the view cache names a stub by its simple name, so a nested stub would
/// land on a path that reads like a top-level class. `package-info` / `module-info` declare no type.
fn binary_of<'a>(entry: &'a str, ext: &str) -> Option<&'a str> {
    let binary = entry.strip_suffix(ext)?;
    let simple = binary.rsplit('/').next().unwrap_or(binary);
    if binary.starts_with("META-INF/")
        || simple.contains('$')
        || simple == "package-info"
        || simple == "module-info"
        || simple.is_empty()
    {
        return None;
    }
    Some(binary)
}

#[cfg(test)]
mod tests {
    use super::binary_of;

    #[test]
    fn a_top_level_class_is_named_by_its_binary_name() {
        assert_eq!(binary_of("lib/Filter.class", ".class"), Some("lib/Filter"));
        assert_eq!(binary_of("lib/PredicateFilters.java", ".java"), Some("lib/PredicateFilters"));
        assert_eq!(binary_of("Root.class", ".class"), Some("Root"), "the default package");
    }

    #[test]
    fn what_declares_no_top_level_type_is_skipped() {
        assert_eq!(binary_of("lib/Filter$Inner.class", ".class"), None);
        assert_eq!(binary_of("lib/Filter$1.class", ".class"), None);
        assert_eq!(binary_of("lib/package-info.class", ".class"), None);
        assert_eq!(binary_of("module-info.class", ".class"), None);
        assert_eq!(binary_of("META-INF/versions/9/lib/Filter.class", ".class"), None);
        assert_eq!(binary_of("lib/Filter.xml", ".class"), None);
    }
}
