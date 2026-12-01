/**
 * The Reasoning and Why tabs' pure part: what each ranking criterion means, the three quick profiles, where the tuning
 * in use comes from, a measurement as shares, a candidate's contributions as bars, and a rule appended to the rules.
 */

import type { CommandCandidate, CommandMeasure, CommandTuning, CommandTuningView } from '$lib/ipc/bennu/commands';

/** A readable name and what it measures, for each of the backend's features. An unknown one shows its raw name. */
export const FEATURE_INFO: Record<string, { label: string; about: string }> = {
  preferred: { label: 'Your rule prefers it', about: 'A rule of yours, «per X usa Y», names this service for a word of the command.' },
  at_hand: { label: 'Service at hand', about: 'The service is already a field of the class — nothing to inject.' },
  used: { label: 'Values used', about: 'How many of the values the command said the call uses.' },
  related: { label: 'Related constant', about: 'A constant the command said names the field the call filters on.' },
  named: { label: 'Fields named', about: 'How many fields the command named appear in the call.' },
  method_said: { label: 'Method words said', about: 'The words of the method’s name the command said.' },
  project: { label: 'The project writes it', about: 'How often the project writes this call, and how close to here.' },
  declared: { label: 'Only declared', about: 'Its shape comes only from the declaration: the project never writes it.' },
  kept: { label: 'You kept it', about: 'How often you kept an answer like this one.' },
  calls: { label: 'Calls', about: 'How often the method is called in the project.' },
  name_fit: { label: 'Name fits', about: 'The method’s name says the fields the command named.' },
  arity: { label: 'Arguments', about: 'How many arguments the method takes — fewer is simpler.' },
  lemma_said: { label: 'Method words, other forms', about: 'Words of the method’s name the command said in another form: «inviate» for invia, «spedite» for spedizione.' },
  verb_fit: { label: 'Verb fits', about: 'The command’s verb (any form of it) is what the method does: «elencami» for a list, «conta» for a count.' },
  number_fit: { label: 'Number fits', about: 'A plural asked of a method that gives several, or a singular of one that gives one; against when they disagree.' },
  type_fit: { label: 'Type fits', about: 'The call gives what the caret’s place wants: a count after «long n =», a list after «return» in a method returning one; against when it cannot.' },
  unsaid: { label: 'Values not said', about: 'How many values the call needs that the command did not say — each one a question it did not ask for.' },
};

export function featureInfo(name: string) {
  return FEATURE_INFO[name] ?? { label: name, about: '' };
}

/** A step the size of the weight it edits: Bennu's go from 100 to 0.05. */
export function weightStep(bennu: number): number {
  const m = Math.abs(bennu);
  return m >= 10 ? 1 : m >= 1 ? 0.5 : 0.05;
}

export type PresetId = 'cautious' | 'balanced' | 'bold';

export const PRESETS: readonly { id: PresetId; label: string; about: string }[] = [
  { id: 'cautious', label: 'Cautious', about: 'Asks when two answers are close, and stays silent under 60% confidence.' },
  { id: 'balanced', label: 'Balanced', about: 'Bennu’s order of criteria; asks only on a real tie, shows every answer.' },
  { id: 'bold', label: 'Bold', about: 'Bennu’s weights as a sum: guesses rather than asks, shows every answer.' },
];

/** The tuning a quick profile stands for — the same three the backend defines. */
export function presetTuning(id: PresetId, bennuWeights: readonly number[]): CommandTuning {
  if (id === 'cautious') return { weights: [...bennuWeights], tie_margin: 1, min_confidence: 0.6 };
  if (id === 'bold') return { weights: [...bennuWeights], tie_margin: 0, min_confidence: 0 };
  return { weights: null, tie_margin: 0, min_confidence: 0 };
}

export function sameTuning(a: CommandTuning | null, b: CommandTuning | null): boolean {
  if (!a || !b) return a === b;
  return a.tie_margin === b.tie_margin && a.min_confidence === b.min_confidence
    && (a.weights === null ? b.weights === null : !!b.weights && a.weights.length === b.weights.length && a.weights.every((w, i) => w === b.weights![i]));
}

