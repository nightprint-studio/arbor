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

//@ jpa.op.greater words: maggiore maggiori sopra oltre greater above keyword=GreaterThan params=1
⦃path⦄ > :⦃p⦄

//@ jpa.op.less words: minore minori sotto less below keyword=LessThan params=1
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
