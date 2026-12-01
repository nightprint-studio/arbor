/**
 * The short command, in the editor: `Alt+Shift+K` opens a field in the caret's line; what is typed there is read as it is
 * typed (after a short pause) and the code it comes to stands as ghost text under the field — or after the current method,
 * for a new method — with how sure the engine is. `Tab` takes it, `↵` stops typing and opens what needs an answer (the
 * questions, the reason for a silence), `Esc` goes back to the command and then closes it. A command that names an IDE
 * action (`apri vulnerabilità`) runs it.
 *
 * Questions and silences never open while typing — that would be a flicker at every letter; the field's end says there is
 * one (`? 2`, `⊘`) and `↵` shows it. While a word is half typed the last code shown stays, faded, instead of blinking out.
 */

import { Decoration, EditorView, ViewPlugin, WidgetType, keymap, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { Annotation, Prec, StateEffect, StateField, type Extension, type Range } from '@codemirror/state';
import { indentUnit } from '@codemirror/language';
import { makeByteToU16, makeU16ToByte } from '$lib/components/shared/ui/code-editor/highlight';
import { trackAccepted } from '$lib/components/shared/ui/code-editor/accepted-tracking';
import { commandMeta, learnDismissed } from './command-learn';
import { commandHints, commandLearnWord, commandLookup, commandRemember, commandRuleAdd, commandRun, type CommandCode, type CommandHint, type CommandOutcome, type CommandReply } from '$lib/ipc/bennu/commands';
import { projectStore } from '$lib/stores/bennu/project.svelte';
import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
import { bennuUiStore } from '$lib/stores/bennu/ui.svelte';
import { formatBuffer } from '$lib/ipc/bennu/format';
import { bennuCommandsStore } from '$lib/stores/bennu/commands.svelte';
import { bennuDataAskStore } from '$lib/stores/bennu/data-ask.svelte';
import { watchesStore } from '$lib/stores/watches.svelte';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import type { WatchPlan } from '$lib/ipc/watches';
import { runSequence } from '$lib/utils/command-sequence';
import { bennuSequenceHost } from './sequence-bennu';
import { applyChip, correctionKey, fillTemplate, percent, planInsert } from './command-text';
import { badge, buildField, docsPanel, el, fitField, foundPanel, ghostLine, kbd, paintHints, paintMirror, questions, reasons, type Field } from './command-panel';
import { commandIconElement } from './command-icon';

/** The pause before the field asks what to offer under it. */
const HINT_MS = 120;
/** What the command draws. In a state field, not the plugin: block widgets (the ghost under the line, the panel) change
 *  the editor's height, and CodeMirror takes those only from the state. */
const setDecos = StateEffect.define<DecorationSet>();
const decoField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setDecos)) return e.value;
    return tr.docChanged ? value.map(tr.changes) : value;
  },
  provide: (f) => EditorView.decorations.from(f),
});
/** Marks the edit that writes an accepted command, so the plugin does not take it for the user typing elsewhere. */
const written = Annotation.define<boolean>();

/** `docs`: the sections of the manual answering a question, one to pick with the arrows. */
type Phase = 'typing' | 'ghost' | 'ask' | 'silent' | 'actions' | 'docs' | 'found';

/** The commands sent in this session, newest first: the field's history, and what `ancora` runs again. */
const commandHistory: string[] = [];
const HISTORY_MAX = 50;

function remember(text: string) {
  const t = text.trim();
  if (!t) return;
  const at = commandHistory.indexOf(t);
  if (at >= 0) commandHistory.splice(at, 1);
  commandHistory.unshift(t);
  commandHistory.length = Math.min(commandHistory.length, HISTORY_MAX);
}

/** A widget whose DOM is built by the plugin; `version` makes a changed one redraw. */
class DomWidget extends WidgetType {
  constructor(readonly build: () => HTMLElement, readonly version: number, readonly id: string) {
    super();
  }
  eq(other: DomWidget): boolean {
    return other.version === this.version && other.id === this.id;
  }
  toDOM(): HTMLElement {
    return this.build();
  }
  /** Buttons and the badge are ours; a click must not move the editor's caret (which would close the command). */
  ignoreEvent(): boolean {
    return true;
  }
}

/** The field: always the same element, so the input keeps its focus and caret across redraws. */
class FieldWidget extends WidgetType {
  constructor(readonly field: Field) {
    super();
  }
  eq(other: FieldWidget): boolean {
    return other.field === this.field;
  }
  toDOM(): HTMLElement {
    return this.field.root;
  }
  ignoreEvent(): boolean {
    return true;
  }
}

let lastFocused: EditorView | null = null;

class ShortCommand {
  open = false;
  anchor = 0;
  phase: Phase = 'typing';
  /** Where ↑ / ↓ are in the commands sent before; -1 when the field holds what was typed. */
  historyAt = -1;
  text = '';
  /** The last reading of the command. */
  read: CommandReply | null = null;
  /** The last reading that wrote code or named actions: what the ghost shows. */
  live: CommandReply | null = null;
  stale = false;
  pending = false;
  choices: number[] = [];
  remember: boolean[] = [];
  q = 0;
  hit = 0;
  whyOpen = false;
  timer: ReturnType<typeof setTimeout> | undefined;
  seq = 0;
  version = 0;
  field: Field | null = null;
  decorations: DecorationSet = Decoration.none;
  /** What the field offers under it, and which one Tab takes. */
  hints: CommandHint[] = [];
  hintAt = 0;
  /** A hint picked with the arrows: only then does ↵ take it (Tab always does); otherwise ↵ runs the command. */
  hintChosen = false;
  hintTimer: ReturnType<typeof setTimeout> | undefined;
  /** A command written as a comment (`// lista messaggi bozza`): the comment gives way to the code. */
  comment: { from: number; to: number } | null = null;

  constructor(readonly view: EditorView) {}

  update(u: ViewUpdate) {
    if (u.focusChanged && this.view.hasFocus) lastFocused = this.view;
    if (!this.open) return;
    if (u.docChanged) {
      if (u.transactions.some((tr) => tr.annotation(written))) return;
      // typing elsewhere while the code stands in ghost: the command is over; while typing it, the line just moves (the
      // drawing is mapped by the state field)
      if (this.phase !== 'typing' && this.phase !== 'silent') {
        this.close(false, true);
        return;
      }
      this.anchor = u.changes.mapPos(this.anchor);
      if (this.comment) this.comment = { from: u.changes.mapPos(this.comment.from, -1), to: u.changes.mapPos(this.comment.to, 1) };
    } else if (u.selectionSet && this.view.hasFocus && (this.phase === 'ghost' || this.phase === 'ask' || this.phase === 'actions' || this.phase === 'docs')) {
      this.close(false, true);
    }
  }

  destroy() {
    clearTimeout(this.timer);
    if (lastFocused === this.view) lastFocused = null;
  }

  start() {
    if (this.open) this.close(false, false);
    const sel = this.view.state.selection.main;
    this.open = true;
    this.misread = null;
    this.anchor = sel.head;
    this.phase = 'typing';
    this.text = '';
    this.comment = null;
    // the caret on a comment that says what to write: the comment is the command, and the code takes its place
    const line = this.view.state.doc.lineAt(sel.head);
    const said = bennuSettingsStore.commands.comment ? /^(\s*)\/\/\s*(\S.*?)\s*$/.exec(line.text) : null;
    if (said) {
      this.comment = { from: line.from + said[1].length, to: line.to };
      this.anchor = this.comment.from;
      this.text = said[2];
    }
    this.read = this.live = null;
    this.stale = this.pending = this.whyOpen = false;
    this.hints = [];
    this.field = buildField('lista messaggi bozza · metodo che conta i messaggi per stato · apri vulnerabilità');
    this.field.input.value = this.text;
    this.wireField(this.field);
    void bennuCommandsStore.publish(true);
    this.refresh();
    requestAnimationFrame(() => {
      if (this.field) fitField(this.field, this.view.contentDOM);
      this.field?.input.focus();
      if (this.text) void this.run();
    });
    this.scheduleHints(0);
  }

