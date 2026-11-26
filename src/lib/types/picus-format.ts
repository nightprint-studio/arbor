/**
 * The SQL formatter's style — a mirror of `SqlStyle` in `crates/products/picus/format/src/style.rs`.
 * The wire names are the field names and the enums travel as snake_case strings; change one side
 * and the other in the same turn.
 */

export type WordCase = 'upper' | 'lower' | 'preserve';
export type CommaPosition = 'trailing' | 'leading';
export type ClauseBody = 'same_line' | 'next_line';
export type ListLayout = 'one_per_line' | 'fill' | 'single_line';
export type LogicalOperator = 'line_start' | 'line_end' | 'inline';
export type BlockLayout = 'expanded' | 'compact' | 'inline';
export type WindowLayout = 'inline' | 'expanded';

export interface SqlStyle {
  // Case
  keyword_case: WordCase;
  function_case: WordCase;
  type_case: WordCase;
  // Indentation
  indent_width: number;
  use_tabs: boolean;
  // Clauses
  clause_per_line: boolean;
  clause_body: ClauseBody;
  join_indent: boolean;
  join_on_new_line: boolean;
  logical_operator: LogicalOperator;
  // Lists
  comma_position: CommaPosition;
  select_list: ListLayout;
  list_layout: ListLayout;
  values_layout: ListLayout;
  line_width: number;
  // Blocks
  subquery_layout: BlockLayout;
  case_layout: BlockLayout;
  case_then_on_new_line: boolean;
  window_layout: WindowLayout;
  // Spacing
  space_inside_parens: boolean;
  space_before_call_paren: boolean;
  // Behaviour
  format_on_save: boolean;
}

export type FormatKey = keyof SqlStyle;

/** A project's override: only the keys it differs on. */
export type FormatPatch = Partial<SqlStyle>;

/** Which layer decides a key's effective value. */
export type FormatLayer = 'default' | 'global' | 'project';

/** Every layer of the style, as the backend reports it. */
export interface FormatSettings {
  defaults: SqlStyle;
  global: SqlStyle;
  project: FormatPatch | null;
  effective: SqlStyle;
}

/** Replace `source[start..end]` (UTF-8 byte offsets) with `text`. */
export interface FormatEdit {
  start: number;
  end: number;
  text: string;
}

export type FormatSkipReason = 'syntax_error' | 'verbatim' | 'unverified';

export interface FormatSkipped {
  start: number;
  end: number;
  reason: FormatSkipReason;
}

/** What formatting a buffer would change, and what it left alone. */
export interface FormatReport {
  edits: FormatEdit[];
  /** Statements laid out, whether or not their text changed. */
  formatted: number;
  skipped: FormatSkipped[];
}
