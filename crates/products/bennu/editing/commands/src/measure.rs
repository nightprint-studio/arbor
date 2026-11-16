//! How well the commands give back what the project writes: every call the project makes (a sample of them) is held out,
//! the command a user would type for it is read, and the answer is compared with the call — right, asked, silent, wrong.
//! What the *Reasoning* tab runs to show whether a tuning helps.

use serde::Serialize;

use crate::decl::{subject_of, Decls};
use crate::grammar::{action_of, Action};
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome};
use crate::scope::scope_at;
use crate::templates::{Shape, Site, Templates};
use crate::words::{self, lower_camel, subwords};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Measure {
    pub n: usize,
    pub right: usize,
    pub asked: usize,
    pub silent: usize,
    pub wrong: usize,
    /// Some of the ones not right: the command, the call wanted, what came.
    pub misses: Vec<Miss>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Miss {
    pub command: String,
    pub want: String,
    pub got: String,
}

fn verb(action: Option<Action>) -> Option<&'static str> {
    Some(match action? {
        Action::Find => "lista",
        Action::Count => "conta",
        Action::Exists => "esiste",
        Action::Delete => "elimina",
        Action::Save => "salva",
        Action::Convert => "mappa",
    })
}

/// The command for a shape and the call it should give: `None` when a slot has no value to say.
pub(crate) fn probe(shape: &Shape) -> Option<(String, String)> {
    let mut words: Vec<String> = match verb(action_of(&shape.method)) {
        Some(v) => vec![v.to_string()],
        None => subwords(&shape.method),
    };
    words.extend(subject_of(&shape.receiver_type));
    let mut code = shape.text.replace("⦃r⦄", &lower_camel(&shape.receiver_type));
    for (i, (name, ty)) in shape.slots.iter().enumerate() {
        let (said, written) = if ty == "String" {
            ("prova".to_string(), "\"prova\"".to_string())
        } else if ty == "boolean" {
            (String::new(), "true".to_string())
        } else {
            let k = shape.seen[i].first()?;
            let owner = if let Some(o) = ty.strip_prefix('§') { o.to_string() } else if shape.qualifiers[i].is_empty() { ty.clone() } else { shape.qualifiers[i].clone() };
            (k.to_lowercase().replace('_', ""), format!("{owner}.{k}"))
        };
        words.extend(subwords(name));
        if !said.is_empty() {
            words.push(said);
        }
        code = code.replace(&format!("⦃{i}⦄"), &written);
    }
    Some((words.join(" "), code))
}

fn flat(s: &str) -> String {
    s.split_whitespace().collect()
}

/// One shape tried: the command for it read in a class that holds its receiver, `held_out` leaving its own file out.
/// `None` when the shape has no command (a slot with no value to say). The class: 0 right, 1 asked, 2 silent, 3 wrong.
pub(crate) fn check(decls: &Decls, templates: &Templates, shape: &Shape, held_out: bool) -> Option<(usize, Miss)> {
    let (command, want) = probe(shape)?;
    let file = shape.files.keys().next().cloned().unwrap_or_default();
    let field = lower_camel(&shape.receiver_type);
    let src = format!("package probe;\npublic class MeasureProbe {{\n    private final {} {field};\n    void probe() {{\n        \n    }}\n}}\n", shape.receiver_type);
    let offset = src.find("        \n").map_or(0, |i| i + 8);
    let scope = scope_at(&src, offset);
    let site = if held_out && !file.is_empty() { Site::held_out(&file) } else { Site::default() };
    let got = templates.answer(decls, &scope, &words::tokens(&command), &NoHabits, site);
    let (class, got) = match got {
        Some(Outcome::Code(c)) if c.asks.is_empty() => {
            let g = fill(&c.template, &c.asks, &[]);
            (if flat(&g) == flat(&want) { 0 } else { 3 }, g)
        }
        Some(Outcome::Code(_)) => (1, "una domanda".to_string()),
        _ => (2, "niente".to_string()),
    };
    Some((class, Miss { command, want, got }))
}

/// Measures at most `limit` of the project's shapes (evenly spread), each with its own file held out.
pub fn measure(decls: &Decls, templates: &Templates, limit: usize) -> Measure {
    let shapes: Vec<&Shape> = templates.shapes.iter().filter(|s| !s.synthetic && !s.files.is_empty()).collect();
    let stride = (shapes.len() / limit.max(1)).max(1);
    let mut m = Measure::default();
    for shape in shapes.into_iter().step_by(stride).take(limit) {
        let Some((class, miss)) = check(decls, templates, shape, true) else { continue };
        m.n += 1;
        match class {
            0 => m.right += 1,
            1 => m.asked += 1,
            2 => m.silent += 1,
            _ => m.wrong += 1,
        }
        if class != 0 && m.misses.len() < 40 {
            m.misses.push(miss);
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decl::tests::sandbox;

    #[test]
    fn the_projects_own_calls_come_back() {
        let uses = "package demo;\npublic class Uses {\n    private MessageService messageService;\n    void a() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.DRAFT).build());\n    }\n}\n";
        let other = "package demo;\npublic class Other {\n    private MessageService messageService;\n    void b() {\n        messageService.list(MessageFilter.builder().status(MessageStatus.SENT).build());\n    }\n}\n";
        let mut d = sandbox();
        d.add_source("Uses.java", uses);
        d.add_source("Other.java", other);
        let t = Templates::from_sources(&d, [("Uses.java", uses), ("Other.java", other)]);
        let m = measure(&d, &t, 50);
        assert_eq!(m.n, 1);
        assert_eq!(m.right, 1, "{:?}", m.misses);
    }
}
