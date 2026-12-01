/**
 * Short commands IPC — a command typed in the editor (`Alt+Shift+K`) read into code, a repository query or an IDE action.
 * Every offset is a **UTF-8 byte offset**, like the rest of the bennu contract.
 */

import { bennu, ensureBackend } from '../rpc';
import type { WatchAction, WatchPlan } from '../watches';

/** When a step of a sequence runs, after the one before. */
export type CommandStepWhen = 'always' | 'if_ok' | 'if_failed';

/** One step of a sequence: what it does, when, and its name in the list. */
export interface CommandStep {
  action: WatchAction;
  when: CommandStepWhen;
  title: string;
}


export interface CommandWord {
  text: string;
  /** verb · entity · field · value · var · text · fixed · unknown · filler · neg · sep · action */
  role: string;
  note?: string;
  /** For a noun: how the command says it. */
  number?: 'singolare' | 'plurale';
}

export interface CommandReason {
  text: string;
  /** What it costs: the confidence is the product of the factors. */
  factor: number;
}

export interface CommandOption {
  label: string;
  detail: string;
  /** What fills the question's slot `⟦n⟧` when this option is chosen. */
  fragment: string;
}

export interface CommandAsk {
  /** Names the decision, to remember the answer. */
  key: string;
  question: string;
  options: CommandOption[];
  preselect: number;
  remember: string;
}

export interface CommandCode {
  kind: 'code';
  template: string;
  asks: CommandAsk[];
  placement: 'here' | 'member';
  member_at: number;
  /** Other insertions the code needs (a constructor's new parameter and assignment), at UTF-8 byte offsets. */
  extra_edits?: { at: number; text: string }[];
  /** A member the code needs beside it (a sorting helper), placed where a new member goes. */
  extra_member?: string;
  inject?: string;
  inject_at: number;
  imports: string[];
  import_at: number;
  danger: boolean;
  understood: string;
  why: CommandReason[];
  confidence: number;
  /** What kind of answer it is (`MessageService.list`, `stream.filter`), for learning from what becomes of it. */
  learn_key: string;
}

export interface CommandActionHit {
  id: string;
  title: string;
  score: number;
  /** What the action acts on, as the command said it (`customerName` for a rename, `120` for a line). */
  arg?: string;
}

export interface CommandActions {
  kind: 'actions';
  hits: CommandActionHit[];
  why: CommandReason[];
  confidence: number;
}

export interface CommandSilent {
  kind: 'silent';
  why: string;
  hint?: string;
  chips: string[];
  /** Picking a chip replaces this in the command with `into` (`{chip}` is the chip). */
  replace: string;
  into: string;
}

/** A question about the project answered in words; `learn` is a word taught (`[word, name]`), stored on ↵. */
export interface CommandAnswer {
  kind: 'answer';
  title: string;
  lines: string[];
  learn: [string, string] | null;
  why: CommandReason[];
}

/** A section of the documentation that answers a question about the IDE. */
export interface CommandDocHit {
  /** What opens it in the docs panel: the page's id, or its title when the index does not know the id. */
  page_id: string;
  /** Whose manual: `Bennu`, or `Arbor` for the pages every window shares (`page_id` then starts with `arbor:`). */
  program: string;
  page: string;
  title: string;
  /** The lines of the section that say most about the question. */
  snippet: string;
  /** The key combination that answers a shortcut question (`Shift+F6`), when the line has one. */
  keys?: string;
  score: number;
}

/** A question about the IDE (`come rinomino un metodo?`): the sections that answer, best first; ↵ opens the one picked. */
export interface CommandDocs {
  kind: 'docs';
  hits: CommandDocHit[];
  why: CommandReason[];
}

/** Something to wait for and what to do then (`avvisami quando finisce la clean install`); ↵ starts watching. */
export interface CommandWatch {
  kind: 'watch';
  plan: WatchPlan;
  why: CommandReason[];
}

