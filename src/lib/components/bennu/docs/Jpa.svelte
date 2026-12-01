<script lang="ts">
  /**
   * JPA: generated sources, derived query names checked against entities, @Query, the gutter, and the generators the toolbar
   * offers on entities and repositories.
   */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
  import { highlightCode } from '$lib/utils/highlight';
</script>

<span class="eyebrow">Java &amp; JSP</span>
<h1>JPA</h1>

<p class="doc-lead">
  Entities, their mapping and the queries written against them — resolved together, so a field name in a query is a reference rather than a string.
</p>
<p>
  On a project with JPA or Spring Data on its classpath — and only there, like every framework tool here.
</p>

<h2>Generated sources are part of the project</h2>
<p>
  The static metamodel Criteria queries are written against — <code>Order_</code>, <code>Customer_</code> — is written by an annotation processor into
  <code>target/generated-sources</code>, and so are MapStruct's <code>*MapperImpl</code>, QueryDSL's <code>QOrder</code> and jOOQ's output. None of it is under
  <code>src/</code>, all of it is referenced from there, so Bennu indexes those generated roots.
</p>
<Callout variant="tip" title="Build once and they resolve">
  Nothing else under <code>target/</code> is indexed — it holds build output, and sometimes an unpacked copy of somebody else's sources.
</Callout>

<h2>Derived query names are checked</h2>
<pre><code>{@html highlightCode(`List<Order> findByCustomerNameAndTotalGreaterThan(String name, BigDecimal total);`, 'java')}</code></pre>
<p>
  That is not a name but a query Spring Data compiles at <em>application start</em>. A typo in one is invisible to the compiler and to every test not touching that
  repository — and then it takes the context down on deploy. So every segment is resolved against the entity:
</p>
<table>
  <thead><tr><th>Segment</th><th>Resolved as</th></tr></thead>
  <tbody>
    <tr><td><code>CustomerName</code></td><td><code>customer.name</code> — relations are followed</td></tr>
    <tr><td><code>TotalGreaterThan</code></td><td><code>total</code>, compared with one argument</td></tr>
  </tbody>
</table>
<ul>
  <li>A segment addressing nothing is flagged where you wrote it.</li>
  <li>The argument count is checked too: <code>Between</code> wants two, <code>IsNull</code> none, and a <code>Pageable</code> is Spring's, not yours.</li>
</ul>
<Callout variant="info" title="Quiet rather than guessing">
  An entity whose <code>@MappedSuperclass</code> chain leaves the project, a relation whose target was never scanned, a repository over a type Bennu does not have —
  each turns the check off for that method. Nothing about the database is checked: whether a column exists needs a connection, which is Picus's business.
</Callout>