  /** Ends the command. `later` from inside an editor update, where a dispatch is not allowed: the drawing goes next tick. */
  close(focusEditor: boolean, later = false) {
    clearTimeout(this.hintTimer);
    clearTimeout(this.previewTimer);
    this.hints = [];
    // closed with an answer standing and nothing written: passed over
    const shown = this.live?.outcome;
    if (focusEditor && this.open && shown?.kind === 'code') learnDismissed(shown);
    clearTimeout(this.timer);
    this.open = false;
    this.seq++;
    this.field = null;
    this.decorations = Decoration.none;
    this.view.dom.classList.remove('cm-sc-stale');
    const clear = () => { if (!this.open) this.view.dispatch({ effects: setDecos.of(Decoration.none) }); };
    if (later) queueMicrotask(clear);
    else clear();
    if (focusEditor) this.view.focus();
  }

  /** Rebuild the decorations and make the editor draw them. */
  refresh() {
    this.rebuild();
    this.view.dispatch({ effects: setDecos.of(this.decorations) });
  }

  private wireField(f: Field) {
    f.input.addEventListener('input', () => {
      // one line of command: a newline pasted in is a space
      if (/[\r\n]/.test(f.input.value)) {
        const at = f.input.selectionStart;
        f.input.value = f.input.value.replace(/\r?\n/g, ' ');
        f.input.setSelectionRange(at, at);
      }
      this.text = f.input.value;
      fitField(f, this.view.contentDOM);
      if (this.phase === 'silent') this.phase = 'typing';
      this.pending = true;
      if (this.live) this.stale = true;
      this.view.dom.classList.toggle('cm-sc-stale', this.stale);
      paintMirror(f.mirror, this.text, this.read?.words ?? null);
      this.paintState();
      clearTimeout(this.timer);
      // the ghost is not redrawn per keystroke (it is parsed for its colours): it only fades until the reading comes back
      this.timer = setTimeout(() => void this.run(), bennuSettingsStore.commands.debounceMs);
      this.scheduleHints(HINT_MS);
    });
    f.input.addEventListener('keydown', (e) => this.fieldKey(e));
    f.input.addEventListener('scroll', () => { f.mirror.scrollLeft = f.input.scrollLeft; f.mirror.scrollTop = f.input.scrollTop; });
  }

  /** Asks what the field offers for what is typed now, after `wait`. */
  private scheduleHints(wait: number) {
    clearTimeout(this.hintTimer);
    this.hintTimer = setTimeout(() => void this.loadHints(), wait);
  }

  private async loadHints() {
    const f = this.field;
    if (!f || !this.open) return;
    const text = this.text;
    const src = this.view.state.doc.toString();
    const root = projectStore.project?.root ?? '';
    const file = projectStore.activeFilePath ?? '';
    const got = await commandHints(root, file, src, makeU16ToByte(src)(this.anchor), text).catch(() => null);
    if (!got || f !== this.field || text !== this.text) return;
    const wanted = bennuSettingsStore.commands;
    this.hints = text.trim() ? (wanted.hints ? got.complete : []) : wanted.suggest ? got.suggest : [];
    this.hintAt = 0;
    this.hintChosen = false;
    this.paintHints();
  }

  private paintHints() {
    if (this.field) paintHints(this.field.hints, this.hints, this.hintAt, (i) => this.takeHint(i));
  }

  /** A hint taken: a word finishes the one typed; a command fills the field (its `…` is where to go on). */
  private takeHint(i: number) {
    const h = this.hints[i];
    const f = this.field;
    if (!h || !f) return;
    // `@` opens an annotation's name: no space after it
    const gap = h.text.endsWith('@') ? '' : ' ';
    this.text = h.kind === 'command' ? h.text.replace(/\s*…$/, ' ').replace(/…/, '').trimStart() : this.text.replace(/\S*$/, `${h.text}${gap}`);
    f.input.value = this.text;
    f.input.setSelectionRange(this.text.length, this.text.length);
    f.input.dispatchEvent(new Event('input'));
    this.hints = [];
    this.paintHints();
  }

  /** The commands sent before, newest first, walked like a terminal's: ↑ in an empty field, or Alt+↑ / Alt+↓. */
  private historyKey(e: KeyboardEvent): boolean {
    const up = e.key === 'ArrowUp';
    if ((!up && e.key !== 'ArrowDown') || e.ctrlKey || e.metaKey || commandHistory.length === 0) return false;
    const walking = this.historyAt >= 0;
    if (!e.altKey && !(up && this.text.trim() === '' && this.hints.length === 0) && !(walking && this.hints.length === 0)) return false;
    e.preventDefault(); e.stopPropagation();
    this.historyAt = Math.max(-1, Math.min(commandHistory.length - 1, this.historyAt + (up ? 1 : -1)));
    this.setText(this.historyAt >= 0 ? commandHistory[this.historyAt] : '');
    return true;
  }

  /** Types `text` into the field just opened — once it is drawn — and reads it. */
  prefill(text: string) {
    setTimeout(() => this.setText(text), 0);
  }

  private setText(text: string) {
    const f = this.field;
    if (!f) return;
    this.text = text;
    f.input.value = text;
    f.input.setSelectionRange(text.length, text.length);
    f.input.dispatchEvent(new Event('input'));
  }

