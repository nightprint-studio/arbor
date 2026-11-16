package shop.support;

/** The project's own argument checks. */
public final class Check {
    private Check() {
    }

    public static void notNull(Object value, String what) {
        if (value == null) {
            throw new IllegalArgumentException(what + " mancante");
        }
    }
}
