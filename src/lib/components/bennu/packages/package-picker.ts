/**
 * The pure half of the package picker: what a typed package means, what to suggest for it, and the
 * tree the chooser draws — with chains compacted the way the project tree shows them, so
 * `it/appaltiecontratti/geneweb` is one row and not three levels saying nothing.
 */

import { fuzzyMatch } from '$lib/utils/fuzzy';
import type { Suggestion } from '$lib/components/shared/ui/SuggestionList.svelte';

/** A package the picker can offer. */
export interface PackageEntry {
  /** Dotted, never empty. */
  name: string;
  /** Types in it; 0 for an empty folder or one not created yet. */
  classes: number;
  /** Not on disk yet: chosen in the dialog, created when the first file is written into it. */
  created?: boolean;
}

/** A package offered first, with why — `beside the entity`, `like the other repositories`. */
export interface PreferredPackage {
  name: string;
  note: string;
}

/** A row of the chooser's tree: one package, or a chain of empty ones compacted into it. */
export interface PackageNode {
  /** The full package of the row's last segment — the id the tree keys on. */
  id: string;
  /** What the row shows: one segment, or a compacted chain (`it.appaltiecontratti`). */
  label: string;
  classes: number;
  created: boolean;
  children: PackageNode[];
}

const KEYWORDS = new Set([
  'abstract', 'assert', 'boolean', 'break', 'byte', 'case', 'catch', 'char', 'class', 'const',
  'continue', 'default', 'do', 'double', 'else', 'enum', 'extends', 'final', 'finally', 'float',
  'for', 'goto', 'if', 'implements', 'import', 'instanceof', 'int', 'interface', 'long', 'native',
  'new', 'package', 'private', 'protected', 'public', 'return', 'short', 'static', 'strictfp',
  'super', 'switch', 'synchronized', 'this', 'throw', 'throws', 'transient', 'try', 'void',
  'volatile', 'while', 'true', 'false', 'null', '_',
]);

const IDENTIFIER = /^[\p{L}_$][\p{L}\p{N}_$]*$/u;

/** Why `name` cannot be a package; `null` when it can. Empty is the default package, which is legal. */
export function packageProblem(name: string): string | null {
  const text = name.trim();
  if (!text) return null;
  if (text.startsWith('.') || text.endsWith('.')) return 'A package cannot start or end with a dot';
  for (const segment of text.split('.')) {
    if (!segment) return 'Two dots in a row leave an empty segment';
    if (KEYWORDS.has(segment)) return `“${segment}” is a Java keyword`;
    if (!IDENTIFIER.test(segment)) return `“${segment}” is not a Java identifier`;
  }
  return null;
}

/** The folder a package is, under `sourceRoot`. */
export function folderOfPackage(sourceRoot: string, name: string): string {
  const root = sourceRoot.replace(/\\/g, '/').replace(/\/+$/, '');
  return name ? `${root}/${name.replace(/\./g, '/')}` : root;
}

/** The suggestions for what is typed: the preferred ones first while nothing is, then the best matches. */
export function suggestPackages(
  entries: readonly PackageEntry[],
  text: string,
  preferred: readonly PreferredPackage[] = [],
  limit = 12,
): Suggestion[] {
  const note = new Map(preferred.map((p) => [p.name, p.note]));
  const classes = new Map(entries.map((e) => [e.name, e]));
  const meta = (name: string) => {
    const e = classes.get(name);
    if (!e) return 'new';
    if (e.created) return 'new';
    return e.classes ? `${e.classes} ${e.classes === 1 ? 'type' : 'types'}` : 'empty';
  };
  const row = (name: string): Suggestion => ({ id: name, label: name, description: note.get(name), meta: meta(name) });
  const query = text.trim();
  // Exactly what is in the field is not a suggestion: the list would offer to replace it by itself.
  if (!query) {
    const first = preferred.map((p) => p.name);
    const rest = entries.map((e) => e.name).filter((n) => !note.has(n));
    return [...first, ...rest].slice(0, limit).map(row);
  }
  const all = [...new Set([...preferred.map((p) => p.name), ...entries.map((e) => e.name)])];
  return all
    .map((name) => ({ name, match: fuzzyMatch(name, query) }))
    .filter((m): m is { name: string; match: NonNullable<typeof m.match> } => m.match !== null && m.name !== query)
    // A preferred package wins a tie: it is the one the dialog thinks is right.
    .sort((a, b) => b.match.score - a.match.score || Number(note.has(b.name)) - Number(note.has(a.name)) || a.name.localeCompare(b.name))
    .slice(0, limit)
    .map((m) => row(m.name));
}

