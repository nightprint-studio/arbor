import { describe, expect, it } from 'vitest';
import type { CommandCandidate, CommandWord } from '$lib/ipc/bennu/commands';
import {
  candidatesSummary, filterCandidates, filterRejected, neverRule, onlyRule, readingSummary, rejectOptions, splitLabel,
  subjectWord, textMatch, wordCaption, wordFixOptions, wordFixRule,
} from './why-model';

const w = (text: string, role: string, extra: Partial<CommandWord> = {}): CommandWord => ({ text, role, ...extra });
const READING = [
  w('cerca', 'verb', { note: 'find' }), w('subito', 'unknown'), w('ordini', 'entity', { note: 'Order', number: 'plurale' }),
  w('in', 'filler'), w('stato', 'field', { note: 'state' }), w('bozza', 'value', { note: 'OrderState.DRAFT' }),
];
const cand = (label: string, confidence: number, code = ''): CommandCandidate => ({ label, code, score: 0, confidence, features: [], written: true });

describe('reading', () => {
  it('says a word as role · meaning · number', () => {
    expect(wordCaption(READING[2])).toBe('subject · Order · plural');
    expect(wordCaption(READING[3])).toBe('ignored');
    expect(wordCaption(w('x', 'names', { note: 'OrderArchiveService / ARCHIVED' }))).toBe('names this call · OrderArchiveService / ARCHIVED');
  });

  it('summarises the words and the unknown ones', () => {
    expect(readingSummary(READING)).toBe('6 words, 1 unknown');
    expect(readingSummary([w('cerca', 'verb')])).toBe('1 word');
  });

  it('offers a number only to what can have one, and marks what the word already reads as', () => {
    expect(wordFixOptions(READING[0]).map((o) => o.id)).toEqual(['means', 'ignore']);
    const noun = wordFixOptions(READING[2]);
    expect(noun.map((o) => o.id)).toEqual(['singular', 'plural', 'means', 'ignore']);
    expect(noun.find((o) => o.id === 'plural')?.current).toBe(true);
    expect(wordFixOptions(READING[3]).find((o) => o.id === 'ignore')?.current).toBe(true);
  });

  it('turns each correction into its rule', () => {
    expect(wordFixRule('ordini', 'singular')).toBe('ordini è singolare');
    expect(wordFixRule('dati', 'plural')).toBe('dati è plurale');
    expect(wordFixRule('subito', 'ignore')).toBe('ignora subito');
    expect(wordFixRule('pratica', 'means', ' Order ')).toBe('pratica è Order');
    expect(wordFixRule('pratica', 'means', '  ')).toBeNull();
  });

  it('finds what the command is about', () => {
    expect(subjectWord(READING)?.text).toBe('ordini');
    expect(subjectWord([w('stato', 'field')])?.text).toBe('stato');
    expect(subjectWord([])).toBeNull();
  });
});

describe('not this one', () => {
  it('splits a call', () => {
    expect(splitLabel('OrderArchiveService.search')).toEqual({ type: 'OrderArchiveService', method: 'search' });
    expect(splitLabel('search')).toEqual({ type: 'search', method: '' });
  });

  it('writes «only when the command says» for the class or the method', () => {
    expect(onlyRule('OrderArchiveService.search', 'type', 'archiviate')).toBe('OrderArchiveService solo con archiviate');
    expect(onlyRule('OrderArchiveService.search', 'method', 'archiviate')).toBe('OrderArchiveService.search solo con archiviate');
    expect(onlyRule('OrderArchiveService.search', 'type', ' ')).toBeNull();
    expect(neverRule('OrderArchiveService.search', 'ordini')).toBe('per ordini non usare OrderArchiveService.search');
  });

  it('puts what teaches the use first and «never» last', () => {
    const opts = rejectOptions(READING, 'OrderArchiveService.search');
    expect(opts.map((o) => o.id)).toEqual(['only', 'words', 'number', 'ignore', 'never']);
    expect(opts.find((o) => o.id === 'number')?.rule).toBe('ordini è singolare');
    expect(opts.find((o) => o.id === 'ignore')?.rule).toBe('ignora subito');
    const never = opts[opts.length - 1];
    expect(never.discouraged).toBe(true);
    expect(never.rule).toBe('per ordini non usare OrderArchiveService.search');
  });

  it('leaves out the reasons the command gives no ground for', () => {
    expect(rejectOptions([w('cerca', 'verb')], 'X.y').map((o) => o.id)).toEqual(['only', 'words', 'never']);
  });
});

describe('filters', () => {
  const cands = [cand('OrderService.search', 0.62, 'orderService.search(f)'), cand('OrderQueryService.findByState', 0.27)];

  it('matches any field, case-insensitively', () => {
    expect(textMatch('', 'a')).toBe(true);
    expect(textMatch('QUERY', 'OrderQueryService')).toBe(true);
    expect(textMatch('x', null, undefined, 'y')).toBe(false);
  });

  it('keeps each candidate its rank', () => {
    expect(filterCandidates(cands, 'query')).toEqual([{ candidate: cands[1], rank: 1 }]);
    expect(filterCandidates(cands, 'search(f)').map((c) => c.rank)).toEqual([0]);
  });

  it('filters the set-aside by call or reason', () => {
    const rej = [{ label: 'OrderService.count', why: 'the verb says another action' }, { label: 'CustomerService.search', why: 'its subject is Customer' }];
    expect(filterRejected(rej, 'verb').map((r) => r.label)).toEqual(['OrderService.count']);
  });

  it('summarises the candidates', () => {
    expect(candidatesSummary(cands)).toBe('2 · best 62%');
    expect(candidatesSummary([])).toBe('none');
  });
});
