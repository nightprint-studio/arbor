<script lang="ts">
  /**
   * Other file types: the files a project holds that are not source — pages, images, documents, spreadsheets, fonts — and
   * the languages Bennu colours and understands beyond Java: RON, package.json, merula, dig, Jinja.
   */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
</script>

<span class="eyebrow">Editor</span>
<h1>Other file types</h1>

<p class="doc-lead">
  A project is not only code. These open in the editor as themselves rather than as bytes — the documents as viewers, not editors: Bennu shows
  them, it does not claim to author them.
</p>

<div class="feature-grid">
  <div class="feature-card">
    <div class="fc-eyebrow">Source, with a preview beside it</div>
    <div class="fc-title">HTML pages</div>
    <div class="fc-desc">The rendered page next to the buffer.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Read-only viewers</div>
    <div class="fc-title">Images, Word, spreadsheets, fonts</div>
    <div class="fc-desc">The file as itself, in a tab.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Coloured and understood</div>
    <div class="fc-title">RON, <code>package.json</code>, merula, dig, Jinja</div>
    <div class="fc-desc">Languages with their own modes.</div>
  </div>
</div>

<h2>HTML pages</h2>
<p>
  An <code>.html</code> opens as source, with a <strong>Preview</strong> button in the toolbar. It puts the rendered page <strong>beside</strong> the source, in a
  pane you can drag wider — a page is edited and looked at in the same breath, and a preview replacing the buffer would make every fix a round trip.
  <kbd>⤢</kbd> grows it to nearly the whole window and back.
</p>
<p>
  It shows the <em>buffer</em>, not the file on disk, so an edit and <kbd>⟳</kbd> is the loop, and the page's stylesheets and images load from beside it.
</p>
<p>
  An <strong>Angular template</strong> is coloured on top of the HTML, locally and with no language server needed: control-flow blocks (<code>@if</code>, <code>@else</code>,
  <code>@for</code>, <code>@switch</code>/<code>@case</code>, <code>@defer</code>, <code>@let</code>…), <code>&#123;&#123; value | pipe &#125;&#125;</code> interpolations,
  and the values of <code>[prop]</code>, <code>(event)</code>, <code>[(model)]</code> and <code>*directive</code> attributes read like TypeScript — strings, numbers,
  <code>?.</code>, operators, calls and the pipe's name. It only colours syntax that means something in Angular, so an ordinary page looks exactly as before.
  An expression that contains a bare <code>&lt;</code> (<code>@if (a &lt; b)</code>) is read by the HTML grammar as a tag; write it as <code>b &gt; a</code>.
</p>
<Callout variant="info" title="Rendering asks nothing">
  The frame is sandboxed and has <em>no origin of its own</em>: it cannot read Arbor's window, its storage, or anything the application holds, whatever the page
  contains. A dialog in front of every preview would be one nobody reads.
</Callout>
<p>
  <strong>Its own scripts are the only question</strong> — that is what lets a page <em>act</em>: run its code and reach the network. The pill on the preview's bar
  says which of the two you are in, and <em>is</em> the switch:
</p>
<ol class="step-list">
  <li>Press the pill to allow scripts.</li>
  <li>Choose <strong>this once</strong>, or <strong>always for this file</strong> — a report opened every morning should not ask every morning.</li>
  <li>Press it again to block.</li>
</ol>
<p>The files remembered are kept in your profile, never inside the repository.</p>

<h2>Images</h2>
<p>
  <code>.png</code>, <code>.jpg</code>, <code>.gif</code>, <code>.bmp</code>, <code>.webp</code>, <code>.ico</code>, <code>.avif</code>, <code>.tiff</code> and
  <code>.svg</code> open as a <strong>preview</strong> in a tab of their own — so checking the asset a <code>.ron</code> or a stylesheet names is a click.
