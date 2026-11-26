import { describe, expect, it } from 'vitest';
import type { CommandReply, CommandRuleLine, CommandTemplateRow, CommandWordRow } from '$lib/ipc/bennu/commands';
import {
  countBySource, describeReply, draftOf, draftProblem, sameDraft, ruleDiagnostics, filterWords, formatKey, freshTemplateId, groupTemplates, normaliseWord, parseKey,
  splitRuleLines, STANDALONE, tryStub, validTemplateId, wordAbilities,
} from './commands-model';

const word = (w: string, meaning: string, source: CommandWordRow['source']): CommandWordRow => ({ word: w, meaning, source });
const tpl = (id: string, family: string, words: string[] = []): CommandTemplateRow => ({
  id, family, words, keys: [], text: '', source: 'bennu', overrides: false,
});
const rule = (line: string, kind: CommandRuleLine['kind'] = 'means'): CommandRuleLine => ({ line, kind, read: '' });

describe('words', () => {
  const rows = [word('prot', 'protocollo', 'project'), word('lista', 'list', 'bennu'), word('sosp', 'sospesa', 'learned')];

  it('filters by word or meaning, case-insensitively', () => {
    expect(filterWords(rows, 'PROTO', []).map((r) => r.word)).toEqual(['prot']);
    expect(filterWords(rows, 'list', []).map((r) => r.word)).toEqual(['lista']);
  });

  it('no source chosen is every source', () => {
    expect(filterWords(rows, '', [])).toHaveLength(3);
    expect(filterWords(rows, '', ['learned', 'project']).map((r) => r.word)).toEqual(['prot', 'sosp']);
  });

  it('counts by source', () => {
    expect(countBySource(rows)).toEqual({ project: 1, bennu: 1, learned: 1 });
  });

  it('says what each source allows', () => {
    expect(wordAbilities('project')).toEqual({ edit: true, forget: true });
    expect(wordAbilities('learned')).toEqual({ edit: false, forget: true });
    expect(wordAbilities('bennu')).toEqual({ edit: false, forget: false });
    expect(wordAbilities('docs')).toEqual({ edit: false, forget: false });
  });

  it('normalises a word', () => {
    expect(normaliseWord('  Mod   Pag ')).toBe('mod pag');
    expect(normaliseWord('   ')).toBeNull();
  });
});

describe('rules', () => {
  it('splits the lines read from both files at the project’s non-empty lines', () => {
    const lines = [rule('a è B'), rule('# note', 'comment'), rule('c è D')];
    const { project, profile } = splitRuleLines(lines, 'a è B\n\n   \n# note\n');
    expect(project.map((l) => l.line)).toEqual(['a è B', '# note']);
    expect(profile.map((l) => l.line)).toEqual(['c è D']);
  });

  it('underlines the lines read as nothing, at byte offsets', () => {
    const text = 'è bene\n\n  boh boh\nx è Y';
    const diags = ruleDiagnostics(text, [rule('è bene'), rule('boh boh', 'unknown'), rule('x è Y')]);
    expect(diags).toHaveLength(1);
    const bytes = new TextEncoder().encode(text);
    expect(new TextDecoder().decode(bytes.slice(diags[0].from, diags[0].to))).toBe('boh boh');
  });

  it('an empty project file leaves every line to the profile', () => {
    expect(splitRuleLines([rule('x è Y')], '').profile).toHaveLength(1);
  });
});

