package corpus.lombok.delegate;

import java.util.ArrayList;
import java.util.List;
import lombok.AccessLevel;
import lombok.experimental.Delegate;
import lombok.experimental.FieldDefaults;

/**
 * {@code @Delegate} in its shapes. Every one of them forwards methods the file never writes, and the
 * calls in {@link DelegateClient} must come out clean: a validator that concluded "no such method" from
 * the written members would be wrong about all of them.
 */
public class Forwarding {

    /** A project interface. */
    public static class ToInterface {
        @Delegate
        private final Greeter greeter;

        public ToInterface(Greeter greeter) {
            this.greeter = greeter;
        }

        /** The forwarded methods are callable from inside the owner, unqualified. */
        public String twice(String who) {
            return greet(who) + greet(who) + calls();
        }
    }

    /** A project class, qualified annotation, no import of it. */
    @FieldDefaults(level = AccessLevel.PRIVATE, makeFinal = true)
    public static class ToClass {
        @lombok.experimental.Delegate
        Auditor auditor = new Auditor();
    }

    /** Only the listed type's methods are forwarded. */
    public static class Narrowed {
        @Delegate(types = Greeter.class)
        private final Greeter greeter;

        public Narrowed(Greeter greeter) {
            this.greeter = greeter;
        }
    }

    /** Some of them left out. */
    public static class Excluding {
        @Delegate(excludes = Skipped.class)
        private final List<String> items = new ArrayList<String>();

        private interface Skipped {
            boolean isEmpty();
        }

        public boolean isEmpty() {
            return items.isEmpty();
        }
    }

    /** On a method with no parameters instead of a field. */
    public static class FromGetter {
        private final Auditor auditor = new Auditor();

        @Delegate
        private Auditor audit() {
            return auditor;
        }
    }

    /** The forwarded methods are inherited like any other. */
    public static class Inheriting extends ToInterface {
        public Inheriting(Greeter greeter) {
            super(greeter);
        }

        public String hello() {
            return greet("again") + shout("again");
        }
    }
}
