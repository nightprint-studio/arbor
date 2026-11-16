import { describe, expect, it } from 'vitest';
import type { CommandProjectTemplate } from '$lib/ipc/bennu/commands';
import { methodWords, minedLabel, minedMatches, receiverField, textParts, tryCommandFor, usageLabel } from './project-templates-model';

const t = (over: Partial<CommandProjectTemplate> = {}): CommandProjectTemplate => ({
  receiver: 'demo.shop.service.OrderService', method: 'findByState', slots: [['state', 'OrderState']], file_count: 7,
  text: '⦃r⦄.findByState(OrderState.⦃n⦄)', count: 18, files: [], tests_only: false, declared: false,
  seen: [['DRAFT', 'CONFIRMED']], seen_in_tests: [['SHIPPED']], test_words: [], ...over,
});

describe('project templates', () => {
  it('names the call and its receiver field', () => {
    expect(minedLabel(t())).toBe('OrderService.findByState');
    expect(receiverField('OrderService')).toBe('orderService');
  });

  it('splits the text into text and named slots', () => {
    expect(textParts(t())).toEqual([
      { kind: 'text', text: 'orderService.findByState(OrderState.' },
      { kind: 'slot', name: 'state', type: 'OrderState' },
      { kind: 'text', text: ')' },
    ]);
    const numbered = textParts(t({ text: '⦃r⦄.m(⦃1⦄, ⦃0⦄)', slots: [['a', 'A'], ['b', 'B']] }));
    expect(numbered.filter((p) => p.kind === 'slot').map((p) => (p.kind === 'slot' ? p.name : ''))).toEqual(['b', 'a']);
  });

  it('matches receiver, method, text and values seen', () => {
    expect(minedMatches(t(), 'orderserv')).toBe(true);
    expect(minedMatches(t(), 'shipped')).toBe(true);
    expect(minedMatches(t(), 'customer')).toBe(false);
    expect(minedMatches(t(), '')).toBe(true);
  });

  it('makes a command from the method and the first value', () => {
    expect(methodWords('findByState')).toBe('find by state');
    expect(tryCommandFor(t())).toBe('find by state DRAFT');
    expect(tryCommandFor(t({ seen: [[]], seen_in_tests: [['"A12"']] }))).toBe('find by state A12');
    expect(tryCommandFor(t({ seen: [], seen_in_tests: [] }))).toBe('find by state');
  });

  it('says how often', () => {
    expect(usageLabel(t())).toBe('18× in 7 files');
    expect(usageLabel(t({ count: 1, file_count: 1 }))).toBe('1× in 1 file');
  });
});
