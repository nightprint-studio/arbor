// Bennu's own templates for short commands: every piece of code a command can write that the project does not already
// write its own way. A call the project makes on its services is read from the project itself and wins over these.
//
// An entry starts at a line `//@ <id>`; after the id, `words:` lists the words that ask for it and `key=value` pairs say
// what Bennu needs to know about it. The text after the header, up to the next entry, is the code: `⦃name⦄` is filled by
// Bennu, everything else is written as it is. Comment lines and blank lines around the text are not part of it.
//
// Several entries with the same id prefix are alternatives (`sort.helper.*`, `jpa.op.*`): adding one is adding a way to say
// something, without touching Bennu.

// ─── Calls ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

//@ call
⦃recv⦄.⦃method⦄(⦃args⦄)

//@ call.builder
⦃type⦄.builder()⦃setters⦄.build()

//@ call.setter
.⦃name⦄(⦃value⦄)

//@ value.collection
⦃collection⦄.of(⦃values⦄)

// ─── Lists ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

//@ list.count words: contali contale
⦃list⦄.size()

//@ list.map words: mappa mappali mappale converti convertili trasforma trasformali map convert
⦃list⦄.stream().map(⦃mapper⦄::⦃method⦄)⦃close⦄

//@ stream.close.list
.toList()

//@ stream.close.collect
.collect(Collectors.toList())

// ─── Statements and members ────────────────────────────────────────────────────────────────────────────────────────────

//@ statement.declare
⦃type⦄ ⦃name⦄ = ⦃expr⦄;

//@ statement.expr
⦃expr⦄;

//@ statement.return
return ⦃expr⦄;

//@ member.method
public ⦃type⦄ ⦃name⦄(⦃params⦄) {
⦃body⦄
}

//@ member.param
⦃type⦄ ⦃name⦄

// ─── Injection: how a class takes a dependency it does not have yet ────────────────────────────────────────────────────

//@ inject.final
private final ⦃type⦄ ⦃name⦄;

//@ inject.annotated
@⦃annotation⦄
private ⦃type⦄ ⦃name⦄;

//@ inject.constructor.param
⦃type⦄ ⦃name⦄

//@ inject.constructor.assign
this.⦃name⦄ = ⦃name⦄;

// ─── Sorting ───────────────────────────────────────────────────────────────────────────────────────────────────────────

//@ sort.comparator.first
Comparator.comparing⦃kind⦄(⦃ref⦄)

//@ sort.comparator.next
.thenComparing⦃kind⦄(⦃ref⦄)

//@ sort.comparator.reversed
.reversed()

//@ sort.in_place
⦃list⦄.sort(⦃comparator⦄);

//@ sort.stream
⦃list⦄.stream().sorted(⦃comparator⦄)⦃close⦄

//@ sort.call
⦃helper⦄(⦃list⦄, ⦃comparator⦄)

//@ sort.helper.merge words: merge mergesort fusione name=mergeSort
private static <T> List<T> mergeSort(List<T> items, Comparator<? super T> order) {
    if (items.size() <= 1) {
        return new ArrayList<>(items);
    }
    int mid = items.size() / 2;
    List<T> left = mergeSort(items.subList(0, mid), order);
    List<T> right = mergeSort(items.subList(mid, items.size()), order);
    List<T> merged = new ArrayList<>(items.size());
    int i = 0;
    int j = 0;
    while (i < left.size() && j < right.size()) {
        merged.add(order.compare(left.get(i), right.get(j)) <= 0 ? left.get(i++) : right.get(j++));
    }
    while (i < left.size()) {
        merged.add(left.get(i++));
    }
    while (j < right.size()) {
        merged.add(right.get(j++));
    }
    return merged;
}

//@ sort.helper.quick words: quick quicksort rapido name=quickSort
private static <T> List<T> quickSort(List<T> items, Comparator<? super T> order) {
    if (items.size() <= 1) {
        return new ArrayList<>(items);
    }
    T pivot = items.get(items.size() / 2);
    List<T> less = new ArrayList<>();
    List<T> equal = new ArrayList<>();
    List<T> greater = new ArrayList<>();
    for (T item : items) {
        int c = order.compare(item, pivot);
        if (c < 0) {
            less.add(item);
        } else if (c > 0) {
            greater.add(item);
        } else {
            equal.add(item);
        }
    }
    List<T> sorted = new ArrayList<>(quickSort(less, order));
    sorted.addAll(equal);
    sorted.addAll(quickSort(greater, order));
    return sorted;
}

