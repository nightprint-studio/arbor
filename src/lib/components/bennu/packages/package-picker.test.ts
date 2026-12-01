import { describe, expect, it } from 'vitest';
import {
  buildPackageTree, filterTree, folderOfPackage, packageProblem, parentOf, pathTo, suggestPackages, visibleRows,
  type PackageEntry,
} from './package-picker';

const entries: PackageEntry[] = [
  { name: 'it', classes: 0 },
  { name: 'it.acme', classes: 0 },
  { name: 'it.acme.imprese', classes: 0 },
  { name: 'it.acme.imprese.entity', classes: 4 },
  { name: 'it.acme.imprese.repository', classes: 3 },
  { name: 'it.acme.utenti', classes: 1 },
];

describe('packageProblem', () => {
  it('accepts a dotted name of identifiers, and the default package', () => {
    expect(packageProblem('it.acme.v2_api')).toBeNull();
    expect(packageProblem('')).toBeNull();
  });

  it('names what is wrong', () => {
    expect(packageProblem('it..acme')).toMatch(/empty segment/);
    expect(packageProblem('it.acme.')).toMatch(/end with a dot/);
    expect(packageProblem('it.new')).toMatch(/keyword/);
    expect(packageProblem('it.2fa')).toMatch(/identifier/);
  });
});

describe('the chooser tree', () => {
  const tree = buildPackageTree(entries);

  it('compacts a chain of rows with no types into one', () => {
    expect(tree.map((n) => n.label)).toEqual(['it.acme']);
    expect(tree[0].children.map((n) => n.label)).toEqual(['imprese', 'utenti']);
    expect(tree[0].children[0].children.map((n) => n.id)).toEqual(['it.acme.imprese.entity', 'it.acme.imprese.repository']);
  });

  it('keeps a package created in the dialog as a row of its own', () => {
    const withNew = buildPackageTree([...entries, { name: 'it.acme.utenti.dto', classes: 0, created: true }]);
    expect(withNew[0].children[1].children.map((n) => n.id)).toEqual(['it.acme.utenti.dto']);
  });

  it('shows the children of the expanded rows only', () => {
    expect(visibleRows(tree, new Set()).map((n) => n.id)).toEqual(['it.acme']);
    expect(visibleRows(tree, new Set(['it.acme'])).map((n) => n.id)).toEqual(['it.acme', 'it.acme.imprese', 'it.acme.utenti']);
  });

  it('filters to the matches and the rows leading to them', () => {
    const cut = filterTree(tree, 'repo');
    expect(cut[0].children.map((n) => n.id)).toEqual(['it.acme.imprese']);
    expect(cut[0].children[0].children.map((n) => n.id)).toEqual(['it.acme.imprese.repository']);
  });

  it('knows the rows to open, and the parent of a row', () => {
    expect(pathTo(tree, 'it.acme.imprese.entity')).toEqual(['it.acme', 'it.acme.imprese']);
    expect(parentOf(tree, 'it.acme.imprese')?.id).toBe('it.acme');
    expect(parentOf(tree, 'it.acme')).toBeNull();
  });
});

describe('suggestPackages', () => {
  it('offers the preferred ones first while nothing is typed', () => {
    const rows = suggestPackages(entries, '', [{ name: 'it.acme.imprese.repository', note: 'beside the entity' }]);
    expect(rows[0]).toMatchObject({ id: 'it.acme.imprese.repository', description: 'beside the entity', meta: '3 types' });
  });

  it('ranks by match and never offers what is already typed', () => {
    const rows = suggestPackages(entries, 'imprese.entity');
    expect(rows[0].id).toBe('it.acme.imprese.entity');
    expect(suggestPackages(entries, 'it.acme.utenti').some((r) => r.id === 'it.acme.utenti')).toBe(false);
  });
});

it('a package is a folder under its source root', () => {
  expect(folderOfPackage('C:\\p\\src\\main\\java\\', 'a.b')).toBe('C:/p/src/main/java/a/b');
  expect(folderOfPackage('/p/src', '')).toBe('/p/src');
});
