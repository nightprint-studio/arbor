import { describe, expect, it } from 'vitest';
import { spliceLines } from './line-splice';

// The same cases as `line_splice.rs` — the two implementations must agree.
describe('spliceLines', () => {
  it('replaces a range keeping the terminator', () => {
    expect(spliceLines('a\nb\nc\n', 2, 2, 'B')).toBe('a\nB\nc\n');
    expect(spliceLines('a\nb\nc\n', 1, 2, 'X')).toBe('X\nc\n');
  });
  it('writes in the text\'s own line ending', () => {
    expect(spliceLines('a\r\nb\r\n', 2, 2, 'x\ny')).toBe('a\r\nx\r\ny\r\n');
  });
  it('inserts and appends', () => {
    expect(spliceLines('a\nc\n', 2, 1, 'b')).toBe('a\nb\nc\n');
    expect(spliceLines('a\nb\n', 3, 2, 'c')).toBe('a\nb\nc\n');
  });
  it('separates an append after an unterminated last line', () => {
    expect(spliceLines('a\nb', 3, 2, 'c')).toBe('a\nb\nc\n');
  });
  it('does not add a newline when editing an unterminated last line', () => {
    expect(spliceLines('a\nb', 2, 2, 'B')).toBe('a\nB');
  });
  it('deletes and clamps the end', () => {
    expect(spliceLines('a\nb\nc\n', 2, 2, null)).toBe('a\nc\n');
    expect(spliceLines('a\nb\nc\n', 2, 99, null)).toBe('a\n');
  });
  it('refuses a range outside the text', () => {
    expect(() => spliceLines('a\n', 0, 1, 'x')).toThrow();
    expect(() => spliceLines('a\n', 5, 5, 'x')).toThrow();
  });
});
