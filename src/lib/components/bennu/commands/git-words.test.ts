import { describe as suite, expect, it } from 'vitest';
import { branchNamed, describe, isGitWord } from './git-words';

suite('git in words', () => {
  it('knows its own ids', () => {
    expect(isGitWord('git-checkout')).toBe(true);
    expect(isGitWord('git-history-file')).toBe(false);
  });

  it('says what it will do before doing it', () => {
    expect(describe({ id: 'git-create-branch', args: { name: 'feature/x', from: 'develop' } }).message).toContain('“develop”');
    expect(describe({ id: 'git-create-branch', args: { name: 'feature/x' } }).message).toContain('quello corrente');
    expect(describe({ id: 'git-cherry-pick', args: { onto: 'release' } }).message).toContain('“release”');
  });

  it('a branch name means the local one, else the remote one', () => {
    const local = [{ name: 'main', is_head: true, head_oid: 'a' }];
    const remote = [{ name: 'origin/develop', is_head: false, head_oid: 'b' }];
    expect(branchNamed('main', local, remote)?.head_oid).toBe('a');
    expect(branchNamed('develop', local, remote)?.head_oid).toBe('b');
    expect(branchNamed('release', local, remote)).toBeUndefined();
  });
});
