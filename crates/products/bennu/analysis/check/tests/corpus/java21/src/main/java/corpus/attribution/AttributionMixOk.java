package corpus.attribution;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Function;

/** Legal twins of {@link AttributionMixBad}: what the same shapes look like when they are right. */
public class AttributionMixOk {
    int inst;

    void instMethod() { }

    int stringAndArrayLengths(String name, String[] names, int[] numbers) {
        int a = "s".length() + name.length() + names.length + numbers.length;
        int b = names[0].length() + names.clone().length + numbers.clone()[0];
        return a + b + names.getClass().getName().length() + names.hashCode();
    }

    int operators(String s, int n, boolean flag, Integer boxed) {
        int a = s.length() - 1;
        int b = n * 2 % 3 / 1 - boxed;
        boolean c = s == null || s != "x" || n == 1 || flag == true;
        String d = s + 1 + n;
        boolean e = flag & c | (n > 1) ^ true;
        return a + b + d.length() + (e ? 1 : 0);
    }

    int indexes(int[] values, int i, short sh, char ch, Integer boxed) {
        return values[i] + values[i + 1] + values[sh] + values[ch] + values[boxed] + values[values.length - 1];
    }

    void nestedBlocksAndLambdas(List<String> names) {
        int outer = 1;
        {
            int inner = 2;
            outer += inner;
        }
        {
            int inner = 3;
            outer += inner;
        }
        Runnable r = () -> {
            int local = 4;
            System.out.println(local);
        };
        Function<String, Integer> f = s -> {
            int size = s.length();
            return size;
        };
        names.forEach(name -> {
            int other = name.length();
            System.out.println(other);
        });
        r.run();
        System.out.println(f.apply("x") + outer);
    }

    void voidCallsAsStatements() {
        instMethod();
        List<String> l = new ArrayList<>();
        l.clear();
    }

    boolean booleans(int n) {
        boolean b = n > 1;
        int c = b ? 1 : 0;
        boolean d = c == 1;
        return d;
    }
}