//@ sort.helper.insertion words: insertion insertionsort inserimento name=insertionSort
private static <T> List<T> insertionSort(List<T> items, Comparator<? super T> order) {
    List<T> sorted = new ArrayList<>(items);
    for (int i = 1; i < sorted.size(); i++) {
        T current = sorted.get(i);
        int j = i - 1;
        while (j >= 0 && order.compare(sorted.get(j), current) > 0) {
            sorted.set(j + 1, sorted.get(j));
            j--;
        }
        sorted.set(j + 1, current);
    }
    return sorted;
}

//@ sort.helper.bubble words: bubble bubblesort bolle name=bubbleSort
private static <T> List<T> bubbleSort(List<T> items, Comparator<? super T> order) {
    List<T> sorted = new ArrayList<>(items);
    for (int end = sorted.size() - 1; end > 0; end--) {
        boolean swapped = false;
        for (int i = 0; i < end; i++) {
            if (order.compare(sorted.get(i), sorted.get(i + 1)) > 0) {
                T t = sorted.get(i);
                sorted.set(i, sorted.get(i + 1));
                sorted.set(i + 1, t);
                swapped = true;
            }
        }
        if (!swapped) {
            break;
        }
    }
    return sorted;
}

// ─── Spring Data: query methods in a repository ────────────────────────────────────────────────────────────────────────
// `keyword` is the operator's part of the method name, `params` how many parameters it takes.

//@ jpa.op.is keyword= params=1
⦃path⦄ = :⦃p⦄

//@ jpa.op.not keyword=Not params=1
⦃path⦄ <> :⦃p⦄

//@ jpa.op.containing words: contiene contengono containing contains like keyword=Containing params=1
⦃path⦄ like concat('%', :⦃p⦄, '%')

//@ jpa.op.starting words: inizia iniziano starts startswith keyword=StartingWith params=1
⦃path⦄ like concat(:⦃p⦄, '%')

//@ jpa.op.ending words: finisce finiscono ends keyword=EndingWith params=1
⦃path⦄ like concat('%', :⦃p⦄)

//@ jpa.op.greater words: maggiore maggiori sopra oltre più piu greater above more over keyword=GreaterThan params=1
⦃path⦄ > :⦃p⦄

//@ jpa.op.less words: minore minori sotto meno less below under fewer keyword=LessThan params=1
⦃path⦄ < :⦃p⦄

//@ jpa.op.after words: dopo after keyword=After params=1
⦃path⦄ > :⦃p⦄

//@ jpa.op.before words: prima before keyword=Before params=1
⦃path⦄ < :⦃p⦄

//@ jpa.op.between words: tra fra between keyword=Between params=2
⦃path⦄ between :⦃p⦄ and :⦃p2⦄

//@ jpa.op.null words: nullo nulli null vuoto keyword=IsNull params=0
⦃path⦄ is null

//@ jpa.op.notnull keyword=IsNotNull params=0
⦃path⦄ is not null

//@ jpa.op.true keyword=True params=0
⦃path⦄ = true

//@ jpa.op.false keyword=False params=0
⦃path⦄ = false

//@ jpa.op.notempty keyword=IsNotEmpty params=0
⦃path⦄ is not empty

//@ jpa.op.empty keyword=IsEmpty params=0
⦃path⦄ is empty

// How many related rows: no derived name says it, so the method carries its `@Query`.
//@ jpa.op.sizegreater keyword=SizeGreaterThan params=1
size(⦃path⦄) > :⦃p⦄

//@ jpa.op.sizeless keyword=SizeLessThan params=1
size(⦃path⦄) < :⦃p⦄

//@ jpa.signature
⦃type⦄ ⦃name⦄(⦃params⦄);

//@ jpa.param
⦃type⦄ ⦃name⦄

//@ jpa.param.named
@Param("⦃name⦄") ⦃type⦄ ⦃name⦄

//@ jpa.query
@Query("⦃query⦄")
⦃signature⦄

// ─── Objects: made, and their fields set ───────────────────────────────────────────────────────────────────────────────
// `words:` here are the verbs that ask for it.

