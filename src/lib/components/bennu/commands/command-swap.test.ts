import { describe, expect, it } from 'vitest';
import { swappedConstant, wordFor } from './command-swap';

describe('a correction of an answer', () => {
  it('is the one constant swapped for another of the same type', () => {
    expect(swappedConstant('list(F.builder().status(MessageStatus.DRAFT).build())', 'list(F.builder().status(MessageStatus.SENT).build())')).toEqual({
      from: 'MessageStatus.DRAFT',
      to: 'MessageStatus.SENT',
    });
  });

  it('is nothing when the type changed, or more than one did', () => {
    expect(swappedConstant('a(MessageStatus.DRAFT)', 'a(Priority.HIGH)')).toBeNull();
    expect(swappedConstant('a(S.A, K.B)', 'a(S.C, K.D)')).toBeNull();
    expect(swappedConstant('a(S.A)', 'a(S.A)')).toBeNull();
  });

  it('finds the word of the command that gave the constant', () => {
    const words = [
      { text: 'lista', role: 'verb' },
      { text: 'bozza', role: 'value', note: 'MessageStatus.DRAFT' },
    ];
    expect(wordFor(words, 'MessageStatus.DRAFT')).toBe('bozza');
    expect(wordFor(words, 'MessageStatus.SENT')).toBeNull();
  });
});
