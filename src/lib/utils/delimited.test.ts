import { describe, expect, it } from 'vitest';
import {
  delimiterForPath, isDelimitedFile, parseDelimited, sniffDelimiter, splitDelimitedLine,
} from './delimited';

describe('file kind', () => {
  it('knows tsv by extension and leaves csv to the content', () => {
    expect(delimiterForPath('C:\\x\\a.TSV')).toBe('\t');
    expect(delimiterForPath('a.tab')).toBe('\t');
    expect(delimiterForPath('a.csv')).toBeNull();
    expect(isDelimitedFile('a.csv')).toBe(true);
    expect(isDelimitedFile('a.txt')).toBe(false);
  });
});

describe('sniffDelimiter', () => {
  it('picks the most frequent candidate in the header', () => {
    expect(sniffDelimiter('a;b;c\n1;2;3')).toBe(';');
    expect(sniffDelimiter('a\tb\tc')).toBe('\t');
    expect(sniffDelimiter('a,b,c')).toBe(',');
  });
  it('ignores delimiters inside quotes', () => {
    expect(sniffDelimiter('"a,b,c";d;e')).toBe(';');
  });
  it('falls back to a comma and skips a blank first line', () => {
    expect(sniffDelimiter('single')).toBe(',');
    expect(sniffDelimiter('\na|b|c')).toBe('|');
  });
});

describe('parseDelimited', () => {
  it('splits rows and cells, any line ending, skipping blank lines', () => {
    const { rows } = parseDelimited('a\tb\r\n1\t2\n\n3\t4', '\t');
    expect(rows).toEqual([['a', 'b'], ['1', '2'], ['3', '4']]);
  });
  it('handles quoted fields with delimiters, doubled quotes and newlines', () => {
    const { rows } = parseDelimited('"a,b","say ""hi""","x\ny"\n1,2,3', ',');
    expect(rows).toEqual([['a,b', 'say "hi"', 'x\ny'], ['1', '2', '3']]);
  });
  it('treats a quote in the middle of a field as plain text', () => {
    expect(parseDelimited('5" pipe\tok', '\t').rows).toEqual([['5" pipe', 'ok']]);
  });
  it('keeps empty cells and ignores a BOM', () => {
    expect(parseDelimited('\uFEFFa,,c', ',').rows).toEqual([['a', '', 'c']]);
  });
  it('reports truncation by rows and by columns', () => {
    const r = parseDelimited('1\n2\n3\n4', ',', { maxRows: 2 });
    expect(r.rows).toHaveLength(2);
    expect(r.truncatedRows).toBe(true);
    const c = parseDelimited('a,b,c,d', ',', { maxCols: 2 });
    expect(c.rows[0]).toEqual(['a', 'b']);
    expect(c.truncatedCols).toBe(true);
    expect(c.width).toBe(2);
  });
});

describe('splitDelimitedLine', () => {
  it('drops the line ending and never returns an empty array', () => {
    expect(splitDelimitedLine('a\tb\r\n', '\t')).toEqual(['a', 'b']);
    expect(splitDelimitedLine('', '\t')).toEqual(['']);
  });
});
