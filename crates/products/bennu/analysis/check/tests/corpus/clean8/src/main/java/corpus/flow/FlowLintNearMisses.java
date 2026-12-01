package corpus.flow;

import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;

/**
 * Legal code shaped like the three flow lints' findings, and right: a loop that ends, a branch that runs, a null case
 * that is handled. Every method is a near miss of `infinite-loop`, `dead-branch` or `possible-null-dereference`.
 */
public class FlowLintNearMisses {

    private volatile boolean running = true;
    private final Deque<String> queue = new ArrayDeque<String>();

    // ── loops that end ───────────────────────────────────────────────────────

    /** The stop flag is a field: another thread clears it. */
    public int spinUntilStopped() {
        int rounds = 0;
        while (running) {
            rounds++;
        }
        return rounds;
    }

    public void stop() {
        running = false;
    }

    /** `while (true)` around a call: the call waits, or throws. */
    public String takeFirstNonEmpty() {
        while (true) {
            String next = queue.poll();
            if (next == null || !next.isEmpty()) {
                return next;
            }
        }
    }

    /** The counter changes in the condition itself. */
    public int countDown(int from) {
        int steps = 0;
        int left = from;
        while (left-- > 0) {
            steps++;
        }
        return steps;
    }

    /** Left by a labelled break from an inner loop. */
    public int firstPair(int[] values, int target) {
        int found = -1;
        int i = 0;
        outer:
        while (i < values.length) {
            for (int k = i + 1; k < values.length; k++) {
                if (values[i] + values[k] == target) {
                    found = i;
                    break outer;
                }
            }
            i++;
        }
        return found;
    }

    /** A do-while whose local changes in a compound assignment. */
    public int doubling(int limit) {
        int value = 1;
        do {
            value *= 2;
        } while (value < limit);
        return value;
    }

    /** Left by a throw. */
    public int indexOf(int[] values, int wanted) {
        int i = 0;
        while (i < values.length) {
            if (values[i] == wanted) {
                return i;
            }
            i++;
        }
        throw new IllegalArgumentException("not found: " + wanted);
    }

    // ── branches that run ────────────────────────────────────────────────────

    /** The local changes between the outer and the inner check. */
    public int clampTwice(int x) {
        int y = x;
        if (y > 5) {
            y = y - 10;
            if (y < 3) {
                return y;
            }
        }
        return y;
    }

    /** A disjunction says too little to decide the inner check. */
    public boolean outside(int x) {
        if (x < 0 || x > 100) {
            if (x > 50) {
                return true;
            }
        }
        return false;
    }

    /** Ranges that overlap: every branch can run. */
    public String band(int x) {
        if (x >= 10) {
            if (x < 20) {
                return "teens";
            } else {
                return "twenty or more";
            }
        } else if (x >= 0) {
            return "small";
        } else {
            return "negative";
        }
    }

    /** The same text twice, but a call: it may answer differently the second time. */
    public String twoPolls() {
        if (queue.poll() == null) {
            return "empty";
        } else if (queue.poll() == null) {
            return "one";
        }
        return "more";
    }

    /** A value and the negation of another. */
    public boolean either(boolean a, boolean b) {
        return a && !b || b && !a;
    }

    // ── null cases handled ───────────────────────────────────────────────────

    /** The null case leaves. */
    public int lengthOrZero(String s) {
        if (s == null) {
            return 0;
        }
        return s.length();
    }

    /** The null case assigns it. */
    public String withDefault(String s) {
        String value = s;
        if (value == null) {
            value = "";
        }
        return value.trim();
    }

    /** Checked again before the use. */
    public int checkedTwice(String s) {
        if (s == null) {
            queue.add("missing");
        }
        if (s != null) {
            return s.length();
        }
        return -1;
    }

    /** Not null by `requireNonNull` before the use. */
    public int required(String s) {
        if (s == null) {
            queue.add("required");
        }
        Objects.requireNonNull(s, "s");
        return s.length();
    }

    /** `orElse` of a real value. */
    public int fromOptional(Optional<String> maybe) {
        String value = maybe.orElse("none");
        return value.length();
    }

    /** `orElse(null)` checked before the use. */
    public int fromOptionalChecked(Optional<String> maybe) {
        String value = maybe.orElse(null);
        if (value == null) {
            return 0;
        }
        return value.length();
    }

    /** The null case continues the loop. */
    public int totalLength(List<String> items) {
        int total = 0;
        for (String item : items) {
            if (item == null) {
                continue;
            }
            total += item.length();
        }
        return total;
    }

    /** A compound condition: its null case leaves. */
    public int sizeOf(Map<String, List<String>> index, String key) {
        List<String> found = index.get(key);
        if (found == null || found.isEmpty()) {
            return 0;
        }
        return found.size();
    }
}
