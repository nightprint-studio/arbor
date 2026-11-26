package corpus.lombok.delegate;

import java.util.ArrayList;

/** Calls methods that only {@code @Delegate} puts on the owners. */
public class DelegateClient {

    public int calls(Greeter greeter) {
        Forwarding.ToInterface viaInterface = new Forwarding.ToInterface(greeter);
        String text = viaInterface.greet("a") + viaInterface.shout("b") + viaInterface.twice("c");

        Forwarding.ToClass viaClass = new Forwarding.ToClass();
        viaClass.record(text);

        Forwarding.Narrowed narrowed = new Forwarding.Narrowed(greeter);
        narrowed.greet("n");

        Forwarding.FromGetter fromGetter = new Forwarding.FromGetter();
        fromGetter.record("g");

        Forwarding.Inheriting inheriting = new Forwarding.Inheriting(greeter);
        inheriting.greet("i");
        inheriting.hello();

        Forwarding.Excluding excluding = new Forwarding.Excluding();
        ArrayList<String> unused = new ArrayList<String>();
        return viaInterface.calls() + viaClass.count() + inheriting.calls() + (excluding.isEmpty() ? 1 : 0) + unused.size();
    }
}
