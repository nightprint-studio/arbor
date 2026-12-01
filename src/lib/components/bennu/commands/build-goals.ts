/**
 * A build the short command named with its goals and, maybe, where (`clean install di geneweb-repo`, `mvn package del
 * modulo core`) — `bennu-commands`' `BuildGoals` — and the place it runs in: a project of the workspace or a module of
 * one. Pure, so it is tested alone; the window runs it.
 */

export interface BuildGoals {
  /** Maven phases or Gradle tasks, in the order said. */
  goals: string[];
  /** The place as said; absent: the open project. */
  target?: string;
}

export type BuildTool = 'maven' | 'gradle';

/** Where to run: the project's root, the module's folder relative to it ('' for the root), and with what. */
export interface BuildPlace {
  root: string;
  module: string;
  tool: BuildTool;
  /** The name the place is shown with. */
  label: string;
}

export interface BuildWorld {
  /** The open project: its root and its build kind (`maven`, `gradle`, …). */
  active: { root: string; kind: string } | null;
  projects: readonly { root: string; name: string }[];
  /** Modules of the workspace: `dir` relative to `root`, `.` for the root itself. */
  modules: readonly { root: string; dir: string; kind: string }[];
}

/** Goals only Gradle has: said alone, they say which tool too. */
const GRADLE_ONLY = new Set(['build', 'assemble', 'check']);

/** Names compared as people type them: case, separators and a trailing `-repo`/`-project` do not count. */
export function sameName(a: string, b: string): boolean {
  const fold = (s: string) => s.toLowerCase().replace(/[-_.\s]/g, '');
  const bare = (s: string) => fold(s).replace(/(repo|repository|project|progetto)$/, '');
  return fold(a) === fold(b) || (bare(a) !== '' && bare(a) === bare(b));
}

function toolOf(kind: string | undefined, goals: readonly string[]): BuildTool {
  const k = (kind ?? '').toLowerCase();
  if (k === 'gradle') return 'gradle';
  if (k === 'maven') return 'maven';
  return goals.some((g) => GRADLE_ONLY.has(g)) ? 'gradle' : 'maven';
}

const leaf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** The place the words name, or `null` when nothing in the workspace is called so. */
export function resolveBuildPlace(words: BuildGoals, world: BuildWorld): BuildPlace | null {
  const buildModules = world.modules.filter((m) => /^(maven|gradle)$/i.test(m.kind));
  const rootKind = (root: string) =>
    buildModules.find((m) => m.root === root && m.dir === '.')?.kind ?? (root === world.active?.root ? world.active.kind : undefined);
  const target = words.target?.trim();
  if (!target) {
    if (!world.active) return null;
    const { root } = world.active;
    return { root, module: '', tool: toolOf(rootKind(root), words.goals), label: world.projects.find((p) => p.root === root)?.name ?? leaf(root) };
  }
  // a project of the workspace, by its name or its folder
  const project = world.projects.find((p) => sameName(p.name, target) || sameName(leaf(p.root), target));
  if (project) return { root: project.root, module: '', tool: toolOf(rootKind(project.root), words.goals), label: project.name };
  // a module, by its folder (`core`, `services/api`) or the folder's last name
  const wanted = target.replace(/\\/g, '/').replace(/^\.?\/|\/$/g, '');
  const module = buildModules.find((m) => m.dir !== '.' && (m.dir === wanted || sameName(leaf(m.dir), wanted)));
  if (module) return { root: module.root, module: module.dir, tool: toolOf(module.kind, words.goals), label: leaf(module.dir) };
  return null;
}
