import { describe, expect, it } from 'vitest';
import { chooseOffer, lineSpan, noOfferReason } from './refactor-words';
import type { RefactorOffer } from '$lib/ipc/bennu/refactor';

const offer = (id: string, over: Partial<RefactorOffer> = {}): RefactorOffer => ({ id, label: id, reason: '', name: '', picks_target: false, ...over });

describe('the refactoring the words name', () => {
  it('takes the row with the same id', () => {
    const offers = [offer('extract-variable'), offer('extract-method', { name: 'extracted' })];
    expect(chooseOffer(offers, { refactor: 'extract-method' })?.offer.id).toBe('extract-method');
  });

  it('takes the move row of the target said, else asks the index through the picker', () => {
    const offers = [offer('move-member:Helper'), offer('move-member:Prezzo'), offer('move-member', { picks_target: true })];
    expect(chooseOffer(offers, { refactor: 'move-member', target: 'Prezzo' })).toEqual({ offer: offers[1], picks: false });
    expect(chooseOffer(offers, { refactor: 'move-member', target: 'Altro' })).toEqual({ offer: offers[2], picks: true });
    expect(chooseOffer([offer('pull-up-member')], { refactor: 'pull-up-member' })?.offer.id).toBe('pull-up-member');
  });

  it('a refused row is no answer, and says why', () => {
    const offers = [offer('extract-method', { reason: 'the selection produces two values' })];
    expect(chooseOffer(offers, { refactor: 'extract-method' })).toBeNull();
    expect(noOfferReason(offers, { refactor: 'extract-method' })).toContain('two values');
  });
});

describe('the lines a command names', () => {
  it("runs from the first line's code to the end of the last", () => {
    const text = ['class A {', '    int a = 1;', '    int b = 2;', '}'].join(String.fromCharCode(10));
    const span = lineSpan(text, 2, 3)!;
    expect(text.slice(span.from, span.to)).toBe(['int a = 1;', '    int b = 2;'].join(String.fromCharCode(10)));
    expect(lineSpan(text, 9, 10)).toBeNull();
  });
});