  private fieldKey(e: KeyboardEvent) {
    if (this.historyKey(e)) return;
    if (e.key.length === 1 || e.key === 'Backspace') this.historyAt = -1;
    const mod = e.ctrlKey || e.metaKey;
    // Ctrl+Space asks the field for its words now — the editor's own completion must not open behind it
    if (mod && (e.code === 'Space' || e.key === ' ')) {
      e.preventDefault(); e.stopPropagation();
      clearTimeout(this.hintTimer);
      void this.loadHints();
      return;
    }
    // editing the text is the input's own: word moves and selections (Ctrl/Option+arrows, Shift, Home/End), deleting, the
    // clipboard and undo go to it and no further — the editor and the window would take them for themselves
    // a wrapped command moves between its lines with the arrows, when no hint list takes them
    const lineMove = (e.key === 'ArrowUp' || e.key === 'ArrowDown') && this.hints.length === 0;
    const editing = ['ArrowLeft', 'ArrowRight', 'Home', 'End', 'Backspace', 'Delete'].includes(e.key) || lineMove
      || (mod && ['a', 'c', 'v', 'x', 'z', 'y'].includes(e.key.toLowerCase()));
    if (editing) {
      e.stopPropagation();
      return;
    }
    // the hints under the field take the arrows and Tab while they show
    if (this.hints.length > 0 && !mod) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault(); e.stopPropagation();
        const n = this.hints.length;
        this.hintAt = (this.hintAt + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
        this.hintChosen = true;
        this.paintHints();
        return;
      }
      // Tab and Enter take the highlighted word, as in the editor's completion; Ctrl+Enter runs the command anyway
      if ((e.key === 'Tab' && !e.shiftKey) || e.key === 'Enter') {
        e.preventDefault(); e.stopPropagation();
        this.takeHint(this.hintAt);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault(); e.stopPropagation();
        this.hints = [];
        this.paintHints();
        return;
      }
    }
    if (e.key === 'Escape') {
      e.preventDefault(); e.stopPropagation();
      this.close(true);
    } else if (e.key === 'Enter') {
      // (Shift+Enter too: the field is one line of command, never a newline)
      e.preventDefault(); e.stopPropagation();
      // the answer takes the place under the field: the hints go, or they would cover it
      this.hints = [];
      this.paintHints();
      void this.finish(mod);
    } else if (e.key === 'Tab' && !e.shiftKey) {
      e.preventDefault(); e.stopPropagation();
      void this.tab();
    } else if (e.altKey && e.shiftKey && e.code === 'KeyW') {
      e.preventDefault(); e.stopPropagation();
      this.whyOpen = !this.whyOpen;
      this.refresh();
    } else if (e.altKey && e.shiftKey && e.code === 'KeyY') {
      e.preventDefault(); e.stopPropagation();
      this.openWhy();
    }
  }

  /** Reads the command now. */
  async run(): Promise<void> {
    clearTimeout(this.timer);
    const mine = ++this.seq;
    const text = this.text;
    if (!text.trim()) {
      this.read = this.live = null;
      this.pending = this.stale = false;
      this.afterRead();
      return;
    }
    this.pending = true;
    const src = this.view.state.doc.toString();
    const root = projectStore.project?.root ?? '';
    const file = projectStore.activeFilePath ?? '';
    let reply: CommandReply | null = null;
    try {
      reply = await commandRun(root, file, src, makeU16ToByte(src)(this.anchor), text);
    } catch {
      reply = null;
    }
    if (mine !== this.seq || !this.open) return;
    this.pending = false;
    const midWord = !/\s$/.test(text);
    this.read = reply;
    if (reply && reply.outcome.kind !== 'silent') {
      const same = this.live?.outcome.kind === reply.outcome.kind && JSON.stringify(this.live.outcome) === JSON.stringify(reply.outcome);
      if (!same) {
        const asks = reply.outcome.kind === 'code' ? reply.outcome.asks : [];
        this.choices = asks.map((a) => a.preselect);
        this.remember = asks.map(() => false);
        this.q = 0;
        this.hit = 0;
      }
      this.live = reply;
      this.stale = false;
    } else if (reply && midWord && this.live) {
      this.stale = true;
    } else {
      this.live = null;
      this.stale = false;
    }
    this.afterRead();
  }

  /** How many things a question about the project finds, counted while it is typed (`⌕ 12`), and the answer's title
   *  (`12 interfacce nel package service`): from the parsed code only, a moment after the typing stops. Keyed by the
   *  question, so a stale count is never shown on another. */
  private previewCount: { key: string; n: number; title: string } | null = null;
  private previewTimer: ReturnType<typeof setTimeout> | undefined;

  private schedulePreview() {
    clearTimeout(this.previewTimer);
    const o = this.read?.outcome;
    if (o?.kind !== 'lookup') return;
    const key = JSON.stringify(o.lookup);
    if (this.previewCount?.key === key) return;
    this.previewTimer = setTimeout(async () => {
      const got = await commandLookup(projectStore.project?.root ?? '', projectStore.activeFilePath ?? '', o.lookup, true).catch(() => null);
      const now = this.read?.outcome;
      if (now?.kind !== 'lookup' || JSON.stringify(now.lookup) !== key) return;
      if (got?.kind === 'found') this.previewCount = { key, n: got.items.length, title: got.title };
      else if (got?.kind === 'answer') this.previewCount = { key, n: 0, title: got.title };
      else return;
      this.refresh();
    }, 450);
  }

  /** The count shown for the question being typed, when there is one for it. */
  private previewFor(lookup: unknown): number | null {
    return this.previewCount?.key === JSON.stringify(lookup) ? this.previewCount.n : null;
  }

  /** The answer's title for the question being typed (`12 interfacce nel package service`), when it is counted. */
  private previewTitle(lookup: unknown): string | null {
    return this.previewCount?.key === JSON.stringify(lookup) ? this.previewCount.title : null;
  }

  private afterRead() {
    this.schedulePreview();
    this.view.dom.classList.toggle('cm-sc-stale', this.stale);
    if (this.field) paintMirror(this.field.mirror, this.text, this.read?.words ?? null);
    this.refresh();
  }

  /** ↵ while typing: done — the question, the silence, the code moved into the line, or the action. */
  async finish(force: boolean) {
    if (this.pending || this.stale || this.read === null) await this.run();
    const o = this.read?.outcome;
    if (!o) return;
    // `ancora`: the last command, read again where the caret is now
    if (o.kind === 'repeat') {
      const last = commandHistory[0];
      if (!last) {
        toastStore.show('Nessun comando da ripetere in questa sessione', 'info');
        return;
      }
      this.setText(last);
      await this.run();
      if (this.read?.outcome.kind !== 'repeat') await this.finish(force);
      return;
    }
    remember(this.text);
    this.historyAt = -1;
    // a watch is started on ↵: the shell keeps it from there
    if (o.kind === 'watch') {
      this.startWatch(o.plan);
      return;
    }
    if (o.kind === 'steps') {
      this.runSteps();
      return;
    }
    // a question for the index is asked now, not while it was typed: what it finds is read like any answer
    if (o.kind === 'lookup') {
      const root = projectStore.project?.root ?? '';
      this.pending = true;
      this.refresh();
      const answer = await commandLookup(root, projectStore.activeFilePath ?? '', o.lookup)
        .catch((e): CommandOutcome => ({ kind: 'silent', why: String(e), chips: [], replace: '', into: '{chip}' }));
      this.pending = false;
      if (this.read) this.read = { words: this.read.words, outcome: answer };
      // a count of nothing, a grouping: the answer is read in the field — the next ↵ closes it
      if (answer.kind === 'answer') {
        this.live = this.read;
        this.phase = 'typing';
        this.refresh();
        return;
      }
      await this.finish(force);
      return;
    }
    // `? quanti ordini oggi`: the number answers in the field — no grid — and the next ↵ closes it
    if (o.kind === 'actions' && o.hits.length === 1 && o.hits[0].id === 'picus-count') {
      this.pending = true;
      this.refresh();
      const answer: CommandOutcome = await bennuDataAskStore
        .count(o.hits[0].arg ?? '')
        .then(({ count, sql }): CommandOutcome => ({ kind: 'answer', title: `${count.toLocaleString()} righe`, lines: [sql], learn: null, why: [] }))
        .catch((e): CommandOutcome => ({ kind: 'silent', why: e instanceof Error ? e.message : String(e), chips: [], replace: '', into: '{chip}' }));
      this.pending = false;
      if (this.read) this.read = { words: this.read.words, outcome: answer };
      this.live = this.read;
      this.phase = answer.kind === 'silent' ? 'silent' : 'typing';
      this.refresh();
      return;
    }
    // an answer is read where it stands; a word taught is kept on ↵
    if (o.kind === 'answer') {
      if (o.learn) {
        const [word, name] = o.learn;
        void commandLearnWord(projectStore.project?.root ?? '', word, name).catch(() => {});
      }
      this.close(true);
      return;
    }
    if (o.kind === 'silent') {
      // not understood: if it is said again in other words and used, these words will mean those
      this.misread = this.text;
      this.phase = 'silent';
      this.live = null;
      this.refresh();
      return;
    }
    this.live = this.read;
    this.stale = false;
    if (o.kind === 'docs') {
      // the sections stay under the field: ↑↓ pick one, ↵ opens it
      this.phase = 'docs';
      this.hit = 0;
    } else if (o.kind === 'found') {
      // what the question found stays under the field: ↑↓ pick one, ↵ opens it where it is declared
      this.phase = 'found';
      this.hit = 0;
    } else if (o.kind === 'actions') {
      if (o.hits.length === 1) {
        this.runAction();
        return;
      }
      this.phase = 'actions';
    } else if (force && o.asks.length === 0) {
      this.accept(true);
      return;
    } else {
      this.phase = o.asks.length > 0 ? 'ask' : 'ghost';
    }
    this.view.focus();
    this.refresh();
  }

  /** Tab while typing takes the ghost as it is; a question, a silence or several actions still need ↵. */
  async tab() {
    if (this.pending || this.stale || this.read === null) await this.run();
    const o = this.read?.outcome;
    if (o?.kind === 'code' && o.asks.length === 0) this.accept(false);
    else if (o?.kind === 'actions' && o.hits.length === 1) this.runAction();
    else if (o?.kind === 'docs') this.openDoc();
    else if (o?.kind === 'found') this.openFound();
    else await this.finish(false);
  }

  accept(force: boolean): boolean {
    const o = this.live?.outcome;
    if (!o) return false;
    if (o.kind === 'actions') return this.runAction();
    if (o.kind === 'docs') return this.openDoc();
    if (o.kind === 'watch') return this.startWatch(o.plan);
    if (o.kind === 'found') return this.openFound();
    if (o.kind !== 'code') return false;
    if (o.danger && !force) {
      const b = this.view.dom.querySelector('.cm-sc-badge');
      b?.classList.remove('cm-sc-shake');
      void (b as HTMLElement | null)?.offsetWidth;
      b?.classList.add('cm-sc-shake');
      return true;
    }
    this.write(o);
    return true;
  }

  /** The wording not understood in this field, kept until another one is understood and used. */
  private misread: string | null = null;

  /** Remembers a correction for the project, when *Learn from corrections* is on. */
  private learnCorrection(kind: 'action' | 'rephrase', label: string, words = this.text) {
    if (!bennuSettingsStore.flc.learn) return;
    void commandRemember(projectStore.project?.root ?? '', correctionKey(kind, words), label, false).catch(() => {});
  }

  /** A command understood and used: the wording not understood before it means this one from now on. */
  private settled() {
    if (this.misread && correctionKey('rephrase', this.misread) !== correctionKey('rephrase', this.text)) this.learnCorrection('rephrase', this.text, this.misread);
    this.misread = null;
  }

  private write(code: CommandCode) {
    this.settled();
    const state = this.view.state;
    const src = state.doc.toString();
    const plan = planInsert(code, this.choices, src, this.anchor, state.facet(indentUnit));
    // a command written as a comment: the comment goes, the code stands in its place
    if (this.comment) {
      const c = this.comment;
      const here = plan.here ? plan.changes.find((ch) => ch.from === this.anchor && ch.to === this.anchor) : undefined;
      if (here) here.to = c.to;
      else plan.changes.push({ from: c.from, to: c.to, insert: '' });
    }
    const root = projectStore.project?.root ?? '';
    code.asks.forEach((a, i) => {
      const opt = a.options[this.choices[i] ?? a.preselect];
      if (opt) void commandRemember(root, a.key, opt.label, this.remember[i] ?? false).catch(() => {});
    });
    this.close(false, true);
    const changes = state.changes(plan.changes);
    const caret = plan.here ? changes.mapPos(plan.here.at, 1) : state.selection.main.head;
    // the code written at the caret is followed until the user is done with it: what became of it is learned from
    const effects: StateEffect<unknown>[] = [setDecos.of(Decoration.none)];
    if (plan.here) {
      const from = changes.mapPos(plan.here.at, -1);
      const ghost = plan.changes[0]?.insert ?? '';
      effects.push(trackAccepted.of({ from, to: from + ghost.length, ghost, meta: commandMeta(code, this.read?.words ?? [], root) }));
    }
    this.view.dispatch({ changes, selection: { anchor: caret }, effects, annotations: written.of(true), scrollIntoView: true, userEvent: 'input.complete' });
    // the code written, laid out in the project's style
    const main = plan.here ? plan.changes[0] : plan.changes.find((c) => c.insert.includes(fillTemplate(code.template, code.asks, this.choices).split('\n')[0]));
    if (main && bennuSettingsStore.commands.format) {
      const from = changes.mapPos(main.from, -1);
      void this.formatWritten(from, from + main.insert.length);
    }
    this.view.focus();
  }

  /** «Why?» in the Short commands window: every call this command could be, here, with its score — to say which was
   *  meant. */
  openWhy(): boolean {
    if (!this.open || !this.text.trim()) return false;
    const src = this.view.state.doc.toString();
    const file = projectStore.activeFilePath ?? '';
    bennuUiStore.openCommands({ command: this.text, context: { file, source: src, offset: makeU16ToByte(src)(this.anchor) } });
    this.close(false, true);
    return true;
  }

  /** Lays out `from..to` with the formatter, if the document has not moved on meanwhile. */
  private async formatWritten(from: number, to: number) {
    const view = this.view;
    const file = projectStore.activeFilePath;
    if (!file) return;
    const src = view.state.doc.toString();
    const toByte = makeU16ToByte(src);
    const edits = await formatBuffer(file, src, undefined, undefined, { start: toByte(from), end: toByte(to) }).catch(() => []);
    if (!edits.length || view.state.doc.toString() !== src) return;
    const toU16 = makeByteToU16(src);
    view.dispatch({ changes: edits.map((e) => ({ from: toU16(e.start), to: toU16(e.end), insert: e.new_text })), annotations: written.of(true), userEvent: 'input.format' });
  }

  /** Runs the actions one after the other — each where the palette would — and keeps the sequence as a macro when the
   *  command named it. */
  private runSteps(): boolean {
    const o = this.read?.outcome;
    if (o?.kind !== 'steps') return false;
    this.settled();
    this.close(true);
    // in the background: a step may wait minutes for the tests it started
    void runSequence(o.steps, bennuSequenceHost).then((r) => {
      if (r.missing.length > 0) toastStore.show(`Non disponibili qui ora: ${r.missing.join(', ')}`, 'error');
      if (r.stoppedAfter) toastStore.show(`Sequenza fermata: «${r.stoppedAfter}» non è andata a buon fine`, 'warning');
    });
    if (o.save_as) {
      const name = o.save_as.split(' fa:')[0];
      commandRuleAdd(projectStore.project?.root ?? '', !o.save_global, o.save_as)
        .then(() => toastStore.show(`Salvato: «${name}» ora esegue la sequenza${o.save_global ? ' in ogni progetto' : ''}`, 'success'))
        .catch((e) => toastStore.show(`Macro non salvata: ${e}`, 'error'));
    }
    return true;
  }

  /** Opens the thing picked among what the question found, where it is declared. */
  openFound(): boolean {
    const o = this.live?.outcome ?? this.read?.outcome;
    if (o?.kind !== 'found') return false;
    const item = o.items[this.hit] ?? o.items[0];
    this.close(true);
    if (item?.file) {
      void projectStore.openFile(item.file).then(() => {
        if (item.line) bennuUiStore.requestGoto(item.line, 1);
      });
    }
    return true;
  }

  /** Hands the watch to the shell, which keeps it — and reports back to this window when it fires. */
  private startWatch(plan: WatchPlan): boolean {
    this.settled();
    this.close(true);
    watchesStore
      .add(plan, 'bennu', projectStore.project?.root ?? '')
      .then(() => toastStore.show(`In attesa: ${plan.summary}`, 'success'))
      .catch((e) => toastStore.show(`Osservazione non avviata: ${e}`, 'error'));
    return true;
  }

  runAction(): boolean {
    const o = this.live?.outcome ?? this.read?.outcome;
    if (o?.kind !== 'actions') return false;
    const hit = o.hits[this.hit] ?? o.hits[0];
    // of several rows, the one picked is offered first for these words next time
    if (hit && o.hits.length > 1 && hit.id !== 'prefill-command') this.learnCorrection('action', hit.id);
    this.settled();
    this.close(true);
    if (hit && !bennuCommandsStore.run(hit.id, hit.arg)) {
      // the window has no such action now (its condition is false): say so where the command was
      console.warn(`short command: action ${hit.id} is not available here`);
    }
    return true;
  }

  /** Opens the section of the manual picked: its page in the docs panel. */
  openDoc(): boolean {
    const o = this.live?.outcome ?? this.read?.outcome;
    if (o?.kind !== 'docs') return false;
    const hit = o.hits[this.hit] ?? o.hits[0];
    this.close(true);
    if (hit) bennuCommandsStore.run(`docs:${hit.page_id}`);
    return true;
  }

  /** Keys while the ghost stands (the editor has the focus). */
  key(name: string): boolean {
    if (!this.open || this.phase === 'typing' || this.phase === 'silent') return false;
    const o = this.live?.outcome;
    if (name === 'Escape') {
      this.phase = 'typing';
      this.refresh();
      requestAnimationFrame(() => this.field?.input.focus());
      return true;
    }
    if (name === 'Tab' || name === 'Enter') return this.accept(false);
    if (name === 'Mod-Enter') return this.accept(true);
    // what a question found, as text: one line each, `label — detail — file:line`
    if (name === 'Mod-c') {
      if (this.phase !== 'found' || o?.kind !== 'found') return false;
      const text = o.items.map((i) => `${i.label} — ${i.detail} — ${i.file}${i.line ? `:${i.line}` : ''}`).join('\n');
      void navigator.clipboard.writeText(`${o.title}\n${text}\n`).then(() => toastStore.show(`Copiati ${o.items.length} risultati`, 'success'));
      return true;
    }
    if (name === 'Alt-Shift-w') {
      this.whyOpen = !this.whyOpen;
      this.refresh();
      return true;
    }
    if ((this.phase === 'actions' && o?.kind === 'actions') || (this.phase === 'docs' && o?.kind === 'docs') || (this.phase === 'found' && o?.kind === 'found')) {
      const n = o.kind === 'found' ? o.items.length : o.hits.length;
      if (name === 'ArrowDown') this.hit = (this.hit + 1) % n;
      else if (name === 'ArrowUp') this.hit = (this.hit + n - 1) % n;
      else return false;
      this.refresh();
      return true;
    }
    if (this.phase === 'ask' && o?.kind === 'code' && o.asks.length > 0) {
      const asks = o.asks;
      const n = asks[this.q].options.length;
      const cur = this.choices[this.q] ?? asks[this.q].preselect;
      if (name === 'ArrowDown') this.choices[this.q] = (cur + 1) % n;
      else if (name === 'ArrowUp') this.choices[this.q] = (cur + n - 1) % n;
      else if (name === 'ArrowRight') this.q = (this.q + 1) % asks.length;
      else if (name === 'ArrowLeft') this.q = (this.q + asks.length - 1) % asks.length;
      else if (/^Alt-[1-9]$/.test(name)) {
        const i = Number(name.slice(4)) - 1;
        if (i >= n) return false;
        this.choices[this.q] = i;
      } else return false;
      this.refresh();
      return true;
    }
    return false;
  }

  private paintState() {
    const f = this.field;
    if (!f) return;
    const o = this.read?.outcome;
    const midWord = this.text && !/\s$/.test(this.text);
    let cls = '';
    let label = '';
    let title = '';
    if (this.pending) [label, title] = ['…', 'sto leggendo'];
    else if (!o) [label, title] = ['', ''];
    else if (o.kind === 'silent') [cls, label, title] = midWord ? ['', '…', 'parola a metà'] : ['off', '⊘', 'non scrivo niente: ↵ per il motivo'];
    else if (o.kind === 'answer') [cls, label, title] = ['act', o.learn ? '✎' : 'ℹ', o.learn ? '↵ la impara' : 'una risposta: ↵ chiude'];
    else if (o.kind === 'docs') [cls, label, title] = ['act', `? ${o.hits.length}`, 'dalla documentazione: ↵ per scegliere la pagina'];
    else if (o.kind === 'watch') [cls, label, title] = ['act', '◷', 'un’osservazione: ↵ la avvia'];
    else if (o.kind === 'steps') [cls, label, title] = ['act', `▶ ×${o.steps.length}`, o.save_as ? '↵ le esegue e salva la macro' : '↵ le esegue in fila'];
    else if (o.kind === 'lookup') {
      const n = this.previewFor(o.lookup);
      [cls, label, title] = ['act', n === null ? '⌕' : `⌕ ${n}`, n === null ? '↵ cerca nel progetto' : `${n} trovati finora: ↵ per l’elenco`];
    }
    else if (o.kind === 'repeat') [cls, label, title] = ['act', '↻', '↵ ripete l’ultimo comando'];
    else if (o.kind === 'found') [cls, label, title] = ['act', `⌕ ${o.items.length}`, '↵ per scegliere'];
    else if (o.kind === 'actions') [cls, label, title] = ['act', o.hits.length > 1 ? `▶ ${o.hits.length}` : '▶', o.hits.length > 1 ? 'più azioni: ↵ per scegliere' : '↵ la esegue'];
    else if (o.asks.length > 0) [cls, label, title] = ['ask', `? ${o.asks.length}`, o.asks.length > 1 ? `${o.asks.length} domande: ↵` : 'una domanda: ↵'];
    else [cls, label, title] = [o.confidence >= 0.8 ? 'ok' : o.confidence >= 0.6 ? 'mid' : 'low', percent(o.confidence), 'Tab accetta'];
    f.state.className = `cm-sc-state${cls ? ` cm-sc-st-${cls}` : ''}`;
    f.state.textContent = label;
    f.state.title = title;
    f.state.hidden = !label;
  }

  private rebuild() {
    if (!this.open) {
      this.decorations = Decoration.none;
      return;
    }
    this.version++;
    const v = this.version;
    const view = this.view;
    const doc = view.state.doc;
    const decos: Range<Decoration>[] = [];
    const typing = this.phase === 'typing' || this.phase === 'silent';
    const anchorLine = doc.lineAt(this.anchor);
    const indent = /^[ \t]*/.exec(anchorLine.text)?.[0] ?? '';
    if (typing && this.field) {
      decos.push(Decoration.widget({ widget: new FieldWidget(this.field), side: 1 }).range(this.anchor));
      this.paintState();
    }
    const o = this.live?.outcome;
    let panelAt = anchorLine.to;
    if (o?.kind === 'code') {
      const code = fillTemplate(o.template, o.asks, this.choices);
      const lines = code.split('\n');
      const extra = o.danger ? 'elimina TUTTO' : o.inject ? '+ campo' : '';
      const badgeEl = () => {
        const b = badge(o.confidence, extra);
        b.addEventListener('mousedown', (e) => { e.preventDefault(); this.whyOpen = !this.whyOpen; this.refresh(); });
        return b;
      };
      const rowCls = `cm-sc-row${o.danger ? ' cm-sc-danger' : ''}`;
      if (o.placement === 'here') {
        const stmts = lines;
        if (typing) {
          decos.push(Decoration.widget({
            widget: new DomWidget(() => {
              const box = el('div', rowCls);
              stmts.forEach((l, i) => {
                const row = el('div');
                row.append(ghostLine(view, l, this.anchor, indent));
                if (i === 0) row.append(badgeEl());
                box.append(row);
              });
              return box;
            }, v, 'ghost'),
            block: true,
            side: 1,
          }).range(anchorLine.to));
        } else {
          decos.push(Decoration.widget({
            widget: new DomWidget(() => {
              const span = el('span', 'cm-sc-inline');
              span.append(ghostLine(view, stmts[0], this.anchor, ''), badgeEl());
              return span;
            }, v, 'ghost-inline'),
            side: 1,
          }).range(this.anchor));
          if (stmts.length > 1) {
            decos.push(Decoration.widget({
              widget: new DomWidget(() => {
                const box = el('div', rowCls);
                stmts.slice(1).forEach((l) => { const row = el('div'); row.append(ghostLine(view, l, this.anchor, indent)); box.append(row); });
                return box;
              }, v, 'ghost-rest'),
              block: true,
              side: 1,
            }).range(anchorLine.to));
          }
        }
      }
      // where a new member goes: the method asked for, and/or the helper the code calls (a sorting algorithm)
      const memberLines = [...(o.placement === 'member' ? lines : []), ...(o.extra_member ? [...(o.placement === 'member' ? [''] : []), ...o.extra_member.split('\n')] : [])];
      if (memberLines.length > 0) {
        const src = doc.toString();
        const at = Math.min(makeByteToU16(src)(o.member_at), doc.length);
        const beforeBrace = src[at] === '}';
        const memberLine = doc.lineAt(at);
        const mIndent = (/^[ \t]*/.exec(memberLine.text)?.[0] ?? '') + (beforeBrace ? view.state.facet(indentUnit) : '');
        if (!typing && o.placement === 'member') {
          decos.push(Decoration.widget({
            widget: new DomWidget(() => {
              const m = el('span', 'cm-sc-marker');
              m.append(commandIconElement(12), ` ${this.text} → nuovo membro più sotto`);
              return m;
            }, v, 'marker'),
            side: 1,
          }).range(this.anchor));
        }
        const pos = beforeBrace ? memberLine.from : memberLine.to;
        decos.push(Decoration.widget({
          widget: new DomWidget(() => {
            const box = el('div', rowCls);
            if (!beforeBrace) box.append(el('div', '', ' '));
            memberLines.forEach((l, i) => {
              const row = el('div');
              row.append(ghostLine(view, l, pos, l ? mIndent : ''));
              // the badge sits on the first line of the code asked for: here at the caret when only the helper comes down here
              if (i === 0 && o.placement === 'member') row.append(badgeEl());
              box.append(row);
            });
            return box;
          }, v, 'member'),
          block: true,
          side: beforeBrace ? -1 : 1,
        }).range(pos));
        if (!typing && o.placement === 'member') panelAt = beforeBrace ? memberLine.from : memberLine.to;
      }
      if (o.inject) {
        const src = doc.toString();
        const at = Math.min(makeByteToU16(src)(o.inject_at), doc.length);
        const line = doc.lineAt(at);
        decos.push(Decoration.widget({
          widget: new DomWidget(() => {
            const box = el('div', 'cm-sc-row');
            const fieldIndent = /^[ \t]*/.exec(line.text)?.[0] || view.state.facet(indentUnit);
            for (const l of (o.inject ?? '').split('\n')) {
              const row = el('div');
              row.append(ghostLine(view, l, line.to, fieldIndent));
              box.append(row);
            }
            return box;
          }, v, 'inject'),
          block: true,
          side: 1,
        }).range(line.to));
      }
    } else if (o?.kind === 'actions' && (typing || this.phase === 'actions')) {
      decos.push(Decoration.widget({
        widget: new DomWidget(() => {
          const box = el('div', 'cm-sc-row cm-sc-action');
          const hits = this.phase === 'actions' ? o.hits : o.hits.slice(0, 1);
          hits.forEach((h, i) => {
            const row = el('div', `cm-sc-hit${this.phase === 'actions' && i === this.hit ? ' cm-sc-sel' : ''}`);
            row.append(indent, el('span', 'cm-sc-play', '▶ '), el('span', '', h.title));
            if (i === 0 && this.phase !== 'actions') row.append(el('span', 'cm-sc-hint', o.hits.length > 1 ? `  e altre ${o.hits.length - 1}: ↵ per scegliere` : '  ↵ per eseguirla'));
            row.addEventListener('mousedown', (e) => { e.preventDefault(); this.hit = i; this.runAction(); });
            box.append(row);
          });
          return box;
        }, v, 'actions'),
        block: true,
        side: 1,
      }).range(anchorLine.to));
    }
    const panel = this.panel();
    if (panel) {
      decos.push(Decoration.widget({ widget: new DomWidget(panel, v, 'panel'), block: true, side: 2 }).range(panelAt));
    }
    this.decorations = Decoration.set(decos, true);
  }

  /** The panel under the ghost, or `null` when nothing needs saying. */
  private panel(): (() => HTMLElement) | null {
    const o = this.live?.outcome;
    const r = this.read?.outcome;
    // the manual's sections show as the question is typed, like an answer; picked with ↑↓ once ↵ moved to them
    const d = this.phase === 'docs' && o?.kind === 'docs' ? o : r?.kind === 'docs' ? r : null;
    if (d) {
      const picking = this.phase === 'docs';
      return () => docsPanel(d.hits, picking ? this.hit : -1, picking, (i) => { this.hit = i; this.openDoc(); });
    }
    // what a question found, picked with ↑↓
    if (this.phase === 'found' && o?.kind === 'found') {
      return () => foundPanel(o.title, o.items, this.hit, true, (i) => { this.hit = i; this.openFound(); });
    }
    // a sequence, and a question for the index, show what was understood before ↵
    if (r?.kind === 'steps' || r?.kind === 'lookup') {
      return () => {
        const p = el('div', 'cm-sc-panel cm-sc-answer');
        const title = r.kind === 'steps' ? r.steps.map((s) => s.title).join('  →  ') : (r.why[0]?.text ?? '');
        p.append(el('div', 'cm-sc-title', title));
        if (r.kind === 'steps' && r.save_as) p.append(el('div', 'cm-sc-answer-line', `salvata come: ${r.save_as}`));
        // a typo read as a word (`«interfacie» letto come «interfacce»`), and what the parsed code answers already
        if (r.kind === 'lookup') {
          for (const w of r.why.slice(1)) p.append(el('div', 'cm-sc-answer-line', w.text));
          const counted = this.previewTitle(r.lookup);
          if (counted) p.append(el('div', 'cm-sc-answer-line', counted));
        }
        const keys = el('div', 'cm-sc-keys-row');
        keys.append(kbd('↵'), el('span', '', r.kind === 'steps' ? ' le esegue  ·  ' : ' cerca  ·  '), kbd('Esc'), el('span', '', ' torna al codice'));
        p.append(keys);
        return p;
      };
    }
    // a watch shows what was understood as it is typed: what it waits for, what it will do
    if (r?.kind === 'watch') {
      return () => {
        const p = el('div', 'cm-sc-panel cm-sc-answer');
        p.append(el('div', 'cm-sc-title', r.plan.summary));
        const keys = el('div', 'cm-sc-keys-row');
        keys.append(kbd('↵'), el('span', '', ' la avvia  ·  '), kbd('Esc'), el('span', '', ' torna al codice'));
        p.append(keys);
        return p;
      };
    }
    // an answer shows as it is typed: it costs nothing to read
    if (r?.kind === 'answer') {
      return () => {
        const p = el('div', 'cm-sc-panel cm-sc-answer');
        p.append(el('div', 'cm-sc-title', r.title));
        for (const l of r.lines) p.append(el('div', 'cm-sc-answer-line', l));
        const keys = el('div', 'cm-sc-keys-row');
        keys.append(kbd('↵'), el('span', '', r.learn ? ' la impara  ·  ' : ' chiude  ·  '), kbd('Esc'), el('span', '', ' torna al codice'));
        p.append(keys);
        return p;
      };
    }
    if (this.phase === 'silent' && r?.kind === 'silent') {
      return () => {
        const p = el('div', 'cm-sc-panel');
        p.append(el('div', 'cm-sc-title', 'Non scrivo niente.'), el('div', '', r.why));
        // what the sentence looks like, when no reader understood it: said even with no words to offer
        if (r.hint && r.chips.length === 0) p.append(el('div', 'cm-sc-hint', r.hint));
        if (r.chips.length > 0) {
          const chips = el('div', 'cm-sc-chips');
          if (r.hint) chips.append(el('span', 'cm-sc-hint', r.hint));
          for (const c of r.chips) {
            const b = el('button', 'cm-sc-chip', c);
            b.type = 'button';
            b.addEventListener('mousedown', (e) => {
              e.preventDefault();
              this.text = applyChip(this.text, r.replace, r.into, c);
              if (this.field) this.field.input.value = this.text;
              this.phase = 'typing';
              void this.run();
              requestAnimationFrame(() => this.field?.input.focus());
            });
            chips.append(b);
          }
          p.append(chips);
        }
        const keys = el('div', 'cm-sc-keys-row');
        keys.append(el('span', '', 'correggi e '), kbd('↵'), el('span', '', '  ·  '), kbd('Esc'), el('span', '', ' chiude'));
        p.append(keys);
        return p;
      };
    }
    if (this.phase === 'ask' && o?.kind === 'code' && o.asks.length > 0) {
      return () => {
        const p = el('div', 'cm-sc-panel cm-sc-ask');
        p.append(questions(o.asks, this.choices, this.q, this.remember, (q, i) => { this.q = q; this.choices[q] = i; this.refresh(); }, (q, on) => { this.remember[q] = on; }));
        const keys = el('div', 'cm-sc-keys-row');
        keys.append(kbd('↑', '↓'), el('span', '', ' / '), kbd('Alt', '1'), el('span', '', ' scegli  ·  '));
        if (o.asks.length > 1) keys.append(kbd('←', '→'), el('span', '', ' domanda  ·  '));
        keys.append(kbd('Tab'), el('span', '', ' accetta  ·  '), kbd('Esc'), el('span', '', ' torna al comando'));
        p.append(keys);
        if (this.whyOpen) p.append(reasons(o.understood, o.why, o.imports));
        return p;
      };
    }
    if (!o || o.kind === 'silent') return null;
    const why = this.whyOpen;
    const danger = o.kind === 'code' && o.danger && this.phase === 'ghost';
    const inject = o.kind === 'code' && o.inject && this.phase === 'ghost' && !why;
    if (!why && !danger && !inject) return null;
    return () => {
      const p = el('div', `cm-sc-panel${danger ? ' cm-sc-danger-panel' : ''}`);
      if (why) p.append(o.kind === 'code' ? reasons(o.understood, o.why, o.imports) : reasons('', o.why, []));
      if (danger) {
        const d = el('div');
        d.append(el('b', '', 'Nessun valore restringe il filtro: elimina tutto. '), kbd('Tab'), el('span', '', ' non basta: '), kbd('Ctrl', '↵'), el('span', '', ' per accettarlo, oppure '), kbd('Esc'), el('span', '', ' e aggiungi un valore.'));
        p.append(d);
      }
      if (inject && o.kind === 'code') {
        const ctor = (o.extra_edits?.length ?? 0) > 0 ? ' e al costruttore (parametro e assegnazione)' : '';
        p.append(el('div', 'cm-sc-note', `Accettando aggiungo anche ${(o.inject ?? '').replace('\n', ' ')} fra i campi${ctor}.`));
      }
      return p;
    };
  }
}

