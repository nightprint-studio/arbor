package corpus.args;

/** Enum constants that call their enum's constructor with the wrong arguments. Twin: {@link ArgsEnumOk}. */
public class ArgsEnumBad {
    enum Header {
        CF_TOKEN("X-CF-TOKEN", false),
        DOMAIN("X-DOMAIN"), // error: compiler.err.cant.apply.symbol
        ;

        private final String headerName;
        private final boolean onMdc;

        Header(String headerName, boolean onMdc) {
            this.headerName = headerName;
            this.onMdc = onMdc;
        }
    }

    enum Plain {
        A,
        B(1), // error: compiler.err.cant.apply.symbol
    }

    enum Overloaded {
        ONE("a"),
        TWO("a", 2),
        THREE("a", 2, 3), // error: compiler.err.cant.apply.symbols
        ;

        Overloaded(String a) {
        }

        Overloaded(String a, int b) {
        }
    }

    enum WithBody {
        RED(1, 2) { // error: compiler.err.cant.apply.symbol
            @Override
            int weight() {
                return 1;
            }
        };

        WithBody(int code) {
        }

        abstract int weight();
    }

    enum NoParentheses {
        BARE; // error: compiler.err.cant.apply.symbol

        NoParentheses(int code) {
        }
    }
}
