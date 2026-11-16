package lib.filter;

import java.util.Objects;

/** The field equals a value. */
public class ExactFilter<T> implements PredicateFilter<T> {
    private final T value;

    public ExactFilter(T value) {
        this.value = value;
    }

    public static <T> ExactFilter<T> exact_value(T value) {
        return new ExactFilter<>(value);
    }

    public T getValue() {
        return value;
    }

    @Override
    public boolean test(T other) {
        return Objects.equals(value, other);
    }
}
