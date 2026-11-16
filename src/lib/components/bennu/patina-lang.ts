/**
 * The `.ptn` {@link LanguageDescriptor} — Patina, the Voriz mod language.
 *
 * ## Colour comes from Patina, not from here
 *
 * A `.ptn` is coloured by **Patina's own rule** (`patina_syntax::highlight` in the Patina repository): the Patina package
 * exports it (`highlight`), `bennu-be` turns its answer into semantic tokens of class `ptn-<kind>`, and `BennuEditor` paints
 * them like a language server's. The colours are Patina's too (`highlight-palette`, see `patina-palette.ts`). fulcrum's
 * studio calls the same function and reads the same palette, so a mod script looks the same in both editors — which is the
 * point: two rules, one in TypeScript and one in Rust, had already drifted apart.
 *
 * The kinds the rule tells apart, from the neighbours of each token: `name(` a call, `.name(` a method, `.name` a field,
 * `Type::name(` an associated function (italic), `Mood::Calm` and `Some` a variant, `POWER` a constant, `fn name` and
 * `struct Name` a declaration (bold), `name:` a field between braces and a named argument between parentheses, `a::b::` a
 * module path, `block!` a form, the string of `t!("…")` a text key and that of `block!("…")` a catalog id, `"{p.x}"` a hole,
 * and in comments a `# heading`, `` `code` `` and `**bold**`.
 *
 * ## The instant layer
 *
 * The answer is a round-trip away, so a file opened now would sit uncoloured until it lands. The stream mode below is the
 * stopgap: the few kinds a single line shows on its face (keywords, comments, strings, numbers, a call, a form, an attribute),
 * painted with the **same classes**, so when the answer arrives the colours refine instead of jumping. It is also what colours
 * a ```ptn fence in a markdown file, where no semantic answer is asked for.
 *
 * Comments are no longer rendered as live markdown in a `.ptn` (14 Nov 2026): the studio cannot draw that, and the two
 * editors are meant to show the same thing. The markdown that matters in a comment — a heading, code, bold — is a kind of
 * the rule, in both.
 *
 * ## Folding
 *
 * A stream mode carries no tree, so blocks fold by their braces: a line whose last real `{` opens a block that
 * closes on a later line folds up to that `}` (strings and `//` comments skipped).
 */

import { patinaExtraFold, useBlockRange } from './patina-fold';
import { foldService, HighlightStyle, StreamLanguage, syntaxHighlighting } from '@codemirror/language';
import type { StreamParser } from '@codemirror/language';
import { ViewPlugin } from '@codemirror/view';
import { Tag } from '@lezer/highlight';
import type { LanguageDescriptor } from '$lib/components/shared/ui/code-editor';
import type { CompletionContext, CompletionResult, CompletionSource } from '@codemirror/autocomplete';
import { backendCompletionSource, backendHoverSource, eagerBackendCompletionSource, keyBackendCompletionSource } from './lsp-lang';
import { patinaIndent } from './patina-indent';
import { patinaLinkRange } from './patina-link';
import { stringContext } from './patina-strings';
import { ensurePatinaPalette, PTN_CLASS_PREFIX } from './patina-palette';

/** Patina's keywords, as its lexer has them — reserved-for-later words included. */
const KEYWORDS = new Set([
  'as', 'break', 'const', 'continue', 'crate', 'else', 'enum', 'fn', 'for', 'if', 'impl', 'in', 'let', 'loop',
  'match', 'mut', 'pub', 'return', 'super', 'struct', 'trait', 'use', 'where', 'while',
  'async', 'await', 'dyn', 'move', 'ref', 'static', 'task', 'type', 'unsafe', 'yield',
]);

/** A number as Patina's lexer reads it; the second group is a duration's unit. */
const NUMBER = /^(?:0x[0-9a-fA-F_]+|0b[01_]+|\d[\d_]*(?:\.\d[\d_]*)?)(f32|min|ms|s|t)?\b/;

