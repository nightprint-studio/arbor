<script lang="ts">
  /** Short command — questions about the project, its libraries, its recordings and its history. */
</script>

<span class="eyebrow">Short command</span>
<h1>Short commands: questions about the project</h1>

<p class="doc-lead">
  A command can ask about the project rather than write code: <code>⌕</code> in the field, and <kbd>↵</kbd> searches. The results stay
  under it, <kbd>↑</kbd> <kbd>↓</kbd> pick, <kbd>↵</kbd> opens where it is declared, and <kbd>Ctrl</kbd>+<kbd>C</kbd> copies them as a list.
  While the question is typed the field suggests what can follow and counts the results (see <a href="#commands">Short commands</a>).
</p>

<h2>What a name is</h2>
<p>
  <code>cos'è MessageService</code> (what it is, where, its fields and methods, how often the project calls it, who extends it),
  <code>cos'è bozza</code> (the constants a word is), <code>statistiche</code> (the project in three lines): the answer shows under the
  field as you type. A name it does not know gets its closest guess.
</p>

<h2>What the project has: count it, list it, group it</h2>
<p>
  One reading for every question about the project's structure. A question says <em>what</em> — classes, interfaces, enums, records,
  annotation types (<code>tipi</code> for all of them), methods, constructors, fields, constants, endpoints, beans, files, folders,
  packages, and the types by their role: <code>service</code>, <code>controller</code>, <code>repository</code>, <code>dao</code>,
  <code>mapper</code>, <code>entità</code>, <code>dto</code>, <code>eccezioni</code>, test classes — <em>what to do</em> — count it
  (<code>conta</code>, <code>quanti</code>, <code>how many</code>), list it (<code>elenca</code>, <code>quali</code>, <code>mostrami</code>,
  or nothing), the first or last few (<code>i primi 10</code>, <code>top 5</code>), grouped (<code>per package</code>, <code>per
  cartella</code>, <code>per modulo</code>, <code>per tipo</code>, <code>per estensione</code>, <code>per classe</code>, <code>per
  annotazione</code>), in an order (<code>i più lunghi</code>, <code>i più grandi</code>, <code>con più metodi</code>, <code>in ordine
  alfabetico</code>, <code>modificati di recente</code>) — and filters, as many as needed:
