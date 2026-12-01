/**
 * Rows asked for in words from Bennu (`? clienti di Milano`, `mostra dal db gli ordini di oggi`): the request is
 * read by Picus against the project's connection — the one the Database window uses — turned into SQL, and run.
 * Read-only: a request in words only ever becomes a SELECT, and anything else is refused before it reaches the
 * database.
 *
 * The same reading answers the short command's other data requests: a count (`? quanti ordini oggi`, a number in the
 * field), the values of a column its enum does not have (shown in the same grid), and one real row for a test.
 */

import { expandSql } from '$lib/ipc/picus/abbrev';
import { closeResult, execute } from '$lib/ipc/picus/db';
import { enumColumns } from '$lib/ipc/bennu/data';
import type { CellValue, Column, Dialect } from '$lib/types/picus';
import { countSql, distinctSql, missingFromEnum } from './data-checks';
import { bennuPicusStore } from './picus.svelte';

/** The first rows shown: a question about data is answered at a glance, Picus is where a result is worked on. */
const WINDOW = 200;

const NOT_CONNECTED = 'Connect the project to a database first, in the Database window (Alt+D).';

/** The project's connection, or why there is none. */
function connection(): { id: string; dialect: Dialect } | string {
  const c = bennuPicusStore.selected;
  if (!bennuPicusStore.connected || !c) return NOT_CONNECTED;
  return { id: c.id, dialect: (c.engine === 'oracle' ? 'oracle' : 'postgres') as Dialect };
}

/** A request in words as the SELECT it reads as: Picus's reading, refused unless it only reads. */
async function readSql(id: string, dialect: Dialect, text: string): Promise<string> {
  const expansion = await expandSql(id, text.startsWith('?') ? text : `? ${text}`, 0, dialect);
  if (!expansion.sql) throw new Error(expansion.error ?? 'The request could not be read against this database.');
  if (!/^\s*(select|with)\b/i.test(expansion.sql)) throw new Error('Only reads are run from here.');
  return expansion.sql;
}

/** Runs a read and gives back its first rows, the cursor closed. */
async function rowsOf(id: string, sql: string, window: number): Promise<{ columns: Column[]; rows: CellValue[][] }> {
  const result = await execute(id, sql, window);
  if (result.resultId) void closeResult(id, result.resultId).catch(() => {});
  return { columns: result.columns, rows: result.rows };
}

function createBennuDataAskStore() {
  let open = $state(false);
  let question = $state('');
  /** The last request in words that ran — what `genera il metodo repository per questa domanda` writes as a method. */
  let lastAsked = $state('');
  let sql = $state('');
  let columns = $state<Column[]>([]);
  let rows = $state<CellValue[][]>([]);
  let total = $state<number | null>(null);
  let loading = $state(false);
  let error = $state('');
  /** The held cursor of the last result, released when it is no longer shown. */
  let held: { connection: string; result: string } | null = null;

  function release() {
    if (held) void closeResult(held.connection, held.result).catch(() => {});
    held = null;
  }

  function reset(title: string) {
    release();
    open = true;
    question = title;
    sql = '';
    columns = [];
    rows = [];
    total = null;
    error = '';
  }

  async function ask(text: string) {
    reset(text.replace(/^\?\s*/, ''));
    const c = connection();
    if (typeof c === 'string') {
      error = c;
      return;
    }
    loading = true;
    try {
      sql = await readSql(c.id, c.dialect, text);
      lastAsked = question;
      const result = await execute(c.id, sql, WINDOW);
      if (result.resultId) held = { connection: c.id, result: result.resultId };
      columns = result.columns;
      rows = result.rows;
      total = result.totalRows ?? null;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  /** How many rows the request reads — `? quanti ordini oggi` answered with a number, no grid. Throws with why not. */
  async function count(text: string): Promise<{ count: number; sql: string }> {
    const c = connection();
    if (typeof c === 'string') throw new Error(c);
    const read = await readSql(c.id, c.dialect, text);
    lastAsked = text.replace(/^\?\s*/, '');
    const counted = countSql(read);
    const { rows: got } = await rowsOf(c.id, counted, 1);
    return { count: Number(got[0]?.[0] ?? 0), sql: read };
  }

  /** The values the columns holding `enumName` have and the enum does not, in the grid: one row per value. */
  async function checkEnum(root: string, enumName: string, table?: string, column?: string) {
    reset(`values the enum ${enumName} does not have`);
    const c = connection();
    if (typeof c === 'string') {
      error = c;
      return;
    }
    loading = true;
    try {
      const found = await enumColumns(root, enumName);
      const wanted = found.columns.filter((col) => (!table || col.table.toLowerCase() === table.toLowerCase()) && (!column || col.column.toLowerCase() === column.toLowerCase()));
      const targets = wanted.length ? wanted : table && column ? [{ table, column, ordinal: false, field: `${table}.${column}` }] : [];
      if (!targets.length) throw new Error(`No entity stores ${enumName} in a column — name it: «valori di TABELLA.COLONNA …»`);
      const out: CellValue[][] = [];
      for (const t of targets) {
        const { rows: values } = await rowsOf(c.id, distinctSql(t.table, t.column), 10_000);
        for (const m of missingFromEnum(values, found.constants, t.ordinal)) out.push([t.table, t.column, m.value, m.rows]);
      }
      sql = targets.map((t) => distinctSql(t.table, t.column)).join(';\n');
      columns = ['table', 'column', 'value', 'rows'].map((name) => ({ name, type: '' }));
      rows = out;
      total = out.length;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  /** One real row of what the words name (`ordine`), for a sample: its columns and values. Throws with why not. */
  async function sampleRow(thing: string): Promise<{ columns: string[]; row: CellValue[] }> {
    const c = connection();
    if (typeof c === 'string') throw new Error(c);
    const read = await readSql(c.id, c.dialect, thing);
    const { columns: cols, rows: got } = await rowsOf(c.id, read, 1);
    if (!got[0]) throw new Error(`No ${thing} in the database to take as a sample`);
    return { columns: cols.map((col) => col.name), row: got[0] };
  }

  return {
    get open() { return open; },
    get question() { return question; },
    get lastAsked() { return lastAsked; },
    get sql() { return sql; },
    get columns() { return columns; },
    get rows() { return rows; },
    get total() { return total; },
    get loading() { return loading; },
    get error() { return error; },
    ask,
    count,
    checkEnum,
    sampleRow,
    close() { open = false; release(); },
  };
}

export const bennuDataAskStore = createBennuDataAskStore();
