//! The short commands' debugger for one method: everything Bennu reads about it and makes of it — its declaration, the
//! action its name says, the slots a command fills (a builder's setters, the nested ones), the ways the project writes the
//! call (how often, where, with which values, in code or only in tests), the words the project says it with, the rules
//! that touch it, and the commands that should give it back, tried now.

use serde::Serialize;

use crate::decl::{subject_of, Decls};
use crate::grammar::action_of;
use crate::measure::check;
use crate::templates::{is_test_path, Templates};

#[derive(Debug, Clone, Serialize)]
pub struct Inspection {
    pub receiver: String,
    pub method: String,
    /// Other methods the name could be (`list` in several services): `Type.method`.
    pub also: Vec<String>,
    /// Each declaration of that name on the receiver: `(params as written, return type)`.
    pub declared: Vec<(String, String)>,
    /// What the name says it does: find, count, exists, delete, save, convert — or nothing (then its words must be said).
    pub action: Option<String>,
    /// The words of the receiver a command must say to reach it.
    pub subject: Vec<String>,
    /// Classes that hold a field of the receiver's type (where a command finds it at hand).
    pub held_by: Vec<String>,
    pub slots: Vec<SlotView>,
    pub shapes: Vec<ShapeView>,
    /// What the project says the method with: its javadoc.
    pub words: Vec<String>,
    /// The user's rules that name it.
    pub rules: Vec<String>,
    /// The commands that should give each written shape back, and what they give now.
    pub probes: Vec<ProbeView>,
    /// What its body does, as the catalog's constructs recognised in it (`absent.throw`, `stream.filter`): read from the
    /// project's code, in the order met.
    pub does: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SlotView {
    pub name: String,
    pub ty: String,
    /// value · text · flag · builder · page · other
    pub kind: String,
    /// For a builder, its setters (`customer.city` one level down); for an enum, its constants.
    pub inside: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShapeView {
    pub text: String,
    pub count: usize,
    pub files: Vec<String>,
    /// Only tests write it: never offered to the code under test.
    pub tests_only: bool,
    /// Made from the declaration: nobody writes it yet.
    pub declared: bool,
    /// Per slot, the values the code passes; then the ones only tests pass.
    pub seen: Vec<Vec<String>>,
    pub seen_in_tests: Vec<Vec<String>>,
    /// The words of the tests it is written in.
    pub test_words: Vec<String>,
}

impl ShapeView {
    pub fn of(s: &crate::templates::Shape) -> Self {
        ShapeView {
            text: s.text.clone(),
            count: s.count,
            files: s.files.keys().take(6).cloned().collect(),
            tests_only: !s.synthetic && !s.files.is_empty() && s.files.keys().all(|f| is_test_path(f)),
            declared: s.synthetic,
            seen: s.seen.clone(),
            seen_in_tests: s.seen_tests.clone(),
            test_words: s.aliases.clone(),
        }
    }
}

/// A template the project's own calls give: the call it is of, its slots, and the shape as the *Inspect* page shows one.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectTemplate {
    pub receiver: String,
    pub method: String,
    /// `(name, type)` of each slot, in the order of `⦃0⦄`, `⦃1⦄`…
    pub slots: Vec<(String, String)>,
    /// How many files write it.
    pub file_count: usize,
    #[serde(flatten)]
    pub shape: ShapeView,
}

/// Every template the project's calls give (none made from a declaration), the most written first.
pub fn project_templates(templates: &Templates) -> Vec<ProjectTemplate> {
    let mut out: Vec<ProjectTemplate> = templates
        .shapes
        .iter()
        .filter(|s| !s.synthetic)
        .map(|s| ProjectTemplate { receiver: s.receiver_type.clone(), method: s.method.clone(), slots: s.slots.clone(), file_count: s.files.len(), shape: ShapeView::of(s) })
        .collect();
    out.sort_by(|a, b| b.shape.count.cmp(&a.shape.count).then_with(|| a.receiver.cmp(&b.receiver)).then_with(|| a.method.cmp(&b.method)));
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeView {
    pub command: String,
    pub want: String,
    pub got: String,
    /// right · asked · silent · wrong
    pub result: String,
}

/// The method named `Type.method` (or `method`, the first one found), or `None` when no class declares it.
pub fn inspect(decls: &Decls, templates: &Templates, name: &str, rules: &[String]) -> Option<Inspection> {
    let (ty, method) = match name.trim().rsplit_once('.') {
        Some((t, m)) => (Some(t.rsplit('.').next().unwrap_or(t).to_string()), m.trim_end_matches("()").to_string()),
        None => (None, name.trim().trim_end_matches("()").to_string()),
    };
    let owners: Vec<&crate::decl::Class> = decls.all().filter(|c| c.methods.iter().any(|m| m.name == method) && ty.as_ref().map_or(true, |t| *t == c.name)).collect();
    let class = *owners.first()?;
    let also = owners.iter().skip(1).map(|c| format!("{}.{method}", c.name)).collect();
    let declared = class.methods.iter().filter(|m| m.name == method).map(|m| (m.params.iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(", "), m.full_ret.clone())).collect();
    let held_by = decls.all().filter(|c| c.fields.iter().any(|f| f.0 == class.name)).map(|c| c.name.clone()).take(12).collect();
    let mut slots = Vec::new();
    if let Some(m) = class.methods.iter().find(|m| m.name == method) {
        for (t, n) in &m.params {
            let (kind, inside): (&str, Vec<String>) = if t == "Pageable" {
                ("page", Vec::new())
            } else if let Some(setters) = decls.builder_setters(t) {
                let mut inside: Vec<String> = Vec::new();
                for (s, st) in &setters {
                    inside.push(format!("{s}: {st}"));
                    if st != t {
                        for (ns, nt) in decls.builder_setters(st).unwrap_or_default() {
                            inside.push(format!("{s}.{ns}: {nt}"));
                        }
                    }
                }
                ("builder", inside)
            } else if let Some(e) = decls.class(t).filter(|e| e.is_enum()) {
                ("value", e.constants.clone())
            } else if t == "String" {
                ("text", Vec::new())
            } else if t == "boolean" || t == "Boolean" {
                ("flag", Vec::new())
            } else {
                ("other", Vec::new())
            };
            slots.push(SlotView { name: n.clone(), ty: t.clone(), kind: kind.into(), inside });
        }
    }
    let mine: Vec<&crate::templates::Shape> = templates.shapes.iter().filter(|s| s.receiver_type == class.name && s.method == method).collect();
    let shapes = mine.iter().map(|s| ShapeView::of(s)).collect();
    let probes = mine
        .iter()
        .filter(|s| !s.synthetic)
        .take(6)
        .filter_map(|s| check(decls, templates, s, false))
        .map(|(class, m)| ProbeView { command: m.command, want: m.want, got: m.got, result: ["right", "asked", "silent", "wrong"][class.min(3)].into() })
        .collect();
    let label = format!("{}.{method}", class.name);
    let rules = rules
        .iter()
        .flat_map(|r| r.lines())
        .filter(|l| l.split_whitespace().any(|w| w == class.name || w == method || w == label))
        .map(String::from)
        .collect();
    Some(Inspection {
        does: templates.does(&class.name, &method),
        receiver: class.name.clone(),
        method: method.clone(),
        also,
        declared,
        action: action_of(&method).map(|a| format!("{a:?}").to_lowercase()),
        subject: subject_of(&class.name),
        held_by,
        slots,
        shapes,
        words: decls.aliases_of(&class.name, &method).to_vec(),
        rules,
        probes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;

    #[test]
    fn a_method_taken_apart() {
        let uses = "package demo;\npublic class Uses {\n    private MessageService messageService;\n    void a() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n    }\n}\n";
        let mut d = sandbox();
        d.add_source("Uses.java", uses);
        let t = Templates::from_sources(&d, [("Uses.java", uses)]);
        let i = inspect(&d, &t, "MessageService.list", &["MessageService solo con messaggi".to_string()]).unwrap();
        assert_eq!(i.action.as_deref(), Some("find"));
        assert_eq!(i.declared.len(), 2, "two overloads");
        assert_eq!(i.slots[0].kind, "builder");
        assert!(i.slots[0].inside.iter().any(|s| s.starts_with("status:")));
        assert!(i.shapes.iter().any(|s| !s.declared && s.count == 1));
        assert!(i.held_by.contains(&"Uses".to_string()));
        assert_eq!(i.rules.len(), 1);
        assert_eq!(i.probes.first().map(|p| p.result.as_str()), Some("right"), "{:?}", i.probes);
        assert!(inspect(&d, &t, "Nothing.here", &[]).is_none());
    }
}
