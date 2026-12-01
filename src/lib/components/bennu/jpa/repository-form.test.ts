import { describe, expect, it } from 'vitest';
import { derivedNameSuggest } from './repository-form';

const props = ['uuid', 'codapp', 'status', 'createdAt'];

describe('derivedNameSuggest', () => {
  it('offers the subjects before a By', () => {
    expect(derivedNameSuggest('ex', 2, props)?.items.map((i) => i.id)).toEqual(['existsBy']);
  });

  it('offers the properties after By, And and Or, replacing only the word typed', () => {
    const after = derivedNameSuggest('findByCo', 8, props);
    expect(after?.items.map((i) => i.id)).toEqual(['Codapp']);
    expect([after?.from, after?.to]).toEqual([6, 8]);
    expect(derivedNameSuggest('findByCodappAnd', 15, props)?.items.map((i) => i.id)).toEqual(['Uuid', 'Codapp', 'Status', 'CreatedAt']);
  });

  it('offers nothing once the word is complete', () => {
    expect(derivedNameSuggest('findByUuid', 10, props)).toBeNull();
  });
});
