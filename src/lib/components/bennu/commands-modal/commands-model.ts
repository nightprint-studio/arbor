/**
 * The «Short commands» window's pure part: what each source of a word allows, the filters, the template families,
 * the rules split back into their two files, the keys' `name=value` form and the stub a command is tried in.
 *
 * Kept out of the components so it is tested without mounting anything, and so the tabs share one reading of the
 * same rows (the Words tab and the Learned tab both decide what a `learned` word allows).
 */

import type { EditorDiagnostic } from '$lib/components/shared/ui/code-editor';
import type {
  CommandReply, CommandRuleLine, CommandTemplateRow, CommandWordRow,
} from '$lib/ipc/bennu/commands';

export type WordSource = CommandWordRow['source'];
export type TemplateSource = CommandTemplateRow['source'];
export type Tone = 'info' | 'success' | 'warning' | 'error' | 'accent' | 'neutral';

/** Where a word comes from, said the way the window shows it. */
export const WORD_SOURCES: readonly { id: WordSource; label: string; tone: Tone; about: string }[] = [
  { id: 'bennu', label: 'Bennu', tone: 'neutral', about: "Bennu's own dictionary — read-only." },
  { id: 'project', label: 'Project', tone: 'accent', about: 'This project’s glossary, .arbor/bennu/glossary.txt — shared through the repository.' },
  { id: 'profile', label: 'Profile', tone: 'info', about: 'Your profile’s glossary — yours in every project.' },
  { id: 'learned', label: 'Learned', tone: 'success', about: 'Taught by a correction: a value you swapped for another.' },
  { id: 'rules', label: 'Rules', tone: 'warning', about: 'Comes from a «means» sentence in the rules — change it in the Rules tab.' },
  { id: 'docs', label: 'Docs', tone: 'neutral', about: 'Read from the project’s javadoc, labels and messages — change it at the source.' },
];

export function wordSource(id: WordSource) {
  return WORD_SOURCES.find((s) => s.id === id) ?? WORD_SOURCES[0];
}

/** What a word of this source lets the user do. */
export interface WordAbilities { edit: boolean; forget: boolean }

export function wordAbilities(source: WordSource): WordAbilities {
  if (source === 'project' || source === 'profile') return { edit: true, forget: true };
  if (source === 'learned') return { edit: false, forget: true };
  return { edit: false, forget: false };
}

/** The rows matching the query (word or meaning) and the chosen sources; no source chosen is every source. */
export function filterWords(rows: readonly CommandWordRow[], query: string, sources: readonly string[]): CommandWordRow[] {
  const q = query.trim().toLowerCase();
  const allowed = sources.length ? new Set(sources) : null;
  return rows.filter((r) =>
    (!allowed || allowed.has(r.source))
    && (!q || r.word.toLowerCase().includes(q) || r.meaning.toLowerCase().includes(q)));
}

/** How many words each source has — the chips' counts. */
export function countBySource(rows: readonly CommandWordRow[]): Record<string, number> {
  const out: Record<string, number> = {};
  for (const r of rows) out[r.source] = (out[r.source] ?? 0) + 1;
  return out;
}

/** A word as it is stored: lower-case, single spaces. `null` when nothing is left. */
export function normaliseWord(raw: string): string | null {
  const w = raw.trim().replace(/\s+/g, ' ').toLowerCase();
  return w ? w : null;
}

// ── rules ────────────────────────────────────────────────────────────────────────────────────────────────────────

export const RULE_KINDS: Record<CommandRuleLine['kind'], { label: string; tone: Tone }> = {
  means: { label: 'means', tone: 'accent' },
  requires: { label: 'requires', tone: 'info' },
  prefers: { label: 'prefers', tone: 'success' },
  avoids: { label: 'never', tone: 'error' },
  number: { label: 'number', tone: 'info' },
  filler: { label: 'ignored', tone: 'neutral' },
  comment: { label: 'comment', tone: 'neutral' },
  unknown: { label: 'not understood', tone: 'warning' },
};

/** The sentence shapes, as starting points. */
export const RULE_EXAMPLES: readonly { text: string; kind: CommandRuleLine['kind']; about: string }[] = [
  { text: 'pratica è Order', kind: 'means', about: 'a word stands for a name' },
  { text: 'OrderArchiveService solo con archiviate', kind: 'requires', about: 'a name only when the command says a word' },
  { text: 'per ordini usa OrderQueryService', kind: 'prefers', about: 'a word picks one name first' },
  { text: 'per ordini non usare OrderArchiveService.search', kind: 'avoids', about: 'a word keeps a name out' },
  { text: 'ordine è singolare', kind: 'number', about: 'the number of a word, when the guess is wrong' },
  { text: 'ignora subito', kind: 'filler', about: 'a word that says nothing' },
];

