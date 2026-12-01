/**
 * Git operations a short command said in words (`crea il branch feature/x da develop`, `passa al branch main`,
 * `metti da parte le modifiche`, `cherry-pick dell'ultimo commit su release`): what each is in a confirmation, and
 * how it runs. They change the repository, so each is confirmed first.
 */

import { checkoutBranch, cherryPick, createBranch, localBranches, remoteBranches, stashSave, type BranchHead } from '$lib/ipc/corvus/gitByPath';

export type GitWordId = 'git-create-branch' | 'git-checkout' | 'git-stash' | 'git-cherry-pick';

export interface GitWordOp {
  id: GitWordId;
  args: { name?: string; from?: string | null; message?: string | null; onto?: string };
}

export function isGitWord(id: string): id is GitWordId {
  return id === 'git-create-branch' || id === 'git-checkout' || id === 'git-stash' || id === 'git-cherry-pick';
}

/** What the confirmation says. */
export function describe(op: GitWordOp): { title: string; message: string; confirm: string } {
  const a = op.args;
  switch (op.id) {
    case 'git-create-branch':
      return { title: 'Nuovo branch', message: `Creare il branch “${a.name}” da ${a.from ? `“${a.from}”` : 'quello corrente'}?`, confirm: 'Crea' };
    case 'git-checkout':
      return { title: 'Cambia branch', message: `Passare al branch “${a.name}”?`, confirm: 'Passa' };
    case 'git-stash':
      return { title: 'Stash', message: 'Mettere da parte le modifiche non committate?', confirm: 'Stash' };
    case 'git-cherry-pick':
      return { title: 'Cherry-pick', message: `Portare l’ultimo commit del branch corrente su “${a.onto}”? Si passa a “${a.onto}”.`, confirm: 'Cherry-pick' };
  }
}

/** The branch a name means: a local one, else `origin/<name>`. */
export function branchNamed(name: string, local: BranchHead[], remote: BranchHead[]): BranchHead | undefined {
  return local.find((b) => b.name === name) ?? remote.find((b) => b.name === name || b.name.endsWith(`/${name}`));
}

/** Run it in the repository of `root`. Returns what happened, in a line. */
export async function runGitWord(op: GitWordOp, root: string): Promise<string> {
  const a = op.args;
  switch (op.id) {
    case 'git-create-branch': {
      const [local, remote] = await Promise.all([localBranches(root), a.from ? remoteBranches(root) : Promise.resolve([])]);
      const from = a.from ? branchNamed(a.from, local, remote) : local.find((b) => b.is_head);
      if (!from) throw new Error(a.from ? `nessun branch “${a.from}”` : 'nessun branch corrente');
      await createBranch(root, a.name ?? '', from.head_oid);
      return `Branch “${a.name}” creato da ${from.name}`;
    }
    case 'git-checkout':
      await checkoutBranch(root, a.name ?? '');
      return `Ora su “${a.name}”`;
    case 'git-stash':
      await stashSave(root, a.message ?? null);
      return 'Modifiche messe da parte';
    case 'git-cherry-pick': {
      // the commit is taken before leaving its branch
      const head = (await localBranches(root)).find((b) => b.is_head);
      if (!head) throw new Error('nessun branch corrente');
      await checkoutBranch(root, a.onto ?? '');
      await cherryPick(root, head.head_oid);
      return `Ultimo commit di ${head.name} portato su “${a.onto}”`;
    }
  }
}
