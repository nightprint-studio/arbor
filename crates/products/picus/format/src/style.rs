//! [`SqlStyle`] — every choice the formatter makes, as one serialisable struct.
//!
//! The struct is the contract with the settings page: the frontend's option catalogue
//! (`format-options.ts`) lists the same keys in the same order, and a frontend unit test
//! fails until the two agree. Every field has a default, so a config file written by an
//! older build — or a project override naming three keys — still deserialises.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Letter case applied to a class of words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordCase {
    Upper,
    Lower,
    /// Leave the words as written.
    Preserve,
}

/// Where the comma of a list goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommaPosition {
    Trailing,
    Leading,
}

/// Where the first item of a clause goes relative to its keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClauseBody {
    /// `SELECT a,` — the items line up under the first one.
    SameLine,
    /// `SELECT` alone, the items indented below it.
    NextLine,
}

/// How a comma-separated list is broken across lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListLayout {
    OnePerLine,
    /// As many items per line as fit the right margin.
    Fill,
    SingleLine,
}

/// Where `AND` / `OR` go when a condition is broken across lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogicalOperator {
    LineStart,
    LineEnd,
    /// The whole condition stays on one line.
    Inline,
}

/// A bracketed construct (subquery, `CASE`) that may or may not be broken open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockLayout {
    Expanded,
    /// Kept on one line when it fits the right margin, opened otherwise.
    Compact,
    Inline,
}

/// How a window definition is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowLayout {
    Inline,
    Expanded,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SqlStyle {
    // ── Case
    pub keyword_case: WordCase,
    pub function_case: WordCase,
    pub type_case: WordCase,

    // ── Indentation
    pub indent_width: u8,
    pub use_tabs: bool,

    // ── Clauses
    pub clause_per_line: bool,
    pub clause_body: ClauseBody,
    pub join_indent: bool,
    pub join_on_new_line: bool,
    pub logical_operator: LogicalOperator,

    // ── Lists
    pub comma_position: CommaPosition,
    pub select_list: ListLayout,
    pub list_layout: ListLayout,
    pub values_layout: ListLayout,
    pub line_width: u16,

    // ── Blocks
    pub subquery_layout: BlockLayout,
    pub case_layout: BlockLayout,
    pub case_then_on_new_line: bool,
    pub window_layout: WindowLayout,

    // ── Spacing
    pub space_inside_parens: bool,
    pub space_before_call_paren: bool,

    // ── Behaviour
    pub format_on_save: bool,
}

impl Default for SqlStyle {
    fn default() -> Self {
        Self {
            keyword_case: WordCase::Upper,
            function_case: WordCase::Preserve,
            type_case: WordCase::Preserve,
            indent_width: 4,
            use_tabs: false,
            clause_per_line: true,
            clause_body: ClauseBody::SameLine,
            join_indent: false,
            join_on_new_line: false,
            logical_operator: LogicalOperator::LineStart,
            comma_position: CommaPosition::Trailing,
            select_list: ListLayout::OnePerLine,
            list_layout: ListLayout::OnePerLine,
            values_layout: ListLayout::OnePerLine,
            line_width: 100,
            subquery_layout: BlockLayout::Expanded,
            case_layout: BlockLayout::Expanded,
            case_then_on_new_line: false,
            window_layout: WindowLayout::Inline,
            space_inside_parens: false,
            space_before_call_paren: false,
            format_on_save: false,
        }
    }
}

impl SqlStyle {
    /// `base` with the keys named in `patch` laid over it — how a project's own
    /// `[format]` table overrides the global style. A non-object patch, an unknown key,
    /// or a value of the wrong type is ignored rather than failing the whole format:
    /// a typo in a project file must not take the formatter away.
    pub fn layered(base: &SqlStyle, patch: Option<&Value>) -> SqlStyle {
        let Some(Value::Object(patch)) = patch else { return base.clone() };
        let Ok(Value::Object(mut merged)) = serde_json::to_value(base) else { return base.clone() };
        for (key, value) in patch {
            if let Some(slot) = merged.get_mut(key) {
                let previous = std::mem::replace(slot, value.clone());
                // Keep the override only if the struct still reads back; one bad value
                // must not discard its neighbours.
                if serde_json::from_value::<SqlStyle>(Value::Object(merged.clone())).is_err() {
                    merged.insert(key.clone(), previous);
                }
            }
        }
        serde_json::from_value(Value::Object(merged)).unwrap_or_else(|_| base.clone())
    }

    /// The indent unit in columns, never zero.
    pub(crate) fn unit(&self) -> usize {
        usize::from(self.indent_width.max(1))
    }

    /// `cols` columns of leading whitespace in this style's own currency.
    pub(crate) fn indent_string(&self, cols: usize) -> String {
        if self.use_tabs {
            let unit = self.unit();
            format!("{}{}", "\t".repeat(cols / unit), " ".repeat(cols % unit))
        } else {
            " ".repeat(cols)
        }
    }
}

impl SqlStyle {
    /// The style as a JSON object — what a settings page edits key by key.
    pub fn to_map(&self) -> serde_json::Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        }
    }

    /// The part of `patch` that is a valid override: keys the style knows, whose value
    /// the style accepts. What is stored in a project file, so it can only ever name
    /// real options.
    pub fn sanitize_patch(patch: &Value) -> serde_json::Map<String, Value> {
        let known = SqlStyle::default().to_map();
        let mut kept = serde_json::Map::new();
        let Value::Object(patch) = patch else { return kept };
        for (key, value) in patch {
            // Every field has a default, so a one-key object reads back exactly when
            // that key's value is of the right type.
            let one = Value::Object(std::iter::once((key.clone(), value.clone())).collect());
            if known.contains_key(key) && serde_json::from_value::<SqlStyle>(one).is_ok() {
                kept.insert(key.clone(), value.clone());
            }
        }
        kept
    }
}