/** The read lines matching the query (the sentence or its reading) and the chosen kinds; no kind chosen is every kind. */
export function ruleLineMatches(l: CommandRuleLine, query: string, kinds: readonly string[]): boolean {
  const q = query.trim().toLowerCase();
  return (!kinds.length || kinds.includes(l.kind))
    && (!q || l.line.toLowerCase().includes(q) || l.read.toLowerCase().includes(q));
}

/** How many lines of each kind — the chips' counts. */
export function countByKind(lines: readonly CommandRuleLine[]): Record<string, number> {
  const out: Record<string, number> = {};
  for (const l of lines) out[l.kind] = (out[l.kind] ?? 0) + 1;
  return out;
}

/** The lines the rules are read from: trimmed, the empty ones left out — what the backend reads, line for line. */
export function ruleSourceLines(text: string): string[] {
  return text.split(/\r?\n/).map((l) => l.trim()).filter((l) => l.length > 0);
}

/**
 * Splits what the backend read from both files back into the project's and the profile's. It reads the project's
 * non-empty lines first, then the profile's, so the first `n` are the project's.
 */
export function splitRuleLines(lines: readonly CommandRuleLine[], projectText: string): { project: CommandRuleLine[]; profile: CommandRuleLine[] } {
  const n = ruleSourceLines(projectText).length;
  return { project: lines.slice(0, n), profile: lines.slice(n) };
}

/**
 * The lines read as nothing, underlined in the text they were read from. Pairs the text's non-empty lines with
 * what was read, in order — so it is only right while the text is the one that was read (not after an edit).
 */
export function ruleDiagnostics(text: string, lines: readonly CommandRuleLine[]): EditorDiagnostic[] {
  const enc = new TextEncoder();
  const out: EditorDiagnostic[] = [];
  let byte = 0;
  let i = 0;
  for (const raw of text.split('\n')) {
    const rawBytes = enc.encode(raw).length;
    const trimmed = raw.trim();
    if (trimmed) {
      const read = lines[i++];
      if (read?.kind === 'unknown') {
        const lead = enc.encode(raw.slice(0, raw.indexOf(trimmed))).length;
        const from = byte + lead;
        out.push({ from, to: from + enc.encode(trimmed).length, severity: 'warning', message: 'Not understood: not one of the rule shapes.' });
      }
    }
    byte += rawBytes + 1;
  }
  return out;
}

// ── templates ────────────────────────────────────────────────────────────────────────────────────────────────────

export interface TemplateGroup { family: string; label: string; rows: CommandTemplateRow[] }

/** The label of a template family; a template of its own has none. */
export const STANDALONE = 'Standalone';

/** The templates matching the query (id, family, words) and the chosen sources, grouped by family; the families in name order, the
 *  standalone ones last. */
export function groupTemplates(rows: readonly CommandTemplateRow[], query: string, sources: readonly string[] = []): TemplateGroup[] {
  const q = query.trim().toLowerCase();
  const hit = (r: CommandTemplateRow) => (!sources.length || sources.includes(r.source)) && (!q
    || r.id.toLowerCase().includes(q)
    || r.family.toLowerCase().includes(q)
    || r.words.some((w) => w.toLowerCase().includes(q)));
  const byFamily = new Map<string, CommandTemplateRow[]>();
  for (const r of rows) {
    if (!hit(r)) continue;
    const list = byFamily.get(r.family) ?? [];
    list.push(r);
    byFamily.set(r.family, list);
  }
  return [...byFamily.entries()]
    .sort(([a], [b]) => (a === '' ? 1 : b === '' ? -1 : a.localeCompare(b)))
    .map(([family, list]) => ({
      family,
      label: family || STANDALONE,
      rows: [...list].sort((x, y) => x.id.localeCompare(y.id)),
    }));
}

/** A template key as written in the header: `name=heapSort`. */
export function formatKey([k, v]: readonly [string, string]): string {
  return `${k}=${v}`;
}

/** `name = heapSort` → `['name', 'heapSort']`; `null` when it is not a key. */
export function parseKey(raw: string): [string, string] | null {
  const at = raw.indexOf('=');
  if (at <= 0) return null;
  const k = raw.slice(0, at).trim();
  const v = raw.slice(at + 1).trim();
  return k && v && !/\s/.test(k) ? [k, v] : null;
}

/** An id a template can be saved under: dotted words, no spaces (`sort.helper.heap`). */
export function validTemplateId(id: string): boolean {
  return /^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)*$/.test(id.trim());
}

