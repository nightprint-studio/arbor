/**
 * The SQL formatter's options as data — ONE list, in the order and groups of `style.rs`, from which
 * the settings page renders every row. Adding a field to the Rust struct means adding one entry here
 * (the unit test fails until the two agree), not writing a row in a component.
 *
 * Pure on purpose (no icons, no components): the page maps a group id to its glyph.
 */
import type { FormatKey } from '$lib/types/picus-format';

export type FormatGroupId = 'case' | 'layout' | 'lists' | 'blocks' | 'spacing' | 'behaviour';

export interface FormatGroup {
  id: FormatGroupId;
  label: string;
  /** One sentence under the group's title. */
  description: string;
}

export interface EnumChoice {
  value: string;
  label: string;
}

interface Common {
  key: FormatKey;
  group: FormatGroupId;
  label: string;
  description: string;
}

export interface BoolOption extends Common { kind: 'bool' }
export interface IntOption extends Common { kind: 'int'; min: number; max: number; step?: number; suffix?: string }
export interface EnumOption extends Common { kind: 'enum'; choices: EnumChoice[] }
export type FormatOption = BoolOption | IntOption | EnumOption;

export const FORMAT_GROUPS: FormatGroup[] = [
  { id: 'case', label: 'Case', description: 'Letter case of the words the grammar knows are case-insensitive. Table and column names are never touched.' },
  { id: 'layout', label: 'Layout', description: 'Indentation, where each clause starts and how joins and conditions are broken.' },
  { id: 'lists', label: 'Lists', description: 'Comma-separated lists: select items, GROUP BY keys, assignments and VALUES rows.' },
  { id: 'blocks', label: 'Blocks', description: 'Subqueries, CASE and window definitions: opened up, kept on one line, or only when short.' },
  { id: 'spacing', label: 'Spacing', description: 'Spaces inside and before parentheses.' },
  { id: 'behaviour', label: 'Behaviour', description: 'When the formatter runs on its own.' },
];

// ── Factories — they exist so the list below reads as a table, not as 25 object literals ─────────

type Meta = [key: FormatKey, label: string, description: string];

const bool = (group: FormatGroupId, [key, label, description]: Meta): BoolOption =>
  ({ kind: 'bool', group, key, label, description });

const int = (
  group: FormatGroupId, [key, label, description]: Meta,
  min: number, max: number, extra: { step?: number; suffix?: string } = {},
): IntOption => ({ kind: 'int', group, key, label, description, min, max, ...extra });

const choice = (group: FormatGroupId, [key, label, description]: Meta, choices: EnumChoice[]): EnumOption =>
  ({ kind: 'enum', group, key, label, description, choices });

const CASE_CHOICES: EnumChoice[] = [
  { value: 'upper', label: 'UPPER' },
  { value: 'lower', label: 'lower' },
  { value: 'preserve', label: 'Keep' },
];

const LIST_CHOICES: EnumChoice[] = [
  { value: 'one_per_line', label: 'One per line' },
  { value: 'fill', label: 'Fill the line' },
  { value: 'single_line', label: 'Single line' },
];

const BLOCK_CHOICES: EnumChoice[] = [
  { value: 'expanded', label: 'Always open' },
  { value: 'compact', label: 'Open if long' },
  { value: 'inline', label: 'One line' },
];