const shortCommandPlugin = ViewPlugin.fromClass(ShortCommand);

/** «Why?» with no command typed: the window's Why, at the caret, for a command to write there. */
function openWhyHere(view: EditorView): boolean {
  if (!bennuSettingsStore.commands.enabled) return false;
  const src = view.state.doc.toString();
  bennuUiStore.openCommands({ tab: 'why', context: { file: projectStore.activeFilePath ?? '', source: src, offset: makeU16ToByte(src)(view.state.selection.main.head) } });
  return true;
}

/** Opens the field at the caret of `view`, with `text` already typed in it when given. */
export function openShortCommand(view: EditorView, text?: string): boolean {
  if (!bennuSettingsStore.commands.enabled) return false;
  const p = view.plugin(shortCommandPlugin);
  if (!p) return false;
  p.start();
  if (text) p.prefill(text);
  return true;
}

bennuCommandsStore.bindOpener((text) => (lastFocused ? openShortCommand(lastFocused, text) : false));

const ghostKey = (name: string) => (view: EditorView) => view.plugin(shortCommandPlugin)?.key(name) ?? false;

const theme = EditorView.baseTheme({
  '.cm-sc-field': {
    display: 'inline-flex', alignItems: 'flex-start', gap: '6px', verticalAlign: 'top',
    background: 'var(--bg-input, #111c2d)', border: '1px solid var(--border-focus, var(--accent))', borderRadius: '5px',
    padding: '0 5px', margin: '0 2px', lineHeight: 'inherit', position: 'relative',
  },
  '.cm-sc-icon': { color: 'var(--accent)', display: 'inline-flex', userSelect: 'none' },
  // the spark of the field's mark turns slowly and bobs a little. The periods are the app's fast duration scaled (6 s and
  // 2.4 s at the default speed), so the app's animation setting slows them, and switching animations off stops them
  '@keyframes cm-sc-spin': { from: { transform: 'rotate(0deg)' }, to: { transform: 'rotate(360deg)' } },
  '@keyframes cm-sc-bob': { '0%, 100%': { transform: 'translateY(0.6px)' }, '50%': { transform: 'translateY(-1.4px)' } },
  '.cm-sc-spark-spin, .cm-sc-spark-bob': { transformBox: 'fill-box', transformOrigin: 'center' },
  '.cm-sc-icon .cm-sc-spark-spin': { animation: 'cm-sc-spin calc(var(--anim-dur-fast, 80ms) * 75) linear infinite' },
  '.cm-sc-icon .cm-sc-spark-bob': { animation: 'cm-sc-bob calc(var(--anim-dur-fast, 80ms) * 30) ease-in-out infinite' },
  '.cm-sc-wrap': { position: 'relative', display: 'inline-block' },
  // the mirror wraps exactly as the text area does, so the coloured words stay under the typed ones
  '.cm-sc-mirror': { position: 'absolute', inset: '0', whiteSpace: 'pre-wrap', overflowWrap: 'anywhere', pointerEvents: 'none', overflow: 'hidden', font: 'inherit', lineHeight: 'inherit' },
  // sized to its content: it widens with the command up to the line's end (`fitField`), then wraps and grows down
  '.cm-sc-input': {
    font: 'inherit', lineHeight: 'inherit', background: 'transparent', border: '0', outline: 'none', color: 'transparent', caretColor: 'var(--text-primary)',
    display: 'block', fieldSizing: 'content', minWidth: '46ch', resize: 'none', overflow: 'hidden',
    whiteSpace: 'pre-wrap', overflowWrap: 'anywhere', padding: '0', margin: '0',
  },
  '.cm-sc-input::placeholder': { color: 'var(--text-disabled)', fontStyle: 'italic' },
  // CodeMirror sets a focused element's caret to its text colour, !important: ours is transparent (the coloured words are
  // the mirror under it), so the caret would vanish
  '.cm-content .cm-sc-input:focus': { caretColor: 'var(--text-primary) !important' },
  '.cm-sc-hints': { display: 'none' },
  '.cm-sc-hints.cm-sc-hints-on': {
    display: 'flex', flexDirection: 'column', position: 'absolute', top: '100%', left: '22px', zIndex: '20', marginTop: '3px', minWidth: '260px', maxWidth: '520px',
    background: 'var(--bg-elevated)', border: '1px solid var(--border-subtle)', borderRadius: '6px', boxShadow: 'var(--shadow-md, 0 6px 18px rgba(0,0,0,.35))', padding: '3px',
  },
  '.cm-sc-sugg': { display: 'flex', gap: '10px', alignItems: 'baseline', padding: '2px 8px', borderRadius: '4px', cursor: 'pointer', whiteSpace: 'nowrap' },
  '.cm-sc-sugg-sel': { background: 'var(--bg-selected, var(--accent-subtle))' },
  '.cm-sc-sugg-text': { color: 'var(--text-primary)' },
  '.cm-sc-sugg-detail': { marginLeft: 'auto', fontSize: '0.85em', color: 'var(--text-muted)', overflow: 'hidden', textOverflow: 'ellipsis' },
  '.cm-sc-h-value .cm-sc-sugg-text': { color: 'var(--success)' },
  '.cm-sc-h-field .cm-sc-sugg-text': { color: 'var(--warning)' },
  '.cm-sc-h-verb .cm-sc-sugg-text, .cm-sc-h-command .cm-sc-sugg-text': { color: 'var(--info)' },
  '.cm-sc-h-var .cm-sc-sugg-text, .cm-sc-h-subject .cm-sc-sugg-text': { color: 'var(--syntax-type, #4d9be6)' },
  '.cm-sc-h-doc .cm-sc-sugg-text': { color: 'var(--text-secondary)' },
  '.cm-sc-state': { fontSize: '0.8em', fontWeight: '600', padding: '0 7px', borderRadius: '99px', color: 'var(--text-muted)', background: 'var(--bg-hover)', minWidth: '24px', textAlign: 'center' },
  '.cm-sc-st-ok': { color: 'var(--success)', background: 'var(--success-subtle)' },
  '.cm-sc-st-mid': { color: 'var(--warning)', background: 'var(--warning-subtle)' },
  '.cm-sc-st-low': { color: 'var(--error)', background: 'var(--error-subtle)' },
  '.cm-sc-st-ask': { color: 'var(--info)', background: 'var(--info-subtle)' },
  '.cm-sc-st-act': { color: 'var(--accent)', background: 'var(--accent-subtle)' },
  '.cm-sc-st-off': { color: 'var(--error)', background: 'transparent' },
  '.cm-sc-w-verb, .cm-sc-w-action': { color: 'var(--info)' },
  '.cm-sc-w-entity': { color: 'var(--syntax-type, #4d9be6)' },
  '.cm-sc-w-field': { color: 'var(--syntax-field, #9876aa)' },
  '.cm-sc-w-value, .cm-sc-w-var': { color: 'var(--success)' },
  '.cm-sc-w-text': { color: 'var(--syntax-string, #6a8759)' },
  '.cm-sc-w-filler, .cm-sc-w-sep': { color: 'var(--text-muted)' },
  '.cm-sc-w-neg': { color: 'var(--error)', fontWeight: '600' },
  '.cm-sc-w-fixed': { color: 'var(--warning)', textDecoration: 'underline dotted' },
  '.cm-sc-w-unknown': { color: 'var(--error)', textDecoration: 'underline wavy' },
  // the ghost: the real colours, faded; a bar on its lines says it is not written yet
  '.cm-sc-row': { boxShadow: 'inset 2px 0 var(--accent)', background: 'var(--accent-subtle)', whiteSpace: 'pre' },
  '.cm-sc-row.cm-sc-danger': { boxShadow: 'inset 2px 0 var(--error)', background: 'var(--error-subtle)' },
  '.cm-sc-ghost': { opacity: '0.55', fontStyle: 'italic', color: 'var(--text-secondary)', transition: 'opacity .12s' },
  '&.cm-sc-stale .cm-sc-ghost': { opacity: '0.25' },
  '.cm-sc-inline': { whiteSpace: 'pre' },
  '.cm-sc-marker': { color: 'var(--text-muted)', fontSize: '0.9em', border: '1px dashed var(--border)', borderRadius: '5px', padding: '0 6px', display: 'inline-flex', alignItems: 'center', gap: '4px' },
  '.cm-sc-badge': {
    display: 'inline-flex', alignItems: 'center', marginLeft: '12px', fontSize: '0.8em', fontWeight: '600', fontStyle: 'normal',
    padding: '0 8px', borderRadius: '99px', border: '1px solid currentColor', cursor: 'pointer', opacity: '0.95',
  },
  '.cm-sc-badge.cm-sc-ok': { color: 'var(--success)', background: 'var(--success-subtle)' },
  '.cm-sc-badge.cm-sc-mid': { color: 'var(--warning)', background: 'var(--warning-subtle)' },
  '.cm-sc-badge.cm-sc-low': { color: 'var(--error)', background: 'var(--error-subtle)' },
  '.cm-sc-badge-extra': { fontWeight: '400', color: 'var(--text-muted)' },
  '.cm-sc-shake': { animation: 'cm-sc-shake .22s' },
  '@keyframes cm-sc-shake': { '25%': { transform: 'translateX(-4px)' }, '75%': { transform: 'translateX(4px)' } },
  '.cm-sc-action': { color: 'var(--text-primary)' },
  '.cm-sc-hit': { cursor: 'pointer', padding: '0 4px' },
  '.cm-sc-hit.cm-sc-sel': { background: 'var(--accent-subtle)', outline: '1px solid var(--accent)' },
  '.cm-sc-play': { color: 'var(--accent)' },
  '.cm-sc-hint': { color: 'var(--text-muted)', fontStyle: 'italic' },
  '.cm-sc-panel': {
    margin: '4px 0 6px 2.5em', maxWidth: '680px', padding: '8px 11px', borderRadius: '8px', whiteSpace: 'normal',
    background: 'var(--bg-elevated)', border: '1px solid var(--border)', boxShadow: '0 8px 24px rgba(0,0,0,.35)',
    fontFamily: 'var(--font-ui, system-ui, sans-serif)', fontSize: '12.5px', lineHeight: '1.45', display: 'flex', flexDirection: 'column', gap: '7px',
  },
  '.cm-sc-ask': { borderColor: 'var(--info)' },
  '.cm-sc-danger-panel': { borderColor: 'var(--error)' },
  '.cm-sc-title, .cm-sc-qhead': { fontWeight: '600' },
  '.cm-sc-n': { color: 'var(--text-muted)', fontWeight: '400' },
  '.cm-sc-q': { display: 'flex', flexDirection: 'column', gap: '4px', padding: '5px 7px', borderRadius: '6px', border: '1px solid transparent' },
  '.cm-sc-q.cm-sc-on': { borderColor: 'var(--info)', background: 'var(--info-subtle)' },
  '.cm-sc-opts': { display: 'flex', flexDirection: 'column', gap: '2px' },
  '.cm-sc-opt': {
    display: 'flex', gap: '10px', alignItems: 'center', textAlign: 'left', padding: '3px 8px', borderRadius: '6px',
    border: '1px solid transparent', background: 'transparent', color: 'var(--text-primary)', cursor: 'pointer', font: 'inherit',
  },
  '.cm-sc-opt:hover': { background: 'var(--bg-hover)' },
  '.cm-sc-opt.cm-sc-sel': { borderColor: 'var(--accent)', background: 'var(--accent-subtle)' },
  '.cm-sc-k': { color: 'var(--text-muted)', width: '12px', fontFamily: 'var(--font-mono, monospace)' },
  '.cm-sc-d': { color: 'var(--text-muted)' },
  '.cm-sc-remember': { display: 'flex', gap: '6px', alignItems: 'center', color: 'var(--text-muted)', cursor: 'pointer' },
  '.cm-sc-chips': { display: 'flex', flexWrap: 'wrap', gap: '5px', alignItems: 'center' },
  '.cm-sc-chip': { padding: '1px 9px', borderRadius: '99px', border: '1px solid var(--border)', background: 'var(--bg-base)', color: 'var(--text-primary)', cursor: 'pointer', font: 'inherit' },
  '.cm-sc-chip:hover': { borderColor: 'var(--accent)' },
  '.cm-sc-keys-row': { color: 'var(--text-muted)', fontSize: '11.5px' },
  '.cm-sc-keys kbd': { fontFamily: 'var(--font-mono, monospace)', fontSize: '10.5px', padding: '0 4px', border: '1px solid var(--border)', borderBottomWidth: '2px', borderRadius: '4px', marginRight: '2px' },
  '.cm-sc-why ul': { listStyle: 'none', margin: '4px 0 0', padding: '0' },
  '.cm-sc-why li': { display: 'flex', gap: '8px', color: 'var(--text-secondary)' },
  '.cm-sc-cost': { color: 'var(--warning)', width: '40px', textAlign: 'right', flex: 'none', fontFamily: 'var(--font-mono, monospace)' },
  '.cm-sc-understood': { color: 'var(--text-secondary)' },
  '.cm-sc-note': { color: 'var(--text-muted)' },
  '.cm-sc-answer-line': { color: 'var(--text-secondary)', whiteSpace: 'pre-wrap' },
  '.cm-sc-docs': { borderColor: 'var(--info)' },
  '.cm-sc-doc': {
    display: 'flex', flexDirection: 'column', gap: '2px', textAlign: 'left', padding: '4px 8px', borderRadius: '6px',
    border: '1px solid transparent', background: 'transparent', color: 'var(--text-primary)', cursor: 'pointer', font: 'inherit',
  },
  '.cm-sc-doc:hover': { background: 'var(--bg-hover)' },
  '.cm-sc-doc.cm-sc-sel': { borderColor: 'var(--accent)', background: 'var(--accent-subtle)' },
  '.cm-sc-doc-page': { color: 'var(--text-muted)' },
  '.cm-sc-doc-snippet': { color: 'var(--text-secondary)' },
});

