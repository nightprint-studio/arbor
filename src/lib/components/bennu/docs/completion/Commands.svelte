<script lang="ts">
  /** Completion — short commands typed in the line. */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
</script>

<span class="eyebrow">Completion</span>
<h1>Short commands</h1>

<p class="doc-lead">
  A few words typed where the caret is — <code>lista messaggi bozza a11</code>, <code>metodo che conta i messaggi per stato</code>,
  <code>apri vulnerabilità</code> — read into code, a query method or an IDE action. No model: a small Italian and English dictionary, the
  project's declarations and what is in scope.
</p>

<h2>Writing a command</h2>
<p>
  <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>K</kbd> in a Java file opens a field in the caret's line (also <em>Short command at caret…</em> in the
  palette). Each word takes the colour of how it was read: verb, service, field, value, variable, text, a word corrected, a word not
  understood. A pause in typing reads the command, and the code it comes to appears in ghost text on the lines below, in its real colours,
  faded, with how sure Bennu is at the end. While a word is half typed the last code stays, fainter, rather than blinking out. The field
  grows with the command up to the end of the line, then wraps onto more lines.
</p>
<dl class="meta-grid">
  <dt><kbd>Tab</kbd></dt>
  <dd>Writes the code as shown — with the imports it needs and, when the service is not a field of the class yet, the field too.</dd>
  <dt><kbd>↵</kbd></dt>
  <dd>Stops typing: the questions, the reason for a silence, or the code moved into the line. On an action, runs it.</dd>
  <dt><kbd>Esc</kbd></dt>
  <dd>From the ghost, back to the command as it was; from the command, closes it.</dd>
  <dt><kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>W</kbd></dt>
  <dd>What was understood and every reason the confidence is lower, each with what it cost. A click on the confidence does the same.</dd>
  <dt><kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Y</kbd></dt>
  <dd>The <em>Why</em> of the <em>Short commands</em> window on this command, where it is written: every candidate with its score and
    what each criterion added, the ones set aside, and <em>It was this one</em> to correct it.</dd>
  <dt><kbd>↑</kbd> <kbd>↓</kbd> <kbd>Tab</kbd> in the field</dt>
  <dd>While a word is being typed, the words that finish it show under the field — the values of the fields the command already named
    first (by their name, by the Italian word for them — <code>bozza</code> for <code>DRAFT</code> — and by the code an enum constant
    carries), then fields, services, variables, and verbs for the first word. The ones starting with what you typed come first, then
    the ones a letter off. With nothing typed yet, commands that fit where the caret is. <kbd>Tab</kbd> takes the one marked; <kbd>↵</kbd>
    takes it only once you moved onto it with <kbd>↑</kbd> <kbd>↓</kbd>, otherwise it runs the command; <kbd>Esc</kbd> hides them.</dd>
</dl>
<p>
  A command can also be written as a comment, as a step of what you are about to write: <code>// lista messaggi bozza e raggruppali per
  mittente</code>. With the caret on that line, <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>K</kbd> opens the field with the comment in it, and the
  code takes the comment's place.
</p>