/** The kinds the instant layer gives: a subset of Patina's, with the same names (and so the same classes and colours). */
export const INSTANT_KINDS = [
  'keyword', 'self_value', 'boolean', 'type', 'function', 'macro', 'attribute', 'label',
  'comment', 'doc_comment', 'string', 'number', 'duration', 'operator', 'punctuation',
] as const;
export type InstantKind = (typeof INSTANT_KINDS)[number];

/** One Lezer tag per kind, with no parent: the shared highlight style must not style them, only the palette's classes do. */
const TAGS = Object.fromEntries(INSTANT_KINDS.map((k) => [`ptn_${k}`, Tag.define()])) as Record<`ptn_${InstantKind}`, Tag>;

interface PatinaState {
  /** Just after an attribute's `[`: the next word is its name. */
  attrName: boolean;
  /** Just after `#` / `#!`: the next `[` opens an attribute. */
  attrOpen: boolean;
}

const tok = (k: InstantKind) => `ptn_${k}`;

export const patinaMode: StreamParser<PatinaState> = {
  name: 'patina',

  startState: () => ({ attrName: false, attrOpen: false }),

  // `'` is a label, never a character literal: Patina has none. The rainbow-bracket scanner reads this, so a
  // `'outer` does not swallow the brackets after it.
  languageData: { commentTokens: { line: '//' }, rainbowSingleQuote: false, indentOnInput: /^\s*[}\])]$/ },

  tokenTable: TAGS,

  token(stream, state): string | null {
    if (stream.eatSpace()) return null;
    // `///` documents, `////` does not (as in the lexer).
    if (stream.match(/^\/\/\/(?!\/)/)) {
      stream.skipToEnd();
      return tok('doc_comment');
    }
    if (stream.match('//')) {
      stream.skipToEnd();
      return tok('comment');
    }
    if (stream.match(/^#!?(?=\[)/)) {
      state.attrOpen = true;
      return tok('attribute');
    }
    if (state.attrOpen && stream.eat('[')) {
      state.attrOpen = false;
      state.attrName = true;
      return null;
    }
    state.attrOpen = false;
    // A string does not span lines: an unterminated one ends where its line does.
    if (stream.match(/^r?"(?:[^"\\]|\\.)*"?/)) return tok('string');
    if (stream.match(/^'[A-Za-z_]\w*/)) return tok('label');
    const num = stream.match(NUMBER) as RegExpMatchArray | null;
    if (num) return tok(num[1] && num[1] !== 'f32' ? 'duration' : 'number');

    const word = stream.match(/^[\p{L}_][\p{L}\p{N}_]*/u) as RegExpMatchArray | null;
    if (word) {
      const w = word[0];
      if (state.attrName) {
        state.attrName = false;
        return tok('attribute');
      }
      if (w === 'self' || w === 'Self') return tok('self_value');
      if (w === 'true' || w === 'false') return tok('boolean');
      if (KEYWORDS.has(w)) return tok('keyword');
      if (stream.peek() === '!' && stream.string.charAt(stream.pos + 1) !== '=') {
        stream.next();
        return tok('macro');
      }
      if (/^\p{Lu}/u.test(w)) return tok('type');
      if (stream.peek() === '(') return tok('function');
      return null;
    }
    state.attrName = false;
    // Brackets get no style of their own: the rainbow-bracket layer colours them by depth.
    if (stream.match(/^[()[\]{}]/)) return null;
    if (stream.match(/^(?:\.\.=?|->|=>|==|!=|<=|>=|&&|\|\||[-+*/%=<>!&|^?])/)) return tok('operator');
    stream.next();
    return tok('punctuation');
  },
};

/** Loads Patina's palette the first time an editor with Patina in it (a `.ptn`, a ```ptn fence) is created. */
const paletteLoader = ViewPlugin.define(() => {
  ensurePatinaPalette();
  return {};
});

/**
 * The instant layer's tags as the palette's classes, plus the palette loader. Also on the markdown host, because a nested
 * language brings no extensions of its own.
 */
export const patinaHighlight = [
  syntaxHighlighting(HighlightStyle.define(INSTANT_KINDS.map((k) => ({ tag: TAGS[`ptn_${k}`], class: `${PTN_CLASS_PREFIX}${k}` })))),
  paletteLoader,
];

// ── folding by braces ───────────────────────────────────────────────────────────

/**
 * Fold the block a line opens: from after its last real `{` to the `}` that closes it, when that is on a later
 * line. Strings and `//` comments are skipped on both sides; Patina has no other construct that hides a brace.
 */
const braceFold = foldService.of((state, lineStart, lineEnd) => {
  const line = state.doc.sliceString(lineStart, lineEnd);
  let open = -1;
  let inStr = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (inStr) {
      if (c === '\\') i++;
      else if (c === '"') inStr = false;
      continue;
    }
    if (c === '"') inStr = true;
    else if (c === '/' && line[i + 1] === '/') break;
    else if (c === '{') open = i;
    else if (c === '}' && open >= 0) open = -1;
  }
  if (open < 0) return null;
  const from = lineStart + open + 1;
  const text = state.doc.sliceString(from, Math.min(state.doc.length, from + 200_000));
  let depth = 1;
  inStr = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (inStr) {
      if (c === '\\') i++;
      else if (c === '"') inStr = false;
      continue;
    }
    if (c === '"') inStr = true;
    else if (c === '/' && text[i + 1] === '/') {
      const nl = text.indexOf('\n', i);
      if (nl < 0) return null;
      i = nl;
    } else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) {
      const to = from + i;
      return state.doc.lineAt(to).number > state.doc.lineAt(from).number ? { from, to } : null;
    }
  }
  return null;
});

