//! [`ModuleGraph`] — which modules of a build a module's sources may use the types of.
//!
//! A reactor is one project index, so without this every module saw every other module's classes:
//! `core` could import a class of `web`, which the build refuses because `core` does not depend on
//! `web`. The graph comes from the build (Maven's reactor dependencies, Gradle's `project(…)`
//! dependencies) and is asked with the module being resolved in (`module_scope`) and the module a
//! type is declared in.

use std::collections::{HashMap, HashSet};

/// Module id → the ids of the modules whose types it may use, itself not included.
#[derive(Debug, Default)]
pub struct ModuleGraph {
    sees: HashMap<String, HashSet<String>>,
}

impl ModuleGraph {
    /// From `(module id, the module ids it compiles against)` rows.
    pub fn new(rows: impl IntoIterator<Item = (String, Vec<String>)>) -> Self {
        Self { sees: rows.into_iter().map(|(id, sees)| (id, sees.into_iter().collect())).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.sees.is_empty()
    }

    /// Whether code of module `from` may use a type declared in module `to`. A module the graph does
    /// not know — on either side — allows it: the build did not say, and hiding a type on a guess
    /// would turn working code into errors.
    pub fn allows(&self, from: &str, to: &str) -> bool {
        if from == to {
            return true;
        }
        match self.sees.get(from) {
            Some(sees) => sees.contains(to) || !self.sees.contains_key(to),
            None => true,
        }
    }

    /// The modules `from` may use the types of, itself not included.
    pub fn visible_from(&self, from: &str) -> Vec<&str> {
        self.sees.get(from).map(|s| s.iter().map(String::as_str).collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> ModuleGraph {
        ModuleGraph::new([
            ("core".to_string(), vec![]),
            ("web".to_string(), vec!["core".to_string()]),
        ])
    }

    #[test]
    fn a_module_uses_itself_and_what_it_depends_on_only() {
        let g = graph();
        assert!(g.allows("web", "core"));
        assert!(g.allows("core", "core"));
        assert!(!g.allows("core", "web"), "core does not depend on web");
    }

    #[test]
    fn a_module_the_build_did_not_name_hides_nothing() {
        let g = graph();
        assert!(g.allows("tools", "web"), "an unknown asker sees everything");
        assert!(g.allows("core", "scripts"), "a type outside every known module is seen");
    }
}
