//! A renamed **field** is also written in the project's queries — `o.customerName` in a `@Query`, a
//! `createQuery(…)`, a named query — and the Java reference index cannot see it: to Java that is text
//! inside a string. Left alone, the rename compiles and then fails at start-up (or the first call) with
//! "could not resolve property".
//!
//! This asks the JPA model, which knows what each alias in a query stands for, where the field is
//! written, and adds those spans to the plan as ordinary reference edits. Only a field of an entity is
//! looked for, only in non-native queries (a native query names a column, which a rename of the Java
//! field does not change), and only where the query resolves to that field — never by name alone.

use bennu_intel::prelude::{Edit, EditReason, FileEdits, RenamePlan, SemanticEngine};

use crate::frameworks::jpa_model_of;

/// Add the query occurrences of the renamed field to `plan`. A no-op when the plan is not a field's,
/// the project has no JPA model, or no query mentions the field.
pub(crate) fn extend_with_query_fields(
    root: &str,
    engine: &SemanticEngine,
    plan: &mut RenamePlan,
    file: &str,
    source: &str,
) {
    let Some((owner, field)) = plan.target_label.strip_prefix("field ").and_then(|l| l.rsplit_once('.')) else { return };
    if plan.blocked.is_some() || field != plan.old_name {
        return;
    }
    let Some(model) = jpa_model_of(root) else { return };
    let (owner, field, new_name) = (owner.to_string(), field.to_string(), plan.new_name.clone());

    let mut found: Vec<(String, Vec<Edit>)> = Vec::new();
    let mut scan = |path: &str, text: &str| {
        // Cheap reject: a file that never writes the name cannot have a query that does.
        if !text.contains(&field) {
            return;
        }
        let edits: Vec<Edit> = bennu_jpa::prelude::field_rename_spans(&model, text, &owner, &field)
            .into_iter()
            .map(|(start, end)| Edit {
                file: path.to_string(),
                start,
                end,
                new_text: new_name.clone(),
                old: text[start..end].to_string(),
                reason: EditReason::Reference,
                inferred: false,
            })
            .collect();
        if !edits.is_empty() {
            found.push((path.to_string(), edits));
        }
    };
    // The buffer under the caret may hold edits the index has not seen yet.
    scan(file, source);
    engine.for_each_java_source(|path, text| {
        if path != file {
            scan(path, text);
        }
    });

    for (path, edits) in found {
        match plan.files.iter_mut().find(|f| f.file == path) {
            Some(existing) => {
                for e in edits {
                    if !existing.edits.iter().any(|x| x.start == e.start && x.end == e.end) {
                        existing.edits.push(e);
                    }
                }
                existing.edits.sort_by_key(|e| e.start);
            }
            None => plan.files.push(FileEdits { file: path, edits }),
        }
    }
}
