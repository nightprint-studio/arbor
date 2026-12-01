import { describe, expect, it } from 'vitest';
import { createPendingPatches } from './pending-patches';

/** A promise and the function that settles it. */
function deferred() {
  let resolve!: () => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<void>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

describe('pending index patches', () => {
  it('nothing tracked: nothing to announce', async () => {
    expect(await createPendingPatches().drain()).toBe(false);
  });

  it('waits for the last patch before answering', async () => {
    const patches = createPendingPatches();
    const first = deferred();
    const second = deferred();
    patches.track(first.promise);
    patches.track(second.promise);
    let done = false;
    const drained = patches.drain().then((any) => { done = true; return any; });
    first.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(done).toBe(false);
    second.resolve();
    expect(await drained).toBe(true);
  });

  it('a failed patch does not hold the announcement back', async () => {
    const patches = createPendingPatches();
    const failing = deferred();
    patches.track(failing.promise);
    const drained = patches.drain();
    failing.reject(new Error('backend gone'));
    expect(await drained).toBe(true);
  });

  it('a drain forgets what it waited for', async () => {
    const patches = createPendingPatches();
    patches.track(Promise.resolve());
    expect(await patches.drain()).toBe(true);
    expect(await patches.drain()).toBe(false);
  });
});
