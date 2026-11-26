package corpus.inherit;

/** A record, an enum and a sealed hierarchy that leave an interface method unimplemented. Twin: {@link InheritRecordEnumOk}. */
public class InheritRecordEnumBad {
    interface Shape {
        double area();
    }

    sealed interface Token permits Word, Count {
        String text();
    }

    record Square(double side) implements Shape { } // error: compiler.err.does.not.override.abstract

    enum Mode implements Shape { ON, OFF } // error: compiler.err.does.not.override.abstract

    record Word(String text) implements Token { }

    record Count(int n) implements Token { } // error: compiler.err.does.not.override.abstract
}