</p>
<ul>
  <li><strong>where</strong>: <code>nella cartella docs</code>, <code>nel package service</code>, <code>nel modulo core</code>,
    <code>nel file OrderService.java</code>, <code>in webapp</code> (a package or a folder of that name), <code>di OrderService</code> /
    <code>della classe X</code> / <code>ha X</code> (members of a class), <code>nei service</code> (members of the classes playing a role),
    <code>questa classe</code>, <code>questo file</code>, <code>questa cartella</code>, <code>questo package</code> (where the caret is); <code>questo progetto</code> is the whole project;</li>
  <li><strong>annotations</strong>: <code>con @Transactional</code>, <code>annotati con Entity</code>, <code>senza @PreAuthorize</code>;</li>
  <li><strong>names</strong>: <code>che iniziano con Abstract</code>, <code>che finiscono con Impl</code>, <code>che contengono Order</code>,
    <code>con Order nel nome</code>, <code>di nome pom.xml</code>, or a pattern: <code>*Impl</code>, <code>Abstract*</code>;</li>
  <li><strong>supertypes</strong>: <code>che estendono BaseService</code>, <code>che implementano Notifier</code>, <code>sottoclassi di
    X</code>, <code>implementazioni di X</code>, <code>che non estendono X</code>;</li>
  <li><strong>modifiers</strong>: <code>pubblici</code>, <code>privati</code>, <code>protetti</code>, <code>package private</code>,
    <code>statici</code>, <code>astratti</code>, <code>final</code>, <code>default</code> — and <code>non</code> before any;</li>
  <li><strong>what it has or lacks</strong>: <code>senza javadoc</code> / <code>documentati</code>, <code>senza costanti</code>,
    <code>senza metodi</code>, <code>senza campi</code>, <code>senza parametri</code>, <code>senza test</code> / <code>non testati</code>
    (concrete classes with no test class named after them), <code>senza implementazioni</code>, <code>vuoti</code> (an enum with no
    constants, a method whose body holds nothing, a folder with nothing in it);</li>
  <li><strong>types</strong>: <code>di tipo Date</code> (a field's), <code>che restituiscono List</code>, <code>che prendono String</code>,
    <code>con parametro idCliente</code>, <code>con un parametro di tipo Long</code>;</li>
  <li><strong>sizes</strong>: <code>con più di 5 parametri</code>, <code>con almeno 20 metodi</code>, <code>più lunghi di 80 righe</code>,
    <code>tra 10 e 20 metodi</code>, <code>più grandi di 100 kb</code>, <code>con più di 50 file</code> (a folder);</li>
  <li><strong>files and endpoints</strong>: <code>.jsp</code>, <code>file java</code>, <code>file di tipo xml</code>; <code>endpoint POST
    su /ordini</code>, <code>endpoint che iniziano con /api</code>;</li>
  <li><strong>sources</strong>: the tests are left out of the code unless asked — <code>classi di test</code>, <code>inclusi i
    test</code>; files count, test or not.</li>
</ul>
<p>
  For example: <code>contami la lista di interfacce</code>, <code>conta i file nella cartella docs</code>, <code>quante interfacce nel
  package service</code>, <code>elenca gli enum senza costanti</code>, <code>conta i file .jsp in webapp</code>, <code>classi che estendono
  BaseService nel modulo core</code>, <code>metodi pubblici senza javadoc</code>, <code>le 5 classi con più metodi</code>, <code>classi per
  package</code>, <code>how many interfaces are there</code>, <code>untested services</code>. Typos and shorthand are read, in the
  verbs too (<code>qnte intefacce nel pkg service</code>, <code>elneca i controller</code>) — never a real word read as a verb
  misspelt; a name of the project said with a typo is read as the nearest one, and the answer says so. A word the reading does not
  understand is never dropped: the sentence is then read as code, or as another question, and when nothing reads it the silence names
  the words it could not read (<code>conta le interfacce colorate</code> → <em>non so leggere «colorate»</em>).
</p>
<p>
  While it is typed the field shows what it understood and, once the project is read, how many it finds; <kbd>↵</kbd> lists them, each
  opening where it is declared. A grouping answers in the field: one line per group, the largest first.
</p>

<h2>Endpoints</h2>
<p>
  Every framework's — Spring, JAX-RS, servlets, Struts — with the filters above: <code>trovami gli endpoint con parametro
  idCliente</code>, <code>endpoint con parametro di tipo Long</code>, <code>endpoint con annotation @PreAuthorize</code> (on the handler,
  its parameters or its class), <code>endpoint POST su /ordini</code>, <code>endpoint senza @PreAuthorize</code>, <code>endpoint POST senza
  @Valid</code>, <code>endpoint per controller</code>. And the endpoints that reach a class or a method through what they are given
  (fields, constructor parameters): <code>quali endpoint arrivano a OrderRepository.delete</code>.
</p>

<h2>Forms</h2>
<p>
  Struts <code>&lt;form-bean&gt;</code>s (and their <code>&lt;form-property&gt;</code>s), <code>ActionForm</code> classes, JSP forms:
  <code>trovami i form con parametro codiceFiscale</code>, <code>form di tipo OrdineForm</code>, <code>form con campo data di tipo
  Date</code>. JSP forms have no types, so a question with a type leaves them out.
</p>

<h2>TODOs</h2>
<p>
  <code>file con più todo</code>: the Java files by how many <code>TODO</code> and <code>FIXME</code> they hold. Where a name is used and
  who calls it: <a href="#commands-actions">Actions and refactorings</a>.
</p>

<h2>Getters and setters a class lacks</h2>
<p>
  <code>quali getter mancano nella classe?</code>, <code>campi senza setter</code>, <code>getter e setter mancanti</code>, <code>which
  accessors are missing</code>: the fields of the class at the caret without them, read from the file as it is — Lombok counted
  (<code>@Data</code>, <code>@Value</code>, <code>@Getter</code> / <code>@Setter</code> on the class or the field), a boolean's
  <code>isX()</code> counted, <code>static</code> fields left out, a <code>final</code> field never missing a setter, a record's accessors
  the language's. <kbd>↵</kbd> opens the generator.
</p>

<h2>Spring and JPA</h2>
<p>
  <code>dove viene iniettato OrderService</code>, <code>bean con scope prototype</code>, <code>relazioni eager</code> (a
  <code>@ManyToOne</code> left at its default counts), <code>query native che toccano ORDINI</code>.
</p>

<h2>Struts</h2>
<p>
  <code>quali jsp usano OrdineForm</code>, <code>campi del form ordineForm senza validazione</code> (no rule in
  <code>validation.xml</code>), <code>action senza forward</code>.
</p>

<h2>Beans and configuration of the in-house libraries</h2>
<p>
  The project's, and its own libraries' (the jars no framework or well-known vendor publishes): <code>trova i bean di tipo
  DataSource</code>, <code>bean delle librerie</code>, <code>conta i bean del progetto</code>, <code>property che contengono
  timeout</code> (set in <code>application*</code> files
  and library property files, read by <code>@Value</code>, bound by <code>@ConfigurationProperties</code>), <code>property delle
  librerie</code>.
</p>

<h2>Deprecated APIs in use</h2>
<p>
  <code>trova i metodi deprecati usati</code>, <code>api deprecate di commons-lang</code> — a deprecated class imported, a deprecated method
  called in a file that imports its class.
</p>

<h2>Bottlenecks from the profiler (colli di bottiglia)</h2>
<p>
  On the last recording: <code>quali sono i colli di bottiglia</code> (what stands out — a method taking a large share of the CPU, GC
  pauses, lock contention, time waiting on the network or files, one type dominating allocations — then the evidence),
  <code>chi consuma più CPU</code>, <code>chi consuma più RAM</code> (allocations, not the heap still held), <code>lock contesi</code>,
  <code>pause del GC</code>, <code>dove aspetta l’applicazione</code>, <code>cosa è peggiorato rispetto alla registrazione precedente</code>.
</p>

<h2>Git history</h2>
<p>
  <code>trova i commit dove è stato modificato calcolaTotale</code> opens the history of that method's own lines; a class or a file
  (<code>chi ha modificato OrderService</code>, <code>storia di pom.xml</code>) opens the file's. A method in several classes is asked as
  <code>Classe.metodo</code>. One author's and a period's: <code>commit di Mario su OrderService la settimana scorsa</code>,
  <code>chi ha modificato calcolaTotale negli ultimi 30 giorni</code>.
  <code>quando è stato aggiunto il campo codiceFiscale</code> lists the commits that added or removed the name — the oldest is where it
  came in. <code>perché questa riga è così</code> opens the history of the caret's line; <code>cosa è cambiato in questo file da
  ieri</code> its local history.
</p>

<h2>Comparing with another branch</h2>
<p>
  <code>confronta questo file con develop</code>, <code>differenze con il branch feature/ordini</code>, <code>cosa cambia rispetto a
  origin/main</code>, <code>confronta con il commit 3fa9c21</code>: the saved file against its version there, split or unified.
</p>
