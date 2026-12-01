//! The endpoints as rows of the generic questions (`endpoint POST senza @PreAuthorize`, `quanti endpoint ci sono`,
//! `endpoint con parametro di tipo Long`): every framework's index, each joined with its controller's parsed source for
//! the annotations it carries — the handler's, its parameters', its class's.

use std::collections::HashMap;
use std::sync::Arc;

use bennu_commands::prelude::{endpoint_row, EndpointFacts, QueryRow};

use super::absolute;
use super::model::JavaFile;
use crate::model_tools::endpoints::{collect, EndpointFilter};

pub(super) fn rows(root: &str, files: &[Arc<JavaFile>]) -> Vec<QueryRow> {
    let by_path: HashMap<String, &JavaFile> = files.iter().map(|f| (f.path.to_lowercase(), f.as_ref())).collect();
    let all = EndpointFilter { path: None, method: None, class: None, framework: None };
    collect(root, &all)
        .into_iter()
        .map(|e| {
            let file = e.file.as_deref().map(|f| absolute(root, f)).unwrap_or_default();
            let java = by_path.get(&file.to_lowercase()).map(|f| (f.source.as_str(), &f.symbols));
            let facts = EndpointFacts {
                methods: e.methods,
                path: e.path,
                class: e.class,
                handler: e.handler,
                params: e.params.iter().map(|p| (p.type_name.clone(), p.name.clone())).collect(),
                returns: e.returns,
                file,
                line: e.line,
            };
            endpoint_row(facts, java)
        })
        .collect()
}
