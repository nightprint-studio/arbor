import { describe, it, expect, vi } from 'vitest';
import { StringStream } from '@codemirror/language';
import Prism from 'prismjs';

// The completion and hover sources pull in the whole editor; the tokenizer needs none of it.
vi.mock('./lsp-lang', () => ({
  backendCompletionSource: () => () => null,
  eagerBackendCompletionSource: () => () => null,
  keyBackendCompletionSource: () => () => null,
  backendHoverSource: () => () => null,
}));
// The palette is asked of the backend over Tauri; the tokenizer needs none of it.
vi.mock('$lib/ipc/bennu/lsp', () => ({ patinaHighlightPalette: () => Promise.resolve([]) }));

import { INSTANT_KINDS, patinaMode } from './patina-lang';
import '$lib/utils/prism-languages/patina';

/** Tokenise several lines with a real {@link StringStream}, carrying the state across them as `StreamLanguage` does. */
function tokensOver(lines: string[]): Array<[string, string | null]> {
  const state = patinaMode.startState!(2);
  const out: Array<[string, string | null]> = [];
  for (const line of lines) {
    const stream = new StringStream(line, 2, 2, undefined);
    let guard = 0;
    while (!stream.eol()) {
      const before = stream.pos;
      const style = patinaMode.token(stream, state);
      expect(stream.pos, `stalled at ${before} in ${JSON.stringify(line)}`).toBeGreaterThan(before);
      out.push([line.slice(before, stream.pos), style]);
      stream.start = stream.pos;
      if (++guard > 400) throw new Error('runaway');
    }
  }
  return out;
}

const tokens = (line: string) => tokensOver([line]);
const styleOf = (line: string, text: string) => tokens(line).find(([s]) => s === text)?.[1];

// The instant layer is a stopgap until Patina's own rule answers: its kinds must be names of that rule (the palette's
// classes), and on what it does colour it must agree with it — or the colours would jump when the answer lands.
describe('patina instant layer: the kinds are Patina’s', () => {
  it('names only kinds of Patina’s palette', () => {
    // `patina_syntax::highlight::Kind::name()`, all of them.
    const patina = new Set([
      'keyword', 'self_value', 'boolean', 'type', 'type_decl', 'primitive_type', 'function', 'function_decl', 'method',
      'associated_fn', 'field', 'named_arg', 'variant', 'constant', 'module_path', 'variable', 'macro', 'attribute', 'label',
      'comment', 'doc_comment', 'comment_code', 'comment_strong', 'comment_heading', 'string', 'string_hole', 'hole_path',
      'i18n_key', 'catalog_id', 'number', 'duration', 'operator', 'punctuation', 'bracket',
    ]);
    for (const k of INSTANT_KINDS) expect(patina.has(k), k).toBe(true);
  });

  it('every token it gives is a `ptn_` kind or nothing', () => {
    const all = tokensOver(['#[on(StepOn)]', 'pub fn f(p: Player) -> int { // c', '  let x = block!("tnt") + 40t + 1.5', '}']);
    for (const [, style] of all) {
      if (style === null) continue;
      expect(style.startsWith('ptn_'), style).toBe(true);
      expect((INSTANT_KINDS as readonly string[]).includes(style.slice(4)), style).toBe(true);
    }
  });
});

