/**
 * The SQL formatter — its style in all its layers, the live preview, and the edits that format a
 * buffer. Round-trips through the generic `picus(...)` rpc bridge to the handlers in
 * `picus-be/src/sql_format.rs`.
 */

import { picus } from '../rpc';
import type { FormatPatch, FormatReport, FormatSettings, SqlStyle } from '$lib/types/picus-format';

/** Every layer of the style, for the project at `root` (the global one alone when omitted). */
export function formatSettings(root?: string): Promise<FormatSettings> {
  return picus('picus_format_settings', { root });
}

/** Save the global style (a full style). */
export function formatSetGlobal(style: SqlStyle): Promise<void> {
  return picus('picus_format_set_global', { style });
}

/**
 * Save the project's sparse override into `<root>/.arbor/picus/format.toml`; `null` removes it.
 * The file is committed with the repository, so callers write it on an explicit save only.
 */
export function formatSetProject(root: string, overrides: FormatPatch | null): Promise<void> {
  return picus('picus_format_set_project', { root, overrides });
}

/** `source` formatted with `style` — pure and fast. */
export function formatPreview(style: SqlStyle, source: string): Promise<string> {
  return picus('picus_format_preview', { style, source });
}

/**
 * What formatting `source` would change, in the style in force for the project at `root`.
 * `selection` (UTF-8 byte offsets) narrows it to the statements it touches.
 */
export function formatDocument(
  source: string,
  root?: string,
  selection?: { start: number; end: number },
): Promise<FormatReport> {
  return picus('picus_format_document', { source, root, selection });
}
