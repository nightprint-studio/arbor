import { describe, it, expect, vi } from 'vitest';

vi.mock('$lib/ipc/bennu/lsp', () => ({ patinaHighlightPalette: () => Promise.resolve([]) }));

import { isDarkColor, paletteCss, PTN_CLASS_PREFIX } from './patina-palette';

const style = (kind: string, dark: string | null, light: string | null, bold = false, italic = false) => ({ kind, dark, light, bold, italic });

describe('patina palette: the stylesheet', () => {
  const palette = [
    style('keyword', '#cc7832', '#b91c1c', true),
    style('associated_fn', '#ffc66d', '#9a3412', false, true),
    style('variable', null, null),
    style('bad kind', '#000000', '#000000'),
  ];

  it('takes the dark or the light column', () => {
    expect(paletteCss(palette, true)).toContain(`.cm-editor .${PTN_CLASS_PREFIX}keyword { color: #cc7832; font-weight: 600; }`);
    expect(paletteCss(palette, false)).toContain(`.cm-editor .${PTN_CLASS_PREFIX}keyword { color: #b91c1c; font-weight: 600; }`);
    expect(paletteCss(palette, true)).toContain(`${PTN_CLASS_PREFIX}associated_fn { color: #ffc66d; font-style: italic; }`);
  });

  it('writes no rule for a kind drawn with the ink, nor for a name that is not snake_case', () => {
    const css = paletteCss(palette, true);
    expect(css).not.toContain('variable');
    expect(css).not.toContain('bad kind');
  });

  it('lets the semantic span decide weight and slant over the instant one nested in it', () => {
    expect(paletteCss([], true)).toBe(`.cm-editor .cm-sem [class*="${PTN_CLASS_PREFIX}"] { font-weight: inherit; font-style: inherit; }`);
  });
});

describe('patina palette: which column', () => {
  it('reads the background of the shipped themes right', () => {
    expect(isDarkColor('#1e1f22')).toBe(true);
    expect(isDarkColor('#ffffff')).toBe(false);
    expect(isDarkColor(' #fff ')).toBe(false);
    expect(isDarkColor('rgb(250, 250, 250)')).toBe(false);
    expect(isDarkColor('rgba(10, 10, 10, 1)')).toBe(true);
  });

  it('takes an unreadable colour for dark, Arbor’s default', () => {
    expect(isDarkColor('')).toBe(true);
    expect(isDarkColor('var(--x)')).toBe(true);
  });
});
