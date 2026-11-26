import type { EditorViewSnapshot } from '$lib/components/shared/ui/code-editor/types';

/**
 * Where each Picus tab's editor was left: caret, scroll, folds and undo history.
 *
 * A tab's editor is torn down when you switch away (the views are keyed on the tab), and the
 * snapshot it emits on the way out is filed here under the key the view was **mounted** with —
 * never the "active tab" read at teardown, which is already the next one. Coming back, the view
 * reads its entry as `initialState`, so the tab is where you left it instead of at line 1.
 *
 * Plain map, not `$state`: nothing renders from it, it is only read when an editor mounts.
 */
function createPicusViewStateStore() {
  const states = new Map<string, EditorViewSnapshot>();
  return {
    get(key: string): EditorViewSnapshot | undefined { return states.get(key); },
    set(key: string | undefined, snapshot: EditorViewSnapshot) {
      if (!key) return;
      // A snapshot taken before the history was serialised must not drop the one already held.
      const previous = states.get(key);
      states.set(key, {
        ...snapshot,
        history: snapshot.history ?? previous?.history,
        historyHash: snapshot.historyHash ?? previous?.historyHash,
      });
    },
    forget(key: string) { states.delete(key); },
  };
}

export const picusViewStateStore = createPicusViewStateStore();
