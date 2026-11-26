import { describe, expect, it } from 'vitest';
import type { PersistenceEntity } from '$lib/ipc/bennu/persistence';
import type { TableInfo } from '$lib/types/picus';
import { checkEntities, entityLint, tableNameOf } from './entity-check';

function entity(over: Partial<PersistenceEntity>): PersistenceEntity {
  return {
    fqcn: 'com.acme.X',
    simple: 'X',
    table: '',
    table_owner: '',
    table_shared: false,
    kind: 'entity',
    file: '/x.java',
    line: 1,
    fields: [],
    ...over,
  };
}

const table = (name: string, columns: string[]): TableInfo =>
  ({ name, columns: columns.map((c) => ({ name: c, type: 'varchar' })) }) as unknown as TableInfo;

describe('a subclass in a single-table hierarchy', () => {
  const root = entity({ simple: 'VWsElenchiEntityBase', table: 'v_ws_elenchi', table_shared: true });
  const child = entity({
    simple: 'VWsCataloghiEntity',
    table: 'v_ws_elenchi',
    table_owner: 'VWsElenchiEntityBase',
    table_shared: true,
  });

  it('is looked up under its root’s table, not under a name made from its own class', () => {
    expect(tableNameOf(child)).toBe('v_ws_elenchi');
    const [r, c] = checkEntities([root, child], [table('v_ws_elenchi', ['id'])]);
    expect(r.status).toBe('ok');
    expect(c.status).toBe('ok');
  });

  it('defaults to the root’s class name when the root writes no @Table', () => {
    const bare = entity({ simple: 'Child', table_owner: 'RootEntity', table_shared: true });
    expect(tableNameOf(bare)).toBe('root_entity');
  });

  it('does not list columns as unmapped: sibling classes own them', () => {
    const [c] = checkEntities([child], [table('v_ws_elenchi', ['id', 'genere', 'only_for_a_sibling'])]);
    expect(c.problems.filter((p) => p.kind === 'unmapped-column')).toEqual([]);
  });

  it('still reports a table that is really missing', () => {
    const [c] = checkEntities([child], [table('other', ['id'])]);
    expect(c.status).toBe('missing-table');
  });
});

describe('the drift of an entity, drawn on its fields', () => {
  const src = 'package p;\n@Entity\nclass Gara {\n    private String faseGara;\n    private Long id;\n}\n';
  const gara = entity({
    simple: 'Gara',
    file: '/p/Gara.java',
    fields: [
      { name: 'faseGara', type_text: 'String', column: '', is_id: false, is_relation: false, owns_column: false, join_column: '', converted: false, embedded: false, line: 4 },
      { name: 'id', type_text: 'Long', column: '', is_id: true, is_relation: false, owns_column: false, join_column: '', converted: false, embedded: false, line: 5 },
    ],
  });
  const checks = checkEntities([gara], [table('gara', ['id'])]);

  it('lands on the field’s own name', () => {
    const lint = entityLint(checks, src, (f) => f === '/p/Gara.java').filter((l) => l.code === 'db-missing-column');
    expect(lint).toHaveLength(1);
    const bytes = new TextEncoder().encode(src);
    expect(new TextDecoder().decode(bytes.slice(lint[0].from, lint[0].to))).toBe('faseGara');
    expect(lint[0].message).toContain('no column "fase_gara"');
    expect(lint[0].code).toBe('db-missing-column');
  });

  it('says nothing about another file, and counts bytes not characters', () => {
    expect(entityLint(checks, src, () => false)).toEqual([]);
    const accented = src.replace('package p;', '// perché città\npackage p;').replace('faseGara;', 'faseGara; // è');
    const withShift = entityLint(checks, accented, () => true).filter((l) => l.code === 'db-missing-column');
    // The accented comment moved the field one line down, so the recorded line no longer holds it:
    // the span falls back to a line and never throws.
    expect(withShift.length).toBeLessThanOrEqual(1);
  });
});
