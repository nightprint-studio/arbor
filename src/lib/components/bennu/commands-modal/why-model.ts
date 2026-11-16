/**
 * The Why section's pure part: how a word's reading is said, the corrections a word allows and the rule sentence each
 * one saves, the reasons «Not this one…» offers for a candidate and their rules, and the filters of its lists.
 *
 * Every correction ends as one rule sentence, saved with `commandRuleAdd`: the sentence is shown before it is saved,
 * so what the user teaches is always something they can read back in the Rules section.
 */

import type { CommandCandidate, CommandExplanation, CommandWord } from '$lib/ipc/bennu/commands';

// ── words ────────────────────────────────────────────────────────────────────────────────────────────────────────

const ROLE_LABEL: Record<string, string> = {
  verb: 'verb', entity: 'subject', field: 'field', value: 'value', var: 'variable', text: 'text', fixed: 'fixed',
  unknown: 'unknown', filler: 'ignored', neg: 'negation', sep: 'separator', action: 'action', names: 'names this call',
  number: 'number',
};

export function roleLabel(role: string): string {
  return ROLE_LABEL[role] ?? role;
}

/** `subject · Order · plural` — the line under a word chip. */
export function wordCaption(w: CommandWord): string {
  const parts = [roleLabel(w.role)];
  if (w.note) parts.push(w.note);
  if (w.number) parts.push(w.number === 'plurale' ? 'plural' : 'singular');
  return parts.join(' · ');
}

/** «6 words, 1 unknown» — the Reading section's summary. */
export function readingSummary(words: readonly CommandWord[]): string {
  const n = words.length;
  const unknown = words.filter((w) => w.role === 'unknown').length;
  const head = `${n} word${n === 1 ? '' : 's'}`;
  return unknown ? `${head}, ${unknown} unknown` : head;
}

export type WordFix = 'singular' | 'plural' | 'means' | 'ignore';

export interface WordFixOption {
  id: WordFix;
  label: string;
  hint: string;
  /** What the word already reads as: shown, not offered. */
  current: boolean;
}

/** Whether a word can have a number: a noun, or a word Bennu did not know (it may be one). */
function countable(w: CommandWord): boolean {
  return w.role === 'entity' || w.role === 'field' || w.role === 'unknown' || !!w.number;
}

/** The corrections a word allows. */
export function wordFixOptions(w: CommandWord): WordFixOption[] {
  const out: WordFixOption[] = [];
  if (countable(w)) {
    out.push({ id: 'singular', label: 'is singular', hint: 'one of them, not a list', current: w.number === 'singolare' });
    out.push({ id: 'plural', label: 'is plural', hint: 'a list of them', current: w.number === 'plurale' });
  }
  out.push({ id: 'means', label: 'means…', hint: 'a type, a value or a verb: Order, OrderState.DRAFT, find', current: false });
  out.push({
    id: 'ignore', label: 'means nothing — ignore it',
    hint: 'Ignored only where it names nothing: as a value, a field or a method word it still counts.',
    current: w.role === 'filler',
  });
  return out;
}

/** The rule a word correction saves; `null` while «means…» has no meaning yet. */
export function wordFixRule(word: string, fix: WordFix, meaning = ''): string | null {
  const w = word.trim();
  if (!w) return null;
  switch (fix) {
    case 'singular': return `${w} è singolare`;
    case 'plural': return `${w} è plurale`;
    case 'ignore': return `ignora ${w}`;
    case 'means': return meaning.trim() ? `${w} è ${meaning.trim()}` : null;
  }
}

/** The word a command is about: its first subject, else its first field, else its first word. */
export function subjectWord(reading: readonly CommandWord[]): CommandWord | null {
  return reading.find((w) => w.role === 'entity') ?? reading.find((w) => w.role === 'field') ?? reading[0] ?? null;
}

// ── «Not this one, because…» ─────────────────────────────────────────────────────────────────────────────────────

export type RejectReason = 'only' | 'words' | 'number' | 'ignore' | 'never';

