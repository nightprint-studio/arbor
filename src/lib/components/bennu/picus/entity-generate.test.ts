import { describe, expect, it } from 'vitest';
import type { TableInfo } from '$lib/types/picus';
import { entityContext, type EntityGenOptions } from './entity-generate';

const table = {
  name: 'customer',
  columns: [
    { name: 'id', type: 'bigint', primaryKey: true, notNull: true },
    { name: 'full_name', type: 'varchar', primaryKey: false, notNull: false },
  ],
  foreignKeys: [],
} as unknown as TableInfo;

function options(over: Partial<EntityGenOptions>): EntityGenOptions {
  return {
    packageName: 'com.acme',
    api: 'jakarta',
    lombok: false,
    fluent: false,
    associations: false,
    generatedIds: false,
    entityOfTable: () => null,
    immutable: false,
    joins: {},
    ...over,
  };
}

describe('what an entity for a table is made of', () => {
  it('maps each column to a field with its annotations', () => {
    const c = entityContext(table, options({}));
    expect(c.name).toBe('Customer');
    expect(c.annotations).toEqual(['@Entity', '@Table(name = "customer")']);
    expect(c.fields.map((f) => [f.name, f.pascal, f.type_name, f.id])).toEqual([
      ['id', 'Id', 'Long', true],
      ['fullName', 'FullName', 'String', false],
    ]);
    expect(c.fields[0].annotations).toEqual(['@Id', '@Column(name = "id")']);
    expect(c.imports).toContain('jakarta.persistence.Entity');
  });

  it('takes the class name it is given', () => {
    const c = entityContext(table, options({}), 'Client');
    expect(c.name).toBe('Client');
  });
});

describe('the constructors and equality of a generated entity', () => {
  it('writes no constructor by default — JPA uses the implicit one', () => {
    expect(entityContext(table, options({})).constructors).toEqual({ no_args: false, all_args: false });
  });

  it('with all-args, asks for the protected no-args one JPA then needs', () => {
    expect(entityContext(table, options({ constructors: 'all-args' })).constructors).toEqual({ no_args: true, all_args: true });
  });

  it('with Lombok, a builder brings both constructors as annotations', () => {
    const c = entityContext(table, options({ lombok: true, builder: true }));
    expect(c.annotations.slice(-3)).toEqual(['@NoArgsConstructor(access = AccessLevel.PROTECTED)', '@AllArgsConstructor', '@Builder']);
    expect(c.constructors).toEqual({ no_args: false, all_args: false });
    expect(c.imports).toContain('lombok.AccessLevel');
    expect(c.imports).toContain('lombok.Builder');
  });

  it('a builder without Lombok is not written', () => {
    const c = entityContext(table, options({ builder: true }));
    expect(c.annotations).not.toContain('@Builder');
    expect(c.constructors.no_args).toBe(false);
  });

  it('equality is over the id', () => {
    const c = entityContext(table, options({ lombok: true, equals: 'id' }));
    expect(c.equality).toEqual({ fields: ['id'], composite: false });
    expect(c.imports).toContain('java.util.Objects');
  });

  it('a composite key gets its key class', () => {
    const composite = {
      ...table,
      columns: [
        { name: 'a', type: 'bigint', primaryKey: true, notNull: true },
        { name: 'b', type: 'int', primaryKey: true, notNull: true },
      ],
    } as unknown as TableInfo;
    const c = entityContext(composite, options({}));
    expect(c.key_class).toEqual({ name: 'CustomerKey', fields: [{ name: 'a', type_name: 'Long' }, { name: 'b', type_name: 'Integer' }] });
    expect(c.annotations).toContain('@IdClass(Customer.CustomerKey.class)');
  });

  it('generates a key the database fills in by itself — serial, sequence default or identity column', () => {
    const keyed = (column: object) =>
      ({ ...table, columns: [{ name: 'id', type: 'bigint', primaryKey: true, notNull: true, ...column }] }) as unknown as TableInfo;
    const idAnnotations = (column: object) => entityContext(keyed(column), options({ generatedIds: true })).fields[0].annotations;
    expect(idAnnotations({ identity: true })).toContain('@GeneratedValue(strategy = GenerationType.IDENTITY)');
    expect(idAnnotations({ type: 'bigserial' })).toContain('@GeneratedValue(strategy = GenerationType.IDENTITY)');
    expect(idAnnotations({ defaultValue: "nextval('customer_id_seq'::regclass)" })).toContain('@GeneratedValue(strategy = GenerationType.IDENTITY)');
    expect(idAnnotations({ defaultValue: "nextval('seq_customer'::regclass)" })).toContain('@GeneratedValue(strategy = GenerationType.SEQUENCE, generator = "seq_customer")');
    expect(idAnnotations({})).not.toContain('@GeneratedValue(strategy = GenerationType.IDENTITY)');
  });
});
