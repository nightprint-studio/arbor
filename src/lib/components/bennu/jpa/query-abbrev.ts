/**
 * Emmet for queries in Java — `s#Ordine>cliente(numero)[stato]` typed in a `@Query` string (or any
 * query string Bennu recognises), or on a line of its own in a repository.
 *
 * In a string it becomes the JPQL or native SQL it stands for; in a repository it becomes a whole
 * method: the `@Query`, the name Spring Data would derive, the `@Param`s. The schema is the
 * project's entities, so it works without a database connection.
 *
 * Same arrangement as Picus's SQL abbreviations (`picus/sql-intel/abbrev.ts`): nothing here decides
 * what an abbreviation is. `bennu_jpa_abbrev` answers for any caret in a Java buffer — usually
 * "not one" — and its single answer drives both the ghost preview (Tab writes it) and the names the
 * popup offers, so the two can never disagree about the line.
 */

import type { Completion, CompletionContext, CompletionResult, CompletionSource } from '@codemirror/autocomplete';
import type { EditorView } from '@codemirror/view';
import { makeByteToU16, makeU16ToByte } from '$lib/components/shared/ui/code-editor';
import type { InlineCompletion, InlineCompletionSource } from '$lib/components/shared/ui/code-editor';
import { jpaAbbrev, type JpaAbbrev, type JpaAbbrevOption } from '$lib/ipc/bennu/jpa';
import { projectStore } from '$lib/stores/bennu/project.svelte';

/** A burst of keystrokes costs one round trip; a question typed past inside the window is never sent. */
const DEBOUNCE_MS = 60;
const MAX_ANSWERS = 60;

/** Cheap shape test that keeps the round trip off ordinary lines: a verb and `#` somewhere on the line.
 *  Only a gate — whether it *is* an abbreviation is the backend's call. */
const MAYBE = /\b[a-z]{1,2}#/i;

const answers = new Map<string, JpaAbbrev>();
const inflight = new Map<string, Promise<JpaAbbrev | null>>();
let latestKey = '';

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function remember(key: string, answer: JpaAbbrev) {
  answers.set(key, answer);
  while (answers.size > MAX_ANSWERS) {
    const oldest = answers.keys().next();
    if (oldest.done) break;
    answers.delete(oldest.value);
  }
}

/** The answer for the caret, `null` when there is no Java file, no abbreviation-looking line, or the
 *  question was superseded. The key holds the line's text and position: the answer depends on the
 *  line, and on the file only through which repository it is — stable while the line is typed. */
async function ask(source: string, pos: number, lineFrom: number, lineText: string): Promise<JpaAbbrev | null> {
  const path = projectStore.activeFilePath;
  const ext = path?.toLowerCase().split('.').pop();
  if (!path || (ext !== 'java' && ext !== 'sql') || !MAYBE.test(lineText)) return null;
  const key = `${path}\n${pos}\n${lineFrom}\n${lineText}`;
  const cached = answers.get(key);
  if (cached) return cached;
  const running = inflight.get(key);
  if (running) return running;
  latestKey = key;
  const call = (async (): Promise<JpaAbbrev | null> => {
    try {
      await sleep(DEBOUNCE_MS);
      if (latestKey !== key) return null;
      const answer = await jpaAbbrev(path, source, makeU16ToByte(source)(pos));
      remember(key, answer);
      return answer;
    } catch {
      // bennu-be busy or the project not indexed yet: no preview, nothing broken
      return null;
    } finally {
      inflight.delete(key);
    }
  })();
  inflight.set(key, call);
  return call;
}

function askAt(view: EditorView, pos: number): Promise<JpaAbbrev | null> {
  const line = view.state.doc.lineAt(pos);
  return ask(view.state.doc.toString(), pos, line.from, line.text);
}

/** Ghost text: ` → <the query>` (or the method), Tab replaces the abbreviation with it. Only from the
 *  end of the abbreviation — shown from its middle, accepting would swallow what the caret faces. */
export const javaQueryAbbrevPreview: InlineCompletionSource = async (view, pos): Promise<InlineCompletion | null> => {
  const answer = await askAt(view, pos);
  if (!answer?.isAbbreviation || !answer.text) return null;
  const source = view.state.doc.toString();
  const toU16 = makeByteToU16(source);
  const from = toU16(answer.start);
  const to = toU16(answer.end);
  if (pos < from || !/^[)\]\s]*$/.test(source.slice(pos, to))) return null;
  const multiline = answer.text.includes('\n');
  return { text: multiline ? `\n${answer.text}` : ` → ${answer.text}`, insert: answer.text, replace: { from, to } };
};

const TYPES: Record<JpaAbbrevOption['kind'], string> = {
  verb: 'keyword',
  entity: 'class',
  field: 'property',
  relation: 'variable',
  operator: 'operator',
};

function option(o: JpaAbbrevOption): Completion {
  return {
    label: o.label,
    type: TYPES[o.kind],
    detail: o.detail || undefined,
    // the relation paths a join follows come before the entities it could name
    boost: o.kind === 'relation' ? 1 : 0,
  };
}

/** For Java: the entities, fields and operators inside a query abbreviation; `inner` everywhere else. */
export function javaQueryAbbrevCompletion(inner: CompletionSource): CompletionSource {
  return async (ctx: CompletionContext): Promise<CompletionResult | null> => {
    const line = ctx.state.doc.lineAt(ctx.pos);
    const answer = MAYBE.test(line.text) ? await ask(ctx.state.doc.toString(), ctx.pos, line.from, line.text) : null;
    if (!answer?.isAbbreviation || answer.options.length === 0) return inner(ctx);
    const labels = answer.options.map((o) => o.label.toUpperCase());
    if (nothingLeftToOffer(labels, answer.prefix)) return null;
    return {
      from: ctx.pos - answer.prefix.length,
      options: answer.options.map(option),
      // a predicate, so the keystroke that completes a name re-asks and the popup closes (see below)
      validFor: (text: string) => WORD.test(text) && !nothingLeftToOffer(labels, text),
    };
  };
}

const WORD = /^[A-Za-z0-9_$]*$/;

/**
 * For a `.sql` file: the same abbreviations read against the tables the entities map — but only while
 * `liveSchema()` is false. A connection open in the Database window knows the real schema (types,
 * every foreign key, the tables no entity maps), so Picus answers then and this stands down.
 */
export function sqlFileEntityAbbrev(liveSchema: () => boolean): {
  preview: InlineCompletionSource;
  completion: (inner: CompletionSource) => CompletionSource;
} {
  return {
    preview: (view, pos) => (liveSchema() ? null : javaQueryAbbrevPreview(view, pos)),
    completion: (inner) => {
      const withEntities = javaQueryAbbrevCompletion(inner);
      return (ctx) => (liveSchema() ? inner(ctx) : withEntities(ctx));
    },
  };
}

/** The typed name is one of the options and nothing longer starts with it. An open popup owns Tab — the
 *  key that writes the preview — so it must close once there is nothing left to pick. */
function nothingLeftToOffer(labels: string[], typed: string): boolean {
  if (!typed) return false;
  const upper = typed.toUpperCase();
  return labels.includes(upper) && !labels.some((l) => l !== upper && l.startsWith(upper));
}
