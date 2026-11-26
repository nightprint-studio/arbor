package corpus.cast;

/** A conditional assigned to a type: each arm is judged on its own, not the join of the two. Twin: {@link CastTernaryBad}. */
public class CastTernaryOk {
    interface Query<T> {
        Query<T> sortBy(String s);
    }

    interface Fetchable<T> extends Query<T> {
        @Override
        Fetchable<T> sortBy(String s); // covariant: javac also emits a bridge returning Query<T>
    }

    <T> Fetchable<T> covariantArms(boolean sorted, Fetchable<T> query) {
        Fetchable<T> q = sorted ? query.sortBy("a") : query;
        return sorted ? q : query.sortBy("b");
    }

    int nullArmUnboxes(boolean flag) {
        int x = flag ? null : 1;
        return x;
    }

    Object arms(boolean flag) {
        Object o = flag ? "text" : Integer.valueOf(1);
        Number n = flag ? Integer.valueOf(1) : Long.valueOf(2L);
        return o == null ? n : o;
    }
}
