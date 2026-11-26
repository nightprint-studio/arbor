package corpus.lombok.delegate;

/** A project interface: what {@code @Delegate} copies is the interface's own methods. */
public interface Greeter {
    String greet(String who);

    int calls();

    default String shout(String who) {
        return greet(who).toUpperCase();
    }
}
