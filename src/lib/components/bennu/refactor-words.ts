/**
 * A refactoring the short command named in words (`estrai le righe 40-60 in un metodo calcolaSconto`, `sposta il metodo
 * calcola in PrezzoService`, `porta su il metodo`) — `bennu-commands`' `RefactorWords` — and which row of the editor's
 * refactoring list answers it. Pure, so it is tested alone; the editor selects, plans and applies.
 */
import type { RefactorOffer } from '$lib/ipc/bennu/refactor';

export interface RefactorWords {
  /** The refactoring's id as the list has it: `extract-method`, `inline-variable`, `move-member`, … */
  refactor: string;
  /** The name of what it introduces, given by a rename right after. */
  name?: string;
  /** The member it acts on, when the caret was not on it (the window goes there first). */
  symbol?: string;
  /** The class a member moves into. */
  target?: string;
  /** Lines to select first, 1-based and both included. */
  lines?: [number, number];
}

/** What answers the words: a row that applies as it is, a row that still asks for its target (`picks`), or none. */
export type OfferChoice = { offer: RefactorOffer; picks: boolean } | null;

/**
 * The row of the list the words name. Moves are rows per target (`move-member:PrezzoService`); a target the list does not
 * carry is asked of the index through the row that picks one.
 */
export function chooseOffer(offers: readonly RefactorOffer[], words: RefactorWords): OfferChoice {
  const usable = offers.filter((o) => !o.reason);
  const base = (o: RefactorOffer) => o.id.split(/[:@]/)[0];
  if (words.target) {
    const exact = usable.find((o) => base(o) === words.refactor && o.id.endsWith(`:${words.target}`));
    if (exact) return { offer: exact, picks: false };
  }
  const same = usable.filter((o) => base(o) === words.refactor);
  const direct = same.find((o) => !o.picks_target);
  if (direct && (!words.target || same.length === 1)) return { offer: direct, picks: false };
  const picker = same.find((o) => o.picks_target);
  if (picker) return { offer: picker, picks: true };
  return direct ? { offer: direct, picks: false } : null;
}

/** Why the words found no row, said as the editor's toast. */
export function noOfferReason(offers: readonly RefactorOffer[], words: RefactorWords): string {
  const refused = offers.find((o) => o.id.split(/[:@]/)[0] === words.refactor && o.reason);
  if (refused) return `Bennu: ${refused.label} — ${refused.reason}`;
  return words.lines
    ? `Bennu: «${words.refactor}» non si applica alle righe ${words.lines[0]}–${words.lines[1]}`
    : 'Bennu: qui non si applica — metti il cursore (o la selezione) su quello da rifattorizzare';
}

/** Lines `first..last` (1-based, both included) of `text` as offsets to select: from the first line's code (its
 *  indentation left out) to the end of the last one. `null` past the end of the text. */
export function lineSpan(text: string, first: number, last: number): { from: number; to: number } | null {
  const starts = [0];
  for (let i = 0; i < text.length; i++) if (text[i] === '\n') starts.push(i + 1);
  if (first < 1 || first > starts.length) return null;
  const lastLine = Math.min(last, starts.length);
  const lineEnd = lastLine < starts.length ? starts[lastLine] - 1 : text.length;
  const to = text[lineEnd - 1] === '\r' ? lineEnd - 1 : lineEnd;
  let from = starts[first - 1];
  while (from < to && (text[from] === ' ' || text[from] === '\t')) from++;
  return { from, to };
}
