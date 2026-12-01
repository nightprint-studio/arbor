/**
 * A bulk edit asked by the short command — what it is, its planned edits, and whether it is being written. The modal
 * renders it; nothing is written until the preview is applied.
 *
 * Rune store — private `$state`, returned getters + methods (CLAUDE.md).
 */
import { bulkEditPlan, type BulkEdit } from '$lib/ipc/bennu/bulk-edit';
import type { RenamePreview } from '$lib/ipc/bennu/nav';

/** The preview's heading per kind of change; the plan's own label says what exactly. */
export const BULK_EDIT_TITLES: Record<string, string> = {
  annotate: 'Annotations',
  'constructor-injection': 'Constructor injection',
  junit5: 'JUnit 4 → JUnit 5',
  'move-package': 'Move to package',
};

function createBulkEditStore() {
  let edit = $state.raw<BulkEdit | null>(null);
  let title = $state('');
  let preview = $state.raw<RenamePreview | null>(null);
  let planning = $state(false);
  let error = $state('');
  let token = 0;

  return {
    get edit() { return edit; },
    get title() { return title; },
    get preview() { return preview; },
    get planning() { return planning; },
    get error() { return error; },

    /** Open the preview of `next` (titled as the command said it) and plan it. */
    async open(root: string, file: string, next: BulkEdit, heading: string) {
      const mine = ++token;
      edit = next;
      title = heading;
      preview = null;
      error = '';
      planning = true;
      try {
        const p = await bulkEditPlan(root, file, next);
        if (mine === token) preview = p;
      } catch (e) {
        if (mine === token) error = e instanceof Error ? e.message : String(e);
      } finally {
        if (mine === token) planning = false;
      }
    },

    close() {
      token++;
      edit = null;
      preview = null;
      error = '';
      planning = false;
    },
  };
}

export const bennuBulkEditStore = createBulkEditStore();
