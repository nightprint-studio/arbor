import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const sqlFolds = vi.fn();
vi.mock('$lib/ipc/picus/db', () => ({ sqlFolds: (...a: unknown[]) => sqlFolds(...a) }));

import { createSqlFoldFeed, editorText, foldPlaceholder, toEditorFolds } from './sql-folds';

const region = (over: Partial<{ label: string; lines: number }> = {}) => ({
  start: 10, end: 50, kind: 'view' as const, label: 'select a from t', lines: 3, ...over,
});

describe('foldPlaceholder', () => {
  it('says what is hidden and how much', () => {
    expect(foldPlaceholder(region())).toBe('select a from t ⋯ (3 lines)');
  });
  it('is just the mark and the size when the label is empty', () => {
    expect(foldPlaceholder(region({ label: '', lines: 42 }))).toBe('⋯ (42 lines)');
  });
  it('uses the singular for one line', () => {
    expect(foldPlaceholder(region({ lines: 1 }))).toBe('select a from t ⋯ (1 line)');
  });
  it('maps regions to editor ranges', () => {
    expect(toEditorFolds([region()])).toEqual([{ start: 10, end: 50, placeholder: 'select a from t ⋯ (3 lines)' }]);
  });
});

describe('editorText', () => {
  it('flattens every line break like the editor does', () => {
    expect(editorText('a\r\nb\rc\nd')).toBe('a\nb\nc\nd');
  });
});

describe('createSqlFoldFeed', () => {
  beforeEach(() => { vi.useFakeTimers(); sqlFolds.mockReset(); });
  afterEach(() => { vi.useRealTimers(); });

  it('asks once for a burst of identical requests, after the debounce', async () => {
    sqlFolds.mockResolvedValue([region()]);
    const apply = vi.fn();
    const feed = createSqlFoldFeed(apply, () => true);
    feed.request('x', false);
    feed.request('x', false);
    expect(sqlFolds).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(500);
    expect(sqlFolds).toHaveBeenCalledTimes(1);
    expect(sqlFolds).toHaveBeenCalledWith('x', false);
    expect(apply).toHaveBeenCalledWith([{ start: 10, end: 50, placeholder: 'select a from t ⋯ (3 lines)' }]);
  });

  it('sends the text with line breaks normalised', async () => {
    sqlFolds.mockResolvedValue([]);
    const feed = createSqlFoldFeed(vi.fn(), () => true);
    feed.request('a\r\nb', false);
    await vi.advanceTimersByTimeAsync(500);
    expect(sqlFolds).toHaveBeenCalledWith('a\nb', false);
  });

  it('asks again when the nested-queries setting flips', async () => {
    sqlFolds.mockResolvedValue([]);
    const feed = createSqlFoldFeed(vi.fn(), () => true);
    feed.request('x', false);
    await vi.advanceTimersByTimeAsync(500);
    feed.request('x', true);
    await vi.advanceTimersByTimeAsync(500);
    expect(sqlFolds).toHaveBeenCalledTimes(2);
  });

  it('drops an answer for text the editor has moved on from', async () => {
    sqlFolds.mockResolvedValue([region()]);
    const apply = vi.fn();
    const feed = createSqlFoldFeed(apply, () => false);
    feed.request('x', false);
    await vi.advanceTimersByTimeAsync(500);
    expect(apply).not.toHaveBeenCalled();
  });

  it('leaves the file unfoldable when the backend fails, and asks again next time', async () => {
    sqlFolds.mockRejectedValueOnce(new Error('down')).mockResolvedValue([region()]);
    const apply = vi.fn();
    const feed = createSqlFoldFeed(apply, () => true);
    feed.request('x', false);
    await vi.advanceTimersByTimeAsync(500);
    expect(apply).toHaveBeenLastCalledWith([]);
    feed.request('x', false);
    await vi.advanceTimersByTimeAsync(500);
    expect(apply).toHaveBeenLastCalledWith([expect.objectContaining({ start: 10 })]);
  });

  it('clear() empties the folds and cancels what is pending', async () => {
    sqlFolds.mockResolvedValue([region()]);
    const apply = vi.fn();
    const feed = createSqlFoldFeed(apply, () => true);
    feed.request('x', false);
    feed.clear();
    await vi.advanceTimersByTimeAsync(500);
    expect(sqlFolds).not.toHaveBeenCalled();
    expect(apply).toHaveBeenCalledWith([]);
  });
});