//@ object.create words: crea crealo creala nuovo nuova istanzia costruisci create new build instantiate
⦃type⦄.builder()⦃setters⦄.build()

//@ object.new
new ⦃type⦄()

//@ object.set words: imposta impostalo impostala setta assegna set assign
⦃var⦄.⦃setter⦄(⦃value⦄);

// ─── Streams on a list in scope ────────────────────────────────────────────────────────────────────────────────────────
// `⦃item⦄` is the lambda's variable, `⦃ref⦄` the accessor (`Message::getSender`), `⦃get⦄` the same read on the item.

//@ stream.filter words: filtra filtrali filtrale filter where seleziona selezionali
⦃list⦄.stream().filter(⦃item⦄ -> ⦃cond⦄)⦃close⦄

//@ stream.group words: raggruppa raggruppali raggruppale group groupby
⦃list⦄.stream().collect(Collectors.groupingBy(⦃ref⦄))

//@ stream.countby words: conteggia conteggio countby
⦃list⦄.stream().collect(Collectors.groupingBy(⦃ref⦄, Collectors.counting()))

//@ stream.index words: indicizza indicizzali index indexby
⦃list⦄.stream().collect(Collectors.toMap(⦃ref⦄, Function.identity(), (a, b) -> a))

//@ stream.sum words: somma sommali sum totale total
⦃list⦄.stream().mapTo⦃kind⦄(⦃ref⦄).sum()

//@ stream.sum.decimal
⦃list⦄.stream().map(⦃ref⦄).reduce(BigDecimal.ZERO, BigDecimal::add)

//@ stream.average words: media average avg
⦃list⦄.stream().mapTo⦃kind⦄(⦃ref⦄).average().orElse(0)

//@ stream.first words: primo prima first
⦃list⦄.stream()⦃filter⦄.findFirst()

//@ stream.max words: massimo maggiore ultimo recente max latest
⦃list⦄.stream().max(⦃comparator⦄)

//@ stream.min words: minimo minore meno min earliest
⦃list⦄.stream().min(⦃comparator⦄)

//@ stream.distinct words: distinti distinte unici uniche distinct unique dedup
⦃list⦄.stream().collect(Collectors.toMap(⦃ref⦄, Function.identity(), (a, b) -> a, LinkedHashMap::new)).values()

//@ stream.top words: primi prime top
⦃list⦄.stream()⦃sorted⦄.limit(⦃n⦄)⦃close⦄

//@ stream.sorted
.sorted(⦃comparator⦄)

//@ stream.where
.filter(⦃item⦄ -> ⦃cond⦄)

//@ cond.equals
⦃get⦄ == ⦃value⦄

//@ cond.equals.object
⦃value⦄.equals(⦃get⦄)

//@ cond.flag
⦃get⦄

//@ cond.not
!⦃cond⦄

//@ cond.not.equals
⦃get⦄ != ⦃value⦄

//@ cond.after
⦃get⦄.isAfter(⦃value⦄)

//@ cond.and
 && 

// ─── A whole request on a list: filtered, sorted, cut, summed — one pipeline (`constructs/pipeline`) ─────────────────────
//@ pipeline.stream
⦃list⦄.stream()

//@ pipeline.filter
.filter(⦃item⦄ -> ⦃cond⦄)

//@ pipeline.limit
.limit(⦃n⦄)

//@ pipeline.distinct
.distinct()

//@ pipeline.first
.findFirst()

//@ pipeline.count
.count()

//@ pipeline.any
.anyMatch(⦃item⦄ -> ⦃cond⦄)

//@ pipeline.sum
.mapTo⦃kind⦄(⦃ref⦄).sum()

//@ pipeline.sum.decimal
.map(⦃ref⦄).reduce(BigDecimal.ZERO, BigDecimal::add)

//@ pipeline.average
.mapTo⦃kind⦄(⦃ref⦄).average().orElse(0)

//@ pipeline.max
.map(⦃ref⦄).max(Comparator.naturalOrder())

//@ pipeline.min
.map(⦃ref⦄).min(Comparator.naturalOrder())

//@ pipeline.group
.collect(Collectors.groupingBy(⦃key⦄))

//@ pipeline.countby
.collect(Collectors.groupingBy(⦃key⦄, Collectors.counting()))

