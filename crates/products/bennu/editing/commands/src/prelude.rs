//! The crate's public surface.

pub use crate::actions::{match_actions, ActionItem};
pub use crate::decl::{classes_in, Class, Decls, Kind, Method};
pub use crate::catalog::{with_entry, Catalog, Entry};
pub use crate::docs::{has_docs, is_question, search as search_docs, use_docs, DocHit, DocSection};
pub use crate::engine::{answer, answer_in, correction_in, explain_in, scope};
pub use crate::layout::layout;
pub use crate::expr::gives_wrapper;
pub use crate::reasons::{read_reason, ReasonReading};
pub use crate::grammar::Action;
pub use crate::habits::{Habits, Learned, NoHabits};
pub use crate::hints::{complete, suggest, Hint};
pub use crate::inspect::{inspect, project_templates, Inspection, ProjectTemplate, ShapeView};
pub use crate::jpa::repository_entity;
pub use crate::outcome::{confidence, fill, ActionHit, Ask, Code, Opt, Outcome, Placement, Reason, Reply, Silent, Word};
pub use crate::rules::{use_rules, RuleLine, Rules};
pub use crate::scope::{scope_at, Scope};
pub use crate::measure::{measure, Measure, Miss};
pub use crate::templates::{is_test_path, returns_many, Candidate, Explanation, Feature, Rejected, Shape, Site, Templates};
pub use crate::tuning::{use_tuning, with_tuning, Tuning, BENNU_WEIGHTS, FEATURES};
