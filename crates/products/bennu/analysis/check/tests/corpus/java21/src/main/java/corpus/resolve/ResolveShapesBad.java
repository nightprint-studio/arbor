package corpus.resolve;

/** The same unresolved names in every shape of type: class (baseline), record, enum, interface and anonymous class. One declaration per line. */
public class ResolveShapesBad {
    static class PlainVar { int f() { return ghost; } } // error: compiler.err.cant.resolve.location

    record RecordVar(int a) { int f() { return ghost; } } // error: compiler.err.cant.resolve.location

    enum EnumVar { A; int f() { return ghost; } } // error: compiler.err.cant.resolve.location

    interface InterfaceVar { default int f() { return ghost; } } // error: compiler.err.cant.resolve.location

    static Runnable anonymousVar() { return new Runnable() { public void run() { int x = ghost; } }; } // error: compiler.err.cant.resolve

    static class PlainCall { void f() { missing(); } } // error: compiler.err.cant.resolve.location.args

    record RecordCall(int a) { void f() { missing(); } } // error: compiler.err.cant.resolve.location.args

    enum EnumCall { A; void f() { missing(); } } // error: compiler.err.cant.resolve.location.args

    interface InterfaceCall { default void f() { missing(); } } // error: compiler.err.cant.resolve.location.args

    static class PlainType { Missing m; } // error: compiler.err.cant.resolve.location

    record RecordType(Missing m) { } // error: compiler.err.cant.resolve.location

    enum EnumType { A; Missing m; } // error: compiler.err.cant.resolve.location

    interface InterfaceType { Missing m(); } // error: compiler.err.cant.resolve.location
}
