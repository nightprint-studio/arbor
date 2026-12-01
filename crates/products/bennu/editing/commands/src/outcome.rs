//! What a command comes to, as the editor receives it.

use serde::Serialize;

/// The placeholder a question's chosen option fills in a code template: `⟦0⟧`. Not braces — a method body has those.
pub fn slot(n: usize) -> String {
    format!("⟦{n}⟧")
}

/// Moves every `⟦n⟧` of `template` by `by`: two statements, each with its own questions, become one template.
pub fn shift_slots(template: &str, by: usize) -> String {
    if by == 0 {
        return template.to_string();
    }
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('⟦') {
        out.push_str(&rest[..i]);
        let after = &rest[i + '⟦'.len_utf8()..];
        match after.find('⟧') {
            Some(j) if after[..j].chars().all(|c| c.is_ascii_digit()) && j > 0 => {
                let n: usize = after[..j].parse().unwrap_or(0);
                out.push_str(&slot(n + by));
                rest = &after[j + '⟧'.len_utf8()..];
            }
            _ => {
                out.push('⟦');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `template` with each question answered by its option at `choices[n]` (the first when missing).
pub fn fill(template: &str, asks: &[Ask], choices: &[usize]) -> String {
    let mut out = template.to_string();
    // from the highest index down, so `⟦1⟧` is never read inside `⟦10⟧`
    for (n, a) in asks.iter().enumerate().rev() {
        let pick = choices.get(n).copied().unwrap_or(a.preselect).min(a.options.len().saturating_sub(1));
        if let Some(o) = a.options.get(pick) {
            out = out.replace(&slot(n), &o.fragment);
        }
    }
    out
}

/// How a word of the command was read: the field colours it by `role`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Word {
    pub text: String,
    /// verb · entity · field · value · var · text · fixed · unknown · filler · neg · sep · action
    pub role: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// For a noun: `singolare` or `plurale`, as the command says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<&'static str>,
}

impl Word {
    pub fn new(text: &str, role: &'static str, note: impl Into<String>) -> Self {
        Word { text: text.to_string(), role, note: note.into(), number: None }
    }

    /// The word with its number, when it has one.
    pub fn numbered(mut self) -> Self {
        self.number = crate::words::number(&self.text).map(|p| if p { "plurale" } else { "singolare" });
        self
    }
}

/// One reason a result is less than certain, and what it costs (a factor ≤ 1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reason {
    pub text: String,
    pub factor: f32,
}

pub fn reason(text: impl Into<String>, factor: f32) -> Reason {
    Reason { text: text.into(), factor }
}

pub fn confidence(why: &[Reason]) -> f32 {
    why.iter().map(|r| r.factor).product::<f32>().clamp(0.0, 1.0)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Opt {
    pub label: String,
    pub detail: String,
    /// What fills the question's slot when this option is chosen.
    pub fragment: String,
}

/// Something the command leaves open. `key` names the decision, so an answer can be remembered for next time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ask {
    pub key: String,
    pub question: String,
    pub options: Vec<Opt>,
    /// The option offered first: the one chosen before, or the habit.
    pub preselect: usize,
    /// What «Ricorda» would remember, said in words.
    pub remember: String,
}

/// Text to insert at a byte offset of the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Insert {
    pub at: usize,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Placement {
    /// At the caret: an expression or statements.
    Here,
    /// A new member of the class, after the method the caret is in.
    Member,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Code {
    /// The code, with `⟦n⟧` where question `n`'s answer goes. Statements end in `;`; a lone expression does not.
    pub template: String,
    pub asks: Vec<Ask>,
    pub placement: Placement,
    /// Byte offset where a member goes (for `Member`).
    pub member_at: usize,
    /// Other insertions the code needs (a constructor's new parameter and assignment): byte offset, text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra_edits: Vec<Insert>,
    /// A member the code needs written beside it (a sorting helper the call at the caret uses), placed like a `Member`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_member: Option<String>,
    /// A field the code needs and the class does not have: the declaration, and the byte offset it goes at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inject: Option<String>,
    pub inject_at: usize,
    /// Imports the code needs, fully qualified, and where they go.
    pub imports: Vec<String>,
    pub import_at: usize,
    /// A destructive call with nothing narrowing it: accepted only on purpose.
    pub danger: bool,
    /// What was understood, in words (`lista di Message da messageService con status = DRAFT`).
    pub understood: String,
    pub why: Vec<Reason>,
    pub confidence: f32,
    /// What kind of answer this is, for learning from what the user does with it: the call (`MessageService.list`) or the
    /// catalog's construct (`stream.filter`).
    pub learn_key: String,
}

/// An IDE action the command names, by the id the editor knows it by.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActionHit {
    pub id: String,
    pub title: String,
    pub score: f32,
    /// What the action acts on, as the command said it (`customerName` for a rename, `120` for a line).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arg: Option<String>,
}

/// One thing found: what it is, a line more about it, and where it is declared.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundItem {
    pub label: String,
    pub detail: String,
    pub file: String,
    /// 1-based; `None` opens the file at its top.
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Silent {
    pub why: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// Words to try instead; picking one replaces `replace` in the command with `into` (where `{chip}` is the word).
    pub chips: Vec<String>,
    pub replace: String,
    pub into: String,
}

impl Silent {
    pub fn plain(why: impl Into<String>) -> Self {
        Silent { why: why.into(), hint: String::new(), chips: Vec::new(), replace: String::new(), into: "{chip}".into() }
    }

    pub fn with_chips(why: impl Into<String>, hint: impl Into<String>, chips: Vec<String>, replace: impl Into<String>) -> Self {
        Silent { why: why.into(), hint: hint.into(), chips, replace: replace.into(), into: "{chip}".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Outcome {
    Code(Code),
    /// The actions that match, best first; one alone is run on ↵, more than one are a choice.
    Actions { hits: Vec<ActionHit>, why: Vec<Reason>, confidence: f32 },
    Silent(Silent),
    /// A question about the project answered in words; `learn` is a word the user teaches (`word`, the name it means),
    /// stored when the answer is confirmed.
    Answer { title: String, lines: Vec<String>, learn: Option<(String, String)>, why: Vec<Reason> },
    /// A question about the IDE answered from its documentation: the sections that answer, best first; ↵ opens the one
    /// picked in the docs panel.
    Docs { hits: Vec<crate::docs::DocHit>, why: Vec<Reason> },
    /// `ancora`, `di nuovo`, `again`: the window runs its last command again.
    Repeat { why: Vec<Reason> },
    /// A question only the project's index can answer (endpoints, forms, history): the backend turns it into `Found`
    /// (or an action), never sent to the window as it is.
    Lookup { lookup: crate::lookups::Lookup, why: Vec<Reason> },
    /// What the project has that answers a question: ↑↓ pick, ↵ opens it where it is declared.
    Found { title: String, items: Vec<FoundItem>, why: Vec<Reason> },
    /// Several actions run in order on ↵ (`formatta, ottimizza gli import e poi esegui i test`); `save_as`, when the command
    /// named the sequence, is the rule line that keeps it as a macro.
    /// Each step waits for the one before when that one starts a process, and runs only when its condition holds;
    /// `save_global` keeps the macro in the profile's rules rather than the project's.
    Steps { steps: Vec<crate::steps::Step>, save_as: Option<String>, save_global: bool, why: Vec<Reason> },
    /// Something to wait for and what to do then (`avvisami quando finisce la clean install`); ↵ starts watching.
    Watch { plan: crate::watches::WatchPlan, why: Vec<Reason> },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reply {
    pub words: Vec<Word>,
    pub outcome: Outcome,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(options: &[&str]) -> Ask {
        Ask { key: "k".into(), question: "q".into(), options: options.iter().map(|o| Opt { label: o.to_string(), detail: String::new(), fragment: o.to_string() }).collect(), preselect: 0, remember: String::new() }
    }

    #[test]
    fn slots_are_filled_by_the_choices() {
        let asks = [ask(&["a", "b"]), ask(&["min", "max"])];
        assert_eq!(fill("f(⟦0⟧, ⟦1⟧)", &asks, &[1, 1]), "f(b, max)");
        assert_eq!(fill("f(⟦0⟧, ⟦1⟧)", &asks, &[]), "f(a, min)");
    }

    #[test]
    fn a_preselected_option_is_the_default() {
        let mut a = ask(&["a", "b"]);
        a.preselect = 1;
        assert_eq!(fill("x(⟦0⟧)", &[a], &[]), "x(b)");
    }

    #[test]
    fn shifting_renumbers_every_slot_and_leaves_the_rest() {
        assert_eq!(shift_slots("a(⟦0⟧).b(⟦1⟧) { }", 2), "a(⟦2⟧).b(⟦3⟧) { }");
        assert_eq!(shift_slots("no slots", 3), "no slots");
    }

    #[test]
    fn slot_ten_is_not_read_as_slot_one() {
        let asks: Vec<Ask> = (0..11).map(|i| ask(&[&format!("v{i}")])).collect();
        assert_eq!(fill("⟦1⟧ ⟦10⟧", &asks, &[]), "v1 v10");
    }

    #[test]
    fn confidence_is_the_product_of_the_reasons() {
        assert!((confidence(&[reason("a", 0.9), reason("b", 0.5)]) - 0.45).abs() < 1e-6);
        assert_eq!(confidence(&[]), 1.0);
    }

    #[test]
    fn outcomes_serialize_with_a_kind_tag() {
        let o = Outcome::Silent(Silent::plain("no"));
        let v = serde_json::to_value(&o).unwrap();
        assert_eq!(v["kind"], "silent");
        assert_eq!(v["why"], "no");
    }
}
