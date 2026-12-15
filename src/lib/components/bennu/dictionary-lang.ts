/**
 * `.df` dictionary files — colouring only.
 *
 * The format, as the Italian Wiktionary-derived dictionaries write it, is one entry per block:
 *
 * ```
 * @ headword
 * : /pronunciation/
 * & inflected form          (any number — plurals, conjugations)
 * <html>…the definition…    (a single, often very long, line)
 *                           (blank line ends the entry)
 * ```
 *
 * The first character of a line says what it is, so a stream mode is enough: the headword is the
 * heading, the pronunciation and the forms get their own hues, and the `<html>` body has its
 * tags and entities picked out so the definition text reads through the markup. No state is
 * needed — every line stands alone — which also keeps a 27 MB file cheap to re-tokenise.
 *
 * Deliberately no table view and no diagnostics: a dictionary has ~65k entries and the editor's
 * job here is reading and fixing one entry, not browsing them all.
 */

import type { StreamParser } from '@codemirror/language';

export const dictionaryParser: StreamParser<null> = {
  name: 'df',
  startState: () => null,
  token(stream) {
    if (stream.sol()) {
      const first = stream.peek();
      if (first === '@') { stream.skipToEnd(); return 'heading'; }
      if (first === ':') { stream.skipToEnd(); return 'atom'; }
      if (first === '&') { stream.skipToEnd(); return 'string'; }
    }
    // Definition body (or a stray continuation line): tags and entities against plain text.
    if (stream.peek() === '<') {
      if (stream.match(/^<\/?[A-Za-z][^>]*>/)) return 'tag';
      stream.next();
      return null;
    }
    if (stream.match(/^&#?\w+;/)) return 'atom';
    // Always advances: the cases above consume at least one character, this one stops before the
    // next `<` or `&`.
    stream.next();
    stream.match(/^[^<&]*/);
    return null;
  },
};
