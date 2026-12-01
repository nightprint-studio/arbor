//! The generic questions about the project's structure ([`Lookup::Query`]): the rows of what the project has, handed to
//! the one executor of `bennu-commands` — the Java files' types and members (parsed once per change, each file's rows
//! kept with it), the endpoints of every framework, the beans of the project and of its own libraries, the files and the
//! folders on disk.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use bennu_commands::prelude::{bean_row, file_row, folder_row, query_needs, run_query, Outcome, ProjectQuery, QueryContext, QueryEntity, QueryMeasure, QueryRow};

use super::model::java_files;
use super::SKIP;

/// A text file read to count its lines only below this size: a question about lines is about code, not dumps.
const MAX_COUNTED: u64 = 4 * 1024 * 1024;

pub(super) fn answer(root: &str, current_file: &str, q: &ProjectQuery) -> Outcome {
    let code = matches!(q.entity, QueryEntity::Types | QueryEntity::Methods | QueryEntity::Constructors | QueryEntity::Fields | QueryEntity::Constants | QueryEntity::Packages);
    let java = if code || q.entity == QueryEntity::Endpoints { java_files(root) } else { Vec::new() };
    let owned: Vec<QueryRow> = match q.entity {
        QueryEntity::Endpoints => super::endpoints::rows(root, &java),
        QueryEntity::Beans => super::libraries::bean_facts(root).into_iter().map(bean_row).collect(),
        QueryEntity::Files | QueryEntity::Folders => disk_rows(root, query_needs(q, QueryMeasure::Lines)),
        _ => Vec::new(),
    };
    let mut rows: Vec<&QueryRow> = owned.iter().collect();
    if code {
        rows.extend(java.iter().flat_map(|f| f.query_rows()));
    }
    let current = current_file.replace('\\', "/");
    let here = (!current.is_empty()).then_some(current.as_str());
    run_query(q, &rows, QueryContext { root, here })
}

fn seconds(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Every file and folder of the project (build output and dependencies left out): a row each — a folder with how many
/// files and folders it holds directly. A file's lines are counted when the question needs them.
fn disk_rows(root: &str, count_lines: bool) -> Vec<QueryRow> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let (mut files, mut folders, mut size, mut latest) = (0u64, 0u64, 0u64, 0u64);
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if !SKIP.contains(&name.as_str()) {
                    folders += 1;
                    stack.push(path);
                }
                continue;
            }
            files += 1;
            size += meta.len();
            latest = latest.max(seconds(&meta));
            let lines = (count_lines && meta.len() <= MAX_COUNTED).then(|| lines_of(&path)).flatten();
            out.push(file_row(&path.to_string_lossy().replace('\\', "/"), meta.len(), seconds(&meta), lines));
        }
        if dir != Path::new(root) {
            out.push(folder_row(&dir.to_string_lossy().replace('\\', "/"), files, folders, size, latest));
        }
    }
    out
}

/// A text file's lines; nothing for one that is not text.
fn lines_of(path: &Path) -> Option<u64> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(4096).any(|b| *b == 0) {
        return None;
    }
    Some(bytes.iter().filter(|b| **b == b'\n').count() as u64 + u64::from(!bytes.is_empty() && bytes.last() != Some(&b'\n')))
}