<h2>A <code>@Query</code> stops being a string</h2>
<ul>
  <li>It is coloured with the same SQL lexer as the Picus editor: keywords, types, function calls, parameters, literals, numbers, comments, and a name after a dot as a column or attribute. The same colours apply in a text block and under <code>// language=sql</code>.</li>
  <li><kbd>Ctrl</kbd>+<kbd>/</kbd> on lines that lie wholly inside the query of a text block comments them with the query's own <code>--</code> and takes it off again — in native SQL and in a plain SQL string. In <strong>HQL / JPQL</strong>, which has no comments (Hibernate reads <code>--</code> as two minus signs and the Spring context then fails with <em>missing ')'</em>), it writes nothing and says so; it still takes a <code>--</code> off. As soon as the selection reaches a line of Java — the one with the opening <code>"""</code>, the closing one, anything around it — it comments Java as usual. A query written as concatenated literals is Java lines, and gets <code>//</code>.</li>
  <li>Completion works inside it, in a one-line string and across the lines of a text block: entities after <code>FROM</code>/<code>JOIN</code>, attributes after <code>alias.</code>, the method's parameters after <code>:</code>. In a native query it offers the tables and columns the entities map (<code>@Table</code>, <code>@Column</code>, <code>@JoinColumn</code>, or the derived upper-snake name) — a table the code does not map is not offered; connect Picus to complete from the live schema.</li>
  <li>JPQL and native SQL are tinted apart, being different risks: JPQL is resolved against the entity model, native SQL sent to the database as written.</li>
  <li>A <code>:name</code> no parameter binds is an error on the placeholder, with the fix named.</li>
  <li>A comma a query cannot survive is an error on the comma, in JPQL and native SQL alike: the one left before <code>FROM</code> when the last columns of a select list are commented out, one before <code>)</code> or <code>WHERE</code> / <code>GROUP BY</code> / <code>ORDER BY</code>, or two in a row. <kbd>Alt</kbd>+<kbd>Enter</kbd> removes it.</li>
  <li>Parentheses that do not balance and a string that is never closed are errors. A query written as concatenated literals is not judged whole, so these two checks leave it alone.</li>
  <li><code>:name</code> and <code>?1</code> in one query, and positional numbers with a gap, are warnings; a <code>?3</code> in a method that takes two parameters is an error, since Spring Data stops at start-up.</li>
  <li>In JPQL, an entity written in the wrong case (<code>from order o</code> for <code>Order</code>) is an error, with the right name as the fix — HQL entity names are case-sensitive.</li>
  <li>A <code>-- …</code> comment in a JPQL / HQL query is an <strong>error</strong>, with the comment removed as the fix: SQL has such comments and HQL does not — Hibernate reads the dashes as two minus signs and the words after them as part of the query, and the Spring context fails to start with <em>missing ')'</em>. A native query may have them, and so may a string literal.</li>
  <li><code>select new com.acme.Row(a, b, …)</code> is checked against the constructors the class has: a count no constructor takes is an error on the class name, and an argument whose type is certain and does not fit (<code>o.name</code> where a <code>Long</code> is taken, <code>NULL</code> for a primitive) is an error on that argument. Between two numeric types (<code>Integer</code> where <code>Long</code> is taken) it is a warning — the provider's rule has changed between versions. Constructors written by Lombok are counted (<code>@AllArgsConstructor</code>, <code>@NoArgsConstructor</code>, <code>@Value</code>, <code>@Data</code>); where Lombok's output cannot be known (<code>@Builder</code>, <code>@RequiredArgsConstructor</code>) nothing is said about a count. A <code>CASE</code> is typed by what its branches agree on; arithmetic, aggregates over a column and entities are not typed, and a class that is not in the project is left alone.</li>
  <li>An aggregate selected beside a plain column with no <code>group by</code> is a warning: PostgreSQL, Oracle and SQL Server reject it.</li>
  <li>A native query is also read by Picus's SQL grammar, and a spot it cannot read is a warning there. JPQL is not asked: it is not SQL.</li>
  <li><kbd>Ctrl</kbd> + <kbd>B</kbd> inside a query goes to what the word under the caret names: a <strong>field</strong> (<code>o.customer.name</code>, or a native <code>alias.COLUMN</code>) to its line in the class — or the mapped superclass — that declares it; an alias, an entity name or a native table to the entity; any other word to the entity the query selects from.</li>
</ul>

<h2>Query methods in words</h2>
<p>
  In a repository, the short command reads relations and states as well as fields:
  <i>clienti che hanno ordini</i> → <code>findByOrdiniIsNotEmpty()</code>, <i>senza allegati</i> →
  <code>IsEmpty</code>, <i>con più di 3 ordini</i> → a <code>@Query</code> with <code>size(c.ordini) &gt; :ordiniSize</code>
  (no derived name says a count), <i>che hanno ordinato più di 5 volte</i> (the verb names the collection),
  <i>attivi ma non archiviati</i> → <code>AttivoTrueAndArchiviatoFalse</code>, and a verb naming its date:
  <i>inviati negli ultimi 30 giorni</i> → <code>findByDataInvioAfter</code>.
</p>

<h2>Query abbreviations</h2>
<p>
  Picus's SQL abbreviations work in Java too, read against the <strong>entities</strong> instead of a database, so no connection is needed. The preview appears as ghost text; <kbd>Tab</kbd> writes it.