describe('patina instant layer: what a line shows on its face', () => {
  it('keywords, reserved words, self and booleans', () => {
    expect(styleOf('pub fn f() {', 'pub')).toBe('ptn_keyword');
    expect(styleOf('pub fn f() {', 'fn')).toBe('ptn_keyword');
    expect(styleOf('let x = async', 'async')).toBe('ptn_keyword');
    expect(styleOf('self.x', 'self')).toBe('ptn_self_value');
    expect(styleOf('-> Self', 'Self')).toBe('ptn_self_value');
    expect(styleOf('x = true', 'true')).toBe('ptn_boolean');
  });

  it('comments, and `///` documentation apart from `////`', () => {
    expect(styleOf('let a = 1 // note', '// note')).toBe('ptn_comment');
    expect(styleOf('/// Doc.', '/// Doc.')).toBe('ptn_doc_comment');
    expect(styleOf('//// not doc', '//// not doc')).toBe('ptn_comment');
  });

  it('strings, raw strings, and one that does not close ends with its line', () => {
    expect(styleOf('f("a\\"b")', '"a\\"b"')).toBe('ptn_string');
    expect(styleOf('r"{x}"', 'r"{x}"')).toBe('ptn_string');
    const two = tokensOver(['let a = "open', 'let b = 1']);
    expect(two.filter(([s, st]) => s === 'let' && st === 'ptn_keyword').length).toBe(2);
  });

  it('numbers and durations, as the lexer tells them apart', () => {
    expect(styleOf('g(42)', '42')).toBe('ptn_number');
    expect(styleOf('g(2.0f32)', '2.0f32')).toBe('ptn_number');
    expect(styleOf('g(0x1F)', '0x1F')).toBe('ptn_number');
    expect(styleOf('g(40t)', '40t')).toBe('ptn_duration');
    expect(styleOf('g(500ms)', '500ms')).toBe('ptn_duration');
    expect(styleOf('g(3min)', '3min')).toBe('ptn_duration');
  });

  it('a label', () => {
    expect(styleOf("break 'outer", "'outer")).toBe('ptn_label');
  });

  it('a form with its `!`, and `!=` left as a comparison', () => {
    expect(styleOf('ui!("x")', 'ui!')).toBe('ptn_macro');
    expect(styleOf('a != b', 'a')).toBe(null);
    expect(styleOf('a != b', '!=')).toBe('ptn_operator');
  });

  it('a capitalised name is a type, a name before `(` a call, any other name nothing', () => {
    expect(styleOf('let p: BlockPos = x', 'BlockPos')).toBe('ptn_type');
    expect(styleOf('spot(1)', 'spot')).toBe('ptn_function');
    expect(styleOf('spot (1)', 'spot')).toBe(null);
    expect(styleOf('let x = y', 'y')).toBe(null);
  });

  it('the `#` and the name of an attribute, even across lines; the arguments keep their own', () => {
    expect(styleOf('#[server]', '#')).toBe('ptn_attribute');
    expect(styleOf('#[server]', 'server')).toBe('ptn_attribute');
    expect(styleOf('#![allow]', '#!')).toBe('ptn_attribute');
    expect(styleOf('#[on(StepOn, every: 10t)]', 'StepOn')).toBe('ptn_type');
    expect(styleOf('#[on(StepOn, every: 10t)]', '10t')).toBe('ptn_duration');
    const split = tokensOver(['#[', 'test]']);
    expect(split.find(([s]) => s === 'test')?.[1]).toBe('ptn_attribute');
    expect(styleOf('a # [b]', 'b')).toBe(null);
  });

  it('brackets are left to the rainbow layer; operators and punctuation have their kinds', () => {
    expect(styleOf('f(x)', '(')).toBe(null);
    expect(styleOf('a ..= b', '..=')).toBe('ptn_operator');
    expect(styleOf('a -> b', '->')).toBe('ptn_operator');
    expect(styleOf('a, b', ',')).toBe('ptn_punctuation');
    expect(styleOf('a::b', ':')).toBe('ptn_punctuation');
  });
});

describe('patina Prism grammar: primitive types', () => {
  const classes = (code: string, text: string): string[] => {
    const walk = (toks: Array<string | Prism.Token>): string[] | null => {
      for (const t of toks) {
        if (typeof t === 'string') continue;
        if (typeof t.content === 'string' && t.content === text) return [t.type, ...(Array.isArray(t.alias) ? t.alias : t.alias ? [t.alias] : [])];
        if (Array.isArray(t.content)) {
          const r = walk(t.content);
          if (r) return r;
        }
      }
      return null;
    };
    return walk(Prism.tokenize(code, Prism.languages.patina)) ?? [];
  };

  it('tokenises primitives as `primitive-type`, apart from keywords and other types', () => {
    expect(classes('let x: int = 3', 'int')).toContain('primitive-type');
    expect(classes('fn f(a: str) -> fx {', 'fx')).toContain('primitive-type');
    expect(classes('Option<bool>', 'bool')).toContain('primitive-type');
    expect(classes('let x: int = 3', 'let')).toContain('keyword');
    expect(classes('Option<bool>', 'Option')).toContain('class-name');
  });

  it('leaves a field called like a primitive alone', () => {
    expect(classes('Foo { str: 1 }', 'str')).not.toContain('primitive-type');
  });
});
