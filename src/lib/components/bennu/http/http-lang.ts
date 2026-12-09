/**
 * The `.http` / `.rest` language for the editor: a request is a method and a URL, then headers, a blank line and
 * a body; `###` separates requests; `{{variables}}` are coloured wherever they are; `<` and `>` lines (a body
 * from a file, a response handler or file) are marked. A legacy stream parser, like the other small formats.
 */
import type { StreamParser, StringStream } from '@codemirror/language';

type Line = 'plain' | 'url' | 'header' | 'directive';

interface State {
  /** Where in a request we are: before it, in its headers, in its body. */
  phase: 'start' | 'headers' | 'body';
  line: Line;
  /** Inside a `{{ … }}`, where names, filters, operators and types each have their own colour. */
  expr: boolean;
  /** Nesting of `(` / `{` inside the expression: a `:` only introduces a type at depth 0. */
  depth: number;
  /** What the next word is, by what came before it: a filter after `|`, a type after `:`. */
  expect: 'filter' | 'type' | null;
}

/** What a new `.http` file starts with. */
export const NEW_HTTP_FILE = `# Run a request with Ctrl+Enter, or the ▶ beside it. Requests are separated by ###.
# Environments: http-client.env.json beside this file. Variables: @name = value, or {{$uuid}}.
@host = https://httpbin.org

### Get something
GET {{host}}/get
Accept: application/json

###
POST {{host}}/post
Content-Type: application/json

{ "id": "{{$uuid}}" }
`;

const DIRECTIVE = /^\s*@(name|doc|if|unless|for|let|expect|timeout|retry|no-redirect|insecure|env|use|fragment|fn)(?=\s|$)/;
const METHOD =/^(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS|TRACE|CONNECT)(?=\s|$)/;

/** One token inside `{{ … }}`: `name`, `$dynamic`, `a.b[0].c`, `| filter(args)`, `~`, `??`, `?`, `:type`, literals. */
function exprToken(stream: StringStream, state: State): string | null {
  if (stream.eatSpace()) return null;
  if (state.depth === 0 && stream.match('}}')) {
    state.expr = false;
    state.expect = null;
    return 'meta';
  }
  if (stream.match(/^"(?:[^"\\]|\\.)*"?/) || stream.match(/^'(?:[^'\\]|\\.)*'?/)) return 'string';
  if (stream.match('??')) return 'operator';
  const ch = stream.peek();
  if (ch === '|') {
    stream.next();
    state.expect = 'filter';
    return 'operator';
  }
  if (ch === '~' || ch === '?') {
    stream.next();
    return 'operator';
  }
  if (ch === ':' && state.depth === 0) {
    stream.next();
    state.expect = 'type';
    return 'operator';
  }
  if (ch === '(' || ch === '{' || ch === '[') {
    stream.next();
    state.depth += 1;
    return 'punctuation';
  }
  if (ch === ')' || ch === '}' || ch === ']') {
    stream.next();
    state.depth = Math.max(0, state.depth - 1);
    return 'punctuation';
  }
  if (ch === ',' || ch === ':') {
    stream.next();
    return 'punctuation';
  }
  if (stream.match(/^-?\d+(?:\.\d+)?(?:ms|[smhdw])?(?![\w$])/)) return 'number';
  if (stream.match(/^[$\w][\w$.\-]*(?:\[\d+\][\w$.\-]*)*/)) {
    const kind = state.expect;
    state.expect = null;
    if (kind === 'filter') return 'keyword';
    if (kind === 'type') return 'typeName';
    return stream.current().startsWith('$') ? 'atom' : 'variableName';
  }
  stream.next();
  return null;
}

/** One token of a directive's own text: conditions, ranges, durations, `@file` sources. */
function directiveToken(stream: StringStream): string | null {
  if (stream.match(/^"(?:[^"\\]|\\.)*"?/) || stream.match(/^'(?:[^'\\]|\\.)*'?/)) return 'string';
  if (stream.match(/^(?:==|!=|<=|>=|&&|\|\||\.\.|[<>=!])/)) return 'operator';
  if (stream.match(/^(?:and|or|not|in|on|backoff|contains|startswith|endswith|is|isnt)(?![\w-])/)) return 'keyword';
  if (stream.match(/^\d+(?:\.\d+)?(?:ms|[smhdw])?(?![\w$])/)) return 'number';
  if (stream.match(/^@[\w.\-/]+/)) return 'string';
  if (stream.match(/^(?:true|false|null)(?![\w-])/)) return 'atom';
  if (stream.match(/^\$[\w.()]+/)) return 'atom';
  stream.eatWhile(/[^\s"'=!<>&|{]/);
  if (!stream.current()) stream.next();
  return 'variableName';
}

export const httpParser: StreamParser<State> = {
  name: 'http',
  startState: () => ({ phase: 'start', line: 'plain', expr: false, depth: 0, expect: null }),

  token(stream, state) {
    if (state.expr && !stream.sol()) return exprToken(stream, state);
    if (stream.sol()) {
      state.line = 'plain';
      state.expr = false;
      state.depth = 0;
      state.expect = null;
      if (stream.match(/^\s*###.*/)) {
        state.phase = 'start';
        return 'heading';
      }
      if (stream.match(/^\s*(#|\/\/).*/)) return 'comment';
      if (stream.match(/^\s*@[^\s=]+(?=\s*=)/)) return 'def';
      // `@if`, `@for`, `@expect`… — the keyword is coloured, the rest of the line is read as usual (so `{{…}}` still is).
      if (stream.match(DIRECTIVE)) {
        state.line = 'directive';
        return 'keyword';
      }
      if (stream.eol() || stream.match(/^\s*$/)) {
        if (state.phase === 'headers') state.phase = 'body';
        return null;
      }
      if (state.phase === 'body') {
        if (stream.match(/^\s*(<>|<|>>!?|>)(?=\s)/)) {
          stream.skipToEnd();
          return 'meta';
        }
      } else if (state.phase === 'start') {
        state.phase = 'headers';
        state.line = 'url';
        if (stream.match(METHOD)) return 'keyword';
      } else if (state.phase === 'headers' && /^\s+[?&]/.test(stream.string)) {
        // An indented line goes on with the URL: `  ?page=1`, `  &debug=true`.
        stream.eatSpace();
        state.line = 'url';
        return null;
      } else if (stream.match(/^[A-Za-z0-9!#$%&'*+.^_`|~-]+(?=\s*:)/)) {
        state.line = 'header';
        return 'propertyName';
      }
    }

    if (stream.match('{{')) {
      state.expr = true;
      return 'meta';
    }
    if (stream.eatSpace()) return null;
    if (state.line === 'directive') return directiveToken(stream);
    if (state.line === 'url') {
      if (stream.match(/^HTTP\/\d(\.\d)?/)) return 'atom';
      stream.eatWhile(/[^\s{]/);
      return stream.current() ? 'string' : (stream.next(), null);
    }
    if (state.line === 'header' && stream.match(':')) return 'punctuation';
    stream.eatWhile(/[^{\s]/);
    if (!stream.current()) stream.next();
    return null;
  },

  languageData: { commentTokens: { line: '#' } },
};
