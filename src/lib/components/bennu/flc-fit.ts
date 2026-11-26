/**
 * Fitting a full-line suggestion to what the line already has after the caret.
 *
 * The model writes the rest of the line from the text BEFORE the caret; what follows the caret on that line —
 * the `)` and `{}` the editor closed for you — is not part of its question. So a suggestion can repeat it, and
 * accepting it would write the closers twice. This keeps only what is missing.
 */

export type FittedSuggestion =
  /** Nothing of it is missing: the line already says it. */
  | null
  /** Show exactly this, written at the caret, before what the line already has. */
  | { text: string }
  /** The suggestion contains what follows the caret in the middle (`a, b);` over `)`): show the whole of it in
   *  place of that text, so the result has it once. `length` is how many characters after the caret it covers. */
  | { text: string; replaceLength: number };

/** `suggestion` as it should be offered, given `afterCaret` — the rest of the caret's line, newline excluded. */
export function fitToLine(suggestion: string, afterCaret: string): FittedSuggestion {
  const rest = afterCaret.replace(/\s+$/, '');
  if (!rest) return suggestion ? { text: suggestion } : null;

  const body = suggestion.replace(/\s+$/, '');
  // The line already ends the way the suggestion does: only what comes before that is new.
  if (body.endsWith(rest)) {
    const missing = body.slice(0, body.length - rest.length);
    return missing.trim() ? { text: missing } : null;
  }
  // The suggestion goes on past what is there (`a, b);` over `)`): replace it, so it is written once.
  if (body.includes(rest)) return { text: body, replaceLength: rest.length };
  return { text: suggestion };
}
