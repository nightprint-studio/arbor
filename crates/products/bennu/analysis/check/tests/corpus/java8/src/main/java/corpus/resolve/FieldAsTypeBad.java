package corpus.resolve;

import java.util.concurrent.TimeUnit;

/** A constant written where a class goes, after `new` — the owner a JDK class, an enum or a project type. Twin: {@link FieldAsTypeOk}. */
public class FieldAsTypeBad {
    interface Codes {
        RuntimeException GENERIC = new RuntimeException("generic");
    }

    static class Failures implements Codes {
    }

    Object jdkConstant() {
        return new Integer.MAX_VALUE(); // error: compiler.err.cant.resolve.location
    }

    Object enumConstant() {
        return new TimeUnit.SECONDS(); // error: compiler.err.cant.resolve.location
    }

    Object projectConstant() {
        return new Codes.GENERIC(); // error: compiler.err.cant.resolve.location
    }

    Object inheritedConstant() {
        return new Failures.GENERIC(); // error: compiler.err.cant.resolve.location
    }
}
