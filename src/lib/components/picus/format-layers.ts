/**
 * The formatter style's layers, as pure functions — no store, no IPC, so the precedence rules the
 * settings page shows can be tested on their own.
 *
 * The backend resolves the same order (`picus_core::format_style::resolve_format`):
 * `defaults ← global ← project`. The page repeats it locally so an edit is reflected at once,
 * without a round trip per keystroke.
 */
import type { FormatKey, FormatLayer, FormatPatch, SqlStyle } from '$lib/types/picus-format';

/** The defaults, mirrored from `SqlStyle::default()`. The backend's answer wins whenever there is
 *  one; this is what the page draws before it has heard, and what the tests compare against. */
export const DEFAULT_FORMAT_STYLE: SqlStyle = {
  keyword_case: 'upper',
  function_case: 'preserve',
  type_case: 'preserve',
  indent_width: 4,
  use_tabs: false,
  clause_per_line: true,
  clause_body: 'same_line',
  join_indent: false,
  join_on_new_line: false,
  logical_operator: 'line_start',
  comma_position: 'trailing',
  select_list: 'one_per_line',
  list_layout: 'one_per_line',
  values_layout: 'one_per_line',
  line_width: 100,
  subquery_layout: 'expanded',
  case_layout: 'expanded',
  case_then_on_new_line: false,
  window_layout: 'inline',
  space_inside_parens: false,
  space_before_call_paren: false,
  format_on_save: false,
};

/** Every layer the page knows about for the project at hand. */
export interface StyleLayers {
  defaults: SqlStyle;
  global: SqlStyle;
  project: FormatPatch | null;
}

/** `base` with each layer laid over it, first to last (later wins). A layer names only the keys it sets. */
export function mergeLayers(base: SqlStyle, ...layers: (FormatPatch | null | undefined)[]): SqlStyle {
  const out: Record<string, unknown> = { ...base };
  for (const layer of layers) {
    if (!layer) continue;
    for (const [key, value] of Object.entries(layer)) {
      if (value !== undefined) out[key] = value;
    }
  }
  return out as unknown as SqlStyle;
}

/** The style that actually formats: all the layers, laid over the defaults. */
export function effectiveStyle(l: StyleLayers): SqlStyle {
  return mergeLayers(l.defaults, l.global, l.project);
}

/** The style as it would be without the project's own override — what clearing an override falls back to. */
export function styleBelowProject(l: StyleLayers): SqlStyle {
  return effectiveStyle({ ...l, project: null });
}

/** Which layer a key's effective value comes from. `global` means the user's own non-default choice;
 *  `default` that nobody changed it. */
export function originOf(key: FormatKey, l: StyleLayers): FormatLayer {
  if (l.project && key in l.project) return 'project';
  return l.global[key] === l.defaults[key] ? 'default' : 'global';
}
