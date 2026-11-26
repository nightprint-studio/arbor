package corpus.lombok.model;

import lombok.Getter;
import lombok.Value;
import lombok.With;

/** The shapes of `corpus.lombokbad.LombokBad`, written correctly: `withX` where `@With` asks for it, and a
 *  generated getter whose type fits the interface it implements. */
public class WithOk {

    @Value
    @With
    public static class OnTheClass {
        long id;
        String note;
    }

    @Value
    public static class OnTheField {
        @With
        long id;
        String note;
    }

    public interface Person {
        Integer getAge();
    }

    @Getter
    public static class Adult implements Person {
        private Integer age;
    }

    public OnTheClass onTheClass(OnTheClass c) {
        return c.withId(2L).withNote("n");
    }

    public OnTheField onTheField(OnTheField f) {
        return f.withId(3L);
    }

    public Integer age(Adult a) {
        return a.getAge();
    }
}