interface Trie {
  name: string;
  segment: string;
  entry: PackageEntry | null;
  children: Map<string, Trie>;
}

/** The chooser's tree: one row per package, a chain of rows with no types compacted into one. */
export function buildPackageTree(entries: readonly PackageEntry[]): PackageNode[] {
  const top: Map<string, Trie> = new Map();
  for (const entry of entries) {
    let level = top;
    let name = '';
    for (const segment of entry.name.split('.')) {
      name = name ? `${name}.${segment}` : segment;
      let node = level.get(segment);
      if (!node) {
        node = { name, segment, entry: null, children: new Map() };
        level.set(segment, node);
      }
      if (name === entry.name) node.entry = entry;
      level = node.children;
    }
  }
  return toNodes(top);
}

function toNodes(level: Map<string, Trie>): PackageNode[] {
  return [...level.values()]
    .sort((a, b) => a.segment.localeCompare(b.segment))
    .map((trie) => {
      let label = trie.segment;
      let at = trie;
      // A row with no types of its own and a single child says nothing the child does not.
      while (at.children.size === 1 && !(at.entry?.classes) && !at.entry?.created) {
        const [only] = at.children.values();
        label = `${label}.${only.segment}`;
        at = only;
      }
      return {
        id: at.name,
        label,
        classes: at.entry?.classes ?? 0,
        created: at.entry?.created ?? false,
        children: toNodes(at.children),
      };
    });
}

/** The rows on screen, in order, for the ones expanded. */
export function visibleRows(nodes: readonly PackageNode[], expanded: ReadonlySet<string>): PackageNode[] {
  const out: PackageNode[] = [];
  const walk = (level: readonly PackageNode[]) => {
    for (const node of level) {
      out.push(node);
      if (expanded.has(node.id)) walk(node.children);
    }
  };
  walk(nodes);
  return out;
}

/** The tree cut down to the rows that match `query` and the ones leading to them. */
export function filterTree(nodes: readonly PackageNode[], query: string): PackageNode[] {
  if (!query.trim()) return [...nodes];
  return nodes.flatMap((node) => {
    const children = filterTree(node.children, query);
    return fuzzyMatch(node.id, query) || children.length ? [{ ...node, children }] : [];
  });
}

/** Every row that has children — what a filtered tree opens. */
export function branchIds(nodes: readonly PackageNode[]): string[] {
  return nodes.flatMap((n) => (n.children.length ? [n.id, ...branchIds(n.children)] : []));
}

/** The rows to open so `name` shows: every one whose package leads to it. */
export function pathTo(nodes: readonly PackageNode[], name: string): string[] {
  for (const node of nodes) {
    if (node.id === name) return [];
    if (name.startsWith(`${node.id}.`)) return [node.id, ...pathTo(node.children, name)];
  }
  return [];
}

/** The row holding `id`, one level up; `null` at the top. */
export function parentOf(nodes: readonly PackageNode[], id: string): PackageNode | null {
  for (const node of nodes) {
    if (node.children.some((c) => c.id === id)) return node;
    const found = parentOf(node.children, id);
    if (found) return found;
  }
  return null;
}
