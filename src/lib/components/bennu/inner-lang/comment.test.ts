import { describe, expect, it } from 'vitest';
import { sqlCommentEdits, type TextEdit } from './comment';

function apply(src: string, edits: TextEdit[]): string {
  let out = src;
  for (const e of [...edits].sort((a, b) => b.from - a.from)) out = out.slice(0, e.from) + e.insert + out.slice(e.to);
  return out;
}

const SRC = [
  'class A {',
  '    String q = """',
  '        select a',
  '          from b',
  '         where c = 1',
  '        """;',
  '    int x = 1;',
  '}',
  '',
].join('\n');

const at = (needle: string) => SRC.indexOf(needle);

describe('commenting a query in a text block', () => {
  it('writes the query\'s own comment when only the query is selected', () => {
    const edits = sqlCommentEdits(SRC, 'java', at('select a'), at('c = 1'))!;
    expect(apply(SRC, edits)).toContain('        -- select a\n        --   from b\n        --  where c = 1\n        """;');
  });

  it('takes the comment off again', () => {
    const once = apply(SRC, sqlCommentEdits(SRC, 'java', at('select a'), at('c = 1'))!);
    const from = once.indexOf('-- select');
    const to = once.indexOf('c = 1');
    expect(apply(once, sqlCommentEdits(once, 'java', from, to)!)).toBe(SRC);
  });

  it('works on the line the caret is on', () => {
    const edits = sqlCommentEdits(SRC, 'java', at('from b'), at('from b'))!;
    expect(apply(SRC, edits)).toContain('        select a\n          -- from b');
  });

  it('leaves it to the Java comment when the selection reaches outside the query', () => {
    expect(sqlCommentEdits(SRC, 'java', at('select a'), at('int x'))).toBeNull();
    expect(sqlCommentEdits(SRC, 'java', at('String q'), at('from b'))).toBeNull();
    expect(sqlCommentEdits(SRC, 'java', at('int x'), at('int x'))).toBeNull();
  });

  it('does not treat the line with the closing delimiter as part of the query', () => {
    expect(sqlCommentEdits(SRC, 'java', at('where'), at('""";') + 3)).toBeNull();
  });

  it('is only for a text block that is a query', () => {
    const notSql = SRC.replace('select a', 'hello').replace('from b', 'big').replace('where c = 1', 'world');
    expect(sqlCommentEdits(notSql, 'java', notSql.indexOf('hello'), notSql.indexOf('world'))).toBeNull();
    expect(sqlCommentEdits(SRC, 'js', at('select a'), at('c = 1'))).toBeNull();
  });

  it('skips blank lines and a selection ending at the start of a line does not take that line', () => {
    const src = SRC.replace('          from b', '\n          from b');
    const edits = sqlCommentEdits(src, 'java', src.indexOf('select a'), src.indexOf('         where'))!;
    const out = apply(src, edits);
    expect(out).toContain('-- select a\n\n        --   from b\n         where c = 1');
  });
});

describe('commenting an HQL query', () => {
  const hql = (head: string, tail = '') =>
    ['class R {', `    ${head}"""`, '        select o', '          from Order o', `        """${tail}`, '    List<Order> m();', '}', ''].join('\n');

  it('refuses to write a `--` into HQL, which has none', () => {
    const src = hql('@Query(');
    expect(sqlCommentEdits(src, 'java', src.indexOf('select o'), src.indexOf('from Order'))).toBe('hql');
    const named = hql('em.createQuery(', ');');
    expect(sqlCommentEdits(named, 'java', named.indexOf('select o'), named.indexOf('from Order'))).toBe('hql');
  });

  it('still takes a `--` off an HQL query that has one', () => {
    const src = hql('@Query(').replace('        select o', '        -- select o');
    const edits = sqlCommentEdits(src, 'java', src.indexOf('-- select'), src.indexOf('-- select'));
    expect(Array.isArray(edits)).toBe(true);
    expect(apply(src, edits as TextEdit[])).toContain('        select o');
  });

  it('keeps writing it into native SQL and into a plain SQL string', () => {
    const native = hql('@Query(', ', nativeQuery = true)');
    expect(Array.isArray(sqlCommentEdits(native, 'java', native.indexOf('select o'), native.indexOf('from Order')))).toBe(true);
    const nativeCall = hql('em.createNativeQuery(', ');');
    expect(Array.isArray(sqlCommentEdits(nativeCall, 'java', nativeCall.indexOf('select o'), nativeCall.indexOf('from Order')))).toBe(true);
    const plain = hql('String sql = ');
    expect(Array.isArray(sqlCommentEdits(plain, 'java', plain.indexOf('select o'), plain.indexOf('from Order')))).toBe(true);
  });
});