export const FORMAT_OPTIONS: FormatOption[] = [
  // ── Case
  choice('case', ['keyword_case', 'Keywords', 'SELECT, FROM, JOIN, AND, CASE, … — every word that is part of the language.'], CASE_CHOICES),
  choice('case', ['function_case', 'Function names', 'The name of a function being called: count(…), coalesce(…). Unquoted names are case-insensitive, so this never changes what runs.'], CASE_CHOICES),
  choice('case', ['type_case', 'Data types', 'integer, varchar(30), timestamp with time zone, …'], CASE_CHOICES),

  // ── Layout
  int('layout', ['indent_width', 'Indent width', 'Width of one indent level, in columns — and the display width of a tab.'], 1, 16, { suffix: 'col' }),
  bool('layout', ['use_tabs', 'Indent with tabs', 'Use tab characters instead of spaces for each indent level. Alignment under a keyword always uses spaces.']),
  bool('layout', ['clause_per_line', 'Each clause on its own line', 'FROM, WHERE, GROUP BY, … start a line. Off, the whole statement stays on one line.']),
  choice('layout', ['clause_body', 'First item of a clause', 'Beside its keyword with the rest aligned under it, or on the line below, indented.'], [
    { value: 'same_line', label: 'Beside the keyword' },
    { value: 'next_line', label: 'Next line' },
  ]),
  bool('layout', ['join_indent', 'Indent joins', 'Put JOIN one level in from FROM instead of under it.']),
  bool('layout', ['join_on_new_line', 'ON on its own line', 'Break the ON condition of a join onto a line below it, and its AND / OR chain with it.']),
  choice('layout', ['logical_operator', 'AND / OR', 'Where AND and OR go when a condition is broken over several lines, or keep it on one line.'], [
    { value: 'line_start', label: 'Start of line' },
    { value: 'line_end', label: 'End of line' },
    { value: 'inline', label: 'One line' },
  ]),

  // ── Lists
  choice('lists', ['comma_position', 'Comma', 'At the end of each line, or at the start of the next one.'], [
    { value: 'trailing', label: 'Trailing' },
    { value: 'leading', label: 'Leading' },
  ]),
  choice('lists', ['select_list', 'Select list', 'The items between SELECT and FROM.'], LIST_CHOICES),
  choice('lists', ['list_layout', 'Other lists', 'GROUP BY, ORDER BY, SET, FROM, USING, RETURNING and the like.'], LIST_CHOICES),
  choice('lists', ['values_layout', 'VALUES rows', 'The rows of a VALUES list.'], LIST_CHOICES),
  int('lists', ['line_width', 'Right margin', 'The width “Fill the line” and “Open if long” fit to. 0 never decides by width.'], 0, 400, { suffix: 'col' }),

  // ── Blocks
  choice('blocks', ['subquery_layout', 'Subqueries', 'A parenthesised SELECT. A WITH query is always opened.'], BLOCK_CHOICES),
  choice('blocks', ['case_layout', 'CASE', 'CASE … END expressions.'], BLOCK_CHOICES),
  bool('blocks', ['case_then_on_new_line', 'THEN on its own line', 'Put the THEN of an opened CASE one level in, below its WHEN.']),
  choice('blocks', ['window_layout', 'Window definitions', 'OVER (PARTITION BY … ORDER BY …): on one line, or each part on its own line.'], [
    { value: 'inline', label: 'One line' },
    { value: 'expanded', label: 'Open' },
  ]),

  // ── Spacing
  bool('spacing', ['space_inside_parens', 'Inside parentheses', '( x ) rather than (x).']),
  bool('spacing', ['space_before_call_paren', 'Before a call’s parenthesis', 'count (x) rather than count(x).']),

  // ── Behaviour
  bool('behaviour', ['format_on_save', 'Format on save', 'Format a script when it is saved (Ctrl+S). A statement the formatter cannot read is left exactly as it is.']),
];

/** The options of one group, in catalogue order. */
export function optionsOf(group: FormatGroupId): FormatOption[] {
  return FORMAT_OPTIONS.filter((o) => o.group === group);
}

/** The option for a key, if the catalogue knows it. */
export function optionFor(key: string): FormatOption | undefined {
  return FORMAT_OPTIONS.find((o) => o.key === key);
}

/** A readable form of a style value, for badges and tooltips: `Start of line`, `on`, `100`. */
export function describeValue(key: string, value: unknown): string {
  const option = optionFor(key);
  if (option?.kind === 'enum') return option.choices.find((c) => c.value === value)?.label ?? String(value);
  if (typeof value === 'boolean') return value ? 'on' : 'off';
  return String(value);
}