/** Several steps run in order on ↵, each waiting for the process the one before started and running only on its
 *  condition; `save_as` is the rule line that keeps them as a macro (in the profile's rules with `save_global`). */
export interface CommandSteps {
  kind: 'steps';
  steps: CommandStep[];
  save_as: string | null;
  save_global: boolean;
  why: CommandReason[];
}

/** `ancora`, `di nuovo`: the last command again. */
export interface CommandRepeat {
  kind: 'repeat';
  why: CommandReason[];
}

/** A question for the project's index (its structure — types, members, endpoints, beans, files, folders — forms,
 *  history, …), answered on ↵ by `commandLookup`: a `found` list, or an `answer` (a grouping, a count of nothing). */
export interface CommandLookup {
  kind: 'lookup';
  lookup: { kind: string; [k: string]: unknown };
  why: CommandReason[];
}

export interface CommandFoundItem {
  label: string;
  detail: string;
  file: string;
  /** 1-based; `null` opens the file at its top. */
  line: number | null;
}

/** What the project has that answers a question: ↑↓ pick, ↵ opens it. */
export interface CommandFound {
  kind: 'found';
  title: string;
  items: CommandFoundItem[];
  why: CommandReason[];
}

export type CommandOutcome =
  | CommandCode | CommandActions | CommandSilent | CommandAnswer | CommandDocs | CommandWatch | CommandSteps | CommandRepeat | CommandLookup | CommandFound;

/** The answer to a question read for the index: what it found, the action that shows it, or why nothing. Wire:
 *  `bennu_command_lookup`. */
/** A command typed outside an editor (the field of any window): everything but code. `actions` are that window's. Starts
 *  Bennu's backend when the window is not Bennu. Wire: `bennu_command_anywhere`. */
export async function commandAnywhere(root: string, text: string, actions: CommandActionItem[]): Promise<CommandReply | null> {
  await ensureBackend('bennu');
  return bennu('bennu_command_anywhere', { args: { root, text, actions } });
}

export function commandLookup(root: string, file: string, lookup: CommandLookup['lookup'], preview = false): Promise<CommandOutcome> {
  // `preview`: asked while the command is typed — refused unless the project's code is parsed already
  return bennu('bennu_command_lookup', { args: { root, file, lookup, preview } });
}

export interface CommandReply {
  words: CommandWord[];
  outcome: CommandOutcome;
}

export interface CommandActionItem {
  id: string;
  title: string;
  keywords?: string[];
}

/** Reads a command where it is typed. `null` for an empty one. Wire: `bennu_command_run`. */
export function commandRun(root: string, file: string, source: string, offset: number, text: string): Promise<CommandReply | null> {
  return bennu('bennu_command_run', { args: { root, file, source, offset, text } });
}

export interface CommandHint {
  /** What goes in the field. */
  text: string;
  /** value · field · subject · verb · var · command */
  kind: string;
  detail: string;
}

/** What the field offers: words that finish the one typed, or — empty — commands that fit the caret. Wire: `bennu_command_hints`. */
export function commandHints(root: string, file: string, source: string, offset: number, text: string): Promise<{ complete: CommandHint[]; suggest: CommandHint[] }> {
  return bennu('bennu_command_hints', { args: { root, file, source, offset, text } });
}

/** The IDE's actions a command can name. Wire: `bennu_command_actions`. */
export function commandActions(actions: CommandActionItem[]): Promise<void> {
  return bennu('bennu_command_actions', { args: { actions } });
}

/** The option picked for a question; `sticky` when «Ricorda» was ticked. Wire: `bennu_command_remember`. */
export function commandRemember(root: string, key: string, label: string, sticky: boolean): Promise<void> {
  return bennu('bennu_command_remember', { args: { root, key, label, sticky } });
}

/** A word of a command meant another constant than the one it gave (the user swapped it): next time it means that one.
 *  Wire: `bennu_command_learn_word`. */
export function commandLearnWord(root: string, word: string, value: string): Promise<void> {
  return bennu('bennu_command_learn_word', { args: { root, word, value } });
}