<h2>What a command can say</h2>
<dl class="meta-grid">
  <dt>An expression</dt>
  <dd><code>lista messaggi bozza a11</code> → a call on the service at hand, its filter built with the values. The values need not name their
    field: <code>bozza</code> goes to the one field whose type has that constant. At the start of a line the result goes into a variable
    named after what it holds (<code>draftA11Messages</code>, or the name the project usually gives that type).</dd>
  <dt>One or many</dt>
  <dd><code>lista</code>, <code>elenca</code> and <code>tutte le …</code> (<code>tutte le comunicazioni in bozza</code>) ask for a collection: a
    method returning a list or a page wins over one returning a single value (an <code>Optional</code>). Without those verbs the noun's
    number decides — <code>comunicazione in bozza</code> is one result, <code>comunicazioni in bozza</code> several. A paged method (it takes a
    page, or its name or result says one, like <code>PagedResult&lt;T&gt;</code>) is chosen only when the command says
    <code>paginati</code>, or when it is the only one. The noun that says what is asked for is never read as a filter value.</dd>
  <dt>Values by their code</dt>
  <dd>An enum constant is found by its name and by what it carries: with <code>AMMINISTRATIVA("XXX")</code>, <code>lista comunicazioni
    xxx</code> filters on <code>AMMINISTRATIVA</code>. Codes of one character are not looked up.</dd>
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
  <dt>Several statements</dt>
  <dd><code>lista messaggi bozza e mappali in dto</code>, <code>… poi …</code>: each statement gets the previous one's result.</dd>
  <dt>A method</dt>
  <dd><code>metodo che conta i messaggi per stato</code> → a new method after the one the caret is in; a field named without a value
    becomes a parameter, and the name says what it does (<code>countMessagesByStatus</code>).</dd>
  <dt>Between members</dt>
  <dd>Outside a method a command still writes, where the caret is: a statement becomes a method (<code>lista messaggi bozza</code> →
    <code>public List&lt;Message&gt; findDraftMessages() &#123; … &#125;</code>); <code>campo MessageService</code> injects the dependency the
    way the class takes them; <code>campo lista messaggi</code>, <code>campo stringa note</code>, <code>campo data scadenza</code> write a
    field; <code>costante stato sospesa = S</code> → <code>private static final String STATO_SOSPESA = "S";</code>, the type from the
    value.</dd>
  <dt>Questions</dt>
  <dd><code>cos'è MessageService</code> (what it is, where, its fields and methods, how often the project calls it, who extends it),
    <code>cos'è bozza</code> (the constants a word is), <code>statistiche</code>, <code>quanti service ci sono</code>,
    <code>quanti metodi ha MessageService</code>: the answer shows under the field as you type. A name it does not know gets its closest
    guess.</dd>
  <dt>Questions about the IDE</dt>
  <dd><code>come rinomino un metodo?</code>, <code>dove vedo i problemi</code>, <code>help formattazione</code>: a command that asks (it ends
    with <code>?</code>, starts with <code>come</code>, <code>dove</code>, <code>perché</code>, or with <code>help</code> / <code>aiuto</code>) is
    answered from this manual and Arbor's: the three sections that answer best, each with the lines that say most, show under the field.
    <kbd>↵</kbd> moves onto them, <kbd>↑</kbd> <kbd>↓</kbd> pick one, <kbd>↵</kbd> opens its page; <kbd>Tab</kbd> opens the first. Italian
    words are looked for in English too.</dd>
  <dt>Teaching a word</dt>
  <dd><code>pratica è Fascicolo</code>, <code>sosp significa SOSPESA_TEMP</code>: on <kbd>↵</kbd> the word means that name in this project,
    in every command.</dd>
  <dt>A query method</dt>
  <dd>Inside a Spring Data repository: <code>messaggi per stato ordinati per data decrescente</code> →
    <code>findByStatusOrderByCreatedAtDesc(MessageStatus status)</code>. <code>conta</code>, <code>esistono</code>, <code>elimina</code>,
    <code>primi 10</code>, <code>paginati</code>, <code>contiene</code>, <code>tra</code>, <code>dopo</code>, <code>o</code> are understood;
    with <code>jpql</code> (or <code>con query</code>) the method carries its <code>@Query</code>.</dd>
  <dt>A service not at hand</dt>
  <dd>The field is added the way the class takes its dependencies: <code>private final</code> under Lombok's
    <code>@RequiredArgsConstructor</code>, <code>@Autowired</code> or <code>@Inject</code> like its other fields, or — with one constructor
    that stores each parameter in its field — a new parameter and its assignment there too. Several constructors, none, or one of
    another shape: the field is added and the reasons say the constructor is yours to change.</dd>
  <dt>Sorting</dt>
  <dd><code>ordina i messaggi per data decrescente</code> → <code>messages.sort(Comparator.comparing(Message::getCreatedAt).reversed())</code>,
    from the entity's accessors (a record's component, a getter, Lombok's); several keys (<code>per stato e data</code>) are tried in order.
    With an algorithm — <code>metodo di merge sort che ordina la lista di messaggi per id</code>; also quick, insertion and bubble sort —
    a generic helper (<code>mergeSort(List&lt;T&gt;, Comparator&lt;? super T&gt;)</code>) is written once in the class and called with the
    comparator; one the class already has is reused.</dd>
  <dt>Lists in scope</dt>
  <dd>On a list the command names (by its name, its elements' class, or with a pronoun: <code>filtrali</code>, <code>raggruppali</code>):
    <code>filtra messaggi priorità alta</code>, <code>raggruppa messaggi per mittente</code>, <code>conteggia messaggi per stato</code>,
    <code>indicizza messaggi per id</code>, <code>somma importo pagamenti</code>, <code>primo messaggio bozza</code>,
    <code>messaggio più recente</code>, <code>messaggi distinti per mittente</code>, <code>primi 10 messaggi per data decrescente</code> —
    written as streams, from the entity's accessors, with negations (<code>non bozza</code>) and dates (<code>ultimi 7 giorni</code>).</dd>
  <dt>Objects</dt>
  <dd><code>crea messaggio bozza mittente mario</code> → its builder when it has one, else <code>new</code> and a setter per value;
    <code>imposta stato inviato su messaggio</code> → the setters on the object in scope.</dd>
  <dt>A value that may be missing</dt>
  <dd><code>trova ordine codice abc o errore</code> → <code>.orElseThrow(…)</code>, with the project's own «not found» exception when it has
    one — or a call to the project's method that already does it (a <code>getOrder</code> beside <code>findOrder</code>, a helper
    whose body is that <code>orElseThrow</code>). Without <code>o errore</code>, a method that throws when the value is missing
    steps aside for one that leaves it to you. <code>controlla che id non sia nullo</code>,
    <code>verifica che messaggi non sia vuota</code> → the guard, written the way the project writes its own: its check method
    (<code>Assert.notNull</code>, its own <code>Check.notNull</code>) or an <code>if</code> that throws its exception, else
    <code>Objects.requireNonNull</code>.</dd>
  <dt>Pages, batches, retries</dt>
  <dd><code>per ogni pagina di messaggi bozza</code> → a loop over every page of the paged method; <code>messaggi a blocchi di 500</code> →
    a loop over sub-lists; <code>riprova 3 volte lista messaggi bozza</code> → the call retried with a growing wait, through a helper written
    once in the class.</dd>
  <dt>Dates in words</dt>
  <dd><code>oggi</code>, <code>ieri</code>, <code>ultimi 7 giorni</code>, <code>ultima settimana</code>, <code>ultimi 3 mesi</code>: in a filter, the
    date field where a range starts (<code>createdFrom</code>), or the only one.</dd>
  <dt>A generator</dt>
  <dd><code>genera builder</code>, <code>genera mapper dto</code>: a generator that only writes members into this class shows them in ghost text
    with its default options; one that creates files opens its dialog.</dd>
  <dt>An action</dt>
  <dd><code>apri vulnerabilità</code>, <code>apri lista cve</code>, <code>mostra problemi</code>, <code>apri documentazione ghost text</code>: any
    entry of the command palette and any page of this manual, by the words of its title, in Italian or English.</dd>
  <dt>An action with what it acts on</dt>
  <dd><code>rinomina in customerName</code> (the rename of the symbol at the caret, its new name already in the field),
    <code>vai alla riga 120</code>, <code>apri MessageService</code>, <code>vai a findByStatus</code>, <code>trova usi di findByStatus</code>,
    <code>dove si usa STATO_BOZZA</code>, <code>chi chiama list</code> (its call hierarchy), <code>esegui i test di MessageService</code>,
    <code>aggiungi parametro String note</code>, and the searches opened on what to look for: <code>cerca nel file orderService</code>,
    <code>cerca nei file TODO</code> (or <code>nel progetto</code>, <code>ovunque</code>), <code>ricerca strutturale $x$.findAll()</code>.</dd>
  <dt>An exception thrown</dt>
  <dd><code>lancia eccezione stato non valido messaggio ordine chiuso</code> → <code>throw new IllegalStateException("Ordine chiuso");</code>;
    the exception is the one its words name — the project's first (<code>throw OrderClosedException</code>), then the JDK's — and the words
    after <code>messaggio</code> are its message.</dd>
  <dt>Refactorings and generators in words</dt>
  <dd>
    <code>converti i field dell'interfaccia in getter</code> → the interface at the caret has its fields turned into abstract getters
    (<code>String nome;</code> → <code>String getNome();</code>); with <code>default</code> they become <code>default</code> getters returning
    what the field held. The same is <em>Convert the interface's fields to getters</em> in Alt+Enter.
    <code>genera entity da tabella ORDINI sul db</code> → the Database window's entity generator, on that table.
    <code>estrai interfaccia (chiamata OrderApi)</code>, <code>genera il repository</code>, <code>crea una proiezione</code>,
    <code>genera costruttore</code>, <code>crea getter e setter</code> → the refactoring or the generator, with its own dialog. The words
    can come in any order, in Italian or English, with a typo.
  </dd>
  <dt>A replacement</dt>
  <dd><code>sostituisci findAll con list</code> opens the structural replace with the query and the replacement written
    (<code>$r$.findAll($args...$)</code> → <code>$r$.list($args...$)</code>) and its preview: nothing changes until you apply it there.</dd>
</dl>

<p>
  Shorthands work as in a quick note: <code>x</code> is <em>per</em>, <code>nn</code> <em>non</em>, <code>cn</code> <em>con</em>,
  <code>k</code> <em>che</em>, <code>tt</code> <em>tutti</em>, <code>msg</code> <em>messaggio</em>. A command with no verb that starts with
  <code>tutti</code> / <code>tutte</code> is a <code>lista</code>.
</p>

<h2>Questions and silences</h2>
<p>
  What the words leave open is asked rather than guessed — a value that fits two fields, two variables of a type, two services — and every
  question of a command is asked at once: <kbd>↑</kbd> <kbd>↓</kbd> (or <kbd>Alt</kbd>+<kbd>1</kbd>…) choose, <kbd>←</kbd> <kbd>→</kbd> move
  between questions, and the ghost follows the choice. <em>Ricorda</em> under a question makes that answer the one used next time without
  asking; without it, the last answer is only offered first. <em>Short commands: forget the remembered answers</em> in the palette clears them.
</p>
<p>
  A command that cannot be written is not: the field ends with <code>⊘</code>, and <kbd>↵</kbd> says why — a word not understood, a value the
  field does not take — with the words that would work, a click away.
</p>

<Callout variant="warning" title="Deleting with nothing to narrow it">
  A delete whose filter has no value deletes everything. It is shown in red with a low confidence, and <kbd>Tab</kbd> does not take it:
  <kbd>Ctrl</kbd>+<kbd>↵</kbd> does, on purpose.
</Callout>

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

<h2>Your own templates and words</h2>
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
  list or a page; a word whose number Bennu guesses wrong is put right with a rule.
</p>
<p>
  The same files can be read and edited without opening them: <em>Short commands: words, rules and templates…</em> in the palette opens
  the <em>Short commands</em> window. Its sections are grouped by what you are doing, and <kbd>Alt</kbd> + <kbd>1</kbd> … <kbd>8</kbd>
  pick them in order. Every list has a filter (<kbd>Ctrl</kbd> + <kbd>F</kbd> or <kbd>/</kbd>, <kbd>Esc</kbd> clears it) that says how
  many rows it lets through. <kbd>F1</kbd>, or <em>How it works</em>, takes the tour; it also opens by itself the first time.
</p>
<p>
  <strong>Understand.</strong> <em>Why</em> takes one command apart, where it was typed: the answer on top, and folded under it how each
  word was read, every call it could have been, the ones set aside with the reason, and the weights in use. Pick a word to correct
  its reading — it is singular or plural, it means something, or it means nothing (ignored only where it names nothing: as a value, a
  field or a method word it still counts). On a candidate, <em>It was this one</em> is a correction the learned weights count;
  <em>Not this one…</em> asks why, and every reason is a rule: use it only when the command says a word
  (<code>OrderArchiveService solo con archiviate</code>), the same in your own words (<code>non ho chiesto le archiviate</code> is read
  like a command, and a word in it that names the call becomes that rule), a word's number, a word that means nothing, and — last,
  since it hides the call even when you ask for it — never use it for a word. The rule is shown before it is saved, to the project's
  rules or the profile's, and the command is explained again under it. <em>Inspect</em> is the debugger of one method: its
  declarations, slots, the ways the project writes it, its words and rules, and probe commands with what they give back now — each
  one a click away from <em>Why</em>.
</p>
<p>
  <strong>Teach.</strong> <em>Words</em> lists every word the commands know and where it comes from; <em>Rules</em> the sentences with
  what each line was read as; <em>Templates</em> the code by family — Bennu's read-only, yours editable, a <em>Customize</em> away from a
  copy — with a field to try a command, and <em>From your project</em>: the calls the project makes on a field with values as
  arguments (constants, texts, a builder of them), each with its slots, the values seen and the files, a click away from
  <em>Inspect</em> and <em>Try</em> (calls with variables as arguments are not templates); <em>Learned</em> the words corrections taught and the commands left without an answer.
</p>
<p>
  <strong>Tune.</strong> <em>Reasoning</em> sets how the calls a command could be are ranked, for the project or the profile: a quick
  profile (Cautious asks more, Bold guesses more), how close two answers must be to become a question, the least confidence an answer
  needs to be shown, and the weight of each criterion — Bennu's order by default. <em>Measure</em> makes commands from the project's
  own calls at the moment you press it, nothing stored, and shows how many come back right, asked, silent or wrong, with the tuning in
  use beside the one being edited. <em>Settings</em> holds the field's switches.
</p>

<h2>What makes it surer</h2>
<p>
  With <em>Learn from corrections</em> on (Settings › Completion › Learning), what you do with an answer counts: kept as it was, changed,
  or dismissed. The kinds of answer you keep come first next time; a value you change into another (<code>DRAFT</code> into
  <code>SENT</code>) teaches the project that the command's word means the other one. The commands that got no answer are listed in
  <em>What Bennu has learned</em>, under <em>Commands not understood</em>.
</p>
<p>
  Typing errors are corrected only when one word is clearly meant, and each correction costs confidence; codes with digits
  (<code>a12</code>) are never corrected, only suggested. Between methods that do the same thing, the one the project calls most — in this
  file first — is chosen, and the reasons say so. Streams are closed the way the project closes them (<code>.toList()</code> or
  <code>collect(Collectors.toList())</code>).
</p>
