//! One statement: a verb, what it acts on, and values — turned into a call on a service at hand.
//!
//! A method is a candidate when its name does what the verb says and its arguments can be written from the command: a filter
//! with a builder (`list(MessageFilter)`: every setter is a slot) or plain parameters (`findByStatus(MessageStatus)`: every
//! parameter is a slot). The command's words are bound to the slots of every candidate; the ones that bind are ranked, and what
//! is still a tie becomes a question instead of a guess.

#![allow(clippy::result_large_err)] // a refusal is the `Err` of binding: built once per command, its size costs nothing

// What a word can be: a constant, a date, a number.
mod values;
// The words bound to the slots of a call.
mod binder;
// A filter's builder as slots, and the factories a wrapped value goes through.
mod builder;
// The binder's step for a constant the words name.
mod constant_step;

pub(crate) use binder::{bind_fields, bind_slots, Binding, AFTER, NOT, TEXT_ONLY};
pub(crate) use builder::bind_builder;
pub use builder::gives_wrapper;
pub use values::{constants_for, negating};
pub(crate) use values::written_owner;
#[cfg(test)]
pub(crate) use values::number_literal;

use crate::catalog::render;
use crate::decl::Decls;
use crate::grammar::Action;
use crate::habits::Habits;
use crate::outcome::{reason, Ask, Reason, Silent};
use crate::words;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// An expression where the caret is: a field without a value takes a variable in scope.
    Expr,
    /// The body of a new method: a field without a value becomes a parameter.
    Method,
}

/// What is around the command.
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    pub class: String,
    pub fields: Vec<(String, String)>,
    pub vars: Vec<(String, String)>,
    /// A local's other words: those of the call that fills it (see `Scope::var_words`).
    pub var_words: Vec<(String, Vec<String>)>,
    /// How the code a command writes is declared — Settings › Java › Code Style (see `Scope::style`).
    pub style: bennu_java::prelude::JavaCodeStyle,
    /// The type the caret's place wants (see `Scope::expected`).
    pub expected: Option<String>,
}

impl Ctx {
    /// The part of `scope` a statement is read against — the one way it is taken, so a new field reaches every reader.
    pub fn of(scope: &crate::scope::Scope) -> Ctx {
        Ctx {
            class: scope.class.clone(),
            fields: scope.fields.clone(),
            vars: scope.vars.clone(),
            var_words: scope.var_words.clone(),
            style: scope.style,
            expected: scope.expected.clone(),
        }
    }

    /// The verb the caret's place asks for when the command says none: a number wants a count (`long n = messaggi bozza`),
    /// a flag wants whether any exist; anything else is found.
    pub fn implied_action(&self) -> Option<Action> {
        match self.expected.as_deref()? {
            "long" | "int" | "Long" | "Integer" | "short" | "Short" => Some(Action::Count),
            "boolean" | "Boolean" => Some(Action::Exists),
            _ => None,
        }
    }

    /// What a local the command declares is declared with: `var`, `final Order` or `Order`, as Code Style says. Never
    /// Lombok's `val`: the command's imports are read off the types it writes, and `val` is one it would not find.
    pub fn local(&self, ty: &str) -> String {
        bennu_java::prelude::JavaCodeStyle { lombok_val: false, ..self.style }.local(ty)
    }

    /// A parameter's type as a signature the command writes declares it: `final` in front when parameters are.
    pub fn param_type(&self, ty: &str) -> String {
        format!("{}{ty}", self.style.final_keyword())
    }
}

/// What one statement computes, with what the next statement or the method around it needs to know.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    /// The call, with `⟦n⟧` for this step's own questions.
    pub expr: String,
    pub asks: Vec<Ask>,
    /// The type it returns as written (`List<Message>`, `long`, `void`).
    pub ret: String,
    pub action: Option<Action>,
    /// The subject, for names: `Message`.
    pub entity: String,
    /// The values fixed by the command, for names: `Draft`, `NotDraft`, `Active`.
    pub values: Vec<String>,
    /// Fields named without a value, in a method: its parameters, `(type, name)`.
    pub params: Vec<(String, String)>,
    /// A service the class does not hold: `(type, name)` of the field to add.
    pub inject: Option<(String, String)>,
    pub why: Vec<Reason>,
    pub understood: Vec<String>,
    pub danger: bool,
    /// Whole statements (a loop, a guard, an object built field by field): written as they are, never assigned.
    pub block: bool,
    /// The name of the variable that holds it, when the construct knows better than the verb (`messagesBySender`).
    pub name: Option<String>,
    /// A member the class needs for it (a helper), written once.
    pub extra_member: Option<String>,
    /// What kind of answer it is, for learning: the call (`MessageService.list`) or the construct (`stream.filter`).
    pub key: String,
    /// Imports it needs that its names alone do not find: a library class the project's own code imports (`Assert`).
    pub imports: Vec<String>,
}

// a `Part` lives for one command and is matched at once: boxing the step would cost an allocation for nothing
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum Part {
    Code(Step),
    /// Why nothing was written, and the word that stopped it when one did (the word a correction is tried on).
    Silent(Silent, Option<usize>),
}

