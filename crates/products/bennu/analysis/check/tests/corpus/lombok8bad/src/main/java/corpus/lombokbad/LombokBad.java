package corpus.lombokbad;

import lombok.Getter;
import lombok.Value;
import lombok.With;

/** Methods Lombok only writes when asked. Twin: the `@With` cases of `corpus.lombok.model`. */
public class LombokBad {

    @Value
    static class Plain {
        long id;
        String note;
    }

    @Getter
    static class OnlyGetter {
        private final long id;

        OnlyGetter(long id) {
            this.id = id;
        }
    }

    @Value
    @With
    static class Withed {
        long id;
    }

    Plain onAValueWithoutWith(Plain p) {
        return p.withId(2L); // error: compiler.err.cant.resolve.location.args
    }

    OnlyGetter onAGetterWithoutWith(OnlyGetter o) {
        return o.withId(3L); // error: compiler.err.cant.resolve.location.args
    }

    Withed onAClassWithWith(Withed w) {
        return w.withId(4L);
    }

    interface Person {
        Integer getAge();
    }

    /** A generated getter is the class's own method: its type has to fit, and javac says so twice. */
    @Getter
    static class Adult implements Person { // error: compiler.err.does.not.override.abstract
        private int age; // error: compiler.err.override.incompatible.ret
    }

    @Getter
    static class Aged implements Person {
        private Integer age;
    }
}
