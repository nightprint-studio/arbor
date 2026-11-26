package corpus.lombok.delegate;

/** A project class with public, static and non-public methods: only public instance ones are copied. */
public class Auditor {
    public void record(String line) {
    }

    public int count() {
        return 0;
    }

    public static Auditor create() {
        return new Auditor();
    }

    void internalOnly() {
    }
}