describe('templates', () => {
  it('groups by family, families in order, standalone last, and searches words', () => {
    const groups = groupTemplates([tpl('own', ''), tpl('sort.helper.b', 'sort.helper'), tpl('sort.helper.a', 'sort.helper', ['heap']), tpl('inject.field', 'inject')], '');
    expect(groups.map((g) => g.label)).toEqual(['inject', 'sort.helper', STANDALONE]);
    expect(groups[1].rows.map((r) => r.id)).toEqual(['sort.helper.a', 'sort.helper.b']);
    expect(groupTemplates([tpl('sort.helper.a', 'sort.helper', ['heap']), tpl('x', '')], 'heap').map((g) => g.family)).toEqual(['sort.helper']);
  });

  it('reads and writes keys', () => {
    expect(parseKey(' name = heapSort ')).toEqual(['name', 'heapSort']);
    expect(parseKey('=x')).toBeNull();
    expect(parseKey('na me=x')).toBeNull();
    expect(parseKey('name')).toBeNull();
    expect(formatKey(['name', 'heapSort'])).toBe('name=heapSort');
  });

  it('accepts dotted ids only', () => {
    expect(validTemplateId('sort.helper.heap')).toBe(true);
    expect(validTemplateId('sort helper')).toBe(false);
    expect(validTemplateId('sort..x')).toBe(false);
    expect(validTemplateId('')).toBe(false);
  });

  it('offers a fresh id', () => {
    expect(freshTemplateId('sort.helper', [])).toBe('sort.helper.mine');
    expect(freshTemplateId('sort.helper', ['sort.helper.mine', 'sort.helper.mine2'])).toBe('sort.helper.mine3');
    expect(freshTemplateId('', [])).toBe('my.template');
  });
});

describe('drafts', () => {
  const row: CommandTemplateRow = { ...tpl('sort.helper.heap', 'sort.helper', ['heap']), keys: [['name', 'heapSort']], text: 'void ⦃name⦄() {}' };

  it('copies a template into an editable draft', () => {
    const d = draftOf(row, 'project', true);
    expect(d).toMatchObject({ id: 'sort.helper.heap', keys: ['name=heapSort'], scope: 'project', idEditable: false, scopeEditable: true });
    expect(sameDraft(d, draftOf(row, 'project', true))).toBe(true);
    expect(sameDraft(d, { ...d, words: ['heap', 'x'] })).toBe(false);
  });

  it('says why a draft cannot be saved', () => {
    const d = draftOf(row, 'profile', false);
    expect(draftProblem(d)).toBeNull();
    expect(draftProblem({ ...d, id: 'a b' })).toMatch(/dotted/);
    expect(draftProblem({ ...d, text: '  ' })).toMatch(/no text/);
  });
});

describe('trying a command', () => {
  it('puts the caret inside the method, at a byte offset', () => {
    const { source, offset } = tryStub();
    const before = new TextDecoder().decode(new TextEncoder().encode(source).slice(0, offset));
    expect(before.endsWith('void run() {\n        ')).toBe(true);
    expect(source.includes('\u0000')).toBe(false);
  });

  it('describes a silence and a code', () => {
    expect(describeReply(null).title).toBe('Nothing to read');
    const silent: CommandReply = { words: [], outcome: { kind: 'silent', why: 'No verb', hint: 'Start with a verb', chips: ['lista'], replace: '', into: '' } };
    expect(describeReply(silent)).toMatchObject({ tone: 'warning', title: 'No verb', code: null, lines: ['Start with a verb', 'try: lista'] });
    const code: CommandReply = {
      words: [],
      outcome: {
        kind: 'code', template: 'items.clear();', asks: [], placement: 'here', member_at: 0, inject_at: 0, imports: [], import_at: 0,
        danger: false, understood: 'clear the list', why: [], confidence: 0.82, learn_key: 'list.clear',
      },
    };
    expect(describeReply(code)).toMatchObject({ tone: 'success', title: 'clear the list · 82%', code: 'items.clear();' });
  });

  it('describes the sections of the manual that answer a question', () => {
    const docs: CommandReply = {
      words: [],
      outcome: { kind: 'docs', why: [], hits: [{ page_id: 'refactoring', page: 'Refactoring', title: 'Rename', snippet: 'Shift+F6 renames a symbol.', score: 9 }] },
    };
    expect(describeReply(docs)).toMatchObject({ tone: 'info', title: 'From the documentation', code: null, lines: ['Refactoring › Rename — Shift+F6 renames a symbol.'] });
  });
});
