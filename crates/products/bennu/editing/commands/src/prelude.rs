//! The crate's public surface.

pub use crate::actions::{match_actions, ActionItem};
pub use crate::decl::{classes_in, Class, Decls, Kind, Method};
pub use crate::catalog::{with_entry, Catalog, Entry};
/// The Italian and English dictionaries the reader of commands leans on, built on a thread of their own.
pub use arbor_phrase::prelude::warm_up as warm_up_lexicon;
/// The learned reader of what kind of request a command is; [`warm_up_intents`] trains it now (a few hundred ms) on the
/// caller's thread.
pub use crate::intent::{classify as classify_intent, warm_up as warm_up_intents, Intent, Prediction};
pub use crate::docs::{has_docs, is_question, search as search_docs, use_docs, DocHit, DocSection};
pub use crate::engine::{answer, answer_in, answer_outside, correction_in, explain_in, scope};
pub use crate::layout::layout;
pub use crate::expr::gives_wrapper;
pub use crate::reasons::{read_reason, ReasonReading};
pub use crate::grammar::Action;
pub use crate::habits::{Habits, Learned, NoHabits};
pub use crate::hints::{complete, suggest, Hint};
pub use crate::inspect::{inspect, project_templates, Inspection, ProjectTemplate, ShapeView};
pub use crate::jpa::repository_entity;
pub use crate::outcome::{confidence, fill, ActionHit, Ask, Code, FoundItem, Opt, Outcome, Placement, Reason, Reply, Silent, Word};
pub use crate::lookups::{Lookup, ProfileFocus};
/// The generic layer of questions about the project's structure: the question, the rows of what the project has (made
/// by whoever has the project — the backend — with these builders), the one executor.
pub use crate::project_query::{
    bean_row, endpoint_row, file_row, folder_row, java_rows, needs as query_needs, plays as type_plays, read as read_project_query, role_named, run as run_query, unread as unread_project_query,
    BeanFacts, Context as QueryContext, EndpointFacts, Entity as QueryEntity, Measure as QueryMeasure, ProjectQuery, Role as TypeRole, Row as QueryRow,
};
pub use crate::bulk::{BulkEdit, Target as BulkTarget};
pub use crate::place::Place;
pub use crate::refactor_words::RefactorWords;
pub use crate::build_goals::BuildGoals;
pub use crate::rules::{use_rules, RuleLine, Rules};
pub use crate::scope::{scope_at, Scope};
pub use crate::measure::{learn_from_project, measure, Measure, Miss, SelfLearned};
pub use crate::templates::{is_test_path, returns_many, Candidate, Explanation, Feature, Rejected, Shape, Site, Templates};
pub use crate::tuning::{use_tuning, with_tuning, Tuning, BENNU_WEIGHTS, FEATURES};
pub use crate::watches::{asks_for_watch, WatchPlan};
pub use crate::steps::{Step, StepWhen};
/// The watch shapes a plan and a step carry, so a host matches on them without depending on the crate itself.
pub use arbor_watch::prelude::{Action as WatchAction, MrGoal, Trigger as WatchTrigger};
