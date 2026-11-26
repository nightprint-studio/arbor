package corpus.inherit;

import java.io.EOFException;
import java.io.FileNotFoundException;
import java.io.IOException;

/** Legal twins of {@link InheritShapesBad}: narrower `throws`, wider access, legal `@Override`, statics that are not inherited. */
public class InheritShapesOk {
    interface Loud {
        void run() throws IOException;
    }

    static class NarrowClass implements Loud { public void run() throws FileNotFoundException { } }

    record NarrowRecord() implements Loud { public void run() { } }

    enum NarrowEnum implements Loud { A; public void run() throws IOException { } }

    static Loud narrowAnonymous() { return new Loud() { public void run() throws EOFException { } }; }

    static class Base {
        protected void hook() { }
    }

    static Base widerAnonymous() { return new Base() { public void hook() { } }; }

    /** `@Override` on a record's accessor and on `Object`'s methods, in a record and an enum. */
    record Point(int x) {
        @Override public int x() { return x; }

        @Override public String toString() { return "p"; }
    }

    enum Color {
        RED;

        @Override public String toString() { return "red"; }
    }

    /** A static interface method is not inherited: an instance method of the same name is no override. */
    interface WithStatic {
        static void util() { }

        void go();
    }

    static class UsesStatic implements WithStatic { public void util() { } public void go() { } }

    record RecordWithStatic() implements WithStatic { public void go() { } }
}
