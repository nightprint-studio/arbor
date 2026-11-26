package corpus.inherit;

/**
 * The same override errors in every shape of type that can override: a class (the baseline), a record, an enum and
 * an anonymous class. One declaration per line.
 */
public class InheritShapesBad {
    interface Quiet {
        void run();
    }

    static class ThrowsClass implements Quiet { public void run() throws Exception { } } // error: compiler.err.override.meth.doesnt.throw

    record ThrowsRecord() implements Quiet { public void run() throws Exception { } } // error: compiler.err.override.meth.doesnt.throw

    enum ThrowsEnum implements Quiet { A; public void run() throws Exception { } } // error: compiler.err.override.meth.doesnt.throw

    static Quiet throwsAnonymous() { return new Quiet() { public void run() throws Exception { } }; } // error: compiler.err.override.meth.doesnt.throw

    static class WeakClass implements Quiet { void run() { } } // error: compiler.err.override.weaker.access

    record WeakRecord() implements Quiet { void run() { } } // error: compiler.err.override.weaker.access

    enum WeakEnum implements Quiet { A; void run() { } } // error: compiler.err.override.weaker.access

    static Quiet weakAnonymous() { return new Quiet() { void run() { } }; } // error: compiler.err.override.weaker.access

    static class NothingClass { @Override public void nope() { } } // error: compiler.err.method.does.not.override.superclass

    record NothingRecord() { @Override public void nope() { } } // error: compiler.err.method.does.not.override.superclass

    enum NothingEnum { A; @Override public void nope() { } } // error: compiler.err.method.does.not.override.superclass

    static Object nothingAnonymous() { return new Object() { @Override public void nope() { } }; } // error: compiler.err.method.does.not.override.superclass

    static class Base {
        public final void fixed() { }
    }

    static Base finalAnonymous() { return new Base() { public void fixed() { } }; } // error: compiler.err.override.meth

    record StaticRecord() implements Quiet { public static void run() { } } // error: compiler.err.override.static
}