</p>
<ul>
  <li><strong>In a query string</strong> (<code>@Query</code>, <code>createQuery</code>, <code>createNativeQuery</code>, or a string marked as SQL): <code>s#Ordine&gt;cliente(numero)[stato]^-dataOrdine</code> becomes <code>SELECT o.numero FROM Ordine o JOIN o.cliente c WHERE o.stato = :stato ORDER BY o.dataOrdine DESC</code>. In JPQL a join follows the relation field (<code>&gt;cliente</code>, or the entity name); in a native query (<code>nativeQuery = true</code>) the names are the mapped tables and columns, and a join is on the foreign key the relation owns.</li>
  <li><strong>On a line of its own in a repository</strong>: the whole method — the <code>@Query</code>, the name Spring Data would derive (<code>findByStatoAndClienteCittaOrderByDataOrdineDesc</code>, <code>countBy…</code> for a <code>count(*)</code>) and the <code>@Param</code>s typed from the fields. The root may be left out (<code>s#[stato]</code>): it is the repository's entity. A limit (<code>!20</code>) becomes a <code>Pageable</code> parameter; in a plain query string JPQL has no limit, and it is refused.</li>
  <li><strong>In a <code>.sql</code> file</strong> with no connection open in the Database window, a line that is an abbreviation expands against the tables and columns the entities map. With a connection, the live schema answers instead (see <em>Checking against a database</em>).</li>
  <li>A condition without a value is a parameter named after its field: <code>[stato]</code> → <code>stato = :stato</code>, <code>[totale&gt;]</code> → <code>totale &gt; :totale</code>.</li>
  <li>Completion inside the abbreviation offers the entities (or tables), the relation fields to join along first, the fields (or columns) of what is named, and the operators — never a value.</li>
  <li>An abbreviation that does not expand — an unknown field, a join with no relation — shows no preview; the rest of the syntax (aggregates, <code>^</code>, <code>!</code>, <code>&gt;?</code>, <code>@[…]</code>) is the one in Picus's Abbreviations page.</li>
</ul>

<h2>Mapping and repository errors</h2>
<p>
  Hibernate and Spring Data report these when the application starts, or the first time the thing is used. Each is marked in the
  editor where it is written, with the failure it would cause. Nothing is reported when the model cannot see everything the check
  needs — a superclass that is not in the project, a target type nobody scanned.
</p>
<p>
  Where the fix is mechanical, <kbd>Alt</kbd>+<kbd>Enter</kbd> offers it: a protected constructor with no parameters or
  <code>@NoArgsConstructor</code>, <code>@Modifying</code> added or removed, a <code>Pageable</code> parameter, the repository's id type,
  <code>@Temporal</code> removed, the <code>mappedBy</code> that points back, a column made read-only. Each brings the import it needs.
</p>
<table>
  <thead><tr><th>Marked</th><th>When</th></tr></thead>
  <tbody>
    <tr><td>The entity</td><td>It has no <code>@Id</code> or <code>@EmbeddedId</code> anywhere in its hierarchy; it is a record, an enum or an interface; another entity has the same name; it has no no-argument constructor — a constructor with arguments switches the implicit one off, and Lombok's <code>@AllArgsConstructor</code>, <code>@Builder</code> or <code>@Value</code> without <code>@NoArgsConstructor</code> does the same</td></tr>
    <tr><td>A relation</td><td><code>mappedBy</code> names a field the other entity does not have, or one that is not a relation; <code>@OneToMany</code> / <code>@ManyToMany</code> on a single entity, or <code>@ManyToOne</code> / <code>@OneToOne</code> on a collection</td></tr>
    <tr><td>A field</td><td><code>@Temporal</code> on a <code>java.time</code> type; <code>@Column(scale = …)</code> on a <code>double</code> / <code>float</code> (removable with Alt+Enter); <code>@Convert</code> naming a converter of the project for another type than the field's; a column mapped by two fields, unless one of them is <code>insertable = false</code> or <code>updatable = false</code></td></tr>
    <tr><td>A repository</td><td>The id type is not the entity's; a method returns <code>Page</code> or <code>Slice</code> with no <code>Pageable</code>; an <code>update</code> or <code>delete</code> query with no <code>@Modifying</code>, or <code>@Modifying</code> on a select</td></tr>
  </tbody>
</table>

<h2>Named queries</h2>
<p>
  <code>@Query(name = "Order.open")</code> and <code>em.createNamedQuery("Order.open")</code> name a query written elsewhere. When the
  name is found it is underlined, and <kbd>Ctrl</kbd> + <kbd>B</kbd> (or Ctrl+click) opens the definition: a <code>@NamedQuery</code> or
  <code>@NamedNativeQuery</code> — alone or inside <code>@NamedQueries</code> — a <code>&lt;named-query&gt;</code> of an <code>orm.xml</code>,
  or a line of <code>jpa-named-queries.properties</code>. Hovering the name shows the query.
</p>
<ul>
  <li>On the definition's name the same gesture lists where it is used, so a named query can be followed back to its callers.</li>
  <li>A name given to <code>createNamedQuery</code>, <code>getNamedQuery</code> / <code>getNamedNativeQuery</code> (a Hibernate <code>Session</code>) or <code>@Query(name = …)</code> that no named query carries is an <strong>error</strong>, with the nearest defined name as the fix. Definitions are read from <code>@NamedQuery</code> / <code>@NamedNativeQuery</code>, <code>orm.xml</code>, the <code>&lt;query&gt;</code> and <code>&lt;sql-query&gt;</code> of a <code>*.hbm.xml</code>, and <code>jpa-named-queries.properties</code>. A name that is not a plain string literal is not read, and one defined only inside a dependency jar cannot be seen.</li>
  <li>A name that matches no definition is left plain: it may live in a file Bennu does not read, and an underline means the link goes somewhere.</li>
  <li>Only a plain string is read. A name built with <code>+</code> or taken from a constant is not followed.</li>
</ul>

<h2>The gutter links the two ends</h2>
<table>
  <thead><tr><th>Icon</th><th>Beside</th><th>Opens</th></tr></thead>
  <tbody>
    <tr><td><code>R</code></td><td>An entity</td><td>The repositories managing it</td></tr>
    <tr><td><code>E</code></td><td>A repository</td><td>Its entity</td></tr>
  </tbody>
</table>
<p>Hovering a repository method says what it asks for — a derived name rendered as the sentence it compiles to.</p>

<h2>The toolbar follows the file</h2>
<table>
  <thead><tr><th>Standing on</th><th>The toolbar offers</th></tr></thead>
  <tbody>
    <tr><td>An entity</td><td><strong>Add attribute</strong>, <strong>Add lifecycle callback</strong>, <strong>Add named query</strong>, <strong>Repository</strong>, <strong>Projection</strong></td></tr>
    <tr><td>A <code>@MappedSuperclass</code></td><td>The attribute and callback buttons — it has no table, so none of the repository ones</td></tr>
    <tr><td>A repository</td><td><strong>Add query method</strong>, <strong>Add modify method</strong>, <strong>Projection</strong></td></tr>
    <tr><td>Anything else</td><td>Nothing — the buttons present <em>are</em> the answer to what kind of file this is</td></tr>
  </tbody>
</table>
<p>
  Every generator previews live, <kbd>Ctrl</kbd> + <kbd>Enter</kbd> commits, and nothing is written before that. Each is also in the command palette by name.
</p>

<h3>Adding an attribute</h3>
<p>
  It writes the field, how it is stored — a plain column, <code>@Enumerated(STRING)</code>, <code>@Embedded</code>, <code>@Lob</code> — its constraints, the Bean
  Validation you ask for, and optionally its accessors. A second preview tab shows the <code>alter table</code> the column implies, because field and column are one
  decision usually made in two places, the second from memory later.
</p>
<Callout variant="warning" title="A starting point, not a migration">
  No dialect, and no back-fill for a <code>not null</code> added to a table that already has rows.
</Callout>
<p>
  Choose a <strong>relation</strong> and it writes the pair people get backwards by hand: the owning side gets the <code>@JoinColumn</code>, and filling in
  <em>mapped by</em> makes it the inverse side, owning no column.
</p>
<ul>
  <li>A to-many is a <code>Set</code> unless you say otherwise — a <code>List</code> of children makes Hibernate delete and re-insert the whole collection on any change.</li>
  <li>It is always initialized: the omission that becomes a <code>NullPointerException</code> the first time anything adds to a new entity.</li>
  <li>Cascade and orphan removal are there; the helper methods keeping both sides of a bidirectional relation in step are still yours to write.</li>
</ul>

<h3>Query methods</h3>
<p>
  Built from the entity's own properties — the point: a name assembled from properties that exist cannot be misspelled, and the parameter list follows from the keywords.
  Leave <em>method name</em> empty and the derived name is used; write one and the method arrives with its <code>@Query</code> spelled out, since a name Spring Data
  cannot parse is no longer a derived query.
  Every type the new method names and the repository does not reach yet is imported with it, in the same undo step:
  <code>Optional</code>, <code>List</code>, <code>Page</code> and <code>Pageable</code>, <code>@Query</code> and <code>@Param</code>,
  the entity, and the types of its fields — an enum or an embeddable is found through the entity's own imports.
</p>
<p>
  The operation — <strong>find</strong>, <strong>count</strong>, <strong>exists</strong> or a derived <strong>delete</strong> — is chosen where the dialog is opened
  (the repository's <em>Add query method</em> menu, the palette, Alt+Enter); the small switch at the top of the dialog can still change it.
  The dialog is one screen: the method name (empty: built from the conditions, shown live), then the switches <em>Distinct</em>, <em>@Query</em>, <em>Sort</em>, the result type and a limit,
  then one line per condition — property, operator, value, case — where an empty value is a method parameter and a typed one is written into the query.
  <kbd>Alt</kbd> + <kbd>Ins</kbd> adds a condition, <kbd>Alt</kbd> + <kbd>↑</kbd>/<kbd>↓</kbd> moves the row (Spring Data reads them left to right),
  <kbd>Ctrl</kbd> + <kbd>Enter</kbd> adds the method; <em>Order by</em> and <em>Projection</em> are folded until needed.
</p>
<table>
  <thead><tr><th>Returns</th><th>Worth knowing</th></tr></thead>
  <tbody>
    <tr><td><code>Optional</code>, the bare entity, <code>List</code>, <code>Stream</code></td><td>—</td></tr>
    <tr><td><code>Page</code></td><td>Takes a <code>Pageable</code>, and also runs a <code>count(*)</code> for the total</td></tr>
    <tr><td><code>Slice</code></td><td>Takes a <code>Pageable</code>, skips the count and only says whether more rows follow — the one behind infinite scrolling</td></tr>
  </tbody>
</table>
<p>
  A finder can take a <code>Sort</code> so the caller decides the order — except a paged one, whose <code>Pageable</code> carries one already; taking both would not
  compile, and the dialog says so. The button you pressed decides where the form <em>opens</em>, not what it produces: the verb, the return shape, the ordering, a limit
  and <code>distinct</code> are all editable. <strong>Add and continue</strong> (<kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>Enter</kbd>) writes one and clears the form for the next, keeping the repository, with the caret back in its first field.
</p>

<h3>Modify methods</h3>
<p>
  Always <code>@Modifying</code> with the JPQL written out — Spring Data has no naming scheme for an update.
</p>
<Callout variant="warning" title="A bulk write skips the entity lifecycle">
  It goes straight to the database: rows are not loaded, so <code>@PreUpdate</code> and <code>@PreRemove</code> do not fire and the persistence context does not see it.
  The dialog says so, and warns when there are no conditions at all.
</Callout>

<h3>Repositories</h3>
<p>
  <strong>Generate repository</strong> opens on the project's own answers. The <strong>package</strong> is where the project keeps
  repositories, read off the ones that exist as a relation to their entity's package — beside it, in a sibling
  (<code>imprese.entity</code> → <code>imprese.repository</code>) or in one central package — and the field says which; it can be
  changed like every package field. <strong>Extends</strong> offers <code>JpaRepository</code>, <code>ListCrudRepository</code>,
  <code>CrudRepository</code> and <code>PagingAndSortingRepository</code>, each with how many of the project's repositories extend it, the
  commonest chosen. The <strong>id</strong> type is read off the entity's <code>@Id</code> (a nested key class keeps its outer class:
  <code>WConfig.Key</code>). <code>JpaSpecificationExecutor</code> and <code>@Repository</code> can be added.
</p>
<p>
  <strong>Methods</strong> lists the finders worth having — by each key-like property (<code>uuid</code>, <code>code</code>, an <code>@NaturalId</code>)
  and by each owning relation — and takes any derived name typed in: the properties are completed after <code>By</code>,
  <code>And</code> and <code>Or</code>, and the name is checked against the entity as you type, showing the signature it implies
  (<code>Optional</code> for a single key-like property, a <code>List</code> otherwise) or why it is not one. Every type the file names
  is imported.
</p>
<p>
  The file is written through the project's <strong>Repository</strong> template (Settings › Templates): Bennu decides
  what the repository is made of, the template only lays it out — so the look can be changed and the result still works.
</p>

<h3>Create projection</h3>
<p>
  <strong>Projection</strong> on an entity or a repository opens a window of three columns, read left to right: <em>where the columns come from</em>, <em>what it looks like</em>, <em>what gets written</em>.
  The result on the right follows every change; nothing is written until the button.
</p>
<ul>
  <li><strong>Where the columns come from.</strong> The entity's own fields (a relation's fields are listed as <code>customer.name</code>), or <strong>a query</strong>. The queries are listed nearest first — those of the repository the window was opened on, then the other queries on the same entity (another repository's, a named query it carries), then the rest of the project — each marked <em>JPQL</em> or <em>native</em>. A query can also be pasted, with or without the <code>@Query(…)</code> it was copied in.</li>
  <li><strong>What it looks like.</strong> An <strong>interface</strong> (closed: Spring proxies it and selects only its getters), a <strong>record</strong> or a <strong>class</strong> (plain, or with Lombok <code>@Value</code> or <code>@Getter @AllArgsConstructor</code>). It is written as a file of its own, or nested in the repository that returns it. It can <strong>extend</strong> existing projection interfaces (a record or class <strong>implements</strong> them, a record bridging <code>getX()</code> to its accessor); what it inherits is listed in the table and locked, a column a parent already declares is not written again, and two parents that disagree on a type are an error. Over a relation's fields an interface writes a nested interface, so it stays closed; a record or class is flat.</li>
  <li><strong>Properties.</strong> One row per column or field: tick it, rename it, change its type. A column's type comes from the entity field it reads; a column nothing maps is an <code>Object</code> marked <em>no type</em> — a <code>NULL AS x</code> has no type, and takes the one the same column has in another arm of a <code>UNION</code> when there is one. Where the names differ from the query's aliases, <em>Rewrite the aliases in the query to match</em> re-spells them in the query — in the repository itself when the query is one of its own, in one undoable edit — or, left off, the getter reads the column through <code>@Value</code>, which makes the projection open (the whole row is fetched), and the window says so.</li>
  <li><strong>A DTO beside an interface.</strong> <em>Convert to a DTO</em> also writes a record <code>&lt;Name&gt;Dto</code> with <code>static from(&lt;Name&gt; p)</code>, so the query keeps its interface and the rest of the code holds a plain value. Over a <em>native</em> query a record or class cannot be built by Spring Data, so a small <code>&lt;Name&gt;Projection</code> interface is written as well, and <code>from(&lt;Name&gt;Projection)</code> builds the DTO from it.</li>
  <li><strong>A DTO you already have.</strong> Under <em>Convert to a DTO</em>, pick a class or record of the project and <code>static &lt;Dto&gt; from(&lt;Name&gt; row)</code> is added to <em>it</em> (and the row's import) instead of a new record being written. The DTO is built through its record constructor, its widest constructor made of its own fields, Lombok's <code>@Value</code> / <code>@AllArgsConstructor</code>, or its setters (written, or <code>@Setter</code> / <code>@Data</code>); a <code>@Builder</code>, several constructors that tie, or a type that does not fit the getter's are refused with the reason rather than guessed at.</li>
  <li><strong>The package</strong> is the package field every generator shares: the ones the project suggests first, the rest completed as you type, and the whole tree a <kbd>Shift</kbd>+<kbd>Enter</kbd> away — a package that does not exist yet is fine. New files are created with their folders; a file that already exists is refused, and a failure is reported with its reason.</li>
  <li><strong>Checks</strong> say what is wrong before anything is written: a name already taken or not a Java name, two properties with one name, a type that cannot hold the column (text read as a number), no properties. An error turns the button off; a warning does not.</li>
</ul>
<p>
  The query is read, never run: <code>select x.id as rinoceronte, x.codiuvalente from lega x</code> gives <code>getRinoceronte()</code> and <code>getCodiuvalente()</code>. The <code>from</code> and
  <code>join</code> aliases say which entity each column belongs to, by entity name or table name; a <code>CASE</code> of <code>TRUE</code> / <code>FALSE</code> is a <code>Boolean</code>, and a <code>CASE</code> with a <code>NULL</code> branch takes the type of the other; comment lines inside a pasted query are ignored.
  <code>select *</code>, an unaliased <code>count(*)</code> and a comma with no column after it are said in a quiet line under the query box — a property has to be called something, and a query being typed is not yet wrong.
</p>

<h3>A query against the projection it returns</h3>
<p>
  A projection is filled <strong>by name</strong>: each getter gets the column of the same name, and a getter with no such column does not fail — it returns <code>null</code>, for ever. The editor compares the select list of a
  repository's <code>@Query</code> with the interface that method returns (and with what that interface extends) and underlines where they disagree: a getter with no column, a column spelled with other capitals
  (<code>codiuvalente</code> against <code>getCodiUvalente()</code>), a number read as text, a column no getter reads. <kbd>Alt</kbd>+<kbd>Enter</kbd> on the underline spells the column the way the getter wants it — quoted in native SQL, where a database folds an
  unquoted alias (PostgreSQL to lower case, Oracle and H2 to upper); a getter that already matches but is written with capitals in an unquoted native alias gets a note, because whether it bites depends on the database.
  A class returned from a native query is flagged too: Spring Data usually cannot build one from a native result.
</p>
<p>
  <strong>Check projections</strong> in the Command Palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>, offered while a repository is open) opens the projection window on <em>Check existing</em>, the same comparison as a table — every method, every getter, the rows that are fine — with the fixes shown as the text they change and one <em>Apply</em> for all of them. The tab is there from <strong>Projection</strong> on a repository too.
  Nothing is said where the query cannot be read column by column (<code>select *</code>, an expression with no alias, a constructor expression) or where an interface extends one the project does not have.
</p>
<p>
  <kbd>Alt</kbd>+<kbd>Enter</kbd> on the header line of an <em>existing</em> DTO (a class or record, not an entity) offers <strong>Add from(Row)</strong> for up to three projection interfaces whose getters can fill it — the closest in size first — written into the DTO, with the import. It is offered only when the text certainly compiles.
</p>
<p>
  <kbd>Alt</kbd>+<kbd>Enter</kbd> on the header line of a projection interface offers <strong>Add a DTO record</strong> or <strong>Add a DTO class</strong>: a plain value written inside the interface, with <code>static Dto from(Row row)</code> that copies the getters.
  It is not offered for an interface that extends others, or one that already has a <code>Dto</code>.
</p>

<h2>Checking against a database</h2>
<p>
  With <strong>Picus</strong> installed, the <strong>Database</strong> tool window (<kbd>Alt</kbd>+<kbd>D</kbd>, right rail) checks the persistence layer against a live schema. Pick one of the connections defined in Picus — connections are created and edited there — and connect.
</p>
<ul>
  <li><strong>Entities</strong> compares each <code>@Entity</code> with its table: a missing table, a field with no column, a Java type that cannot be stored in the column's type. Names are compared loosely (<code>firstName</code>, <code>first_name</code> and <code>FIRST_NAME</code> are one column), so the project's naming strategy does not matter. Columns no field maps are listed dimmed — a legacy table has columns an entity never needed. A finding jumps to the field. An entity that extends another <code>@Entity</code> is looked up in its root's table (the default <code>SINGLE_TABLE</code> strategy, with or without a bare <code>@Inheritance</code>), and in a table shared that way no column is listed as unmapped; <code>JOINED</code> and <code>TABLE_PER_CLASS</code> subclasses keep a table of their own.</li>
  <li><strong>Queries</strong> prepares every <code>@Query(nativeQuery = true)</code> on the server without running it; the server's own rejection is the finding. <code>:name</code> and <code>?1</code> placeholders are rewritten for the engine first.</li>
  <li><strong>MyBatis</strong> (shown when the project has mappers) prepares every mapper statement the same way, so a missing table or column, or a join on a column that is not there, comes back as the server's message. Dynamic tags are flattened first — every <code>&lt;if&gt;</code> kept, the first <code>&lt;when&gt;</code> of a <code>&lt;choose&gt;</code>, <code>&lt;where&gt;</code>/<code>&lt;set&gt;</code>/<code>&lt;trim&gt;</code> applied, <code>&lt;foreach&gt;</code> written once — and <code>#&#123;…&#125;</code> becomes <code>NULL</code>. A statement using <code>$&#123;…&#125;</code> or a fragment from another mapper cannot be rendered and is reported as not checked, with the reason.</li>
  <li>The window shows only what the project has: <strong>Entities</strong> and <strong>Queries</strong> need JPA or Hibernate, <strong>MyBatis</strong> needs mappers. Lists are filterable, every verdict can be checked again, and a field stored through an <code>AttributeConverter</code> (<code>@Convert</code>, or an auto-applied one) or an embedded object is not judged by its Java type. A column no field maps is listed as <em>unmapped</em>; it is left unsaid when an embedded object or a foreign key of an unknown name might own it. A statement that splices <code>$&#123;name&#125;</code> can be given a value in the MyBatis tab, per project, and is then checked too.</li>
  <li>The first connection is chosen by hand. The project is then paired with it: coming back to the project reconnects that database, and a project with no pairing is checked against nothing (the unlink button forgets it).</li>
  <li>A native query is also checked as you type: what the server rejects is a red squiggle at the place it names, in a repository's <code>@Query</code> and <code>countQuery</code>, <code>createNativeQuery</code>, <code>@NamedNativeQuery</code>, and any string under <code>// language=sql</code> (or <code>@Language("SQL")</code>), which is also coloured and completed as SQL. A query written as <code>"…" + "…"</code> is left unchecked. A MyBatis statement the database rejects is red on its opening tag in the mapper, and is checked again as you edit it (not when it uses a <code>$&#123;…&#125;</code> with no value, or a fragment from another mapper). A field that a JPQL / HQL query names and its entity does not have is an error where it is written, without a connection.</li>
  <li><strong>Generate entity</strong> (the wand in the window's header, a dialog) writes entities from tables — tick one or several,
    each becomes a file, listed across the top of the preview. The <strong>package</strong> (and, in a multi-module project, the
    module) is chosen once for all of them, starting where most existing entities live; the <strong>class name</strong> and the
    associations are each table's, set on the one shown. A file that exists is skipped, never overwritten. The entity's style comes from
    <strong>Settings → Java → Code Style → Entities</strong>, summed up in the dialog with a link there: <strong>Lombok accessors</strong>
    (<code>@Getter</code>/<code>@Setter</code>), <strong>fluent accessors</strong> (<code>name()</code>/<code>name(v)</code> returning <code>this</code>), <em>Constructors</em> (none, so JPA's implicit one is used, or one taking
    every column — then the protected no-args one JPA needs is written too), <em>Lombok builder</em> (<code>@Builder</code> with the
    constructors it needs, only with Lombok accessors) and <em>equals / hashCode</em> by id (equal only once persisted, hashed by
    class, written out even with Lombok). A single-column foreign key becomes a <code>@ManyToOne(fetch = LAZY)</code> with its <code>@JoinColumn</code> (pointing at the project's entity for that table when there is one), a <code>serial</code> or sequence-default key gets <code>@GeneratedValue</code>, and a composite key gets an <code>@IdClass</code> with a nested key class — each with its own switch. A composite foreign key stays plain columns. The file is written through the project's
    <strong>Entity from a table</strong> template (Settings › Templates): Bennu decides every column's type and annotations,
    the associations, the constructors JPA needs and the imports, and the template lays them out.</li>
</ul>
<p>
  The same connection feeds <strong>completion</strong> in <code>.sql</code> files, inside native queries (<code>createNativeQuery("…")</code>, <code>@NamedNativeQuery</code>, <code>@Query(…, nativeQuery = true)</code>) and in the text of a MyBatis mapper's statements (<code>&lt;select&gt;</code>, <code>&lt;insert&gt;</code>, <code>&lt;update&gt;</code>, <code>&lt;delete&gt;</code>, <code>&lt;sql&gt;</code>; not inside a tag or a <code>#&#123;…&#125;</code>): tables after <code>FROM</code>/<code>JOIN</code>, the columns of a table or alias after <code>alias.</code>, and the columns of the tables the statement already names elsewhere. In a <code>.sql</code> file Picus's <strong>SQL abbreviations</strong> work too (<code>s#orders(id)[id=1]</code> expands to the full statement, with the column types deciding the quotes and the foreign keys the joins). It works once a connection is chosen and open in the Database window; without one, completion in those places is unchanged.
</p>
<p>Without Picus, the tool window and its commands are not offered.</p>
