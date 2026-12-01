<script lang="ts">
  /** Short command — IDE actions, refactorings, replacements, bulk edits, sequences and macros. */
</script>

<span class="eyebrow">Short command</span>
<h1>Short commands: actions and refactorings</h1>

<p class="doc-lead">
  A command can name what the IDE does rather than code to write: a palette entry, a refactoring with what it needs, a replacement across
  the project, a change to many declarations at once, several actions in a row. How the field works: <a href="#commands">Short commands</a>.
</p>

<h2>An action of the palette or a page of the manual</h2>
<p>
  <code>apri vulnerabilità</code>, <code>apri lista cve</code>, <code>mostra problemi</code>, <code>apri documentazione ghost text</code>: any
  entry of the command palette and any page of this manual, by the words of its title, in Italian or English.
  <code>genera builder</code>, <code>genera mapper dto</code>: a generator that only writes members into this class shows them in ghost text
  with its default options; one that creates files opens its dialog.
</p>

<h2>An action with what it acts on</h2>
<p>
  <code>rinomina in customerName</code> (the rename of the symbol at the caret, its new name already in the field),
  <code>vai alla riga 120</code>, <code>apri MessageService</code>, <code>vai a findByStatus</code>, <code>trova usi di findByStatus</code>,
  <code>dove si usa STATO_BOZZA</code>, <code>chi chiama list</code> (its call hierarchy), <code>trova le implementazioni di
  OrderService</code>, <code>chi implementa Repository</code>, <code>esegui i test di MessageService</code>, and the searches opened on what
  to look for: <code>cerca nel file orderService</code>, <code>cerca nei file TODO</code> (or <code>nel progetto</code>,
  <code>ovunque</code>), <code>ricerca strutturale $x$.findAll()</code>.
</p>
<p>
  <code>rinomina OrderService in OrdineService</code> goes to it and opens the rename with the new name (<code>rinomina in …</code>
  renames what is under the caret); <code>aggiungi parametro boolean urgente con default false</code> opens <em>Add parameter</em> filled
  in, the default being what the callers pass.
</p>

<h2>Refactorings and generators in words</h2>
<p>
  <code>converti i field dell'interfaccia in getter</code> → the interface at the caret has its fields turned into abstract getters
  (<code>String nome;</code> → <code>String getNome();</code>); with <code>default</code> they become <code>default</code> getters returning
  what the field held. The same is <em>Convert the interface's fields to getters</em> in Alt+Enter.
  <code>genera entity da tabella ORDINI sul db</code> → the Database window's entity generator, on that table.
  <code>estrai interfaccia (chiamata OrderApi)</code>, <code>genera il repository</code>, <code>crea una proiezione</code>,
  <code>genera costruttore</code>, <code>crea getter e setter</code> → the refactoring or the generator, with its own dialog. The words
  can come in any order, in Italian or English, with a typo.
</p>

<h2>Extract, inline and move at the caret</h2>
<p>
  <code>estrai le righe 40-60 in un metodo calcolaSconto</code> selects the lines, extracts them and renames the new method;
  <code>estrai variabile totale</code>, <code>estrai costante MAX_RIGHE</code>, <code>estrai campo</code> work on the selection.
  <code>incorpora la variabile</code> / <code>inline method</code> on what is at the caret. <code>sposta il metodo calcola in
  PrezzoService</code> goes to <code>calcola</code> and moves it there (a class the project has but the list does not opens the target
  picker); <code>porta su il metodo</code> pulls it into the superclass, <code>push down</code> into the subclasses,
  <code>sposta la classe nel suo file</code> gives a nested class its own file. A refactoring that does not apply says why.
</p>

<h2>A replacement across the project</h2>
<p>
  <code>sostituisci findAll con list</code> opens the structural replace with the query and the replacement written
  (<code>$r$.findAll($args...$)</code> → <code>$r$.list($args...$)</code>) and its preview: nothing changes until you apply it there.
  <code>rimuovi tutti i System.out.println</code>, <code>elimina le chiamate a flush</code> and <code>sostituisci System.out.println con
  log.info</code> open it the same way. A migration said as a replacement is one too: <code>sostituisci new Date() con
  LocalDateTime.now()</code>.
</p>

