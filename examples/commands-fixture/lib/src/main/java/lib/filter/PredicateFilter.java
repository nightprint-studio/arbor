package lib.filter;

/** A condition on one field of a search filter. */
public interface PredicateFilter<T> {
    boolean test(T value);
}
