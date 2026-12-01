import { platform } from './rpc';

/** Mirrors `arbor_watch::Outcome` — which ends of a run a watch is for. */
export type RunOutcome = 'any' | 'success' | 'failure';

/** Mirrors `arbor_watch::MrGoal`. */
export type MrGoal = 'closed' | 'merged' | 'checks_done';

/** Mirrors `arbor_watch::Trigger` — what a watch waits for. */
export type WatchTrigger =
  | { kind: 'run_ended'; program: string; root?: string | null; words: string; outcome: RunOutcome }
  | { kind: 'service_ready'; program: string; root?: string | null; words: string }
  | { kind: 'mr'; repo: string; number: number; goal: MrGoal }
  | { kind: 'at'; recurrence: { kind: string; [k: string]: unknown } }
  | { kind: 'pipeline'; repo: string; branch: string; outcome: RunOutcome }
  | { kind: 'mr_comment'; repo: string; number: number }
  | { kind: 'branch_moved'; repo: string; branch: string }
  | { kind: 'log_line'; program: string; words: string; pattern: string }
  | { kind: 'url'; url: string; status?: number | null }
  | { kind: 'file_changed'; path: string }
  | { kind: 'overdue'; program: string; words: string; minutes: number };

/** Mirrors `arbor_watch::Action` — what a watch does when it fires. */
export type WatchAction =
  | { kind: 'notify'; title: string; message: string }
  | { kind: 'call'; program: string; method: string; params: unknown; repo?: string | null; what: string }
  | { kind: 'ide'; window: string; id: string; arg?: string | null; what: string };

/** Mirrors `arbor_phrase::When` — a time a sentence gave, turned into instants by the shell. */
export type WatchWhen =
  | { kind: 'in'; minutes: number }
  | { kind: 'next'; time: string; day?: string }
  | { kind: 'daily'; time: string }
  | { kind: 'weekly'; days: string[]; time: string }
  | { kind: 'every'; minutes: number };

/** Mirrors `arbor_watch::Watch`. */
export interface Watch {
  id: string;
  /** The sentence it was made from. */
  said: string;
  trigger: WatchTrigger;
  action: WatchAction;
  created_ms: number;
  /** For a timed watch, when it fires next (unix ms). */
  next_ms: number | null;
  /** The window it was asked from, where it reports back. */
  origin: string;
}

/** A watch read out of a sentence (`bennu_commands::WatchPlan`): a trigger or a time, and an action. */
export interface WatchPlan {
  said: string;
  summary: string;
  trigger?: WatchTrigger;
  when?: WatchWhen;
  action: WatchAction;
}

/** The list changed — carries every watch. */
export const WATCHES_CHANGED = 'arbor://watches-changed';
/** A window is asked to run one of its own actions. */
export const WATCH_IDE_ACTION = 'arbor://watch/ide-action';

export interface WatchIdeAction {
  target: string;
  id: string;
  arg: string | null;
  what: string;
}

/** Start watching what `plan` says, reporting back to `origin`'s window; `root` is the project it was asked in. */
export function addWatch(plan: WatchPlan, origin: string, root: string): Promise<Watch> {
  return platform('watch_add', {
    said: plan.said,
    trigger: plan.trigger ?? null,
    when: plan.when ?? null,
    action: plan.action,
    origin,
    root,
  });
}

export function listWatches(): Promise<Watch[]> {
  return platform('watch_list');
}

export function removeWatch(id: string): Promise<boolean> {
  return platform('watch_remove', { id });
}

/** Do an action now — a step of a sequence that is not one of the window's own (a notification, a merge). */
export function doWatchAction(action: WatchAction, origin: string, root: string): Promise<void> {
  return platform('watch_do', { action, origin, root });
}
