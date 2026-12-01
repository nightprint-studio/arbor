/**
 * The short command's DOM: the field typed in the line, the ghost lines, the confidence badge and the panel under the
 * ghost (questions, the reason for a silence, the reasons for a doubt, the actions to choose from). Built with text nodes
 * only — what a command or a project says is never read as markup.
 */

import type { EditorView } from '@codemirror/view';
import { highlightSnippet, renderTokens } from '$lib/components/shared/ui/code-editor/highlight';
import type { CommandAsk, CommandDocHit, CommandFoundItem, CommandHint, CommandReason, CommandWord } from '$lib/ipc/bennu/commands';
import { cost, level, percent } from './command-text';
import { commandIconElement } from './command-icon';

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

export function kbd(...keys: string[]): HTMLElement {
  const span = el('span', 'cm-sc-keys');
  keys.forEach((k) => span.append(el('kbd', '', k)));
  return span;
}

export interface Field {
  root: HTMLElement;
  /** A text area sized to its content (`field-sizing: content`): it widens with the command, then wraps. */
  input: HTMLTextAreaElement;
  mirror: HTMLElement;
  state: HTMLElement;
  /** The words that finish the one typed, or the commands that fit the caret: under the field. */
  hints: HTMLElement;
}

/** The field: an icon, the input (its text transparent) over a mirror that colours each word by how it was read, and
 *  a chip at the end saying what the engine thinks. */
export function buildField(placeholder: string): Field {
  const root = el('span', 'cm-sc-field');
  root.contentEditable = 'false';
  const icon = el('span', 'cm-sc-icon');
  icon.append(commandIconElement(14));
  const wrap = el('span', 'cm-sc-wrap');
  const mirror = el('span', 'cm-sc-mirror');
  mirror.setAttribute('aria-hidden', 'true');
  const input = el('textarea', 'cm-sc-input');
  input.rows = 1;
  input.spellcheck = false;
  input.autocomplete = 'off';
  input.setAttribute('aria-autocomplete', 'list');
  input.placeholder = placeholder;
  input.setAttribute('aria-label', 'Comando');
  wrap.append(mirror, input);
  const state = el('span', 'cm-sc-state');
  const hints = el('span', 'cm-sc-hints');
  hints.setAttribute('role', 'listbox');
  root.append(icon, wrap, state, hints);
  return { root, input, mirror, state, hints };
}

/** Caps the field's width to what is left of the editor's line from where it starts, so a long command wraps inside the
 *  view instead of running off it. Called when the field opens and as it is typed in. */
export function fitField(f: Field, content: HTMLElement): void {
  const left = f.input.getBoundingClientRect().left;
  const right = content.getBoundingClientRect().right;
  // room for the state chip after the text, and a little air
  const room = Math.floor(right - left - 64);
  f.input.style.maxWidth = room > 200 ? `${room}px` : '';
}

/** The hints under the field, `selected` marked; `pick` runs on a click. */
export function paintHints(box: HTMLElement, hints: CommandHint[], selected: number, pick: (i: number) => void): void {
  box.replaceChildren();
  box.classList.toggle('cm-sc-hints-on', hints.length > 0);
  hints.forEach((h, i) => {
    const row = el('span', `cm-sc-sugg cm-sc-h-${h.kind}`);
    row.setAttribute('role', 'option');
    row.setAttribute('aria-selected', String(i === selected));
    row.classList.toggle('cm-sc-sugg-sel', i === selected);
    row.append(el('span', 'cm-sc-sugg-text', h.text));
    if (h.detail) row.append(el('span', 'cm-sc-sugg-detail', h.detail));
    // mousedown, not click: the input must keep the focus
    row.addEventListener('mousedown', (e) => { e.preventDefault(); pick(i); });
    box.append(row);
  });
}

/** The command's words in their colours, laid over the input character for character. */
export function paintMirror(mirror: HTMLElement, text: string, words: CommandWord[] | null): void {
  mirror.replaceChildren();
  let n = 0;
  for (const tok of text.split(/(\s+|[^\p{L}\p{N}\s]+)/u)) {
    if (!tok) continue;
    if (!/[\p{L}\p{N}]/u.test(tok)) {
      mirror.append(tok);
      continue;
    }
    const w = words?.[n++];
    if (w && w.text === tok.toLowerCase()) {
      const span = el('span', `cm-sc-w-${w.role}`, tok);
      if (w.note) span.title = w.note;
      mirror.append(span);
    } else {
      mirror.append(tok);
    }
  }
}

export function badge(confidence: number, extra = ''): HTMLElement {
  const b = el('span', `cm-sc-badge cm-sc-${level(confidence)}`, percent(confidence));
  if (extra) b.append(el('span', 'cm-sc-badge-extra', ` ${extra}`));
  b.append(' ▾');
  b.title = 'Perché (Alt+Shift+W)';
  return b;
}

/** One line of ghost code, coloured as the code around `pos` would colour it. */
export function ghostLine(view: EditorView, text: string, pos: number, indent: string): HTMLElement {
  const line = el('span', 'cm-sc-ghost');
  line.append(indent);
  const code = el('span');
  renderTokens(code, text, highlightSnippet(view, pos, text));
  line.append(code);
  return line;
}

/** The sections of the manual that answer a question: page › heading and the lines that say most, `selected` marked when
 *  `picking` (after ↵); a click opens one. */
