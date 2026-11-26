/**
 * Commenting out lines of a query written as a Java text block.
 *
 * `Ctrl+/` on lines inside a string would write `//` into the string — which is part of the query, not a
 * comment — so when every line touched lies inside one text block's contents, and the block is a query,
 * the comment written is the query's own: `-- `. A selection that reaches outside the block (the line
 * with the opening `"""`, the closing one, any Java around it) is a selection of Java, and is left to
 * the editor's ordinary comment.
 *
 * Only a text block: its lines are real lines, so `--` ends where the line does. A query built from
 * concatenated literals has its lines joined without a newline, and a `--` there would swallow the
 * fragments after it.
 */

import { scanLiterals, type Host } from './literals';

/** One replacement: `from..to` becomes `insert`. */
export interface TextEdit { from: number; to: number; insert: string }

const LOOKS_LIKE_A_QUERY = /\b(select|insert|update|delete|from|where|with)\b/i;
const MARK = '-- ';

/**
 * The edits that toggle the query's comment over the lines `from..to` touch, or `null` when the
 * selection is not purely inside a query's text block.
 */
export function sqlCommentEdits(src: string, host: Host, from: number, to: number): TextEdit[] | 'hql' | null {
  if (host !== 'java') return null;
  const lit = scanLiterals(src, host).find((l) => l.textBlock && from >= l.start && to <= l.end);
  if (!lit || !LOOKS_LIKE_A_QUERY.test(src.slice(lit.start, lit.end))) return null;

  // The lines touched; a selection that ends at the very start of a line does not include that line.
  const lastOffset = to > from && src[to - 1] === '\n' ? to - 1 : to;
  const lines: { start: number; end: number }[] = [];
  let start = src.lastIndexOf('\n', from - 1) + 1;
  while (start <= lastOffset) {
    const nl = src.indexOf('\n', start);
    const end = nl < 0 ? src.length : nl;
    lines.push({ start, end });
    if (nl < 0) break;
    start = nl + 1;
  }
  if (!lines.length) return null;
  // A line holding the opening or the closing delimiter is Java around the query.
  if (lines[0].start < lit.start || lines[lines.length - 1].end > lit.end) return null;

  const body = lines.filter((l) => src.slice(l.start, l.end).trim() !== '');
  if (!body.length) return null;
  const indentOf = (l: { start: number; end: number }) => src.slice(l.start, l.end).match(/^[ \t]*/)![0].length;
  const common = Math.min(...body.map(indentOf));
  const commented = body.every((l) => src.slice(l.start + indentOf(l), l.end).startsWith('--'));
  // HQL has no comment of its own, and a `--` written into it is read as two minus signs: refuse, and say so.
  // Taking one off is still fine — it is how a query that has one is mended.
  if (!commented && isHqlQuery(src, lit)) return 'hql';

  return body.map((l) => {
    const at = l.start + (commented ? indentOf(l) : common);
    if (!commented) return { from: at, to: at, insert: MARK };
    const text = src.slice(at, l.end);
    return { from: at, to: at + (text.startsWith(MARK) ? MARK.length : 2), insert: '' };
  });
}

/**
 * Whether a text block is **HQL / JPQL** — the language Hibernate parses itself, which has no `--`.
 *
 * Read from the code around it: the string is the query of a `@Query` / `@NamedQuery`, or the argument of
 * `createQuery` / `createNamedQuery`-family calls, or marked `// language=jpaql` / `hql`, and nothing says
 * it is native (`nativeQuery = true`, `createNativeQuery`, `@NamedNativeQuery`). A string no such code
 * surrounds — a `JdbcTemplate` query, a bare `String` — is SQL, and keeps its `--`.
 */
function isHqlQuery(src: string, lit: { open: number; close: number }): boolean {
  const before = src.slice(Math.max(0, lit.open - 240), lit.open);
  const after = src.slice(lit.close, lit.close + 240);
  const native = /nativeQuery\s*=\s*true/.test(before) || /nativeQuery\s*=\s*true/.test(after.split(/\)\s*\n/)[0]);
  if (native || /createNativeQuery\s*\(\s*$/.test(before) || /@NamedNativeQuery\b[^@]*$/.test(before)) return false;
  return (
    /@(Named)?Query\s*\([^)]*$/.test(before) ||
    /create(Typed)?Query\s*\(\s*$/.test(before) ||
    /language\s*=\s*(jpaql|hql|jpql)\b[^\n]*\n\s*[\w<>\[\], ?.]*\s*=?\s*$/i.test(before)
  );
}
