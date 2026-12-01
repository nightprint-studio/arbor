//! Canonical entry point for `bennu-intentions`'s public API.
//!
//! Workspace convention: call sites reach this crate's surface through
//! `bennu_intentions::prelude::...`.

// The aggregation seam the editor calls — every applicable intention at the caret.
pub use crate::intentions::{intentions_at, Offer, INTERFACE_DEFAULT_GETTERS, INTERFACE_GETTERS};

// The individual transforms (also usable directly / from tests).
pub use crate::import_class::{insert_import_edit, insert_static_import_edit};
pub use crate::interface_fields::fields_to_getters;
pub use crate::log_param::{parameterize_log_call, LogParamRewrite};
pub use crate::np_equals::{np_safe_equals, EqualsSwap};
pub use crate::simplify::{
    simplify_boolean_compare, simplify_negated_comparison, simplify_size_check,
};
pub use crate::Edit;

// Generating an override: the rendered method and where in the class body it goes.
pub use crate::override_stub::{class_body_insertion, render_override, OverrideSpec};

// Quick-fixes — the repair attached to a diagnostic, keyed by its `code` and span.
pub use crate::quick_fix::{fixes_for, Fix};

// The Java formatter — re-indentation and whitespace tidying, as line-range edits.
pub use crate::format::{
    detect::{detect_style, Detection, Evidence, Undecided},
    editorconfig::editorconfig_style,
    format_edits, format_range, format_source, format_source_checked,
    imports::organize_imports,
    Formatted,
    AnnotationPlacement, BraceStyle, FormatStyle, LambdaBody, LineEnding, LoopBraces, StaticImports, WrapPolicy,
};

// The accessor a field does not have yet — the text a completion candidate inserts.
pub use crate::accessor_stub::{accessor_name, offers, render_accessor, Accessor, FieldSpec};
