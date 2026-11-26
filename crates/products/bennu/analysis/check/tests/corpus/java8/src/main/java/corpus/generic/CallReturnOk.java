package corpus.generic;

import java.util.Collection;
import java.util.List;

/** What a call returns, handed to a target it fits — or one whose arguments javac takes from the target. */
public class CallReturnOk {

    interface Repository {
        List<Integer> ids();

        <T> List<T> generic();
    }

    List<Integer> same(Repository repository) {
        return repository.ids();
    }

    Collection<Integer> supertype(Repository repository) {
        return repository.ids();
    }

    List<? extends Number> wildcard(Repository repository) {
        return repository.ids();
    }

    List<?> unbounded(Repository repository) {
        return repository.ids();
    }

    @SuppressWarnings("rawtypes")
    List raw(Repository repository) {
        return repository.ids();
    }

    // The arguments of a generic method come from where the value is going.
    List<Number> inferredFromTheTarget(Repository repository) {
        return repository.generic();
    }
}