</p>
<table>
  <thead><tr><th>Control</th><th>What it does</th></tr></thead>
  <tbody>
    <tr><td><strong>Fit</strong> <kbd>F</kbd></td><td>The default. It never magnifies: a 16 × 16 icon blown up to fill the panel answers "what is this" worse than a 16 × 16 icon.</td></tr>
    <tr><td><strong>Actual size</strong> <kbd>0</kbd></td><td>1:1.</td></tr>
    <tr><td><kbd>+</kbd> / <kbd>−</kbd>, <kbd>Ctrl</kbd> + scroll</td><td>Steps through a zoom ladder. Above 1:1 pixels are drawn with hard edges — zooming into an icon is how you count its pixels.</td></tr>
  </tbody>
</table>
<p>
  The status line gives the format, the pixel dimensions and the file size. A chequerboard behind the image tells a transparent background from a black one.
</p>
<Callout variant="info" title="An image cannot be saved over">
  An image tab has no buffer, so <kbd>Ctrl</kbd> + <kbd>S</kbd> on one does nothing rather than writing an empty file over your artwork. Formats a browser cannot
  decode — <code>.psd</code>, <code>.xcf</code>, <code>.svgz</code> — are declined: a broken-image glyph is worse than a clear refusal.
</Callout>

<h2>Word documents</h2>
<p>
  A <code>.docx</code> opens as a <strong>rendered page</strong> — pages, styles, tables and images as Word laid them out, not a converted approximation. You open one
  from a project to check <em>the document</em> — a spec, a hand-off, a table somebody sent — and a version with the layout thrown away cannot be checked against the
  one the sender is looking at.
</p>
<p>
  It is read-only, and its bar says so with a badge. The same bar opens the file in whatever application owns it, and it is the <em>only</em> bar: a viewer has
  nothing for the editor's toolbar to act on. The document never becomes a buffer, so no stray <kbd>Ctrl</kbd> + <kbd>S</kbd> can write back over it. The old binary
  <code>.doc</code> is not supported — Bennu says so rather than rendering it wrong.
</p>

<h2>Spreadsheets</h2>
<p>
  A workbook opens as a <strong>grid</strong>: the values, the sheet tabs, the column letters and row numbers pinned, and numbers aligned right so one that does not
  belong in a column shows itself.
</p>
<table>
  <thead><tr><th>Format</th><th>Files</th></tr></thead>
  <tbody>
    <tr><td>Office Open XML</td><td><code>.xlsx</code>, <code>.xlsm</code></td></tr>
    <tr><td>Binary</td><td><code>.xlsb</code></td></tr>
    <tr><td>Excel 97-2003</td><td><code>.xls</code></td></tr>
    <tr><td>OpenDocument</td><td><code>.ods</code></td></tr>
  </tbody>
</table>
<dl class="meta-grid">
  <dt>The bytes decide, not the name</dt>
  <dd>A file saved as OOXML under an <code>.xls</code> name — every export tool has shipped one — opens as what it is, and the bar above the grid says which format that turned out to be.</dd>
  <dt>A grid, not a rendering</dt>
  <dd>The opposite call from Word, deliberately: nobody opens a spreadsheet from a source tree for its borders and fills, but for the column mapping an import expects, the codes, the translations.</dd>
  <dt>What the file records</dt>
  <dd>A formula shows its last computed value, saved with the workbook, never recalculated; a cell whose value was never stored is empty rather than guessed. A date is a number in a spreadsheet, shown as a date only where the cell's own format says so.</dd>
  <dt>Read-only</dt>
  <dd>Nothing for a stray <kbd>Ctrl</kbd> + <kbd>S</kbd> to write over. A long or wide sheet shows its beginning and says so; <em>Open externally</em> hands the file to the spreadsheet application.</dd>
</dl>

<h2>Delimited tables — <code>.tsv</code>, <code>.csv</code></h2>
<p>
  These open in the <strong>editor</strong>, because they are text you change: each column gets its own colour, the first row is drawn as the header, and a quoted
  field that spans lines stays one cell. A <code>.tsv</code> is split on tabs; a <code>.csv</code> reads its delimiter from the first line — comma, semicolon or pipe.
</p>
<p>
  The <em>table</em> button on the file's toolbar opens the rows as a grid beside the source. It follows the buffer as you type, sorts on a column header and filters per
  column, and the <em>Header row</em> switch decides whether the first line names the columns. It is a view only — edits are made in the source — and a file longer
  than the grid shows says so and displays the beginning.
