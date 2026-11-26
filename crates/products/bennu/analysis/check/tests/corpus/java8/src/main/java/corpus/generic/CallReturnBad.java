package corpus.generic;

import java.util.List;

/** A call is typed by what the method DECLARES. Twin: {@link CallReturnOk}. */
public class CallReturnBad {

    interface Repository {
        List<Integer> ids();

        <T> List<T> generic();
    }

    List<Number> asReturned(Repository repository) {
        return repository.ids(); // error: compiler.err.prob.found.req
    }

    void asAssigned(Repository repository) {
        List<Number> numbers = repository.ids(); // error: compiler.err.prob.found.req
        System.out.println(numbers);
    }
}