<h2>A replacement limited to a place</h2>
<p>
  A place said at the end limits it — <code>… solo nei service</code> (and <code>nei controller</code>, <code>nei repository</code>,
  <code>nei dao</code>, <code>nei mapper</code>), <code>… in questo file</code>, <code>… in questo package</code>,
  <code>… nel package it.app.web</code>, <code>… nei test</code>, <code>… in OrderService</code> — written as the query's
  <code>in</code> clause, which also takes globs: <code>in *Service.java</code>, <code>in **/web/**</code>. The same works for
  <code>rimuovi i System.out.println nei test</code>.
</p>

<h2>Changes to many declarations</h2>
<p>Planned across the project and shown file by file before anything is written (<kbd>Ctrl</kbd>+<kbd>Enter</kbd> applies):</p>
<ul>
  <li><code>aggiungi @Transactional(readOnly = true) ai metodi find dei service</code> — to the methods (or <code>classi</code>,
    <code>campi</code>) that fit: a name's start, <code>pubblici</code> / <code>privati</code>, a place. The ones already annotated are
    left alone; the import comes along for the usual annotations.</li>
  <li><code>togli @Deprecated da OrderService</code>, <code>rimuovi @Deprecated dalle classi nel package it.app.old</code>.</li>
  <li><code>passa da field injection a constructor injection</code> (optionally <code>nei service</code>): <code>@Autowired</code> fields
    become <code>final</code> and a constructor sets them, <code>@Qualifier</code> moving onto its parameter; with Lombok's
    <code>@RequiredArgsConstructor</code> only the fields change. A class with its own constructor is named and left as it is.</li>
  <li><code>migra i test a JUnit 5</code>: imports, <code>@Before</code> → <code>@BeforeEach</code> and the others, <code>Assert</code>
    → <code>Assertions</code>, <code>@RunWith(SpringRunner.class)</code> → <code>@ExtendWith(SpringExtension.class)</code>. What has
    no mechanical rewrite (<code>@Test(expected = …)</code>, a message passed first) is counted, to do by hand.</li>
  <li><code>sposta OrderMapper nel package mapper</code>: its <code>package</code>, its file, the imports that name it; the package
    said by its last part is the project's one beside the class's own. The imports read from the code are marked for review.</li>
</ul>

<h2>A build, where you say</h2>
<p>
  Maven phases or Gradle tasks, and the place they run in: <code>clean install di geneweb-repo</code>,
  <code>clean install del progetto geneweb-repo</code>, <code>mvn package del modulo core</code>, <code>test del modulo api</code>,
  <code>gradle clean build</code>. The place is a project of the workspace (by its name or its folder) or a module of the open
  one; none said, or <code>questo progetto</code>, is the open project. A single goal needs the tool or a project/module said —
  <code>test di OrderService</code> stays a test class. The run uses the build window’s toggles (skip tests, offline) and, on
  the open project, its profiles.
</p>
<h2>Git in words</h2>
<p>
  Each confirmed before it runs: <code>crea il branch feature/ordini da develop</code>, <code>passa al branch main</code>,
  <code>metti da parte le modifiche</code>, <code>cherry-pick dell’ultimo commit su release</code>. Questions about the history:
  <a href="#commands-questions">Questions about the project</a>.
</p>

<h2>Several actions in a row, each waiting for the one before; macros</h2>
<p>
  <code>formatta, ottimizza gli import e poi esegui i test</code> runs them in order (commas, <code>poi</code>, <code>e poi</code>,
  <code>then</code>); each part is an action of the palette said as you would say it alone. A step that starts a process — a run,
  the tests, a build — is waited for, and the sequence stops if it fails. A step can depend on it:
  <code>esegui i test, se passano fai il merge della MR 12, altrimenti avvisami</code>.
</p>
<p>
  Ending with <code>chiamalo rilascia</code> (<code>salvalo come …</code>, <code>call it …</code>) also saves the sequence as a rule —
  <code>rilascia fa: formatta, …</code> in the project's <code>rules.txt</code>, or the profile's with <code>… per tutti i progetti</code>
  — and from then on <code>rilascia</code> alone runs it. A macro can take words: <code>deploy {'{'}servizio{'}'} fa: clean install, poi
  avvia {'{'}servizio{'}'}</code> is run by <code>deploy ordini</code>.
</p>
<p>
  <code>ancora</code> (<code>di nuovo</code>, <code>again</code>) runs the last command again; <kbd>↑</kbd> in the empty field, or
  <kbd>Alt</kbd>+<kbd>↑</kbd> / <kbd>Alt</kbd>+<kbd>↓</kbd> anywhere, walks the commands sent in this session. Something to wait for before
  acting: <a href="#commands-watches">Watches</a>.
</p>