</p>

<h2>Previews: beside the source, or alone</h2>
<p>
  A table or a dictionary has three ways to open: the <strong>source</strong> alone, the source with the <strong>preview beside it</strong>, or the <strong>preview alone</strong>
  as a full tab. The toolbar button switches between the first two and the preview's own expand button between the last two. The choice belongs to the <em>extension</em>, not to the file —
  close one <code>.tsv</code> and the next opens the way you left it — and it is remembered across restarts.
</p>
<p>
  A file too large for the editor (past 4&nbsp;MB) still opens: it goes straight to the preview alone, which reads the whole file without a buffer behind it.
</p>

<h2>Editing from the preview</h2>
<p>
  Both previews edit in place. In a table, double-click a cell (or press <kbd>Enter</kbd> on a row for the whole row, up to 30 columns) to open a small form; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> saves.
  The plus and trash buttons add a row below the selected one and delete it. In a dictionary, <kbd>F2</kbd> or a double-click edits the headword, pronunciation, forms and definition of the selected entry,
  and the plus and trash buttons add an entry before it or delete it.
</p>
<p>
  An edit rewrites only the lines of that row or entry; the rest of the file is untouched, and so are its encoding and line endings. A row you edit is written back quoted only where it needs to be,
  and an entry keeps its definition on a single line. For a file too large for the editor the change is written straight to disk, and refused if the file changed there in the meantime.
</p>

<h2>Dictionaries — <code>.df</code></h2>
<p>
  A dictionary file is a run of entries: <code>@</code> the headword, <code>:</code> its pronunciation, <code>&amp;</code> each inflected form, then one
  <code>&lt;html&gt;</code> line with the definition. The editor colours each kind of line and picks the tags out of the definition so the text reads through the markup.
</p>
<p>
  The <em>book</em> button on the toolbar opens a dictionary view beside the source: a list of headwords and the selected entry's definition, rendered. The search field
  looks at headwords and inflected forms (<code>cose</code> finds <code>cosa</code>), exact matches first; the <em>Aa</em> key extends it to the definitions' text, and matches are marked in
  the entry. <kbd>↑</kbd> / <kbd>↓</kbd> move through the results without leaving the field. It follows the buffer, re-reading a moment after you stop typing, and is read-only.
</p>

<h2>Fonts</h2>
<p>
  A <code>.ttf</code>, <code>.otf</code>, <code>.woff</code> or <code>.woff2</code> opens as a <strong>specimen</strong>: a field you type into, with size, weight,
  tracking and italic beside it; a waterfall of the line at eight sizes; and a coverage column. Every question about a font in a project is visual — how it looks,
  whether it has this project's accents, how it holds up at eleven pixels.
</p>
<Callout variant="info" title="Coverage is measured">
  A code point counts when it draws as something other than the replacement box — the judgement your eye makes — so it reports blocks rather than glyph names, and works
  on any font the browser can load. <code>.eot</code> is not among them: no engine loads it any more, so Bennu says it cannot open one.
</Callout>

<h2><code>.ron</code> files</h2>
<p>
  RON borrows Rust's syntax and none of its vocabulary, so it has a mode of its own. A field reasonably called <code>type:</code>, <code>mod:</code> or
  <code>ref:</code> is a field, not a keyword, and what a RON file is mostly made of — the <strong>field names</strong> — has its colour:
