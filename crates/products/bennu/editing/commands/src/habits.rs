//! What the project and the user usually do, as the engine asks it. The backend answers from what it has learned (answers
//! remembered with «Ricorda», the names the project gives a type, how often a method is called, how streams are closed); tests
//! answer from a table. With nothing learned every answer is "no idea", and the engine falls back to its own defaults.

use std::collections::HashMap;

pub trait Habits {
    /// The option label remembered for a decision (`value:archiviati@MessageFilter` → `status`), and whether the user asked to
    /// remember it (then it is applied without asking) or it is only the last choice (then it is offered first).
    fn choice(&self, _key: &str) -> Option<(String, bool)> {
        None
    }

    /// The name the project usually gives a variable of `ty` (`OrderService` → `orderSvc`).
    fn name_for(&self, _ty: &str) -> Option<String> {
        None
    }

    /// How often `method` is called on a `ty` in this file and in the whole project.
    fn calls(&self, _ty: &str, _method: &str) -> (u32, u32) {
        (0, 0)
    }

    /// How often the project writes the constant `owner.name` (`OrderState.DRAFT`): of two constants a word names, the one
    /// the project uses is meant.
    fn uses(&self, _owner: &str, _name: &str) -> u32 {
        0
    }

    /// How often the project writes a way of making a value: a call by its name (`exact_value`) or a constructor
    /// (`new ExactFilter`). Of the ways a slot can be filled, the one the project writes is the one meant.
    fn writes(&self, _way: &str) -> u32 {
        0
    }

    /// The share of the answers of this kind (`MessageService.list`, `stream.filter`) the user kept as they were or only
    /// wrote on, once enough have been seen; `None` while there is too little to say.
    fn useful(&self, _key: &str) -> Option<f32> {
        None
    }

    /// Whether the project closes a stream into a list with `.collect(Collectors.toList())` rather than `.toList()`.
    fn collects_to_list(&self) -> bool {
        false
    }

    /// The catalog's way of closing a stream into a list, the one the project uses.
    fn stream_close(&self) -> &'static str {
        let id = if self.collects_to_list() { "stream.close.collect" } else { "stream.close.list" };
        crate::catalog::Catalog::bennu().get(id).text.as_str()
    }
}

/// No habit at all.
pub struct NoHabits;
impl Habits for NoHabits {}

/// Habits from tables: what tests use, and what the backend builds per call.
#[derive(Default, Debug, Clone)]
pub struct Learned {
    pub choices: HashMap<String, (String, bool)>,
    pub names: HashMap<String, String>,
    /// `Type.method` → (in this file, in the project).
    pub calls: HashMap<String, (u32, u32)>,
    pub collect_to_list: bool,
    /// Answer kind → share kept.
    pub useful: HashMap<String, f32>,
}

impl Habits for Learned {
    fn choice(&self, key: &str) -> Option<(String, bool)> {
        self.choices.get(key).cloned()
    }

    fn name_for(&self, ty: &str) -> Option<String> {
        self.names.get(ty).cloned()
    }

    fn calls(&self, ty: &str, method: &str) -> (u32, u32) {
        self.calls.get(&format!("{ty}.{method}")).copied().unwrap_or((0, 0))
    }

    fn collects_to_list(&self) -> bool {
        self.collect_to_list
    }

    fn useful(&self, key: &str) -> Option<f32> {
        self.useful.get(key).copied()
    }
}
