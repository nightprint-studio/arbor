/**
 * A `bytea` that arrived as text.
 *
 * Normally a large object is masked on the server and the cell holds its size. When the result cannot be
 * rewritten (two columns with one name, a statement the server could not describe) the bytes come back as
 * PostgreSQL prints them — `\x` and two hex digits a byte. These helpers recognise that shape and turn it
 * back into bytes, so the cell can offer the same viewer instead of a wall of hex.
 */

/** Hex, at least this many digits, when the column's type is not known to say `bytea`. */
const SHAPE_ONLY_MIN_DIGITS = 16;

const HEX = /^\\x([0-9a-fA-F]*)$/;

/** Whether a cell is a printed `bytea`: its column says so, or it is long enough that nothing else looks like it. */
export function isHexBytea(value: unknown, columnType = ''): boolean {
  if (typeof value !== 'string') return false;
  const found = HEX.exec(value);
  if (!found || found[1].length < 2 || found[1].length % 2 !== 0) return false;
  return /bytea|blob|raw|binary/i.test(columnType) || found[1].length >= SHAPE_ONLY_MIN_DIGITS;
}

/** The bytes a `\x…` literal stands for. */
export function hexToBytes(value: string): Uint8Array {
  const digits = HEX.exec(value)?.[1] ?? '';
  const out = new Uint8Array(Math.floor(digits.length / 2));
  for (let i = 0; i < out.length; i += 1) out[i] = parseInt(digits.slice(i * 2, i * 2 + 2), 16);
  return out;
}

/** The size in bytes of a `\x…` literal, without decoding it. */
export function hexSize(value: string): number {
  return Math.floor(((HEX.exec(value)?.[1] ?? '').length) / 2);
}

/** Bytes → base64, in chunks so a large value does not overflow the argument list. */
export function toBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

/** Whether bytes read as text: no NUL, and almost nothing but printable characters and whitespace. */
export function looksLikeText(bytes: Uint8Array): boolean {
  if (!bytes.length) return false;
  const sample = bytes.subarray(0, 4096);
  let odd = 0;
  for (const b of sample) {
    if (b === 0) return false;
    if (b < 32 && b !== 9 && b !== 10 && b !== 13) odd += 1;
  }
  return odd / sample.length < 0.02;
}
