package corpus.resolve;

import java.util.AbstractList;
import java.util.List;

/** Legal names inside nested, local and anonymous classes. Twin: {@link ResolveNestedScopeBad}. */
public class ResolveNestedScopeOk {
    private int counter = 1;

    static class Helper {
        int size;
        static int total;

        int inANestedClass() {
            total++;
            return size + total;
        }
    }

    class Inner {
        int seen;

        int readsTheOuterField() {
            seen = counter;
            return seen + counter;
        }
    }

    enum Level {
        LOW, HIGH;

        Level other() {
            return this == LOW ? HIGH : LOW;
        }
    }

    Runnable anonymousSeesLocalsAndFields(final int step) {
        final int base = counter;
        return new Runnable() {
            int calls;

            public void run() {
                calls += step + base + counter;
                Runnable again = () -> calls++;
                again.run();
            }
        };
    }

    List<String> anonymousSeesInheritedFields() {
        return new AbstractList<String>() {
            public String get(int index) {
                modCount++;
                return "x" + index;
            }

            public int size() {
                return counter;
            }
        };
    }

    int localClassSeesEnclosingLocals(int factor) {
        int offset = 3;
        class Local {
            int own = 1;

            int apply(int v) {
                return v * factor + offset + own + counter;
            }
        }
        return new Local().apply(2);
    }
}
