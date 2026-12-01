/**
 * Bennu refactor store — drives the caret-based refactor surfaces:
 *   • **Add parameter**: the dialog opens off the caret context (`addParameterCtx`), previews via
 *     `bennu_add_parameter_plan` and applies the same edit list a rename would.
 *   • **Extract interface**: the dialog opens off the caret context (`extractInterfaceCtx`); the
 *     editor applies the plan it returns, because only the editor owns the buffer.
 *   • **Rename** (Shift+F6): the editor captures the caret context (file, current
 *     buffer, byte offset, the identifier under the caret) and opens the rename modal
 *     off it. The modal previews via `bennu_rename_plan` and applies on confirm.
 *   • **Find usages** (Alt+F7): a caret-anchored popover listing the resolved use
 *     sites from `bennu_references`; picking one opens the file + jumps to the line.
 *   • **Move target picker**: the second half of a member move — which type it lands in — when
 *     the answer is not written in the file the caret is in. See `BennuMoveTargetPicker`.
 *
 * Window-local session UI state. Rune-store pattern: private `$state`, returned
 * getters + methods (CLAUDE.md · "Store pattern").
 */

import type { UsageHit } from '$lib/ipc/bennu/nav';
import type { MoveTarget } from '$lib/ipc/bennu/refactor';

/** The caret context a rename is requested against (the buffer is classified at the
 *  BE against `source`/`offset`; `initialName` seeds the modal input). */
export interface RenameRequest {
  /** Absolute path (forward slashes) of the file the caret is in. */
  file: string;
  /** Current (possibly-unsaved) buffer text. */
  source: string;
  /** Caret UTF-8 byte offset. */
  offset: number;
  /** The identifier under the caret (pre-fills the new-name field). */
  initialName: string;
  /**
   * A name to pre-fill instead of `initialName`, when the caller already knows what the rename
   * should produce — the naming-convention fix computes it, so the field opens on the answer and
   * the user only has to confirm. `initialName` stays what the symbol is *called*, which is what
   * the header shows and what "unchanged" is measured against.
   */
  suggestedName?: string;
}

/** The caret context *Add parameter* is requested against — the method is found from it. */
export interface AddParameterContext {
  file: string;
  source: string;
  /** Caret UTF-8 byte offset, on the method's declaration or on a call of it. */
  offset: number;
  /** The method's name, for the header. */
  method: string;
  /** What a short command already said (`aggiungi parametro String note con default null`): seeds the fields. */
  prefill?: { type?: string; name?: string; value?: string };
}

/** The caret context *Extract interface* is requested against — the type is found from it. */
export interface ExtractInterfaceContext {
  file: string;
  /** Current (possibly-unsaved) buffer text. */
  source: string;
  /** Caret UTF-8 byte offset, anywhere inside the class or record. */
  offset: number;
}

/** What the move-target picker is open for. */
export interface MoveRequest {
  /** The refactoring's id — carries the direction, and goes back with the choice. */
  id: string;
  /** The menu row's own words, so the picker's placeholder says what was asked for. */
  title: string;
  /** The member being moved. */
  member: string;
  /** The file the caret is in, so a choice made after switching tabs is dropped. */
  file: string;
}

/** Caret-anchored popover position, viewport coords. */
export interface UsagesAnchor {
  x: number;
  y: number;
}

function createBennuRefactorStore() {
  // ── Rename ──────────────────────────────────────────────────────────────────
  let renameOpen = $state(false);
  let renameReq = $state<RenameRequest | null>(null);

  // ── Add parameter ───────────────────────────────────────────────────────────
  let addParameterCtx = $state<AddParameterContext | null>(null);

  // ── Extract interface ───────────────────────────────────────────────────────
  let extractInterfaceCtx = $state<ExtractInterfaceContext | null>(null);

  // ── Find usages ─────────────────────────────────────────────────────────────
  let usagesOpen = $state(false);
  let usagesAnchor = $state<UsagesAnchor | null>(null);
  let usagesLoading = $state(false);
  let usagesLabel = $state<string | null>(null);
  let usagesHits = $state<UsageHit[]>([]);
  // The identifier under the caret when usages was invoked (for the empty-state copy).
  let usagesSymbol = $state<string | null>(null);

  // ── Move target picker ──────────────────────────────────────────────────────
  let moveReq = $state<MoveRequest | null>(null);
  let moveTargets = $state<MoveTarget[]>([]);
  let moveLoading = $state(false);

  return {
    get renameOpen() { return renameOpen; },
    get renameReq() { return renameReq; },

    get addParameterCtx() { return addParameterCtx; },
    /** Open the add-parameter dialog for a caret context. */
    openAddParameter(ctx: AddParameterContext) { addParameterCtx = ctx; },
    closeAddParameter() { addParameterCtx = null; },

    get extractInterfaceCtx() { return extractInterfaceCtx; },
    /** Open the extract-interface dialog for a caret context. */
    openExtractInterface(ctx: ExtractInterfaceContext) { extractInterfaceCtx = ctx; },
    closeExtractInterface() { extractInterfaceCtx = null; },

    get usagesOpen() { return usagesOpen; },
    get usagesAnchor() { return usagesAnchor; },
    get usagesLoading() { return usagesLoading; },
    get usagesLabel() { return usagesLabel; },
    get usagesHits() { return usagesHits; },
    get usagesSymbol() { return usagesSymbol; },

    get moveReq() { return moveReq; },
    get moveTargets() { return moveTargets; },
    get moveLoading() { return moveLoading; },

    /** Open the rename modal for a caret context. */
    openRename(req: RenameRequest) {
      renameReq = req;
      renameOpen = true;
    },
    closeRename() {
      renameOpen = false;
      renameReq = null;
    },

    /** Open the target picker in a loading state; the candidates arrive with `setMoveTargets`. */
    startMove(req: MoveRequest) {
      moveReq = req;
      moveTargets = [];
      moveLoading = true;
    },
    setMoveTargets(targets: MoveTarget[]) {
      moveTargets = targets;
      moveLoading = false;
    },
    closeMove() {
      moveReq = null;
      moveTargets = [];
      moveLoading = false;
    },

    /** Open the usages popover in a loading state at `anchor`, for `symbol`. */
    startUsages(anchor: UsagesAnchor | null, symbol: string | null) {
      usagesAnchor = anchor;
      usagesSymbol = symbol;
      usagesLabel = null;
      usagesHits = [];
      usagesLoading = true;
      usagesOpen = true;
    },
    /** Fill the popover with results (or an empty list). */
    setUsages(label: string | null, hits: UsageHit[]) {
      usagesLabel = label;
      usagesHits = hits;
      usagesLoading = false;
    },
    closeUsages() {
      usagesOpen = false;
    },
  };
}

export const bennuRefactorStore = createBennuRefactorStore();
