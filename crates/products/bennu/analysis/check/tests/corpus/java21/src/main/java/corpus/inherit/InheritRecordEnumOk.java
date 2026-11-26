package corpus.inherit;

/** Legal twins of {@link InheritRecordEnumBad}: what a record and an enum already have counts. */
public class InheritRecordEnumOk {
    interface Shape {
        double area();
    }

    interface Named {
        String name();

        String label();
    }

    interface Box<T> {
        T get();
    }

    interface Greeter {
        default String hello() {
            return "hi";
        }

        void run();
    }

    sealed interface Token permits Word, Count {
        String text();
    }

    record Square(double side) implements Shape {
        public double area() {
            return side * side;
        }
    }

    /** A component is its own accessor. */
    record Circle(double area) implements Shape { }

    /** …also through a type argument. */
    record Holder(String get) implements Box<String> { }

    /** `name()` is `Enum`'s. */
    enum Mode implements Named {
        ON, OFF;

        public String label() {
            return name().toLowerCase();
        }
    }

    /** Each constant carries the method. */
    enum Size implements Shape {
        SMALL { public double area() { return 1; } },
        BIG { public double area() { return 2; } }
    }

    record Word(String text) implements Token { }

    record Count(int n) implements Token {
        public String text() {
            return String.valueOf(n);
        }
    }

    record Runner() implements Greeter {
        public void run() { }
    }
}