/** The short command: `Alt+Shift+K` in a Java editor. */
export function shortCommands(): Extension {
  return [
    decoField,
    shortCommandPlugin,
    theme,
    // the chords with Alt by the key's place, not by what it types: on a Mac Option+Shift+K types «», Option+2 «™», and a
    // keymap matching the character never sees them
    Prec.highest(EditorView.domEventHandlers({
      keydown(e, view) {
        if (!e.altKey || e.ctrlKey || e.metaKey) return false;
        let handled = false;
        if (e.shiftKey && e.code === 'KeyK') handled = openShortCommand(view);
        else if (e.shiftKey && e.code === 'KeyW') handled = ghostKey('Alt-Shift-w')(view);
        else if (e.shiftKey && e.code === 'KeyY') handled = view.plugin(shortCommandPlugin)?.openWhy() || openWhyHere(view);
        else if (!e.shiftKey && /^Digit[1-9]$/.test(e.code)) handled = ghostKey(`Alt-${e.code.slice(5)}`)(view);
        if (handled) e.preventDefault();
        return handled;
      },
    })),
    Prec.highest(keymap.of([
      { key: 'Tab', run: ghostKey('Tab') },
      { key: 'Enter', run: ghostKey('Enter') },
      { key: 'Mod-Enter', run: ghostKey('Mod-Enter') },
      { key: 'Mod-c', run: ghostKey('Mod-c') },
      { key: 'Escape', run: ghostKey('Escape') },
      { key: 'ArrowUp', run: ghostKey('ArrowUp') },
      { key: 'ArrowDown', run: ghostKey('ArrowDown') },
      { key: 'ArrowLeft', run: ghostKey('ArrowLeft') },
      { key: 'ArrowRight', run: ghostKey('ArrowRight') },
    ])),
  ];
}
