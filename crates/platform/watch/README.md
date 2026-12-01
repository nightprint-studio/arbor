# arbor-watch

Watches: *when this happens, do that* — as data, and the rules that say when one fires. Pure: nothing here waits,
listens or keeps a clock; the shell (`src-tauri/src/watch/`) drives it.

- **`Trigger`** — what to wait for: a run ending (`RunEnded`, by the words of its label / command line, with the outcome
  wanted), a service saying it is up (`ServiceReady`), a merge request reaching a state (`Mr`: closed, merged, checks
  done), a time (`At`, an `arbor-scheduler` `Recurrence`).
- **`Action`** — what to do: `Notify`, `Call` a backend handler (with the tab of a repository as `tab_id`), or `Ide`:
  run one of a window's palette actions there.
- **`Watch`** — the sentence it came from, the trigger, the action, the window it reports back to. `persistent()`:
  watches on the world (merge requests, times) survive a restart; watches on a run end with the session.
- **`Seen`** + `Trigger::matches` — an event a backend reported, as the matcher reads it; `MrGoal::reached` reads a
  provider's state and checks; `names_run`, `same_root`, `within` are the comparisons.
- **`Watches`** — the list, with the persistent ones mirrored to a JSON file: `add`, `remove`, `take_matching` (a watch
  on an event fires once), `take_due` (a timed one fires once or moves to its next time), `on_merge_requests`.

## Public surface

Everything through `arbor_watch::prelude`.

## Depends on

- `arbor-scheduler` — `Recurrence`, `next_after`, `write_json_atomic`.
- `serde`, `serde_json`.

## Consumed by

- `src-tauri/src/watch/` — the driver: Bennu's run events through the event tap, a 15-second clock, a one-minute poll of
  merge requests through `corvus-be`, and the actions (notifications, backend calls, window actions).
- `bennu-commands` — reads a sentence into a `WatchPlan` of these types.
