//! Shapes from the declarations: a call nobody writes yet still has a template, the method's own signature. Each parameter
//! is a slot; a filter with a builder is one slot holding all its setters (`builder:MessageFilter`); a `Pageable` is the page
//! (`Pageable`). Only the services count: a type the project holds in a field, or one with a method whose name says what it
//! does (`find…`, `count…`, `delete…`). A declared shape steps aside when the project writes the same call itself.

use std::collections::{HashMap, HashSet};

use super::{Shape, Templates};
use crate::decl::{subject_of, Decls};
use crate::grammar::action_of;

/// A slot's type for a builder of that type.
pub(crate) const BUILDER: &str = "builder:";
/// A slot's type for the page.
pub(crate) const PAGE: &str = "Pageable";

impl Templates {
    /// Only the shapes the declarations give: a project with no calls of its own yet, or a test.
    pub fn synthesized(decls: &Decls) -> Self {
        let mut t = Templates::default();
        t.synthesize(decls);
        t
    }

    /// The declared shapes, made again from `decls`.
    pub fn synthesize(&mut self, decls: &Decls) {
        self.shapes.retain(|s| !s.synthetic);
        let held: HashSet<&str> = decls.all().flat_map(|c| c.fields.iter().map(|f| f.0.as_str())).collect();
        for c in decls.all().filter(|c| !c.is_enum()) {
            let service = held.contains(c.name.as_str()) || (!c.library && c.methods.iter().any(|m| action_of(&m.name).is_some()));
            if !service {
                continue;
            }
            for m in c.methods.iter().filter(|m| !m.is_static && (!m.params.is_empty() || action_of(&m.name).is_some())) {
                let mut slots = Vec::new();
                let mut qualifiers = Vec::new();
                for (pt, pn) in &m.params {
                    let enum_owner = decls.class(pt).filter(|e| e.is_enum()).map(|e| e.outer.as_ref().map_or(e.name.clone(), |o| format!("{o}.{}", e.name)));
                    let (name, ty, q) = if pt == PAGE {
                        ("page".to_string(), PAGE.to_string(), String::new())
                    } else if decls.builder_setters(pt).is_some() {
                        (pn.clone(), format!("{BUILDER}{pt}"), String::new())
                    } else if let Some(owner) = enum_owner {
                        (pn.clone(), pt.clone(), owner)
                    } else if pt == "Boolean" {
                        (pn.clone(), "boolean".to_string(), String::new())
                    } else {
                        (pn.clone(), pt.clone(), String::new())
                    };
                    slots.push((name, ty));
                    qualifiers.push(q);
                }
                if slots.iter().filter(|s| s.1.starts_with(BUILDER)).count() > 1 {
                    continue;
                }
                let args: Vec<String> = (0..slots.len()).map(|i| format!("⦃{i}⦄")).collect();
                let n = slots.len();
                self.shapes.push(Shape {
                    text: format!("⦃r⦄.{}({})", m.name, args.join(", ")),
                    receiver_type: c.name.clone(),
                    method: m.name.clone(),
                    slots,
                    qualifiers,
                    seen: vec![Vec::new(); n],
                    seen_tests: vec![Vec::new(); n],
                    files: HashMap::new(),
                    count: 0,
                    synthetic: true,
                    ret: crate::decl::simple_generic(&m.full_ret),
                    arity: m.params.len(),
                    aliases: Vec::new(),
                });
            }
        }
        self.reindex();
    }

    /// The indexes, made again after shapes were added or taken away.
    pub(super) fn reindex(&mut self) {
        self.by_subject.clear();
        self.by_method.clear();
        self.by_text.clear();
        for (at, shape) in self.shapes.iter().enumerate() {
            if !shape.synthetic {
                self.by_text.insert(format!("{}|{}|{:?}", shape.receiver_type, shape.text, shape.slots), at);
            }
            for w in subject_of(&shape.receiver_type) {
                self.by_subject.entry(w).or_default().push(at);
            }
            for w in crate::words::subwords(&shape.method) {
                self.by_method.entry(w).or_default().push(at);
            }
        }
    }
}