//@ pipeline.group.sum
.collect(Collectors.groupingBy(⦃key⦄, Collectors.summing⦃kind⦄(⦃ref⦄)))

//@ pipeline.group.sum.decimal
.collect(Collectors.groupingBy(⦃key⦄, Collectors.reducing(BigDecimal.ZERO, ⦃ref⦄, BigDecimal::add)))

//@ pipeline.group.average
.collect(Collectors.groupingBy(⦃key⦄, Collectors.averagingDouble(⦃ref⦄)))

//@ pipeline.map
.map(⦃ref⦄)

//@ pipeline.flatmap
.flatMap(⦃item⦄ -> ⦃get⦄.stream())

//@ pipeline.order.size
Comparator.comparingInt((⦃type⦄ ⦃item⦄) -> ⦃get⦄.size())

//@ pipeline.reversed
.reversed()

//@ cond.or
 || 

//@ cond.group
(⦃cond⦄)

//@ cond.compare
⦃get⦄ ⦃op⦄ ⦃value⦄

//@ cond.compare.decimal
⦃get⦄.compareTo(new BigDecimal("⦃value⦄")) ⦃op⦄ 0

//@ cond.text.equals
"⦃value⦄".equalsIgnoreCase(⦃get⦄)

//@ cond.text.contains
⦃get⦄ != null && ⦃get⦄.toLowerCase().contains("⦃value⦄")

//@ cond.text.starts
⦃get⦄ != null && ⦃get⦄.toLowerCase().startsWith("⦃value⦄")

//@ cond.text.ends
⦃get⦄ != null && ⦃get⦄.toLowerCase().endsWith("⦃value⦄")

//@ cond.null
⦃get⦄ == null

//@ cond.notnull
⦃get⦄ != null

//@ cond.empty
⦃get⦄.isEmpty()

//@ cond.size
⦃get⦄.size() ⦃op⦄ ⦃n⦄

//@ cond.any
⦃get⦄.stream().anyMatch(⦃inner⦄ -> ⦃cond⦄)

//@ cond.param
⦃name⦄.equals(⦃get⦄)

// A date between two bounds, as `LocalDate`s: `⦃d⦄` is the field read as a date.
//@ date.from
!⦃d⦄.isBefore(⦃from⦄)

//@ date.to
⦃d⦄.isBefore(⦃to⦄)

//@ date.parse
LocalDate.parse("⦃iso⦄")

//@ date.ago
LocalDate.now().minus⦃unit⦄(⦃n⦄)

//@ date.of.datetime
⦃get⦄.toLocalDate()

//@ date.plus
⦃base⦄.plus⦃unit⦄(⦃n⦄)

//@ date.minus
⦃base⦄.minus⦃unit⦄(⦃n⦄)

//@ date.start.day
LocalDate.now()

//@ date.start.week
LocalDate.now().with(DayOfWeek.MONDAY)

//@ date.start.month
LocalDate.now().withDayOfMonth(1)

//@ date.start.year
LocalDate.now().withDayOfYear(1)

//@ date.month
LocalDate.now().withDayOfYear(1).withMonth(⦃month⦄)

//@ date.key.month
YearMonth.from(⦃d⦄)

//@ date.key.year
⦃d⦄.getYear()

// ─── Absence: a value that may not be there ────────────────────────────────────────────────────────────────────────────

//@ absent.throw words: errore eccezione throw error exception fallisci
⦃expr⦄.orElseThrow(() -> new ⦃exception⦄(⦃message⦄))

//@ absent.throw.plain
⦃expr⦄.orElseThrow()

// ─── Throwing: `lancia eccezione stato non valido messaggio ordine chiuso` ─────────────────────────────────────────────

//@ flow.throw words: lancia lanciare lancio throw solleva sollevare raise butta
throw new ⦃exception⦄(⦃message⦄);

//@ flow.throw.plain
throw new ⦃exception⦄();

//@ guard.null words: nullo nulla null nulli
Objects.requireNonNull(⦃var⦄, "⦃var⦄");

// the project's own ways of the same guard, learned from its methods: a check method (`Assert.notNull`,
// `Preconditions.checkNotNull`), or an `if` that throws its exception
//@ guard.null.call check=notnull|nonnull
⦃check⦄(⦃var⦄, ⦃message⦄);

