/**
 * `.tsv` / `.csv` colouring — one hue per **column**, so a value can be followed down the file
 * without counting delimiters.
 *
 * A stream mode and not a grammar: the whole language is "cells separated by one character",
 * and the only state is which column the caret is in and whether a quoted field is still open
 * (it may run across lines, so the state survives a line break).
 *
 * The delimiter is fixed by the extension for a `.tsv`; for a `.csv` it is sniffed from the first
 * line — `;` is what an Italian Excel writes, and a `.csv` that is not comma-separated is the
 * rule here, not the exception. `utils/delimited.ts` owns the sniffing and the quote rule, so the
 * colours, the table preview and the diff cannot disagree about where a cell ends.
 */

import type { StreamParser } from '@codemirror/language';
import { sniffDelimiter, type Delimiter } from '$lib/utils/delimited';

interface State {
  /** Zero-based column of the cell being read. */
  col: number;
  /** One-based line number; the header is line 1. */
  line: number;
  /** A quoted field is open — it can span lines, so `col` must not reset at the next one. */
  quoted: boolean;
  /** The next character starts a field (the only place a quote opens one). */
  fieldStart: boolean;
  delimiter: Delimiter | null;
}

/** Four hues cycle: enough to tell neighbours apart, few enough not to read as noise. */
const COLUMN_TOKENS = ['string', 'typeName', 'number', 'atom'] as const;

/**
 * @param fixed  The delimiter, when the extension decides it; otherwise it is sniffed from line 1.
 */
export function delimitedParser(fixed?: Delimiter): StreamParser<State> {
  return {
    name: fixed === '\t' ? 'tsv' : 'csv',
    startState: () => ({ col: 0, line: 0, quoted: false, fieldStart: true, delimiter: fixed ?? null }),
    copyState: (s) => ({ ...s }),
    token(stream, state) {
      if (stream.sol() && !state.quoted) {
        state.col = 0;
        state.line += 1;
        state.fieldStart = true;
        if (state.line === 1 && !fixed) state.delimiter = sniffDelimiter(stream.string);
      }
      const delimiter = state.delimiter ?? ',';
      const tone = state.line === 1 ? 'heading' : COLUMN_TOKENS[state.col % COLUMN_TOKENS.length];

      if (!state.quoted && stream.peek() === delimiter) {
        stream.next();
        state.col += 1;
        state.fieldStart = true;
        return 'operator';
      }
      if (!state.quoted && state.fieldStart && stream.peek() === '"') {
        state.quoted = true;
        stream.next();
      }
      state.fieldStart = false;

      if (state.quoted) {
        while (!stream.eol()) {
          if (stream.next() !== '"') continue;
          if (stream.peek() === '"') stream.next();
          else { state.quoted = false; break; }
        }
        return tone;
      }
      // Always advances: the delimiter case returned above, so the first character is cell text.
      stream.next();
      while (!stream.eol() && stream.peek() !== delimiter) stream.next();
      return tone;
    },
  };
}
