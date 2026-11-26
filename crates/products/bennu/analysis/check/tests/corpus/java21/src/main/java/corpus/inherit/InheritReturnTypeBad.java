package corpus.inherit;

/** An override whose return type is no longer the inherited one, in a class, record, enum, interface and anonymous class. Twin: {@link InheritReturnTypeOk}. */
public class InheritReturnTypeBad {
    interface Source {
        Number value();
    }

    static class Plain implements Source { public int value() { return 0; } } // error: compiler.err.override.incompatible.ret compiler.err.does.not.override.abstract

    record Rec() implements Source { public String value() { return ""; } } // error: compiler.err.override.incompatible.ret compiler.err.does.not.override.abstract

    enum Mode implements Source { A; public String value() { return ""; } } // error: compiler.err.override.incompatible.ret compiler.err.does.not.override.abstract

    interface Wide extends Source { String value(); } // error: compiler.err.override.incompatible.ret

    static Source anonymous() { return new Source() { public String value() { return ""; } }; } // error: compiler.err.override.incompatible.ret compiler.err.does.not.override.abstract
}