/** `OrderArchiveService.search` → `{ type: 'OrderArchiveService', method: 'search' }`. */
export function splitLabel(label: string): { type: string; method: string } {
  const at = label.lastIndexOf('.');
  return at < 0 ? { type: label, method: '' } : { type: label.slice(0, at), method: label.slice(at + 1) };
}

/** What «only when the command says…» narrows: the whole class, or just this method. */
export type OnlyScope = 'type' | 'method';

/** `OrderArchiveService solo con archiviate` — the call stays usable, but only when the command says the word. */
export function onlyRule(label: string, scope: OnlyScope, word: string): string | null {
  const w = word.trim();
  if (!w) return null;
  const { type } = splitLabel(label);
  return `${scope === 'type' && type ? type : label} solo con ${w}`;
}

/** `per ordini non usare OrderArchiveService.search` — the call is never offered for that word. */
export function neverRule(label: string, word: string): string | null {
  const w = word.trim();
  return w ? `per ${w} non usare ${label}` : null;
}

export interface RejectOption {
  id: RejectReason;
  label: string;
  hint?: string;
  /** The rule it saves, when it is fixed by the option itself (number, ignore). */
  rule?: string;
  /** Last, and said to be the last resort. */
  discouraged?: boolean;
}

/**
 * The reasons offered for a candidate, best first: the two that teach when the call IS used come before the ones about
 * the command's words, and «never» comes last — it hides the call even when it is asked for.
 */
export function rejectOptions(reading: readonly CommandWord[], label: string): RejectOption[] {
  const out: RejectOption[] = [
    { id: 'only', label: 'use it only when the command says…', hint: 'It stays available — it just needs that word.' },
    { id: 'words', label: 'in your words…', hint: 'Read like a command, and turned into the rule that says when this call is used.' },
  ];
  const subject = subjectWord(reading);
  if (subject?.number) {
    const other = subject.number === 'plurale' ? 'singular' : 'plural';
    out.push({ id: 'number', label: `«${subject.text}» is ${other}`, rule: wordFixRule(subject.text, other) ?? undefined });
  }
  const stray = reading.find((w) => w.role === 'unknown');
  if (stray) {
    out.push({
      id: 'ignore', label: `«${stray.text}» means nothing`, rule: wordFixRule(stray.text, 'ignore') ?? undefined,
      hint: 'Ignored only where it names nothing: as a value, a field or a method word it still counts.',
    });
  }
  out.push({
    id: 'never', label: `never use ${label} for «${subject?.text ?? '…'}»`, discouraged: true,
    rule: subject ? neverRule(label, subject.text) ?? undefined : undefined,
    hint: 'The last resort: it hides the call even when you do ask for it. Prefer «only when the command says…».',
  });
  return out;
}

// ── filters ──────────────────────────────────────────────────────────────────────────────────────────────────────

/** Whether any field holds the query, case-insensitively; an empty query holds everywhere. */
export function textMatch(query: string, ...fields: readonly (string | null | undefined)[]): boolean {
  const q = query.trim().toLowerCase();
  return !q || fields.some((f) => !!f && f.toLowerCase().includes(q));
}

/** The candidates matching the query on their call or code, each with its rank in the full list. */
export function filterCandidates(cands: readonly CommandCandidate[], query: string): { candidate: CommandCandidate; rank: number }[] {
  return cands.map((candidate, rank) => ({ candidate, rank })).filter(({ candidate: c }) => textMatch(query, c.label, c.code));
}

export function filterRejected(rejected: CommandExplanation['rejected'], query: string): CommandExplanation['rejected'] {
  return rejected.filter((r) => textMatch(query, r.label, r.why));
}

/** «3 · best 62%» — the Candidates section's summary. */
export function candidatesSummary(cands: readonly CommandCandidate[]): string {
  if (!cands.length) return 'none';
  return `${cands.length} · best ${Math.round(cands[0].confidence * 100)}%`;
}
