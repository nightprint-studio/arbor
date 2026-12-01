package corpus.args;

/** Enum constants whose arguments fit a constructor of their enum. Twin: {@link ArgsEnumBad}. */
public class ArgsEnumOk {
    enum Header {
        CF_TOKEN("X-CF-TOKEN", false),
        DOMAIN("X-DOMAIN"),
        ;

        private final String headerName;
        private final boolean onMdc;

        Header(String headerName) {
            this(headerName, true);
        }

        Header(String headerName, boolean onMdc) {
            this.headerName = headerName;
            this.onMdc = onMdc;
        }
    }

    enum Plain {
        A,
        B(),
    }

    enum Varargs {
        NONE,
        ONE("a"),
        MANY("a", "b", "c"),
        ;

        Varargs(String... names) {
        }
    }

    enum WithBody {
        RED(1) {
            @Override
            int weight() {
                return 1;
            }
        };

        WithBody(int code) {
        }

        abstract int weight();
    }

    enum Empty {
        ;

        Empty(int code) {
        }
    }
}
