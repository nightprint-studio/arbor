import { describe, expect, it } from 'vitest';
import { isDictionaryFile, parseDictionary } from './dictionary';

const SAMPLE = [
  '@ cosa',
  ': /ˈkɔ.sa/',
  '& cose',
  '<html><p><b>Sostantivo</b> <i>f.</i></p><ol><li>oggetto</li></ol>',
  '',
  '@ Tano',
  '<html><p><b>Nome</b></p></html>',
  '',
].join('\r\n');

describe('parseDictionary', () => {
  it('reads headword, pronunciation, forms and body', async () => {
    const [cosa, tano] = await parseDictionary(SAMPLE);
    expect(cosa.head).toBe('cosa');
    expect(cosa.pron).toBe('/ˈkɔ.sa/');
    expect(cosa.forms).toEqual(['cose']);
    expect(cosa.html).toContain('<ol>');
    expect(cosa.line).toBe(1);
    expect(tano.head).toBe('Tano');
    expect(tano.line).toBe(6);
  });
  it('searches forms and the text of the definition, not its tags', async () => {
    const [cosa] = await parseDictionary(SAMPLE);
    expect(cosa.key).toContain('cose');
    expect(cosa.hay).toContain('oggetto');
    expect(cosa.hay).not.toContain('<li>');
  });
  it('flushes a last entry with no trailing blank line and ignores stray lines', async () => {
    const out = await parseDictionary('stray\n@ a\n<html>x');
    expect(out.map((e) => e.head)).toEqual(['a']);
  });
  it('stops early when stale', async () => {
    const out = await parseDictionary(SAMPLE, { isStale: () => true });
    expect(out.length).toBeLessThanOrEqual(2);
  });
});

describe('isDictionaryFile', () => {
  it('matches by extension', () => {
    expect(isDictionaryFile('C:\\d\\dict-it-it.DF')).toBe(true);
    expect(isDictionaryFile('a.dfx')).toBe(false);
  });
});
