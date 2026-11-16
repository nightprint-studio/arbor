package lib.filter;

/** The field contains a text, case ignored. */
public class LikeFilter implements PredicateFilter<String> {
    private final String pattern;

    public LikeFilter(String pattern) {
        this.pattern = pattern;
    }

    public static LikeFilter like_value(String pattern) {
        return new LikeFilter(pattern);
    }

    public String getPattern() {
        return pattern;
    }

    @Override
    public boolean test(String value) {
        return value != null && value.toLowerCase().contains(pattern.toLowerCase());
    }
}