</p>
<ul>
  <li>the left-hand column reads as the left-hand column;</li>
  <li>struct and variant names are told apart from plain values — a <strong>constructor</strong> (<code>Sequence(</code>, <code>Single(</code>) and a bare
    <strong>unit variant</strong> (<code>blend: Additive</code>) both read as the type names they are;</li>
  <li><code>#![enable(…)]</code> reads as the header it is.</li>
</ul>

<h3>Checking a <code>.ron</code> as you type</h3>
<p>
  Every <code>.ron</code> is checked for <strong>brackets and syntax</strong>: an unclosed <code>(</code> is marked on the bracket that was never closed, not at the end of the file,
  and a closer that closes the wrong kind says which opener it met. Brackets inside strings, chars and comments do not count.
</p>
<p>
  To check the <strong>contents</strong> against a Rust type, say which type on the first line — the same comment Studio reads:
</p>
<pre><code>{`// ron-studio: schema = "src/settings.rs", root = "crate::Settings"
#![enable(implicit_some)]
(window_title: "Game", vsync: true)`}</code></pre>
<p>
  The path is relative to the <code>.ron</code>; a <code>.arbor/studio.toml</code> with a default and per-glob overrides works instead. Bennu then marks:
</p>
<ul>
  <li>a <strong>field the type does not have</strong> (with <em>did you mean</em>), and an <strong>unknown variant</strong> — warnings;</li>
  <li>a <strong>required field the document leaves out</strong> — an info on the struct, since a type that is <code>#[serde(default)]</code> as a whole makes them all optional;</li>
  <li>a <strong>string where a number goes</strong>, and the like — a warning.</li>
</ul>
<p>
  Serde's <code>rename</code>, <code>rename_all</code>, <code>alias</code>, <code>default</code> and <code>flatten</code> on fields are honoured; <code>Option</code> accepts <code>Some(…)</code>,
  <code>None</code> or a bare value. The check runs after you pause typing, reads the crate once and remembers it for a minute (and again when the <code>.rs</code> named by the directive is saved).
  A directive that cannot be followed — no crate, no such type — is marked on the directive line. Bevy scene files (<code>.scn.ron</code>) name types by path rather than being one type,
  so they get the syntax check only.
</p>

<h2><code>package.json</code></h2>
<p>
  Recognised by <strong>name</strong>, so a <code>tsconfig.json</code> stays ordinary JSON and a manifest under <code>node_modules</code> is left alone. On top of the
  JSON colouring it gets what the syntax cannot say:
</p>
<dl class="meta-grid">
  <dt>Sections as headings</dt>
  <dd><code>scripts</code>, the four dependency sections, <code>engines</code>, <code>exports</code> — landmarks instead of four hundred identical strings. A script's command, the one string that is code, is coloured as code.</dd>
  <dt>How pinned a version is</dt>
  <dd>Three colours and no more: a range that <em>floats</em> on install (<code>^5.0.0</code>, <code>~2.1</code>, a comparator), one <em>pinned</em> (<code>5.0.0</code>), and one not from the registry (<code>workspace:*</code>, <code>file:../lib</code>, a git URL).</dd>
  <dt>Run a script from its line</dt>
  <dd>Each <code>scripts</code> entry has a ▶ naming the command it runs — <code>pnpm dev</code>, not <em>Run</em>. The package manager is read off the lockfile (<code>bun.lockb</code>, <code>pnpm-lock.yaml</code>, <code>yarn.lock</code>, else npm). Output goes to the Run console, and a workspace member's script runs in its directory.</dd>
  <dt>A dependency that is behind</dt>
  <dd>An <em>↑ 6.0.0 available</em> offer, as in a <code>Cargo.toml</code>, writing the version in place — only for <code>^</code>, <code>~</code> and exact versions, never a comparator range, an alternation, a dist-tag or a <code>workspace:</code>, <code>file:</code> or git dependency. The lookups share the <em>Look crates up online</em> setting and its cache.</dd>
</dl>

<h2>merula <code>.merula</code> patterns</h2>
<p>
  A piece of music for <strong>Merula</strong>, highlighted with <em>the grammar Merula's own editor uses</em>, so a file looks the same in both windows, mini-notation
  included: notes and chords share the pitch colour, sound names the other, the island brackets and a <code>$splice</code> mark where a pattern meets host code, and
  <code>~</code> / <code>_</code> stay muted so a dense pattern reads as its sounds.
</p>
<p>
  <strong>Folding</strong> collapses a call's arguments — so a whole track inside <code>tracks(…)</code> folds away — a <code>meta &#123; … &#125;</code> block, and a
  block comment. <kbd>Ctrl</kbd> + <kbd>/</kbd> toggles a <code>//</code> comment.
</p>
<p>
  <strong>Structure</strong> lists the file the way Merula's Outline does: imports, <code>let</code> constants and <code>fn</code>s, then each <code>track</code> with its
  <code>section</code>s nested under it; click a row to jump.
</p>
<p>
  <strong>Play</strong> runs the open file on Merula's audio engine: the ▶ in the gutter's first line, <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>C</kbd> or
  <kbd>Shift</kbd> + <kbd>F10</kbd>, or <em>Merula: Play this file</em> in the palette. The buffer is what plays, saved or not. The engine starts on the first play and
  ends with this window. Each play is a Run console tab: the engine's log, evaluation errors as <code>file:line:col</code> links, and how it ended. ■ in the gutter,
  the same chord, <em>Merula: Stop</em> or the console's Stop ends it. One file plays at a time — playing another replaces it, and so does anything Merula's own window is playing.
</p>
<Callout variant="info" title="Completion and hover are Merula's">
  They come from the DSL catalogue the audio backend serves, which Bennu does not keep running while you edit. Open the file in Merula for those; play it from here beside the rest of the project.
</Callout>

<h2>geode <code>.dig</code> scripts</h2>
<p>
  A mole program for <strong>geode</strong> — indentation-delimited, with a fixed set of host builtins — parsed with geode's own grammar. Highlighting and
  <strong>folding</strong> — a <code>fn</code>, <code>if</code>, <code>while</code>, <code>for</code>, <code>match</code> or <code>struct</code> body, multi-line lists and
  maps — work from the tree, and <kbd>Ctrl</kbd> + <kbd>/</kbd> toggles a <code>#</code> comment.
</p>
<p>The vocabulary is <strong>closed</strong>, so completion and hover are answered locally, with no index and no waiting:</p>
<ul>
  <li><strong>Completion</strong> offers the builtins, reserved words, namespaces, and the <code>fn</code>, <code>struct</code> and <code>let</code> names of the file.
    After <code>Crystal.</code>, <code>Tool.</code>, <code>Tick.</code>, <code>Speed.</code> or <code>Item.</code>, <strong>that namespace's members and nothing
    else</strong>; after a dot on anything else, the <strong>collection methods</strong> of both lists and maps, each labelled — without type inference both are true.
    An <code>import</code> line is not completed: a module is a library unlocked in the shop, not a file.</li>
  <li><strong>Hover</strong> shows the signature and the full explanation with its examples — the game's own help text, so <code>ripe_left()</code> explains the enormous
    number and <code>block_size()</code> warns that above 1 also means a wall. A member is looked up <em>with</em> its namespace, so <code>Speed.MAX_VALUE</code> and
    <code>Tick.MAX_VALUE</code> never swap texts. Over a name the language does not own, hover is silent.</li>
</ul>

<h2>Jinja templates</h2>
<p>
  A <code>.jinja</code>, <code>.jinja2</code> or <code>.j2</code> file is coloured as the language it generates, with its tags on top: <code>OrderTest.java.jinja</code>
  is Java, <code>page.html.jinja</code> HTML. The name says which — Java, Kotlin, Rust, SQL, Go, Lua, XML, HTML and JSP, YAML, properties, TOML, JSON, CSS, Python,
  JavaScript, shell — and one whose name does not say is text with coloured tags. Each tag sits on a faint ground of its own, so the output and the logic writing it read as two layers, and the file wears the Jinja
  mark in the tree.
</p>
<ul>
  <li>Inside a tag, completion offers the statement names after <code>{'{%'}</code>, the filters after <code>|</code>, the tests after <code>is</code>, and the names the
    template binds with <code>set</code> and <code>for</code> — plus <code>loop</code> inside a loop. Hovering any of them says what it is.</li>
  <li>A code template also completes and explains the data its kind is rendered with, and the eye button previews what it renders beside the source — see
    <strong>Code templates</strong>.</li>
  <li><kbd>Ctrl</kbd> + <kbd>/</kbd> comments a line out with <code>{'{# … #}'}</code>.</li>
  <li>In Markdown, a fence marked <code>jinja</code> is coloured as a template, and one marked with the language it writes — <code>java.jinja</code>,
    <code>yml.jinja</code> — as a template that writes it.</li>
</ul>