export interface CommandUnanswered {
  text: string;
  why: string;
}

/** The commands typed in this project that got no answer, most recent first. Wire: `bennu_command_unanswered`. */
export function commandUnanswered(root: string): Promise<CommandUnanswered[]> {
  return bennu('bennu_command_unanswered', { args: { root } });
}

/** Forgets every remembered answer. Wire: `bennu_command_forget`. */
export function commandForget(): Promise<void> {
  return bennu('bennu_command_forget', {});
}

// ── The «Short commands» window: words, rules, templates ─────────────────────────────────────────────────────────────

/** A word the commands know, and where it comes from. */
export interface CommandWordRow {
  word: string;
  meaning: string;
  /** bennu · project · profile · learned · rules · docs */
  source: 'bennu' | 'project' | 'profile' | 'learned' | 'rules' | 'docs';
}

/** Every word: Bennu's dictionary, the user's glossaries, what corrections taught, the rules' and the documentation's.
 *  Wire: `bennu_command_words`. */
export function commandWords(root: string): Promise<CommandWordRow[]> {
  return bennu('bennu_command_words', { args: { root } });
}

/** A word of the user's added or changed, in the project's glossary or the profile's. Wire: `bennu_command_word_save`. */
export function commandWordSave(root: string, project: boolean, word: string, meaning: string): Promise<void> {
  return bennu('bennu_command_word_save', { args: { root, project, word, meaning } });
}

/** A word of the user's, or one a correction taught, forgotten. Wire: `bennu_command_word_forget`. */
export function commandWordForget(root: string, source: 'project' | 'profile' | 'learned', word: string): Promise<void> {
  return bennu('bennu_command_word_forget', { args: { root, source, word } });
}

/** What a line of the rules was read as. */
export interface CommandRuleLine {
  line: string;
  /** means · requires · prefers · avoids · number · filler · comment · unknown */
  kind: 'means' | 'requires' | 'prefers' | 'avoids' | 'number' | 'filler' | 'comment' | 'unknown';
  read: string;
}

/** The rules in sentences as written (project, profile) and what each line was read as. Wire: `bennu_command_rules`. */
export function commandRules(root: string): Promise<{ project: string; profile: string; lines: CommandRuleLine[] }> {
  return bennu('bennu_command_rules', { args: { root } });
}

/** Saves the project's or the profile's rules; what each line is read as. Wire: `bennu_command_rules_save`. */
export function commandRulesSave(root: string, project: boolean, text: string): Promise<CommandRuleLine[]> {
  return bennu('bennu_command_rules_save', { args: { root, project, text } });
}

export interface CommandReasonReading {
  /** The reason's words: role `neg` · `names` (note: what of the call) · `number` · `filler` · `unknown`. */
  words: CommandWord[];
  /** The rule it teaches (when the call is used), to save with `commandRuleAdd`; none when it names nothing of the call. */
  rule?: string | null;
  explain: string;
}

/** «Not this one, because …» in the user's words, read against the rejected call. Wire: `bennu_command_reason`. */
export function commandReason(root: string, label: string, code: string, command: string, reason: string): Promise<CommandReasonReading> {
  return bennu('bennu_command_reason', { args: { root, label, code, command, reason } });
}

/** One rule more, in use at once (`ordine è singolare`, `per ordini non usare X.search`, `ignora qui`): what it was read
 *  as; rejected when it is not a rule. Wire: `bennu_command_rule_add`. */
export function commandRuleAdd(root: string, project: boolean, line: string): Promise<CommandRuleLine> {
  return bennu('bennu_command_rule_add', { args: { root, project, line } });
}

/** A template in use. */
export interface CommandTemplateRow {
  id: string;
  /** The family it is an alternative of (`sort.helper`), empty for one of its own. */
  family: string;
  words: string[];
  keys: [string, string][];
  /** The Java text, `⦃name⦄` where Bennu fills in. */
  text: string;
  /** Which one is in use: Bennu's, or the user's in the project or the profile. */
  source: 'bennu' | 'project' | 'profile';
  /** A user's template that replaces one of Bennu's of the same id. */
  overrides: boolean;
}

