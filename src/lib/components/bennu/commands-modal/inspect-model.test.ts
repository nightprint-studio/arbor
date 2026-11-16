import { describe, expect, it } from 'vitest';
import { actionLabel, keptLabel, relativeFile, signature, splitName, valuesBySlot } from './inspect-model';

describe('inspect', () => {
  it('writes a declaration as a signature', () => {
    expect(signature(['String stato', 'List<Message>'])).toBe('(String stato) → List<Message>');
    expect(signature(['', ''])).toBe('() → void');
  });

  it('reads the verb, or says there is none', () => {
    expect(actionLabel('count')).toBe('counts');
    expect(actionLabel('archive')).toBe('archive');
    expect(actionLabel(null)).toMatch(/no verb/);
  });

  it('pairs seen values with their slots, deduplicated, empty slots left out', () => {
    const slots = [
      { name: 'stato', ty: 'Stato', kind: 'value' as const, inside: [] },
      { name: 'page', ty: 'int', kind: 'page' as const, inside: [] },
    ];
    expect(valuesBySlot(slots, [['BOZZA', 'BOZZA', 'SENT'], []])).toEqual([{ slot: 'stato', values: ['BOZZA', 'SENT'] }]);
    expect(valuesBySlot([], [['x']])).toEqual([{ slot: '#1', values: ['x'] }]);
  });

  it('makes files relative to the root', () => {
    expect(relativeFile('/p/app', '/p/app/src/A.java')).toBe('src/A.java');
    expect(relativeFile('C:\\p\\app\\', 'C:\\p\\app\\src\\A.java')).toBe('src/A.java');
    expect(relativeFile('/p/app', '/other/A.java')).toBe('/other/A.java');
  });

  it('says the kept share or that too few were seen', () => {
    expect(keptLabel(0.734)).toBe('73%');
    expect(keptLabel(null)).toBe('not enough seen');
  });

  it('splits a qualified name', () => {
    expect(splitName('a.b.MessageService.findByStato')).toEqual({ type: 'a.b.MessageService', method: 'findByStato' });
    expect(splitName('findByStato')).toEqual({ type: '', method: 'findByStato' });
  });
});
