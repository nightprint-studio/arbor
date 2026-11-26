package corpus.generic;

import java.util.List;
import java.util.Optional;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** `Collectors.joining` over a stream that does not hold text. Twin: {@link GenericJoiningOk}. */
public class GenericJoiningBad {
    String streamOfOptionals(List<Optional<String>> items) {
        return items.stream().collect(Collectors.joining("|")); // error: compiler.err.cant.apply.symbols
    }

    String streamOfIntegers(List<Integer> numbers) {
        return numbers.stream().collect(Collectors.joining(",")); // error: compiler.err.cant.apply.symbols
    }

    String theReportedShape(Optional<String> code) {
        return Stream.of(code).filter(Optional::isPresent).collect(Collectors.joining("|")); // error: compiler.err.cant.apply.symbols
    }
}
