/**
 * The pure half of the short command's data requests: the SQL a count or a column check runs, the values a column holds
 * that its enum does not, and a real row written as code for a test. Tested alone; the store runs them through Picus.
 */
import type { CellValue } from '$lib/types/picus';

/** How many rows a read gives, as one query. */
export function countSql(read: string): string {
  return `SELECT COUNT(*) AS n FROM (${read.replace(/;\s*$/, '')}) q`;
}

/** The distinct values of a column, with how many rows hold each. Names are left as said: the database decides case. */
export function distinctSql(table: string, column: string): string {
  return `SELECT ${column} AS value, COUNT(*) AS n FROM ${table} GROUP BY ${column} ORDER BY ${column}`;
}

/** The values (and their row counts) an enum does not have: not a constant's name, or — stored as ordinals — not a
 *  position in it. `null` is no value, and is left to the column's own constraint. */
export function missingFromEnum(rows: readonly (readonly CellValue[])[], constants: readonly string[], ordinal: boolean): { value: string; rows: number }[] {
  const known = (v: CellValue) => {
    if (v === null) return true;
    if (ordinal) {
      const n = Number(v);
      return Number.isInteger(n) && n >= 0 && n < constants.length;
    }
    return constants.includes(String(v));
  };
  return rows.filter((r) => !known(r[0])).map((r) => ({ value: String(r[0]), rows: Number(r[1] ?? 0) }));
}

/** `DATA_CONSEGNA` → `dataConsegna`. */
export function camel(column: string): string {
  const parts = column.toLowerCase().split(/[_\s]+/).filter(Boolean);
  return parts.map((p, i) => (i === 0 ? p : p[0].toUpperCase() + p.slice(1))).join('');
}

/** `ordini` → `Ordini`, `order_line` → `OrderLine`: the class a sample is built as. */
export function className(thing: string): string {
  const c = camel(thing);
  return c ? c[0].toUpperCase() + c.slice(1) : 'Record';
}

function javaLiteral(v: CellValue): string {
  if (v === null) return 'null';
  if (typeof v === 'number') return Number.isInteger(v) ? (Math.abs(v) > 2147483647 ? `${v}L` : String(v)) : String(v);
  return JSON.stringify(v);
}

/**
 * A row as code for a test: a Lombok-style builder in Java (`Ordine.builder().id(1).stato("BOZZA").build()`), a JSON
 * object elsewhere. The fields are the columns in camel case — what the entity is usually named after.
 */
export function sampleSnippet(columns: readonly string[], row: readonly CellValue[], thing: string, java: boolean): string {
  if (!java) {
    const obj: Record<string, CellValue> = {};
    columns.forEach((c, i) => { obj[camel(c)] = row[i] ?? null; });
    return JSON.stringify(obj, null, 2);
  }
  const calls = columns.map((c, i) => `\n        .${camel(c)}(${javaLiteral(row[i] ?? null)})`).join('');
  return `${className(thing)}.builder()${calls}\n        .build()`;
}
