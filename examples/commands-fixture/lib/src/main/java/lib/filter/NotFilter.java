package lib.filter;

import java.util.Objects;

/** The field differs from a value. */
public class NotFilter<T> implements PredicateFilter<T> {
    private final T value;

    public NotFilter(T value) {
        this.value = value;
    }

    public static <T> NotFilter<T> not_value(T value) {
        return new NotFilter<>(value);
    }

    public T getValue() {
        return value;
    }

    @Override
    public boolean test(T other) {
        return !Objects.equals(value, other);
    }
}
