package corpus.resolve;

import java.util.function.IntSupplier;

/** Legal twins of {@link ResolveShapesBad}: names a record, an enum, an interface and an anonymous class really can see. */
public class ResolveShapesOk {
    private int counter = 1;

    static int helper() {
        return 1;
    }

    record Pair(int a, String label) {
        static final int LIMIT = 3;

        Pair {
            if (a > LIMIT) {
                throw new IllegalArgumentException(label);
            }
        }

        int twice() {
            return a * 2 + LIMIT + helper();
        }

        String describe() {
            return label + twice() + a();
        }
    }

    enum Level {
        LOW, HIGH;

        int rank() {
            return ordinal() + helper() + values().length;
        }

        Level next() {
            return values()[(ordinal() + 1) % values().length];
        }

        boolean isLow() {
            return this == LOW || name().equals("LOW");
        }
    }

    interface Base {
        int BASE = 2;

        default int f() {
            return BASE + helper() + hashCode();
        }
    }

    class Inner {
        int g() {
            return counter + helper();
        }
    }

    IntSupplier anonymous() {
        return new IntSupplier() {
            int calls;

            public int getAsInt() {
                calls++;
                return calls + counter + helper() + hashCode();
            }
        };
    }
}
