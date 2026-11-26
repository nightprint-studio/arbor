package corpus.cast;

/** One arm of a conditional that cannot become the target. Twin: {@link CastTernaryOk}. */
public class CastTernaryBad {
    String wrongArm(boolean flag) {
        String s = flag ? 1 : "a"; // error: compiler.err.prob.found.req
        return s;
    }

    Integer wrongReturn(boolean flag) {
        return flag ? "x" : Integer.valueOf(2); // error: compiler.err.prob.found.req
    }
}