/** Which quick profile a tuning is, if any. */
export function presetOf(t: CommandTuning | null, bennuWeights: readonly number[]): PresetId | null {
  if (!t) return null;
  return PRESETS.find((p) => sameTuning(t, presetTuning(p.id, bennuWeights)))?.id ?? null;
}

export type TuningOrigin = 'project' | 'profile' | 'learned' | 'bennu';

export const ORIGIN_LABEL: Record<TuningOrigin, string> = {
  project: 'the project’s tuning',
  profile: 'your profile’s tuning',
  learned: 'the weights learned from corrections',
  bennu: 'Bennu’s order',
};

/** Where the tuning in use comes from: a file of the project, then of the profile, then learned weights, then Bennu. */
export function tuningOrigin(v: CommandTuningView): TuningOrigin {
  if (v.project) return 'project';
  if (v.profile) return 'profile';
  if (v.effective.weights && v.learned_enabled && v.learned_examples > 0) return 'learned';
  return 'bennu';
}

// ── measuring ────────────────────────────────────────────────────────────────────────────────────────────────────

export interface MeasureRow { id: 'right' | 'asked' | 'silent' | 'wrong'; label: string; count: number; share: number; tone: 'success' | 'info' | 'muted' | 'danger' }

export function measureRows(m: CommandMeasure): MeasureRow[] {
  const share = (x: number) => (m.n > 0 ? x / m.n : 0);
  return [
    { id: 'right', label: 'Right', count: m.right, share: share(m.right), tone: 'success' },
    { id: 'asked', label: 'Asked', count: m.asked, share: share(m.asked), tone: 'info' },
    { id: 'silent', label: 'Silent', count: m.silent, share: share(m.silent), tone: 'muted' },
    { id: 'wrong', label: 'Wrong', count: m.wrong, share: share(m.wrong), tone: 'danger' },
  ];
}

export const percent = (share: number) => `${Math.round(share * 100)}%`;

// ── why ──────────────────────────────────────────────────────────────────────────────────────────────────────────

export interface ContributionBar { name: string; label: string; about: string; value: number; contribution: number; weight: number; width: number }

/**
 * A candidate's score taken apart: the features that added or took something, largest first, each with a bar as wide
 * as its share of the largest. The weight is read back from `contribution / value`, so it is the one actually used.
 */
export function contributionBars(c: CommandCandidate): ContributionBar[] {
  const parts = c.features.filter((f) => f.contribution !== 0);
  const max = Math.max(0, ...parts.map((f) => Math.abs(f.contribution)));
  return parts
    .sort((a, b) => Math.abs(b.contribution) - Math.abs(a.contribution))
    .map((f) => ({
      name: f.name, ...featureInfo(f.name), value: f.value, contribution: f.contribution,
      weight: f.value !== 0 ? f.contribution / f.value : 0,
      width: max > 0 ? Math.abs(f.contribution) / max : 0,
    }));
}

/** A number short enough for a bar's label: `1.5`, `0.05`, `100`. */
export function short(n: number): string {
  return Number.isInteger(n) ? String(n) : String(Math.round(n * 100) / 100);
}

/** What «It was this one» came back with, and whether its rule was added to the rules. */
export interface Preference { rule: string; examples: number; agreement: number; added: boolean }

/** The rules text with `rule` added on a line of its own; unchanged when the rule is already there. */
export function appendRule(text: string, rule: string): string {
  const r = rule.trim();
  if (!r || text.split(/\r?\n/).some((l) => l.trim() === r)) return text;
  return text && !text.endsWith('\n') ? `${text}\n${r}\n` : `${text}${r}\n`;
}

/** A stepped number without the float noise of the steps (`0.30000000000000004` → `0.3`). */
export function tidy(n: number): number {
  return Number.isFinite(n) ? Math.round(n * 10_000) / 10_000 : 0;
}

/** Where a command is read: the file's name and the 1-based line of the byte offset, for «in Foo.java, line 12». */
export function contextLabel(file: string, source: string, offset: number): { name: string; line: number } {
  const bytes = new TextEncoder().encode(source);
  const head = new TextDecoder().decode(bytes.slice(0, Math.max(0, Math.min(offset, bytes.length))));
  return { name: file.split(/[\\/]/).pop() || file, line: head.split('\n').length };
}