/** A list under the field to pick from — the manual's sections, the things a question found: ↑↓ pick, ↵ opens. */
function pickPanel<T>(
  title: string,
  items: T[],
  selected: number,
  picking: boolean,
  open: (i: number) => void,
  row: (item: T) => HTMLElement[],
  opens: string,
): HTMLElement {
  const p = el('div', 'cm-sc-panel cm-sc-docs');
  p.append(el('div', 'cm-sc-title', title));
  items.forEach((item, i) => {
    const b = el('button', `cm-sc-doc${i === selected ? ' cm-sc-sel' : ''}`);
    b.type = 'button';
    b.setAttribute('role', 'option');
    b.setAttribute('aria-selected', String(i === selected));
    b.append(...row(item));
    b.addEventListener('mousedown', (e) => { e.preventDefault(); open(i); });
    p.append(b);
  });
  const keys = el('div', 'cm-sc-keys-row');
  if (picking) keys.append(kbd('↑', '↓'), el('span', '', ' scegli  ·  '), kbd('↵'), el('span', '', ` ${opens}  ·  `), kbd('Esc'), el('span', '', ' torna alla domanda'));
  else keys.append(kbd('↵'), el('span', '', ' per scegliere  ·  '), kbd('Tab'), el('span', '', ' apre la prima'));
  p.append(keys);
  return p;
}

export function docsPanel(hits: CommandDocHit[], selected: number, picking: boolean, open: (i: number) => void): HTMLElement {
  return pickPanel('Dalla documentazione', hits, selected, picking, open, (h) => {
    const head = el('div', 'cm-sc-doc-head');
    head.append(el('span', 'cm-sc-doc-page', `${h.program} · ${h.page} › `), el('b', '', h.title));
    // A shortcut question answered: the key itself, where the eye lands first.
    if (h.keys) head.append(el('span', '', '  '), kbd(...h.keys.split('+')));
    return [head, el('div', 'cm-sc-doc-snippet', h.snippet)];
  }, 'apre la pagina');
}

/** What a question about the project found: each thing and where it is declared. */
export function foundPanel(title: string, items: CommandFoundItem[], selected: number, picking: boolean, open: (i: number) => void): HTMLElement {
  return pickPanel(title, items, selected, picking, open, (f) => {
    const head = el('div', 'cm-sc-doc-head');
    const where = f.file.split('/').pop() ?? f.file;
    head.append(el('b', '', f.label), el('span', 'cm-sc-doc-page', `  ${where}${f.line ? `:${f.line}` : ''}`));
    return [head, el('div', 'cm-sc-doc-snippet', f.detail)];
  }, 'lo apre  ·  Ctrl+C copia la lista');
}

export function reasons(understood: string, why: CommandReason[], imports: string[]): HTMLElement {
  const box = el('div', 'cm-sc-why');
  if (understood) {
    const u = el('div', 'cm-sc-understood', 'Ho capito: ');
    u.append(el('b', '', understood));
    box.append(u);
  }
  const list = el('ul');
  if (why.length === 0) list.append(el('li', '', 'nessuna incertezza: ogni parola ha un solo significato qui'));
  for (const r of why) {
    const li = el('li');
    li.append(el('span', 'cm-sc-cost', cost(r)), el('span', '', r.text));
    list.append(li);
  }
  box.append(list);
  if (imports.length > 0) box.append(el('div', 'cm-sc-note', `Aggiunge gli import: ${imports.join(', ')}`));
  // the other calls it could have been, and why this one: in the Short commands window
  const more = el('div', 'cm-sc-keys-row');
  more.append(kbd('Alt', 'Shift', 'Y'), el('span', '', ' le alternative, con il perché di ognuna'));
  box.append(more);
  return box;
}

/** The questions: one block each, the active one outlined, every option a button. */
export function questions(asks: CommandAsk[], choices: number[], active: number, remember: boolean[], pick: (q: number, i: number) => void, toggle: (q: number, on: boolean) => void): HTMLElement {
  const box = el('div', 'cm-sc-asks');
  asks.forEach((a, qi) => {
    const block = el('div', `cm-sc-q${asks.length > 1 && qi === active ? ' cm-sc-on' : ''}`);
    const head = el('div', 'cm-sc-qhead');
    if (asks.length > 1) head.append(el('span', 'cm-sc-n', `${qi + 1}/${asks.length} `));
    head.append(a.question);
    const opts = el('div', 'cm-sc-opts');
    opts.setAttribute('role', 'listbox');
    a.options.forEach((o, i) => {
      const chosen = (choices[qi] ?? a.preselect) === i;
      const b = el('button', `cm-sc-opt${chosen ? ' cm-sc-sel' : ''}`);
      b.type = 'button';
      b.setAttribute('role', 'option');
      b.setAttribute('aria-selected', String(chosen));
      b.append(el('span', 'cm-sc-k', String(i + 1)), el('code', '', o.label), el('span', 'cm-sc-d', o.detail));
      b.addEventListener('mousedown', (e) => { e.preventDefault(); pick(qi, i); });
      opts.append(b);
    });
    const label = el('label', 'cm-sc-remember');
    const box2 = el('input');
    box2.type = 'checkbox';
    box2.checked = remember[qi] ?? false;
    box2.addEventListener('change', () => toggle(qi, box2.checked));
    label.append(box2, ` ${a.remember}`);
    block.append(head, opts, label);
    box.append(block);
  });
  return box;
}
