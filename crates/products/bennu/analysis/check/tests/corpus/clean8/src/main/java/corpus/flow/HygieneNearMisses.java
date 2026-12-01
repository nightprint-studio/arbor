package corpus.flow;

import java.io.BufferedReader;
import java.io.FileInputStream;
import java.io.FileReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.StringReader;
import java.math.BigDecimal;
import java.text.MessageFormat;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Legal code shaped like the hygiene checks' findings, and right: values compared with `equals`, results kept, both
 * `equals` and `hashCode`, resources closed or handed on, exceptions handled, collections changed safely, formats that
 * agree, real locks.
 */
public class HygieneNearMisses {

    private final Object lock = new Object();
    private final List<String> listeners = new CopyOnWriteArrayList<String>();
    private int counter;

    // ── values compared by value ──────────────────────────────────────────────

    public boolean sameName(String a, String b) {
        return a != null && a.equals(b);
    }

    public boolean sameCount(Integer a, int b) {
        return a == b;
    }

    public boolean sameAmount(BigDecimal a, BigDecimal b) {
        return a.compareTo(b) == 0;
    }

    public boolean isNull(Integer a) {
        return a == null;
    }

    // ── results kept ──────────────────────────────────────────────────────────

    public String clean(String s) {
        String trimmed = s.trim();
        return trimmed.toUpperCase();
    }

    public BigDecimal withTax(BigDecimal net, BigDecimal rate) {
        BigDecimal tax = net.multiply(rate);
        return net.add(tax);
    }

    // ── equals with hashCode ──────────────────────────────────────────────────

    static final class Key {
        private final String code;

        Key(String code) {
            this.code = code;
        }

        @Override
        public boolean equals(Object other) {
            return other instanceof Key && ((Key) other).code.equals(code);
        }

        @Override
        public int hashCode() {
            return code.hashCode();
        }

        /** An overload, not the override. */
        public boolean equals(Key other) {
            return other != null && other.code.equals(code);
        }
    }

    // ── resources closed or handed on ─────────────────────────────────────────

    public String firstLine(String path) throws IOException {
        try (BufferedReader reader = new BufferedReader(new FileReader(path))) {
            return reader.readLine();
        }
    }

    public int firstByte(String path) throws IOException {
        FileInputStream in = new FileInputStream(path);
        try {
            return in.read();
        } finally {
            in.close();
        }
    }

    public InputStream open(String path) throws IOException {
        FileInputStream in = new FileInputStream(path);
        counter++;
        return in;
    }

    public int length(String text) throws IOException {
        StringReader reader = new StringReader(text);
        int n = 0;
        while (reader.read() >= 0) {
            n++;
        }
        return n;
    }

    // ── exceptions handled ────────────────────────────────────────────────────

    public int parse(String s) {
        try {
            return Integer.parseInt(s);
        } catch (NumberFormatException ignored) {
            return -1;
        }
    }

    public void sleepQuietly(long millis) {
        try {
            Thread.sleep(millis);
        } catch (InterruptedException e) {
            // restored, so whoever runs this thread sees it
            Thread.currentThread().interrupt();
        }
    }

    // ── collections changed safely ────────────────────────────────────────────

    public void dropEmpty(List<String> items) {
        Iterator<String> it = items.iterator();
        while (it.hasNext()) {
            if (it.next().isEmpty()) {
                it.remove();
            }
        }
    }

    public boolean removeFirstEmpty(List<String> items) {
        for (String item : items) {
            if (item.isEmpty()) {
                items.remove(item);
                return true;
            }
        }
        return false;
    }

    public void notifyAll(String event) {
        for (String listener : listeners) {
            if (listener.equals(event)) {
                listeners.remove(listener);
            }
        }
    }

    public List<String> copyWithout(List<String> items, String unwanted) {
        List<String> kept = new ArrayList<String>();
        for (String item : items) {
            if (!item.equals(unwanted)) {
                kept.add(item);
            }
        }
        return kept;
    }

    public int total(Map<String, Integer> counts) {
        int sum = 0;
        for (Map.Entry<String, Integer> e : counts.entrySet()) {
            sum += e.getValue();
        }
        return sum;
    }

    // ── formats that agree ────────────────────────────────────────────────────

    public String describe(String name, int count) {
        return String.format("%s: %d items (100%%)%n", name, count);
    }

    public String italian(String order) {
        return MessageFormat.format("L''ordine {0} è chiuso, {0} non si riapre", order);
    }

    public String withDate(Object when, Object who) {
        return MessageFormat.format("{1} alle {0,time,short}", when, who);
    }

    // ── real locks ────────────────────────────────────────────────────────────

    public int next() {
        synchronized (lock) {
            return Objects.hash(++counter);
        }
    }

    public synchronized int current() {
        return counter;
    }
}