/** The id a copy is offered under when the template is new in a family: `family.mine`, `family.mine2`, … */
export function freshTemplateId(base: string, taken: readonly string[]): string {
  const stem = base ? `${base}.mine` : 'my.template';
  const used = new Set(taken);
  if (!used.has(stem)) return stem;
  for (let i = 2; ; i++) if (!used.has(`${stem}${i}`)) return `${stem}${i}`;
}

/** A template being written: a copy of one (Customize), one of the user's, or a new one. Keys as `name=value`. */
export interface TemplateDraft {
  id: string;
  words: string[];
  keys: string[];
  text: string;
  scope: 'project' | 'profile';
  /** Only a new template picks its id: a copy replaces the one it copies, and a saved one is its id. */
  idEditable: boolean;
  /** Only a new template or a copy picks where it goes; a saved one stays in its file. */
  scopeEditable: boolean;
}

export function draftOf(row: CommandTemplateRow, scope: 'project' | 'profile', copy: boolean): TemplateDraft {
  return {
    id: row.id, words: [...row.words], keys: row.keys.map(formatKey), text: row.text, scope,
    idEditable: false, scopeEditable: copy,
  };
}

export function sameDraft(a: TemplateDraft, b: TemplateDraft): boolean {
  return a.id === b.id && a.text === b.text && a.scope === b.scope
    && a.words.join('\u0001') === b.words.join('\u0001') && a.keys.join('\u0001') === b.keys.join('\u0001');
}

/** Why a draft cannot be saved yet, or `null` when it can. */
export function draftProblem(d: TemplateDraft): string | null {
  if (!validTemplateId(d.id)) return 'The id is dotted words with no spaces (sort.helper.heap).';
  if (!d.text.trim()) return 'The template has no text.';
  return null;
}

// ── trying a command ─────────────────────────────────────────────────────────────────────────────────────────────

/** The marker for where the caret is in the stub. */
const CARET = '\u0000';

/** A small Java class a command is read in: a method with the caret inside it and a list field in scope. */
const STUB = `package demo;

import java.util.List;

public class Try {
    private List<String> items;

    void run() {
        ${CARET}
    }
}
`;

/** The stub's source and the caret's UTF-8 byte offset in it. */
export function tryStub(): { source: string; offset: number } {
  const at = STUB.indexOf(CARET);
  const source = STUB.slice(0, at) + STUB.slice(at + 1);
  return { source, offset: new TextEncoder().encode(STUB.slice(0, at)).length };
}

/** What a reply comes to, to show in the Try box. */
export interface TryView {
  tone: Tone;
  title: string;
  /** Java to show highlighted (code), or `null`. */
  code: string | null;
  /** Plain lines under the title. */
  lines: string[];
}

export function describeReply(reply: CommandReply | null): TryView {
  if (!reply) return { tone: 'neutral', title: 'Nothing to read', code: null, lines: ['Type a command.'] };
  const o = reply.outcome;
  switch (o.kind) {
    case 'code':
      return {
        tone: o.danger ? 'warning' : 'success',
        title: `${o.understood} · ${Math.round(o.confidence * 100)}%`,
        code: o.template,
        lines: [
          ...(o.imports.length ? [`imports ${o.imports.join(', ')}`] : []),
          ...o.why.map((w) => `${w.text} (×${w.factor.toFixed(2)})`),
        ],
      };
    case 'actions':
      return {
        tone: 'info',
        title: o.hits.length ? 'An IDE action' : 'No action matches',
        code: null,
        lines: o.hits.map((h) => `${h.title}${h.arg ? ` — ${h.arg}` : ''}`),
      };
    case 'answer':
      return { tone: 'info', title: o.title, code: null, lines: o.lines };
    case 'docs':
      return { tone: 'info', title: 'From the documentation', code: null, lines: o.hits.map((h) => `${h.page} › ${h.title} — ${h.snippet}`) };
    case 'steps':
      return { tone: 'info', title: `${o.steps.length} actions in a row`, code: null, lines: [...o.steps.map((s) => s.title), ...(o.save_as ? [`saved as: ${o.save_as}`] : [])] };
    case 'repeat':
      return { tone: 'info', title: 'The last command again', code: null, lines: [] };
    case 'lookup':
      return { tone: 'info', title: 'A question for the project index', code: null, lines: o.why.map((w) => w.text) };
    case 'found':
      return { tone: 'info', title: o.title, code: null, lines: o.items.map((f) => `${f.label} — ${f.detail}`) };
    case 'watch':
      return { tone: 'info', title: 'A watch', code: null, lines: [o.plan.summary, ...o.why.map((w) => w.text)] };
    case 'silent':
      return { tone: 'warning', title: o.why, code: null, lines: [...(o.hint ? [o.hint] : []), ...(o.chips.length ? [`try: ${o.chips.join(', ')}`] : [])] };
  }
}
