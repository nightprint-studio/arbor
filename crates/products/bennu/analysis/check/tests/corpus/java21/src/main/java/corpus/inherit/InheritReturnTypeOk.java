package corpus.inherit;

/** Legal twins of {@link InheritReturnTypeBad}: the same return, or a narrower one (covariance). */
public class InheritReturnTypeOk {
    interface Source {
        Number value();
    }

    static class Plain implements Source { public Integer value() { return 0; } }

    record Rec() implements Source { public Double value() { return 1.0; } }

    enum Mode implements Source { A; public Number value() { return 1; } }

    interface Narrow extends Source { Integer value(); }

    static Source anonymous() { return new Source() { public Long value() { return 2L; } }; }
}
