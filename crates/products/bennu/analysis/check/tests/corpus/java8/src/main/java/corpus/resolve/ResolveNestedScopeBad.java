package corpus.resolve;

/** Names that bind to nothing inside a nested, local or anonymous class. Twin: {@link ResolveNestedScopeOk}. */
public class ResolveNestedScopeBad {
    private int counter = 1;

    static class Helper {
        int size;

        int inANestedClass() {
            return size + ghost; // error: compiler.err.cant.resolve.location
        }
    }

    Runnable anonymousOverAnInterface() {
        return new Runnable() {
            public void run() {
                counter = ghost; // error: compiler.err.cant.resolve
            }
        };
    }

    int inALocalClass() {
        class Local {
            int twice(int v) {
                return v * missing; // error: compiler.err.cant.resolve.location
            }
        }
        return new Local().twice(2);
    }

    Runnable lambdaInsideAnAnonymousClass() {
        return new Runnable() { public void run() { Runnable r = () -> counter = ghost; r.run(); } }; // error: compiler.err.cant.resolve
    }
}
