/**
 * The Projection modal's state, as plain functions: how rows are made from a query or from entity
 * fields, how a user's edits layer over them, what the backend is asked for, and how a result is
 * applied. No JPA rule lives here — the backend decides what a row means and what is wrong with it.
 */
import type {
  JpaLombok,
  JpaPlanProperty,
  JpaPlanSpec,
  JpaProjectionPlan,
  JpaProjectionShape,
  JpaProperty,
  JpaQueryAnalysis,
  JpaQuerySource,
} from '$lib/ipc/bennu/jpa';

/** Where the columns come from. */
export type ProjectionSource = 'entity' | 'query' | 'audit';

/** What the user changed on a row; everything else is what the source says. */
export interface RowEdit {
  include?: boolean;
  name?: string;
  type?: string;
}

/** A row of the properties table: a plan property plus what the table needs to show it. */
export interface PropRow extends JpaPlanProperty {
  /** Stable across re-reads of the same source, so an edit survives a keystroke in the query. */
  key: string;
  /** The type came from the source and was not changed by hand. */
  inferred: boolean;
}

const PRIMITIVES: Record<string, string> = {
  boolean: 'Boolean', byte: 'Byte', short: 'Short', int: 'Integer', long: 'Long', float: 'Float', double: 'Double', char: 'Character',
};

/** A projection getter may see null, so a primitive is boxed. */
export function boxedType(type: string): string {
  return PRIMITIVES[type.trim()] ?? type.trim();
}

const capitalize = (s: string) => (s ? s[0].toUpperCase() + s.slice(1) : s);

/** `customer.name` → `customerName`: the flat name of a path. */
export function flatName(path: string): string {
  const [first, ...rest] = path.split('.');
  return first + rest.map(capitalize).join('');
}

function applyEdit<T extends PropRow>(row: T, edit: RowEdit | undefined): T {
  if (!edit) return row;
  return {
    ...row,
    include: edit.include ?? row.include,
    name: edit.name ?? row.name,
    type_text: edit.type ?? row.type_text,
    inferred: row.inferred && (edit.type === undefined || edit.type === row.type_text),
  };
}

/** The rows of an analysed query: every column, named as the query names it. */
export function queryRows(analysis: JpaQueryAnalysis, edits: Record<string, RowEdit>): PropRow[] {
  return analysis.columns.map((c) => {
    const known = c.type_text !== 'Object';
    const row: PropRow = {
      key: `q:${c.name}`,
      source: c.source,
      name: c.name,
      type_text: c.type_text,
      column: c.name,
      column_type: known ? c.type_text : '',
      path: '',
      note: c.note ?? '',
      include: true,
      inferred: known,
    };
    return applyEdit(row, edits[row.key]);
  });
}

/** The rows of the entity fields that are ticked, in the entity's own order. */
export function entityRows(properties: JpaProperty[], selected: ReadonlySet<string>, edits: Record<string, RowEdit>): PropRow[] {
  return properties
    .filter((p) => selected.has(p.path))
    .map((p) => {
      const row: PropRow = {
        key: `e:${p.path}`,
        source: p.path,
        name: flatName(p.path),
        type_text: boxedType(p.type_text),
        column: '',
        column_type: '',
        path: p.path,
        note: '',
        include: true,
        inferred: true,
      };
      return applyEdit(row, edits[row.key]);
    });
}

/** A name for what the source returns: `findOpen` → `FindOpenRow`, an entity → `OrderSummary`. */
export function defaultName(source: ProjectionSource, entitySimple: string, query: JpaQuerySource | null): string {
  if (source === 'query') {
    const own = query ? (query.method || query.label.split('.').pop() || '') : '';
    return own ? `${capitalize(own)}Row` : `${entitySimple || 'Query'}Row`;
  }
  return `${entitySimple || 'Projection'}Summary`;
}

/** Everything the modal holds that decides what is written. */
export interface ModalChoices {
  source: ProjectionSource;
  shape: JpaProjectionShape;
  lombok: JpaLombok;
  name: string;
  pkg: string;
  nested: boolean;
  dto: boolean;
  /** An existing DTO (fully qualified) the interface is linked to; empty for none. */
  linkDto?: string;
  rewrite: boolean;
  extendsList: string[];
  rows: PropRow[];
  query: { text: string; native: boolean; repository: string; method: string } | null;
}

/** The request for the backend: rows without the table's bookkeeping, the query only when it is the source. */
export function toSpec(c: ModalChoices): JpaPlanSpec {
  return {
    name: c.name,
    package: c.pkg,
    shape: c.shape,
    lombok: c.lombok,
    extends: c.extendsList,
    properties: c.rows.map(({ key: _key, inferred: _inferred, ...p }) => p),
    nested: c.nested,
    dto: c.dto && c.shape === 'interface' && !c.linkDto,
    link_dto: c.shape === 'interface' && c.linkDto ? c.linkDto : undefined,
    rewrite_aliases: c.rewrite,
    query: c.source === 'query' ? c.query : null,
  };
}

/** Whether a row's name is fixed by where it sits: a relation path of an interface becomes a nested getter. */
export function isNestedRow(row: PropRow, shape: JpaProjectionShape): boolean {
  return shape === 'interface' && row.path.includes('.');
}

/**
 * The fixes of "Check existing", as the text they would change: each one's label, then `-` the bytes it
 * replaces and `+` what goes there. Offsets are UTF-8 bytes of `source`, like every edit the backend sends.
 */
export function fixesDiff(source: string, fixes: { label: string; edits: { start: number; end: number; new_text: string }[] }[]): string {
  const bytes = new TextEncoder().encode(source);
  const decoder = new TextDecoder();
  return fixes
    .map((f) => [
      `// ${f.label}`,
      ...f.edits.map((e) => `- ${decoder.decode(bytes.slice(e.start, e.end)) || '(nothing)'}\n+ ${e.new_text}`),
    ].join('\n'))
    .join('\n\n');
}

/** The label of the result's destination, for the footer's primary button. */
export function createLabel(plan: JpaProjectionPlan | null): string {
  if (!plan) return 'Create projection';
  return plan.insertion && plan.files.length === 0 ? 'Add to the repository' : 'Create projection';
}

/**
 * The package a folder names, relative to a source root: `…/src/main/java/com/acme/dto` under
 * `…/src/main/java` is `com.acme.dto`. `''` for the root itself, `null` for a folder outside it — a
 * package is a path under a source root and nothing else is one. Separators and the drive letter's
 * case are whatever the picker returned, so both sides are normalised first.
 */
export function packageOfFolder(sourceRoot: string, folder: string): string | null {
  const clean = (p: string) => p.split('\\').join('/').replace(/\/+$/, '');
  const root = clean(sourceRoot);
  const path = clean(folder);
  if (!root) return null;
  if (path.toLowerCase() === root.toLowerCase()) return '';
  if (!path.toLowerCase().startsWith(`${root.toLowerCase()}/`)) return null;
  return path.slice(root.length + 1).split('/').filter(Boolean).join('.');
}
