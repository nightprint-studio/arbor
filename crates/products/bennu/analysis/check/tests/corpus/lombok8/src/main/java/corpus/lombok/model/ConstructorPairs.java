package corpus.lombok.model;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Getter;
import lombok.NoArgsConstructor;
import lombok.RequiredArgsConstructor;
import lombok.Setter;
import lombok.Value;
import lombok.With;

/**
 * Every legal way to give `@With` and `@Builder` the all-args constructor they call. The shapes that
 * look alike but are not legal (`@With @NoArgsConstructor`, `@Builder @NoArgsConstructor`) are errors
 * in javac, so they cannot live in a clean module; the validator must stay silent on all of these.
 */
public final class ConstructorPairs {
    private ConstructorPairs() {
    }

    /** `@Builder` alone writes its own all-args constructor, so `@With` finds it. */
    @With
    @Builder
    @Getter
    public static class BuilderSupplies {
        private final String name;
        private final int age;
    }

    /** Both constructor annotations written: the builder and the withers have what they call. */
    @With
    @Builder
    @Getter
    @Setter
    @NoArgsConstructor
    @AllArgsConstructor
    public static class BothWritten {
        private String name;
        private int age;
    }

    /** Every field `final`: the required-args constructor IS the all-args one. */
    @With
    @Builder
    @Getter
    @RequiredArgsConstructor
    public static class RequiredIsAll {
        private final String name;
        private final long id;
    }

    /** `@Value` writes the all-args constructor itself. */
    @With
    @Value
    public static class Valued {
        String name;
        int age;
    }

    /** A hand-written constructor with every field: `@With` calls it. */
    @With
    @Getter
    public static class Handwritten {
        private final String name;
        private final int age;

        public Handwritten(String name, int age) {
            this.name = name;
            this.age = age;
        }
    }

    /** A lazy getter written the way Lombok requires. */
    public static class Lazy {
        @Getter(lazy = true)
        private final String expensive = compute();

        private static String compute() {
            return "computed";
        }
    }
}