// A condition on an object in scope, said in words (`constructs/conditional`): `se l'ordine è evaso …`.
//@ flow.if
if (⦃cond⦄) {
⦃body⦄
}

//@ flow.if.else
if (⦃cond⦄) {
⦃body⦄
} else {
⦃other⦄
}

//@ flow.validate
if (!(⦃cond⦄)) {
    throw new ⦃exception⦄(⦃message⦄);
}

//@ guard.null.if
if (⦃var⦄ == null) {
    throw new ⦃exception⦄(⦃message⦄);
}

//@ guard.null.if.bare
if (⦃var⦄ == null) throw new ⦃exception⦄(⦃message⦄);

//@ guard.empty words: vuoto vuota vuoti vuote empty
if (⦃var⦄.isEmpty()) {
    throw new ⦃exception⦄(⦃message⦄);
}

//@ guard.blank
if (⦃var⦄ == null || ⦃var⦄.isBlank()) {
    throw new ⦃exception⦄(⦃message⦄);
}

// ─── Flow: pages, batches, retries ─────────────────────────────────────────────────────────────────────────────────────

//@ flow.pages words: pagine pagina pages
Pageable ⦃page⦄ = PageRequest.of(0, ⦃size⦄);
Page<⦃entity⦄> ⦃var⦄;
do {
    ⦃var⦄ = ⦃call⦄;
    for (⦃entity⦄ ⦃item⦄ : ⦃var⦄.getContent()) {
    }
    ⦃page⦄ = ⦃var⦄.nextPageable();
} while (⦃var⦄.hasNext());

//@ flow.batch words: blocchi blocco lotti lotto batch batches chunks chunk
for (int i = 0; i < ⦃list⦄.size(); i += ⦃size⦄) {
    List<⦃entity⦄> ⦃batch⦄ = ⦃list⦄.subList(i, Math.min(i + ⦃size⦄, ⦃list⦄.size()));
}

//@ flow.retry.call words: riprova ritenta retry
retry(() -> ⦃call⦄, ⦃times⦄)

//@ flow.retry.helper name=retry
private static <T> T retry(Supplier<T> action, int attempts) {
    RuntimeException last = null;
    for (int attempt = 1; attempt <= attempts; attempt++) {
        try {
            return action.get();
        } catch (RuntimeException e) {
            last = e;
            try {
                Thread.sleep(200L * (1L << (attempt - 1)));
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                throw e;
            }
        }
    }
    throw last;
}

// ─── Dates said in words: `ultimi 7 giorni`, `oggi` ────────────────────────────────────────────────────────────────────

//@ date.today words: oggi today
⦃type⦄.now()

//@ date.yesterday words: ieri yesterday
⦃type⦄.now().minusDays(1)

//@ date.days words: giorni giorno days day
⦃type⦄.now().minusDays(⦃n⦄)

//@ date.weeks words: settimane settimana weeks week
⦃type⦄.now().minusWeeks(⦃n⦄)

//@ date.months words: mesi mese months month
⦃type⦄.now().minusMonths(⦃n⦄)

//@ date.years words: anni anno years year
⦃type⦄.now().minusYears(⦃n⦄)

// ─── Members written between members: a field, a constant ──────────────────────────────────────────────────────────────

//@ member.field words: campo attributo proprietà proprieta field attribute property
private ⦃type⦄ ⦃name⦄;

//@ member.constant words: costante constant
private static final ⦃type⦄ ⦃name⦄ = ⦃value⦄;

// ─── Standard algorithms ───────────────────────────────────────────────────────────────────────────────────────────────
// `crea metodo fibonacci`, `scrivi un metodo che calcola il fattoriale`, `metodo per verificare se un numero è primo`.
// `words:` names the algorithm (any one of them); `with=` lists word groups that must all be said too (`|` between the
// ways of saying one, `,` between groups), `also=` words that may be said around it. Written as a member of the class.

//@ std.algo.fibonacci words: fibonacci fibo also=numero,n,esimo,ennesimo,nth,serie,successione,sequenza,sequence,number say=Fibonacci
public static long fibonacci(int n) {
    if (n < 0) {
        throw new IllegalArgumentException("n must be >= 0: " + n);
    }
    long previous = 0;
    long current = 1;
    for (int i = 0; i < n; i++) {
        long next = previous + current;
        previous = current;
        current = next;
    }
    return previous;
}

