import { describe, expect, it } from 'vitest';
import { DIGIT_SECTIONS, isFilterKey, SECTIONS, sectionForDigit, sectionInfo, sectionShortcut } from './commands-nav';

const key = (k: string, mods: Partial<Record<'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey', boolean>> = {}) =>
  ({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods });

describe('sections', () => {
  it('numbers the sections in nav order, «How it works» aside', () => {
    expect(DIGIT_SECTIONS).toEqual(['why', 'inspect', 'words', 'rules', 'templates', 'learned', 'reasoning', 'settings']);
    expect(SECTIONS.map((s) => s.id)).toContain('help');
  });

  it('maps Alt+digit by key code, whatever the layout', () => {
    expect(sectionForDigit('Digit1')).toBe('why');
    expect(sectionForDigit('Digit2')).toBe('inspect');
    expect(sectionForDigit('Numpad8')).toBe('settings');
    expect(sectionForDigit('Digit9')).toBeNull();
    expect(sectionForDigit('KeyA')).toBeNull();
  });

  it('names each shortcut', () => {
    expect(sectionShortcut('rules')).toBe('Alt+4');
    expect(sectionShortcut('help')).toBeNull();
    expect(sectionInfo('learned').group).toBe('Teach');
  });

  it('focuses the filter on Ctrl/Cmd+F, and on / only when not typing', () => {
    expect(isFilterKey(key('f', { ctrlKey: true }), true)).toBe(true);
    expect(isFilterKey(key('F', { metaKey: true }), false)).toBe(true);
    expect(isFilterKey(key('/'), false)).toBe(true);
    expect(isFilterKey(key('/'), true)).toBe(false);
    expect(isFilterKey(key('f', { ctrlKey: true, shiftKey: true }), false)).toBe(false);
  });
});
