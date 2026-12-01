package corpus.resolve;

import java.util.AbstractMap;
import java.util.Map;

/** A field and a member type may share a name: written where a class goes, the name is the type. Twin: {@link FieldAsTypeBad}. */
public class FieldAsTypeOk {
    static class Codes {
        static final RuntimeException Generic = new RuntimeException("generic");

        static class Generic extends RuntimeException {
        }
    }

    void sameNameAsAField() {
        RuntimeException constant = Codes.Generic;
        if (constant != null) {
            throw new Codes.Generic();
        }
    }

    Map.Entry<String, String> jdkMemberTypes() {
        return new AbstractMap.SimpleEntry<String, String>("a", "b");
    }

    Thread.State nestedEnumOfAJdkClass() {
        return Thread.State.NEW;
    }
}
