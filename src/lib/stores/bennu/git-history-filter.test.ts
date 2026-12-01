import { describe, expect, it } from 'vitest';
import { filterHistory } from './git-history-filter';

const commits = [
  { author: 'Mario Rossi', date: '2026-11-30', commit: 'a' },
  { author: 'Luca Bianchi', date: '2026-11-25', commit: 'b' },
  { author: 'Mario Rossi', date: '2026-10-01', commit: 'c' },
];
const today = new Date('2026-12-01T10:00:00Z');

describe('filterHistory', () => {
  it('keeps one author, by part of the name, any case', () => {
    expect(filterHistory(commits, { author: 'mario' }, today).map((c) => c.commit)).toEqual(['a', 'c']);
  });

  it('keeps the last days', () => {
    expect(filterHistory(commits, { days: 7 }, today).map((c) => c.commit)).toEqual(['a', 'b']);
  });

  it('both at once, and nothing asked keeps everything', () => {
    expect(filterHistory(commits, { author: 'Rossi', days: 7 }, today).map((c) => c.commit)).toEqual(['a']);
    expect(filterHistory(commits, {}, today)).toHaveLength(3);
  });
});
