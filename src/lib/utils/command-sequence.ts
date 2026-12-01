/**
 * Running the steps of a short command in order (`esegui i test, se passano fai il merge della MR 12, altrimenti
 * avvisami`).
 *
 * A step that starts a process — a run, a build — is waited for, and how it ended is the outcome the next steps go
 * by: a conditional step runs only on its outcome, an unconditional one only after a step that went well (`esegui i
 * test e poi fai il push` does not push failing tests). What "started a process" means is the host's: this only asks.
 */

import type { CommandStep, CommandStepWhen } from '$lib/ipc/bennu/commands';
import type { WatchAction } from '$lib/ipc/watches';

export type StepWhen = CommandStepWhen;

export type SequenceStep = CommandStep;

export interface SequenceHost<S> {
  /** Run one of the window's own actions; `false` when it has none such now. */
  runWindowAction(id: string, arg?: string): boolean;
  /** Do any other action (a notification, a merge): the shell carries it out. */
  doAction(action: WatchAction): Promise<void>;
  /** What is running now, to tell afterwards what a step started. */
  snapshot(): S;
  /** What the step started since `before`, once it has ended: `true` / `false` for how it went, `null` when it
   *  started nothing. */
  settle(before: S): Promise<boolean | null>;
}

export interface SequenceReport {
  ran: string[];
  skipped: string[];
  /** Window actions not available when their turn came. */
  missing: string[];
  /** The step after which the sequence stopped, because it failed. */
  stoppedAfter: string | null;
}

export async function runSequence<S>(steps: SequenceStep[], host: SequenceHost<S>): Promise<SequenceReport> {
  const report: SequenceReport = { ran: [], skipped: [], missing: [], stoppedAfter: null };
  // how the last unconditional step went: what conditions are about
  let gate = true;
  let gateTitle: string | null = null;
  for (const step of steps) {
    const due = step.when === 'always' ? gate : step.when === 'if_ok' ? gate : !gate;
    if (!due) {
      if (step.when === 'always') {
        report.stoppedAfter = gateTitle;
        break;
      }
      report.skipped.push(step.title);
      continue;
    }
    let ok = true;
    if (step.action.kind === 'ide') {
      const before = host.snapshot();
      if (host.runWindowAction(step.action.id, step.action.arg ?? undefined)) {
        ok = (await host.settle(before)) ?? true;
      } else {
        report.missing.push(step.title);
        ok = false;
      }
    } else {
      await host.doAction(step.action);
    }
    report.ran.push(step.title);
    if (step.when === 'always') {
      gate = ok;
      gateTitle = step.title;
    }
  }
  return report;
}