/** Every template in use, the user's over Bennu's. Wire: `bennu_command_templates`. */
export function commandTemplates(root: string): Promise<CommandTemplateRow[]> {
  return bennu('bennu_command_templates', { args: { root } });
}

/** A template of the user's saved (new, or replacing Bennu's of that id). Wire: `bennu_command_template_save`. */
export function commandTemplateSave(root: string, project: boolean, id: string, words: string[], keys: [string, string][], text: string): Promise<void> {
  return bennu('bennu_command_template_save', { args: { root, project, id, words, keys, text } });
}

/** A template of the user's removed: Bennu's of that id is in use again. Wire: `bennu_command_template_forget`. */
export function commandTemplateForget(root: string, project: boolean, id: string): Promise<void> {
  return bennu('bennu_command_template_forget', { args: { root, project, id } });
}

// ── Reasoning: how candidates are ranked, why a command came out as it did, corrections, measurement ─────────────────

/** How the ranking is tuned. `weights: null` is Bennu's own order of criteria. */
export interface CommandTuning {
  /** In the order of `features`. */
  weights: number[] | null;
  /** Scores closer than this are a question rather than a choice. */
  tie_margin: number;
  /** A code answer less sure than this (0–1) is not shown. 0 shows everything. */
  min_confidence: number;
}

export interface CommandTuningView {
  project: CommandTuning | null;
  profile: CommandTuning | null;
  effective: CommandTuning;
  /** The criteria, in order: preferred, at_hand, used, related, named, method_said, project, declared, kept, calls, name_fit, arity, lemma_said, verb_fit, number_fit, type_fit, unsaid. */
  features: string[];
  bennu_weights: number[];
  learned_enabled: boolean;
  learned_examples: number;
  /** Examples the project's own calls taught (Learn from the project). */
  project_examples: number;
  learned_weights: number[];
  learned_agreement: number;
}

/** The tuning as set in the project and the profile, the one in use, and the learned weights. Wire: `bennu_command_tuning`. */
export function commandTuning(root: string): Promise<CommandTuningView> {
  return bennu('bennu_command_tuning', { args: { root } });
}

/** Saves the project's or the profile's tuning; `null` removes it. Wire: `bennu_command_tuning_save`. */
export function commandTuningSave(root: string, project: boolean, tuning: CommandTuning | null): Promise<void> {
  return bennu('bennu_command_tuning_save', { args: { root, project, tuning } });
}

/** Switches the learned weights on or off, or forgets every correction. Wire: `bennu_command_learned_weights`. */
export function commandLearnedWeights(root: string, change: { enabled?: boolean; reset?: boolean }): Promise<void> {
  return bennu('bennu_command_learned_weights', { args: { root, ...change } });
}

export interface CommandCandidate {
  /** `Type.method` */
  label: string;
  code: string;
  score: number;
  /** 0–1, its share among the candidates. */
  confidence: number;
  features: { name: string; value: number; contribution: number }[];
  /** The project writes it (not only declared). */
  written: boolean;
}

export interface CommandExplanation {
  candidates: CommandCandidate[];
  rejected: { label: string; why: string }[];
  weights: number[];
  custom: boolean;
  /** How each word of the command was read. */
  reading: CommandWord[];
}

/** «Why?»: every call the command could be, best first, and the ones set aside. Wire: `bennu_command_explain`. */
export function commandExplain(root: string, file: string, source: string, offset: number, text: string): Promise<CommandExplanation> {
  return bennu('bennu_command_explain', { args: { root, file, source, offset, text } });
}

/** «It was this one»: kept for the learned weights; returns the rule that would say it outright. Wire: `bennu_command_prefer`. */
export function commandPrefer(root: string, file: string, source: string, offset: number, text: string, label: string): Promise<{ rule: string; examples: number; agreement: number }> {
  return bennu('bennu_command_prefer', { args: { root, file, source, offset, text, label } });
}

