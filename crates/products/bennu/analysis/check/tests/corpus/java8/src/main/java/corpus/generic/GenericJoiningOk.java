package corpus.generic;

import java.util.List;
import java.util.Optional;
import java.util.stream.Collectors;

/** Legal twins of {@link GenericJoiningBad}. */
public class GenericJoiningOk {
    String streamOfStrings(List<String> items) {
        return items.stream().collect(Collectors.joining("|"));
    }

    String streamOfCharSequences(List<CharSequence> items) {
        return items.stream().collect(Collectors.joining(","));
    }

    String optionalsMappedToTheirValue(List<Optional<String>> items) {
        return items.stream().filter(Optional::isPresent).map(Optional::get).collect(Collectors.joining("|"));
    }

    String numbersMappedToText(List<Integer> numbers) {
        return numbers.stream().map(String::valueOf).collect(Collectors.joining(","));
    }

    String aStringBuilderIsText(List<StringBuilder> items) {
        return items.stream().collect(Collectors.joining());
    }
}