pub(crate) fn silent(why: impl Into<String>) -> Part {
    Part::Silent(Silent::plain(why), None)
}

/// One statement: the constructs the catalog writes from what is in scope (a list counted, mapped), else a call — read by
/// the templates, the project's own and the ones made from the declarations.
pub fn run(decls: &Decls, templates: &crate::templates::Templates, ctx: &Ctx, words: &[String], habits: &dyn Habits, mode: Mode, site: crate::templates::Site) -> Part {
    let here = crate::constructs::Here { decls, templates, ctx, habits, mode, site };
    if let Some(part) = crate::constructs::read(&here, words) {
        return part;
    }
    let mut why: Vec<Reason> = Vec::new();
    // a whole request on a list is the fallback of the project's calls: a derived query beats a stream on findAll(), a service's
    // count a stream of a list that happens to be in scope
    let pipeline = || crate::constructs::pipeline::read(&here, words);
    if let Some(w) = words.iter().find(|w| words::DISJUNCTIONS.contains(&w.as_str())) {
        // a pipeline writes alternatives (`evasi o annullati`); a call has one value per field
        if let Some(p) = pipeline() {
            return p;
        }
        return silent(format!("le alternative («{w}») non si possono scrivere: un valore per campo"));
    }
    let verb = words.iter().find_map(|w| words::verb(w));
    // no verb said: the one the caret's place asks for (`long n = …` counts), else a search
    let action = match (verb, ctx.implied_action()) {
        (Some(v), _) => v,
        (None, Some(implied)) => {
            why.push(reason(format!("nessun verbo: qui serve un {}, quindi {}", ctx.expected.as_deref().unwrap_or(""), if implied == Action::Count { "conto" } else { "verifico se esistono" }), 0.9));
            implied
        }
        (None, None) => {
            why.push(reason("nessun verbo: cerco", 0.85));
            Action::Find
        }
    };
    if action == Action::Convert {
        // a list in scope mapped; else the words may be a call's own (`toDto`, `asMap`)
        match crate::compose::mapping(decls, ctx, words, habits) {
            Part::Silent(s, at) => {
                return match templates.read(decls, ctx, words, habits, mode, action, site) {
                    code @ Part::Code(_) => code,
                    _ => Part::Silent(s, at),
                }
            }
            code => return code,
        }
    }
    if action == Action::Count && words.iter().any(|w| crate::catalog::Catalog::bennu().get("list.count").words.contains(w)) {
        let list = ctx.vars.iter().rev().find(|(t, _)| t.starts_with("List<"));
        return match list {
            Some((t, n)) => {
                let entity = t.trim_start_matches("List<").trim_end_matches('>').to_string();
                Part::Code(Step { expr: render("list.count", &[("list", n)]), ret: "int".into(), action: Some(Action::Count), entity, why: vec![reason(format!("la lista contata è «{n}»"), 0.9)], understood: vec![format!("quanti in {n}")], ..Default::default() })
            }
            None => silent("nessuna lista qui da contare"),
        };
    }
    // two calls named: a pair of statements the project writes together, when it has one
    if let Some(p) = templates.read_pair(decls, ctx, words, habits) {
        return p;
    }
    match templates.read(decls, ctx, words, habits, mode, action, site) {
        Part::Code(mut step) => {
            why.append(&mut step.why);
            step.why = why;
            Part::Code(step)
        }
        // no method says whether any exist: a count says it (`esistono messaggi falliti` → `count(…) > 0`)
        silent if action == Action::Exists => match templates.read(decls, ctx, words, habits, mode, Action::Count, site) {
            Part::Code(mut step) => {
                why.append(&mut step.why);
                why.push(reason("nessun metodo dice se esistono: lo dice il conteggio", 0.9));
                step.expr = format!("{} > 0", step.expr);
                step.ret = "boolean".into();
                step.action = Some(Action::Exists);
                step.understood.push("ce n’è almeno uno".into());
                step.why = why;
                Part::Code(step)
            }
            _ => pipeline().unwrap_or(silent),
        },
        silent => pipeline().unwrap_or(silent),
    }
}

#[cfg(test)]
mod code_style_tests {
    use super::Ctx;
    use bennu_java::prelude::JavaCodeStyle;

    fn ctx(style: JavaCodeStyle) -> Ctx {
        Ctx { style, ..Ctx::default() }
    }

    /// What a command declares follows Code Style — but never Lombok's `val`, whose import the command would not add.
    #[test]
    fn declarations_follow_the_code_style() {
        assert_eq!(ctx(JavaCodeStyle::default()).local("List<Order>"), "List<Order>");
        assert_eq!(ctx(JavaCodeStyle { final_params: true, ..Default::default() }).local("Order"), "final Order");
        assert_eq!(ctx(JavaCodeStyle { local_var: true, ..Default::default() }).local("Order"), "var");
        assert_eq!(ctx(JavaCodeStyle { lombok_val: true, ..Default::default() }).local("Order"), "Order");
        assert_eq!(ctx(JavaCodeStyle { final_params: true, ..Default::default() }).param_type("Long"), "final Long");
        assert_eq!(ctx(JavaCodeStyle::default()).param_type("Long"), "Long");
    }
}