//@ std.algo.factorial words: fattoriale factorial also=numero,n,number say=fattoriale
public static long factorial(int n) {
    if (n < 0) {
        throw new IllegalArgumentException("n must be >= 0: " + n);
    }
    long result = 1;
    for (int i = 2; i <= n; i++) {
        result = Math.multiplyExact(result, i);
    }
    return result;
}

//@ std.algo.gcd words: mcd gcd divisore with=mcd|gcd|divisore also=massimo,comun,comune,greatest,common,divisor,due,numeri,two,numbers say=massimo_comun_divisore
public static long gcd(long a, long b) {
    a = Math.abs(a);
    b = Math.abs(b);
    while (b != 0) {
        long rest = a % b;
        a = b;
        b = rest;
    }
    return a;
}

//@ std.algo.lcm words: mcm lcm multiplo with=mcm|lcm|multiplo also=minimo,comune,least,common,multiple,due,numeri,two,numbers say=minimo_comune_multiplo
public static long lcm(long a, long b) {
    if (a == 0 || b == 0) {
        return 0;
    }
    long x = Math.abs(a);
    long y = Math.abs(b);
    long gcd = x;
    for (long rest = y; rest != 0; ) {
        long t = gcd % rest;
        gcd = rest;
        rest = t;
    }
    return x / gcd * y;
}

//@ std.algo.prime words: primo prime isprime primalità primalita with=numero|number|primalità|primalita|isprime|se|is|verifica|controlla|check also=numero,number,se,è,un,is,a,verifica,verificare,controlla,controllare,check say=numero_primo
public static boolean isPrime(long n) {
    if (n < 2) {
        return false;
    }
    if (n % 2 == 0) {
        return n == 2;
    }
    for (long d = 3; d * d <= n; d += 2) {
        if (n % d == 0) {
            return false;
        }
    }
    return true;
}

//@ std.algo.binarysearch words: binaria binary dicotomica with=ricerca|search|cerca|trova|find also=ricerca,search,cerca,trova,find,array,vettore,ordinato,sorted,in,un,elemento,element say=ricerca_binaria
public static int binarySearch(int[] sorted, int wanted) {
    int low = 0;
    int high = sorted.length - 1;
    while (low <= high) {
        int mid = (low + high) >>> 1;
        if (sorted[mid] < wanted) {
            low = mid + 1;
        } else if (sorted[mid] > wanted) {
            high = mid - 1;
        } else {
            return mid;
        }
    }
    return -1;
}

//@ std.algo.reverse words: inverti invertire rovescia rovesciare reverse with=stringa|string|testo|text also=stringa,string,testo,text,una,a say=inversione_di_una_stringa
public static String reverse(String text) {
    return text == null ? null : new StringBuilder(text).reverse().toString();
}

//@ std.algo.palindrome words: palindromo palindroma palindrome also=stringa,string,parola,word,testo,text,se,è,una,is,a,verifica,controlla,check say=palindromo
public static boolean isPalindrome(String text) {
    if (text == null) {
        return false;
    }
    String letters = text.replaceAll("[^\\p{L}\\p{N}]", "").toLowerCase();
    return new StringBuilder(letters).reverse().toString().equals(letters);
}

//@ std.algo.power words: potenza power elevamento also=di,un,numero,number,elevato,base,esponente,exponent say=potenza_intera
public static long power(long base, int exponent) {
    if (exponent < 0) {
        throw new IllegalArgumentException("exponent must be >= 0: " + exponent);
    }
    long result = 1;
    long factor = base;
    for (int e = exponent; e > 0; e >>= 1) {
        if ((e & 1) == 1) {
            result = Math.multiplyExact(result, factor);
        }
        if (e > 1) {
            factor = Math.multiplyExact(factor, factor);
        }
    }
    return result;
}

