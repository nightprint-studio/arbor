import { describe, expect, it } from 'vitest';
import { runSequence, type SequenceHost, type SequenceStep } from './command-sequence';
import type { WatchAction } from '$lib/ipc/watches';

const ide = (id: string): WatchAction => ({ kind: 'ide', window: 'bennu', id, arg: null, what: id });
const notify = (title: string): WatchAction => ({ kind: 'notify', title, message: '' });
const step = (action: WatchAction, when: SequenceStep['when'] = 'always'): SequenceStep => ({
  action,
  when,
  title: action.kind === 'notify' ? action.title : action.kind === 'ide' ? action.id : action.what,
});

/** A host where `outcomes[id]` is how the process that action starts ends (none: it starts nothing). */
function host(outcomes: Record<string, boolean>, available = (_: string) => true) {
  const done: string[] = [];
  let last = '';
  const h: SequenceHost<null> = {
    runWindowAction(id) {
      if (!available(id)) return false;
      done.push(id);
      last = id;
      return true;
    },
    async doAction(a) { done.push(a.kind === 'notify' ? `notify:${a.title}` : a.kind); },
    snapshot: () => null,
    async settle() { return last in outcomes ? outcomes[last] : null; },
  };
  return { h, done };
}

describe('runSequence', () => {
  it('runs every step in order when nothing fails', async () => {
    const { h, done } = host({ runtests: true });
    const r = await runSequence([step(ide('format')), step(ide('runtests')), step(ide('push'))], h);
    expect(done).toEqual(['format', 'runtests', 'push']);
    expect(r.stoppedAfter).toBeNull();
  });

  it('stops before an unconditional step when the one before failed', async () => {
    const { h, done } = host({ runtests: false });
    const r = await runSequence([step(ide('runtests')), step(ide('push'))], h);
    expect(done).toEqual(['runtests']);
    expect(r.stoppedAfter).toBe('runtests');
  });

  it('takes the branch the outcome asks for', async () => {
    const steps = [step(ide('runtests')), step(ide('merge'), 'if_ok'), step(notify('failed'), 'if_failed')];
    const passing = host({ runtests: true });
    await runSequence(steps, passing.h);
    expect(passing.done).toEqual(['runtests', 'merge']);
    const failing = host({ runtests: false });
    const r = await runSequence(steps, failing.h);
    expect(failing.done).toEqual(['runtests', 'notify:failed']);
    expect(r.skipped).toEqual(['merge']);
  });

  it('counts an action the window does not have as a failure', async () => {
    const { h } = host({}, (id) => id !== 'deploy');
    const r = await runSequence([step(ide('deploy')), step(notify('ko'), 'if_failed')], h);
    expect(r.missing).toEqual(['deploy']);
    expect(r.ran).toEqual(['deploy', 'ko']);
  });
});
