import { describe, expect, it } from 'vitest';
import {
  boxedType, createLabel, defaultName, entityRows, fixesDiff, flatName, isNestedRow, packageOfFolder, queryRows, toSpec, type ModalChoices, type PropRow,
} from './projection-model';
import type { JpaQueryAnalysis, JpaQuerySource } from '$lib/ipc/bennu/jpa';

const analysis: JpaQueryAnalysis = {
  entity: 'Lega',
  native: true,
  text: 'select x.id as rinoceronte, null as note from lega x',
  columns: [
    { source: 'x.id', name: 'rinoceronte', type_text: 'Long', note: null },
    { source: 'null', name: 'note', type_text: 'Object', note: 'NULL has no type of its own' },
  ],
};

describe('rows from a query', () => {
  it('names each column as the query does and marks an inferred type', () => {
    const rows = queryRows(analysis, {});
    expect(rows.map((r) => [r.name, r.type_text, r.inferred, r.column])).toEqual([
      ['rinoceronte', 'Long', true, 'rinoceronte'],
      ['note', 'Object', false, 'note'],
    ]);
    expect(rows[1].note).toContain('NULL');
    expect(rows[1].column_type).toBe('');
  });

  it('layers the user edits over the source and survives a re-read', () => {
    const edits = { 'q:rinoceronte': { name: 'id' }, 'q:note': { type: 'String', include: false } };
    const rows = queryRows(analysis, edits);
    expect(rows[0].name).toBe('id');
    expect(rows[0].column).toBe('rinoceronte');
    expect(rows[1]).toMatchObject({ type_text: 'String', include: false, inferred: false });
  });
});

describe('rows from entity fields', () => {
  const props = [
    { path: 'id', type_text: 'long' },
    { path: 'customer.name', type_text: 'String' },
    { path: 'total', type_text: 'java.math.BigDecimal' },
  ];

  it('keeps the entity order, boxes primitives and flattens paths', () => {
    const rows = entityRows(props, new Set(['total', 'id', 'customer.name']), {});
    expect(rows.map((r) => [r.name, r.type_text, r.path])).toEqual([
      ['id', 'Long', 'id'],
      ['customerName', 'String', 'customer.name'],
      ['total', 'java.math.BigDecimal', 'total'],
    ]);
    expect(entityRows(props, new Set(['id']), {})).toHaveLength(1);
  });

  it('a relation path is fixed by its place in an interface only', () => {
    const [, nested] = entityRows(props, new Set(['id', 'customer.name']), {});
    expect(isNestedRow(nested, 'interface')).toBe(true);
    expect(isNestedRow(nested, 'record')).toBe(false);
  });
});

describe('names', () => {
  const q = (label: string, method: string): JpaQuerySource => ({ label, method, repository: '', kind: '@Query', text: '', native: false, scope: 'repository', entity: '', file: '' });

  it('a query is named after its method, an entity after itself', () => {
    expect(defaultName('query', 'Order', q('OrderRepository.findOpen', 'findOpen'))).toBe('FindOpenRow');
    expect(defaultName('query', 'Order', q('Order.activity', ''))).toBe('ActivityRow');
    expect(defaultName('query', 'Lega', null)).toBe('LegaRow');
    expect(defaultName('entity', 'Order', null)).toBe('OrderSummary');
  });

  it('boxes and flattens', () => {
    expect(boxedType('int')).toBe('Integer');
    expect(boxedType(' String ')).toBe('String');
    expect(flatName('a.b.c')).toBe('aBC');
  });
});

describe('the fixes of a check', () => {
  it('shows what each edit replaces, by byte offset', () => {
    // `è` is two bytes: the offsets of what follows it are not the string indexes.
    const source = 'select è as x, createdat from t';
    const start = new TextEncoder().encode('select è as x, ').length;
    const text = fixesDiff(source, [{ label: 'Spell the column as "createdAt"', edits: [{ start, end: start + 9, new_text: 'createdat as "createdAt"' }] }]);
    expect(text).toBe('// Spell the column as "createdAt"\n- createdat\n+ createdat as "createdAt"');
    expect(fixesDiff('abc', [{ label: 'add', edits: [{ start: 3, end: 3, new_text: ' as x' }] }])).toContain('- (nothing)');
  });
});

describe('the request', () => {
  const rows: PropRow[] = [{ key: 'q:a', source: 'x.a', name: 'a', type_text: 'String', column: 'a', column_type: 'String', path: '', note: '', include: true, inferred: true }];
  const base: ModalChoices = {
    source: 'query', shape: 'interface', lombok: 'none', name: 'ARow', pkg: 'p', nested: false, dto: true, rewrite: true,
    extendsList: [], rows, query: { text: 'select x.a from t x', native: false, repository: '', method: '' },
  };

  it('drops the table bookkeeping and sends the query only for a query source', () => {
    const spec = toSpec(base);
    expect(spec.properties[0]).not.toHaveProperty('key');
    expect(spec.properties[0]).not.toHaveProperty('inferred');
    expect(spec.query?.text).toBe('select x.a from t x');
    expect(toSpec({ ...base, source: 'entity' }).query).toBeNull();
  });

  it('a DTO is an interface\'s companion, not a record\'s', () => {
    expect(toSpec(base).dto).toBe(true);
    expect(toSpec({ ...base, shape: 'record' }).dto).toBe(false);
  });

  it('the button says where it writes', () => {
    expect(createLabel(null)).toBe('Create projection');
    const plan = { files: [], insertion: { file: 'R.java', offset: 0, text: '' }, edits: [], java: '', repository: '', query: '', checks: [], summary: '', blocked: false };
    expect(createLabel(plan)).toBe('Add to the repository');
    expect(createLabel({ ...plan, files: [{ path: 'A.java', content: '' }] })).toBe('Create projection');
  });
});

describe('packageOfFolder', () => {
  it('names the package a folder is, under the source root', () => {
    const root = String.raw`C:\proj\mod\src\main\java`;
    expect(packageOfFolder(root, 'C:/proj/mod/src/main/java/com/acme/dto')).toBe('com.acme.dto');
    // The drive letter's case and the separators are the picker's business, and a trailing one is dropped.
    expect(packageOfFolder(root, String.raw`c:\proj\mod\src\main\java\com\acme`)).toBe('com.acme');
    expect(packageOfFolder(root, 'C:/proj/mod/src/main/java/com/acme/')).toBe('com.acme');
  });

  it('is empty for the root itself and null for a folder outside it', () => {
    expect(packageOfFolder('/p/src/main/java', '/p/src/main/java')).toBe('');
    expect(packageOfFolder('/p/src/main/java', '/p/src/main/resources/x')).toBeNull();
    // A sibling that merely starts with the same letters is not inside it.
    expect(packageOfFolder('/p/src/main/java', '/p/src/main/javascript/x')).toBeNull();
    expect(packageOfFolder('', '/p/x')).toBeNull();
  });
});

describe('toSpec — an existing DTO', () => {
  const base = { source: 'entity', shape: 'interface', lombok: 'none', name: 'R', pkg: 'p', nested: false, dto: true, rewrite: false, extendsList: [], rows: [], query: null } as ModalChoices;

  it('links the interface and drops the new record that would sit beside it', () => {
    const spec = toSpec({ ...base, linkDto: 'p.OrderDto' });
    expect(spec.link_dto).toBe('p.OrderDto');
    expect(spec.dto).toBe(false);
  });

  it('is ignored for a record or a class', () => {
    expect(toSpec({ ...base, shape: 'record', linkDto: 'p.OrderDto' }).link_dto).toBeUndefined();
  });
});
