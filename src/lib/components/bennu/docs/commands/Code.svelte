<script lang="ts">
  /** Short command — the code a command writes. */
</script>

<span class="eyebrow">Short command</span>
<h1>Short commands: code from words</h1>

<p class="doc-lead">
  What a short command writes at the caret: a call on a service with its filter, a stream on a list in scope, a new method, a query method
  in a repository, an object, a guard. How the field works: <a href="#commands">Short commands</a>.
</p>

<h2>An expression</h2>
<p>
  <code>lista messaggi bozza a11</code> → a call on the service at hand, its filter built with the values. The values need not name their
  field: <code>bozza</code> goes to the one field whose type has that constant. At the start of a line the result goes into a variable
  named after what it holds (<code>draftA11Messages</code>, or the name the project usually gives that type).
</p>

<h2>What the code around the caret says</h2>
<p>
  The place the command is typed at says what it wants. After <code>long n = </code>, <code>int total = </code> or a
  <code>return</code> in a method returning a number, <code>messaggi bozza</code> is a count; after <code>boolean any = </code> or inside
  an <code>if (</code> it is whether any exist; after <code>List&lt;Message&gt; drafts = </code> a search. A verb said still decides
  (<code>lista …</code> lists), and of two calls the one whose result fits the place comes first. An assignment begun at the caret
  (<code>this.total = </code>, nothing after it yet) is read with the class around it, fields and variables included.
</p>
<p>
  With no service named, the value says it: <code>elimina le bozze</code>, <code>conta le bozze</code> go to the service whose filter
  takes a <code>MessageStatus</code>. <code>esistono messaggi falliti</code> (or <code>ci sono …</code>) uses a method that says
  whether any exist, else the count: <code>messageService.count(…) &gt; 0</code>. <code>numero di messaggi falliti</code> is a count. Of
  two calls, the one that needs a value the command did not say (and would have to ask) steps aside for one that does not.
</p>
<p>
  A Spring Data repository brings the methods it inherits even though the project never declares them: <code>trova il messaggio con id
  5</code> → <code>messageRepository.findById(5L)</code>, <code>elimina il messaggio con id 3</code>, <code>esiste il messaggio con id
  7</code>, <code>salva il messaggio</code> (the one at hand), <code>conta i messaggi</code>. A number after a numeric field is written as
  its type takes it: <code>5L</code> for a <code>Long</code>, <code>BigDecimal.valueOf(12)</code>.
</p>

<h2>One or many</h2>
<p>
  <code>lista</code>, <code>elenca</code> and <code>tutte le …</code> (<code>tutte le comunicazioni in bozza</code>) ask for a collection: a
  method returning a list or a page wins over one returning a single value (an <code>Optional</code>). Without those verbs the noun's
  number decides — <code>comunicazione in bozza</code> is one result, <code>comunicazioni in bozza</code> several. A paged method (it takes a
  page, or its name or result says one, like <code>PagedResult&lt;T&gt;</code>) is chosen only when the command says
  <code>paginati</code>, or when it is the only one. The noun that says what is asked for is never read as a filter value.
</p>

<h2>Values and fields</h2>
<dl class="meta-grid">
  <dt>Values by their code</dt>
  <dd>An enum constant is found by its name and by what it carries: with <code>AMMINISTRATIVA("XXX")</code>, <code>lista comunicazioni
    xxx</code> filters on <code>AMMINISTRATIVA</code> — an enum of the project, or of a library jar (its codes are read from the jar's
    bytecode). Codes of one character are not looked up.</dd>
  <dt>Fields said roughly</dt>
  <dd>A field named with a synonym, a shorthand, the start of its name or one letter off is still that field: <code>tipo</code> for
    <code>tipologiaComunicazione</code>, <code>cod</code> for <code>codice</code>, <code>desc</code> for <code>descrizione</code>,
    <code>tipolgia</code> for <code>tipologia</code>. Only when one field fits: a word that fits two (<code>data</code> beside
    <code>dataCreazione</code> and <code>dataInvio</code>) is a question.</dd>
  <dt>Nested objects</dt>
  <dd>A filter field that has a builder of its own is looked into: <code>lista ordini pagati cliente città roma</code> →
    <code>.status(OrderStatus.PAID).customer(CustomerRef.builder().city("roma").build())</code>. A value goes to the first level when
    it fits there, inside the object when only a field of the object takes it, or when the object was just named
    (<code>cliente business</code>). Fitting two nested fields, it asks you to name the field.</dd>
  <dt>Fields without a value</dt>
  <dd><code>lista messaggi per stato</code> takes the variable in scope of that type — the one named like the field, or the only one; two of
    them are a question.</dd>
  <dt>Negation</dt>
  <dd><code>non in bozza</code>, <code>tranne le bozze</code>: written with the filter's own exclusion (<code>statusNot</code>), or as every other
    value when the filter takes several (<code>statusIn(List.of(…))</code>). A filter that can say neither is not worked around: Bennu says
    so and offers the values to name instead. A negated flag is <code>false</code>.</dd>
  <dt>Dates in words</dt>
  <dd><code>oggi</code>, <code>ieri</code>, <code>ultimi 7 giorni</code>, <code>ultima settimana</code>, <code>ultimi 3 mesi</code>: in a filter, the
    date field where a range starts (<code>createdFrom</code>), or the only one.</dd>
</dl>

<h2>Several statements</h2>
<p><code>lista messaggi bozza e mappali in dto</code>, <code>… poi …</code>: each statement gets the previous one's result.</p>

<h2>A new method</h2>
<p>
  <code>metodo che conta i messaggi per stato</code> → a new method after the one the caret is in; a field named without a value
  becomes a parameter, and the name says what it does (<code>countMessagesByStatus</code>).
</p>
<p>
  <code>metodo che trova i clienti attivi di una città ordinati per nome</code>, written between members: a whole request as a method.
  Its list is the class's repository (<code>clienteRepository.findAll()</code>) when it has one, else a parameter; a value said as
  «un/una» (<code>di una città</code>, <code>dato un cliente</code>) is a parameter too, compared with its field. A call the project
  already has for it (a derived query) is preferred to a stream. The name says the state, the subject and the parameters:
  <code>findAttivoClientiByCitta(String citta)</code>.
</p>

<h2>Between members: fields, constants, methods</h2>
<p>
  Outside a method a command still writes, where the caret is: a statement becomes a method (<code>lista messaggi bozza</code> →
  <code>public List&lt;Message&gt; findDraftMessages() &#123; … &#125;</code>); <code>campo MessageService</code> injects the dependency the
  way the class takes them; <code>campo lista messaggi</code>, <code>campo stringa note</code>, <code>campo data scadenza</code> write a
  field; <code>costante stato sospesa = S</code> → <code>private static final String STATO_SOSPESA = "S";</code>, the type from the value.
</p>

<h2>A whole request on a list</h2>
<p>
  <code>clienti attivi con più di 5 ordini ordinati per nome i primi 10</code>, <code>ordini evasi o annullati negli ultimi 30
  giorni</code>, <code>quanti ordini con importo maggiore di 100</code>, <code>somma importo degli ordini evasi</code>, <code>clienti che
  hanno speso più di 1000 euro</code>, <code>ordini evasi raggruppati per stato</code>: read as one sentence and written as one stream
  on the list in scope — filter, order, limit, then the list, the first one, a count, a sum, an average, a maximum or a grouping.
  <code>nome dei clienti attivi</code> takes one field (<code>.map</code>), <code>ordini dei clienti</code> the rows a collection holds
  (<code>.flatMap</code>); two fields at once are refused (Java has no tuple: a DTO and a mapping are the way).
  <code>i 5 clienti con più ordini</code> orders by how many a collection holds; <code>somma importo degli ordini per stato</code> is a
  total per group. A word typed with a capital is a value: <code>clienti di Milano</code>.
</p>
<p>
  Conditions are comparisons (<code>BigDecimal</code> through <code>compareTo</code>), states (a yes/no field, an enum constant), periods
  (<code>LocalDate</code> bounds), relations (<code>con più di 3 ordini</code> → <code>size()</code>), and what the rows did, looked for in
  the collection the verb names (<code>che hanno ordinato nell'ultimo mese</code> → <code>anyMatch</code> on its dates). When the words work
  on the list (<code>filtra</code>, <code>primi</code>, <code>raggruppa</code>, a pronoun) or say what no call can (an alternative, a relation),
  the stream is written first; otherwise the project's own call is asked first — <code>conta messaggi falliti</code> stays the service's
  count.
</p>

<h2>Lists in scope</h2>
<p>
  On a list the command names (by its name, its elements' class, or with a pronoun: <code>filtrali</code>, <code>raggruppali</code>):
  <code>filtra messaggi priorità alta</code>, <code>raggruppa messaggi per mittente</code>, <code>conteggia messaggi per stato</code>,
  <code>indicizza messaggi per id</code>, <code>somma importo pagamenti</code>, <code>primo messaggio bozza</code>,
  <code>messaggio più recente</code>, <code>messaggi distinti per mittente</code>, <code>primi 10 messaggi per data decrescente</code> —
  written as streams, from the entity's accessors, with negations (<code>non bozza</code>) and dates (<code>ultimi 7 giorni</code>).
</p>

<h2>Sorting</h2>
<p>
  <code>ordina i messaggi per data decrescente</code> → <code>messages.sort(Comparator.comparing(Message::getCreatedAt).reversed())</code>,
  from the entity's accessors (a record's component, a getter, Lombok's); several keys (<code>per stato e data</code>) are tried in order.
  With no list at hand, the words before the order make it: <code>lista messaggi bozza ordinati per data</code> (or <code>… e ordinali
  per data</code>) declares the call's list, then sorts it. With an algorithm — <code>metodo di merge sort che ordina la lista di messaggi per id</code>; also quick, insertion and bubble sort —
  a generic helper (<code>mergeSort(List&lt;T&gt;, Comparator&lt;? super T&gt;)</code>) is written once in the class and called with the
  comparator; one the class already has is reused.
</p>

<h2>A query method</h2>
<p>
  Inside a Spring Data repository: <code>messaggi per stato ordinati per data decrescente</code> →
  <code>findByStatusOrderByCreatedAtDesc(MessageStatus status)</code>. <code>conta</code>, <code>esistono</code>, <code>elimina</code>,
  <code>primi 10</code>, <code>paginati</code>, <code>contiene</code>, <code>tra</code>, <code>dopo</code>, <code>o</code> are understood;
  with <code>jpql</code> (or <code>con query</code>) the method carries its <code>@Query</code>. The last request made to the database can
  become one too: <a href="#commands-data">Data</a>.
</p>

<h2>A service not at hand</h2>
<p>
  The field is added the way the class takes its dependencies: <code>private final</code> under Lombok's
  <code>@RequiredArgsConstructor</code>, <code>@Autowired</code> or <code>@Inject</code> like its other fields, or — with one constructor
  that stores each parameter in its field — a new parameter and its assignment there too. Several constructors, none, or one of
  another shape: the field is added and the reasons say the constructor is yours to change.
</p>

<h2>Objects</h2>
<p>
  <code>crea messaggio bozza mittente mario</code> → its builder when it has one, else <code>new</code> and a setter per value;
  <code>imposta stato inviato su messaggio</code> → the setters on the object in scope.
</p>

<h2>A value that may be missing</h2>
<p>
  <code>trova ordine codice abc o errore</code> → <code>.orElseThrow(…)</code>, with the project's own «not found» exception when it has
  one — or a call to the project's method that already does it (a <code>getOrder</code> beside <code>findOrder</code>, a helper
  whose body is that <code>orElseThrow</code>). Without <code>o errore</code>, a method that throws when the value is missing
  steps aside for one that leaves it to you. <code>controlla che id non sia nullo</code>,
  <code>verifica che messaggi non sia vuota</code> → the guard, written the way the project writes its own: its check method
  (<code>Assert.notNull</code>, its own <code>Check.notNull</code>) or an <code>if</code> that throws its exception, else
  <code>Objects.requireNonNull</code>.
</p>

<h2>Pages, batches, retries</h2>
<p>
  <code>per ogni pagina di messaggi bozza</code> → a loop over every page of the paged method; <code>messaggi a blocchi di 500</code> →
  a loop over sub-lists; <code>riprova 3 volte lista messaggi bozza</code> → the call retried with a growing wait, through a helper written
  once in the class.
</p>

<h2>Standard algorithms as a method</h2>
<p>
  Asked by name, written as a member of the class: <code>crea metodo fibonacci</code>, <code>scrivi la funzione fattoriale</code>,
  <code>metodo per il massimo comun divisore</code> (and <code>mcm</code>), <code>metodo che verifica se un numero è primo</code>,
  <code>ricerca binaria</code>, <code>inverti una stringa</code>, <code>palindromo</code>, <code>potenza</code>,
  <code>anno bisestile</code>, <code>somma delle cifre</code>, <code>massimo di un array</code>, <code>fizzbuzz</code>; and the sorting
  algorithms with no list named — <code>crea metodo merge sort</code>, <code>quicksort</code>, <code>bubble sort</code>,
  <code>insertion sort</code> — as a generic <code>mergeSort(List&lt;T&gt;, Comparator&lt;? super T&gt;)</code>. With a list in scope or
  named, the sort is of that list (see Sorting). Each is an entry of the catalog (<code>std.algo.*</code>): one of your own in
  <code>templates.java</code> is asked the same way.
</p>

<h2>Java idioms at the caret</h2>
<p>
  <code>nome classe corrente</code> → <code>getClass().getSimpleName()</code>, <code>nome completo della classe</code>,
  <code>nome del metodo corrente</code>, <code>data di oggi</code> → <code>LocalDate.now()</code>, <code>data e ora correnti</code>,
  <code>timestamp corrente</code>, <code>uuid casuale</code>, <code>numero casuale tra 1 e 10</code>, <code>nome del thread corrente</code>,
  <code>cartella di lavoro</code>, <code>separatore di riga</code>, <code>nome dell'utente</code> — with the import they need. Entries
  <code>std.expr.*</code> of the catalog. A command that says more than the idiom (<code>nome dei clienti attivi</code>) is read as code
  of the project.
</p>

<h2>An exception thrown</h2>
<p>
  <code>lancia eccezione stato non valido messaggio ordine chiuso</code> → <code>throw new IllegalStateException("Ordine chiuso");</code>;
  the exception is the one its words name — the project's first (<code>throw OrderClosedException</code>), then the JDK's — and the words
  after <code>messaggio</code> are its message.
</p>

<h2>Written the way the project writes it</h2>
<p>
  Every call the project already makes on a service, a repository or a client — with constants, texts, flags or a filter's
  builder as arguments — is a template: a command that names its receiver and gives its values comes back written exactly
  that way, with the constants qualified as the project qualifies them. A method nobody calls yet is still reachable through
  its declaration, below the project's own ways. A type the project takes from a dependency jar — a filter and its builder, an
  enum — is known as well, once the index is built, and read again when the libraries are reloaded. When two ways fit equally,
  the question shows both; a way written in this file or its package weighs more.
</p>
<p>
  Everything else a command writes — a mapping, a sort and its algorithms, a query method, a new method, the field of a service
  to inject — comes from Bennu's own templates, the same way for every project.
</p>

<h2>What the project says beside the names</h2>
<p>
  A member is also found by the words the project says it with: a method's or a field's javadoc (<code>trova pratiche scadute</code> reaches
  the method documented «Restituisce le pratiche scadute»), an enum constant's label (<code>SOSPESA("Sospesa temporaneamente")</code>), a text
  constant's value, a column's name (<code>@Column(name = "COD_FISCALE")</code>), the labels in <code>messages*.properties</code>, and the names
  of the tests that call it (<code>dovrebbeTrovarePraticheSospese</code>).
</p>

<h2>Your own templates, words and rules</h2>
<p>
  Everything a command writes that the project does not already write its own way comes from Bennu's catalog of templates: Java text
  with <code>⦃name⦄</code> where Bennu fills in. Your own go in <code>.arbor/bennu/templates.java</code> in a project (shared with the team
  through the repository) or in the profile's; an entry with the id of one of Bennu's replaces it, a new one in a family adds an
  alternative — a sorting helper of your own, found by its words:
</p>
<pre><code>//@ sort.helper.heap words: heap heapsort name=heapSort
private static &lt;T&gt; List&lt;T&gt; heapSort(List&lt;T&gt; items, Comparator&lt;? super T&gt; order) &#123;
    …
&#125;</code></pre>
<p>
  Words of your own go in <code>.arbor/bennu/glossary.txt</code> (or the profile's), one per line: <code>prot = protocollo</code>,
  <code>sosp = sospesa, suspended</code>. A shorthand that stands for one word is that word in every command.
</p>
<p>
  Rules are sentences in <code>.arbor/bennu/rules.txt</code> (or the profile's): <code>pratica è Order</code> (a word means a name),
  <code>OrderArchiveService solo con archivio</code>, <code>per ordini usa OrderQueryService</code>,
  <code>per ordini non usare OrderArchiveService.search</code>, <code>ordine è singolare</code> and <code>ignora subito</code>. The
  number a thing is said in counts: <code>ordine</code> prefers a method that gives one result, <code>ordini</code> one that gives a
  list or a page; a word whose number Bennu guesses wrong is put right with a rule. All three are edited in the
  <a href="#commands">Short commands window</a>.
</p>