export interface CommandMeasure {
  n: number;
  right: number;
  asked: number;
  silent: number;
  wrong: number;
  misses: { command: string; want: string; got: string }[];
}

/** How well the commands give back the project's own calls, with the tuning in use and with `tuning` if given. Slow on a
 *  big project (seconds). Wire: `bennu_command_measure`. */
export function commandMeasure(root: string, tuning?: CommandTuning): Promise<{ current: CommandMeasure; candidate: CommandMeasure | null }> {
  return bennu('bennu_command_measure', { args: { root, tuning: tuning ?? null } });
}

export interface CommandLearnedFromProject {
  /** Examples the project's calls taught. */
  examples: number;
  /** On the calls not learned from: the ranking in use, and with the learned weights. */
  before: CommandMeasure;
  after: CommandMeasure;
  /** Kept: it measured better, and the learned weights are switched on. */
  adopted: boolean;
  why_not?: string;
}

/** Learns the ranking from the project's own calls — half teach, half judge — and keeps it only when it measures better.
 *  Slow on a big project (seconds). Wire: `bennu_command_learn_from_project`. */
export function commandLearnFromProject(root: string): Promise<CommandLearnedFromProject> {
  return bennu('bennu_command_learn_from_project', { args: { root } });
}

// ── Inspect: the debugger of one method ────────────────────────────────────────────────────────────────────────────

/** One shape of a call: the text with `⦃n⦄` slots, how often and where it is written, the values seen per slot. */
export interface CommandShapeView {
  text: string;
  count: number;
  /** Up to six of the files that write it (relative to the project in `commandProjectTemplates`). */
  files: string[];
  tests_only: boolean;
  declared: boolean;
  seen: string[][];
  seen_in_tests: string[][];
  test_words: string[];
}

/** A template the project's own calls give. */
export interface CommandProjectTemplate extends CommandShapeView {
  receiver: string;
  method: string;
  /** `[name, type]` of each slot, in the order of `⦃0⦄`, `⦃1⦄`… */
  slots: [string, string][];
  file_count: number;
}

/** Every template the project's calls give, most written first. Wire: `bennu_command_project_templates`. */
export function commandProjectTemplates(root: string): Promise<CommandProjectTemplate[]> {
  return bennu('bennu_command_project_templates', { args: { root } });
}

export interface CommandInspection {
  receiver: string;
  method: string;
  /** Other methods of that name in the project (`Type.method`). */
  also: string[];
  /** Each declaration on the receiver: [params as written, return type]. */
  declared: [string, string][];
  /** find · count · exists · delete · save · convert — null: the name says no verb, so its words must be said. */
  action: string | null;
  /** The words of the receiver a command must say. */
  subject: string[];
  /** Classes holding a field of the receiver's type. */
  held_by: string[];
  slots: { name: string; ty: string; kind: 'value' | 'text' | 'flag' | 'builder' | 'page' | 'other'; inside: string[] }[];
  shapes: CommandShapeView[];
  /** Its javadoc's words. */
  words: string[];
  /** The user's rules that name it. */
  rules: string[];
  /** Commands that should give each written shape back, and what they give now. */
  probes: { command: string; want: string; got: string; result: 'right' | 'asked' | 'silent' | 'wrong' }[];
  /** What its body does: the catalog's constructs recognised in it (`absent.throw`, `stream.filter`), in order. */
  does: string[];
  /** How often the project calls it. */
  calls: number;
  /** Share of its answers the user kept (0–1), once enough were seen. */
  kept: number | null;
}

/** Everything Bennu reads about a method (`Type.method` or `method`) and makes of it; null when nothing declares it.
 *  Wire: `bennu_command_inspect`. */
export function commandInspect(root: string, name: string): Promise<CommandInspection | null> {
  return bennu('bennu_command_inspect', { args: { root, name } });
}
