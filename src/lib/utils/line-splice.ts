/**
 * Replace, insert or delete whole lines of a text — the frontend twin of `line_splice.rs`.
 *
 * Used for a buffer the editor already holds (a table row or dictionary entry edited from its
 * preview); a file too large for the editor goes through the backend's `bennu_splice_file_lines`,
 * which runs the Rust one. The two must give the same answer for the same input, so the cases in
 * both test files are the same cases.
 *
 * `from`/`to` are 1-based and inclusive; `to === from - 1` inserts, `from === lines + 1` appends,
 * `replacement === null` deletes, and a `to` past the end is clamped.
 */

const terminator = (line: string): string =>
  line.endsWith('\r\n') ? '\r\n' : line.endsWith('\n') ? '\n' : '';

/** Split keeping each line's own terminator, like Rust's `split_inclusive('\n')`. */
function linesOf(body: string): string[] {
  const out: string[] = [];
  let start = 0;
  for (let i = body.indexOf('\n'); i >= 0; i = body.indexOf('\n', start)) {
    out.push(body.slice(start, i + 1));
    start = i + 1;
  }
  if (start < body.length) out.push(body.slice(start));
  return out;
}

export function spliceLines(body: string, from: number, to: number, replacement: string | null): string {
  const lines = linesOf(body);
  const count = lines.length;
  const end = Math.min(to, count);
  if (from < 1 || from > count + 1 || end + 1 < from) {
    throw new Error(`line range ${from}..${to} is outside the text (${count} lines)`);
  }
  const eol = lines.map(terminator).find((t) => t !== '') ?? '\n';
  const closing = end >= from ? terminator(lines[end - 1]) : eol;

  let out = lines.slice(0, from - 1).join('');
  if (from > 1 && from === count + 1 && terminator(lines[from - 2]) === '' && replacement !== null) out += eol;
  if (replacement !== null) out += replacement.replace(/\r\n/g, '\n').replace(/\n/g, eol) + closing;
  return out + lines.slice(end).join('');
}

/** How many lines `text` has — what an entry's or a row's span is measured in. */
export function lineCount(text: string): number {
  return linesOf(text).length;
}
