<script lang="ts">
  /** Short command — the project's data, read by Picus. */
</script>

<span class="eyebrow">Short command</span>
<h1>Short commands: data from the database</h1>

<p class="doc-lead">
  A command can ask the project's database: Picus reads the request on the connection of the Database window
  (<kbd>Alt</kbd>+<kbd>D</kbd>), as SQL, and only reads are run. How the field works: <a href="#commands">Short commands</a>.
</p>

<h2>Rows (? and dal db)</h2>
<p>
  <code>? clienti di Milano con più di 5 ordini</code> or <code>mostra dal db gli ordini di oggi</code>: the first 200 rows open in a grid,
  with the SQL the request was read as.
</p>

<h2>A count in the field</h2>
<p>
  <code>? quanti ordini oggi</code> (or <code>quanti ordini ci sono nel db</code>): the number answers in the field, no grid, with the SQL
  under it. Without <code>?</code> or <code>nel db</code>, <code>quanti …</code> is code — a count of a list (see
  <a href="#commands-code">Code from words</a>).
</p>

<h2>The last request as a repository method</h2>
<p>
  <code>genera il metodo repository per questa domanda</code>: the last request, read again at the caret — in a Spring Data repository it
  becomes a query method.
</p>

<h2>The database against an enum</h2>
<p>
  <code>valori di STATO nel db che non esistono nell'enum StatoOrdine</code>: the columns that hold the enum are found from the entities
  (<code>@Column</code>, <code>@Table</code>, <code>@Enumerated</code> — an ordinal is a position), or named (<code>ORDINI.STATO</code>);
  the values the enum does not have open in the grid, with how many rows hold each.
</p>

<h2>A sample record for a test</h2>
<p>
  <code>dammi un ordine di esempio</code>: one real row, written at the caret as a builder in Java (<code>Ordine.builder()…</code>) or as
  JSON elsewhere.
</p>