//@ std.algo.leapyear words: bisestile leap with=anno|year|bisestile|leap also=anno,year,se,è,un,is,a,verifica,controlla,check say=anno_bisestile
public static boolean isLeapYear(int year) {
    return (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
}

//@ std.algo.digitsum words: cifre digits with=somma|sum|sommare also=somma,sum,sommare,delle,di,un,numero,number,the,of say=somma_delle_cifre
public static int digitSum(long n) {
    int sum = 0;
    for (long rest = Math.abs(n); rest > 0; rest /= 10) {
        sum += (int) (rest % 10);
    }
    return sum;
}

//@ std.algo.maxarray words: massimo max maggiore with=array|vettore|elementi|numeri also=array,vettore,elementi,numeri,di,un,in,elemento,the,of,an,valore,value say=massimo_di_un_array
public static int max(int[] values) {
    if (values.length == 0) {
        throw new IllegalArgumentException("no values");
    }
    int max = values[0];
    for (int v : values) {
        max = Math.max(max, v);
    }
    return max;
}

//@ std.algo.fizzbuzz words: fizzbuzz say=FizzBuzz
public static String fizzBuzz(int n) {
    if (n % 15 == 0) {
        return "FizzBuzz";
    }
    if (n % 3 == 0) {
        return "Fizz";
    }
    return n % 5 == 0 ? "Buzz" : String.valueOf(n);
}

// ─── Standard expressions ──────────────────────────────────────────────────────────────────────────────────────────────
// `nome classe corrente`, `data di oggi`, `uuid casuale`, `numero casuale tra 1 e 10`: what Java writes for them, at the
// caret. `⦃n1⦄` / `⦃n2⦄` are the numbers the command says, else `n1=` / `n2=`.

//@ std.expr.classname words: classe class with=nome|name also=corrente,attuale,questa,this,current,della,del,di,the,of,semplice,simple say=nome_della_classe_corrente
getClass().getSimpleName()

//@ std.expr.classfullname words: classe class with=nome|name,completo|qualificato|full|qualified also=corrente,attuale,questa,this,current,della,del,di,the,of say=nome_completo_della_classe
getClass().getName()

//@ std.expr.methodname words: metodo method with=nome|name,corrente|attuale|questo|current|this also=corrente,attuale,questo,current,this,del,di,the,of say=nome_del_metodo_corrente
new Object() {}.getClass().getEnclosingMethod().getName()

//@ std.expr.today words: oggi today also=data,date,di,del,giorno,day,the,of,corrente,attuale,current say=data_di_oggi imports=java.time.LocalDate
LocalDate.now()

//@ std.expr.now words: adesso ora now orario also=data,date,ora,time,e,and,corrente,attuale,current,di,the say=data_e_ora_correnti imports=java.time.LocalDateTime
LocalDateTime.now()

//@ std.expr.timestamp words: timestamp millisecondi millis epoch also=corrente,attuale,current,in,di,the,unix,ora,now,tempo,time say=timestamp_in_millisecondi
System.currentTimeMillis()

//@ std.expr.nanotime words: nanosecondi nanos nanotime also=corrente,attuale,current,in,di,the,tempo,time say=tempo_in_nanosecondi
System.nanoTime()

//@ std.expr.uuid words: uuid guid also=casuale,random,nuovo,new,un,a,genera,generate,univoco,unique,identificativo,id say=UUID_casuale imports=java.util.UUID
UUID.randomUUID().toString()

//@ std.expr.random words: casuale random caso with=numero|number|intero|int also=numero,number,intero,int,tra,between,e,and,da,from,a,to,un,al say=numero_casuale_nell_intervallo n1=0 n2=100 imports=java.util.concurrent.ThreadLocalRandom
ThreadLocalRandom.current().nextInt(⦃n1⦄, ⦃n2⦄ + 1)

//@ std.expr.thread words: thread with=nome|name|corrente|current also=nome,name,corrente,attuale,current,del,di,the,of say=nome_del_thread_corrente
Thread.currentThread().getName()

//@ std.expr.workdir words: directory cartella dir with=corrente|attuale|lavoro|working|current also=corrente,attuale,di,lavoro,working,current,the say=cartella_di_lavoro
System.getProperty("user.dir")

//@ std.expr.homedir words: home with=directory|cartella|dir|utente|user also=directory,cartella,dir,utente,user,dell,della,the,di say=cartella_home_dell_utente
System.getProperty("user.home")

//@ std.expr.newline words: separatore separator acapo newline also=di,riga,line,the,sistema,system say=separatore_di_riga
System.lineSeparator()

//@ std.expr.username words: utente user with=nome|name also=nome,name,dell,del,di,the,of,corrente,current,sistema,system say=nome_dell_utente
System.getProperty("user.name")
