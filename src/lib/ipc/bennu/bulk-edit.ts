/**
 * Bulk edits a short command names (`aggiungi @Transactional ai metodi find dei service`, `migra i test a JUnit 5`,
 * `sposta OrderMapper nel package mapper`): the backend plans them across the project in the rename's wire shape, so the
 * same preview lists them and the same checked path writes them.
 */
import { bennu } from '../rpc';
import type { RenamePreview } from './nav';

/** The change as the short command read it — `bennu-commands`' `BulkEdit`, passed through unread. */
export type BulkEdit = { kind: string } & Record<string, unknown>;

/** The edits of `edit`, planned against the files on disk. `file` is the one open in the editor (`questa classe`, `in
 *  questo file`). Wire: `bennu_bulk_edit_plan`. */
export function bulkEditPlan(root: string, file: string, edit: BulkEdit): Promise<RenamePreview> {
  return bennu('bennu_bulk_edit_plan', { args: { root, file, edit } });
}