/**
 * Completion for `.ptn`: the backend answers *what*, this chooses *how the token is read* — which depends on where the caret is.
 *
 * - in the text of a string: an id (`ui:avvio.solo`) is one token with its `:` and `.`, asked everywhere inside the quotes;
 * - in an interpolation hole `"{p.x}"`: a plain identifier, asked everywhere (a `{` is the trigger);
 * - anywhere else: the usual source.
 *
 * Without this the default source read `con` as the word in `t!("ui:con`, replaced only that, and left `ui:ui:conta`.
 */
const patinaCompletionSource: CompletionSource = (ctx: CompletionContext): Promise<CompletionResult | null> | CompletionResult | null => {
  const line = ctx.state.doc.lineAt(ctx.pos);
  const where = stringContext(line.text.slice(0, ctx.pos - line.from));
  if (where === 'text') return keyBackendCompletionSource(ctx);
  if (where === 'hole') return eagerBackendCompletionSource(ctx);
  return backendCompletionSource(ctx);
};

/** The `.ptn` language: shape from here, truth from the `language-intel` extension. */
export const patinaLanguage: LanguageDescriptor = {
  id: 'patina',
  createParser: () => Promise.reject(new Error('patina: highlighted by a stream mode')),
  classify: () => null,
  // Colour: the instant layer here, refined by Patina's own rule as semantic tokens (see the module doc).
  cmExtension: [
    StreamLanguage.define(patinaMode),
    patinaHighlight,
    foldService.of(patinaExtraFold),
    braceFold,
    patinaIndent,
  ],
  // `use …` collassa da solo all'apertura (impostazione "fold imports"), come gli import di Java.
  importFold: useBlockRange,
  // The gutter: the ranges come from `braceFold` above, not from a grammar.
  cmFold: true,
  serverFold: false,
  commentTokens: { line: '//' },
  // Ctrl/Cmd-hover: the one name under the pointer, not the whole `a.b` / `a::b` chain.
  linkRange: patinaLinkRange,
  // A Rust-shaped language: completion after a dot, a `::`, or a word — the default backend source's gate.
  intel: { completion: patinaCompletionSource, hover: backendHoverSource },
};
