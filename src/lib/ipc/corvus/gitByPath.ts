/**
 * Git operations for the repository a path is in — the tab-less door into Corvus, as `fileHistory.ts` is: Bennu
 * has a project folder, not a Corvus tab. Corvus adopts the repository headless and answers by its tab id.
 */
import { corvus, ensureBackend } from '../rpc';

export interface BranchHead {
  name: string;
  is_head: boolean;
  head_oid: string;
}

/** The tab id of the repository `path` is in. */
async function tabOf(path: string): Promise<string> {
  await ensureBackend('corvus');
  return corvus<string>('repo_tab_for_path', { path });
}

export async function localBranches(path: string): Promise<BranchHead[]> {
  return corvus<BranchHead[]>('list_local_branches', { tab_id: await tabOf(path) });
}

export async function remoteBranches(path: string): Promise<BranchHead[]> {
  return corvus<BranchHead[]>('list_remote_branches', { tab_id: await tabOf(path) });
}

export async function createBranch(path: string, name: string, fromOid: string): Promise<void> {
  await corvus('create_branch', { tab_id: await tabOf(path), name, from_oid: fromOid });
}

export async function checkoutBranch(path: string, name: string): Promise<void> {
  await corvus('checkout_branch', { tab_id: await tabOf(path), name });
}

export async function stashSave(path: string, message: string | null): Promise<void> {
  await corvus('stash_save', { tab_id: await tabOf(path), message, include_untracked: false });
}

export async function cherryPick(path: string, oid: string): Promise<void> {
  await corvus('cherry_pick', { tab_id: await tabOf(path), oid });
}
