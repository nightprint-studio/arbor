import { describe, it, expect } from 'vitest';
import { fitToLine } from './flc-fit';

describe('fitToLine', () => {
  it('keeps the whole suggestion when nothing follows the caret', () => {
    expect(fitToLine('foo(bar);', '')).toEqual({ text: 'foo(bar);' });
    expect(fitToLine('foo(bar);', '   ')).toEqual({ text: 'foo(bar);' });
  });

  it('drops what the line already ends with', () => {
    expect(fitToLine('a, b)', ')')).toEqual({ text: 'a, b' });
  });

  it('says nothing when the line already has all of it', () => {
    expect(fitToLine(')', ')')).toBeNull();
  });

  it('replaces what follows the caret when the suggestion goes on past it', () => {
    expect(fitToLine('a, b);', ')')).toEqual({ text: 'a, b);', replaceLength: 1 });
  });

  it('leaves a suggestion that shares nothing with the rest of the line alone', () => {
    expect(fitToLine('x = 1;', ' // note')).toEqual({ text: 'x = 1;' });
  });
});
