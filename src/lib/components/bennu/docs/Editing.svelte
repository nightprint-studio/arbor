<script lang="ts">
  /**
   * The editor: what a file looks like and does once it is open — languages, tabs, Markdown, folding, the surface,
   * formatting, imports, hints, pasting into strings, saving, and files changed underneath you. Moving around is
   * Navigation; what is offered while typing is Completion.
   */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
  import { highlightCode } from '$lib/utils/highlight';
</script>

<span class="eyebrow">Editor</span>
<h1>The editor</h1>

<p class="doc-lead">
  What a file looks like and does once it is open — highlighting, folding, guides, the overview ruler, and what
  happens when you save it or when something else changes it underneath you. Moving <em>around</em> the code is
  <strong>Navigation</strong>; what the editor offers as you type is <strong>Completion</strong>.
</p>

<h2>Languages</h2>
<p>How much the editor knows about a file depends on the language, in four tiers:</p>
<table>
  <thead><tr><th>Tier</th><th>Languages</th><th>What you get</th></tr></thead>
  <tbody>
    <tr>
      <td><strong>A real grammar</strong></td>
      <td>Java, JSP, <code>.dig</code></td>
      <td>Semantic highlighting and folding. Java and JSP add navigation and index-backed completion; <code>.dig</code>
        completes from its own vocabulary.</td>
    </tr>
    <tr>
      <td><strong>Highlight and fold</strong></td>
      <td>HTML, JSON</td>
      <td>Colour and folding.</td>
    </tr>
    <tr>
      <td><strong>Ready for a server</strong></td>
      <td>Rust, C, C++, Python, Lua, Go</td>
      <td>A colouring mode of their own, so a <code>.py</code> build script, a plugin's <code>main.lua</code> or a
        <code>.cpp</code> beside a JNI library reads as code with no server at all — and gains completion, hover and
        semantic colour the moment clangd, pyright, lua-language-server or gopls is installed.</td>
    </tr>
    <tr>
      <td><strong>Colour only</strong></td>
      <td>TOML, RON, XML, YAML, <code>.properties</code>, CSS/SCSS/LESS, JavaScript/TypeScript, shell, Windows batch
        (<code>.bat</code>, <code>.cmd</code>), Dockerfile, SQL</td>
      <td>Highlighting. Navigation and completion want a language server, and until one is wired those actions are
        hidden rather than offered and silent.</td>
    </tr>
  </tbody>
</table>
<p>Markdown is a case of its own — below. A few languages have details worth knowing:</p>
<dl class="meta-grid">
  <dt>Dockerfile</dt>
  <dd>
    Matched by <em>name</em>, so <code>Dockerfile</code>, the <code>Dockerfile.dev</code> a project gains once it builds more
    than one image, <code>api.dockerfile</code> and Podman's <code>Containerfile</code> all read the same.
  </dd>
  <dt>DTD</dt>
  <dd>
    <code>.dtd</code>, and the <code>.ent</code> and <code>.mod</code> fragments a large one is split into, have a mode of
    their own. A DTD is not XML — <code>&lt;!ELEMENT</code> is a malformed tag to an XML highlighter — and it is what the
    <code>struts.xml</code>s and <code>.tld</code>s of a legacy project are written against. The declarations, the name
    each one <em>declares</em> and the parameter entities (<code>%common;</code>) a real DTD is mostly made of each read apart.
  </dd>
  <dt>SQL</dt>
  <dd>
    Highlighted per <strong>dialect</strong>, because the engines disagree about quoting: Oracle's <code>q'[…]'</code> and
    PostgreSQL's <code>$$ … $$</code> are each a broken string under the other's rules, and getting it wrong paints the rest
    of the file as one literal. Nothing in a <code>.sql</code> file says which engine it targets, so it is a setting —
    <strong>Settings → Editor → SQL → Dialect</strong>. The default, <em>Portable</em>, uses the rules valid on both.
    A <code>.sql</code> file also <strong>folds</strong>: <code>CREATE FUNCTION / PROCEDURE / TRIGGER / VIEW / TABLE / INDEX /
    PACKAGE / TYPE</code>, <code>DO $ … $</code> and <code>BEGIN … END</code> blocks get a gutter arrow, and the collapsed
    line says what it hides (<code>select a, b from t ⋯ (12 lines)</code>). Where a block ends is read from the parsed text, so
    an <code>END</code> inside a string or a comment never closes one, and half-typed text does not fold. Subqueries and
    <code>WITH x AS ( … )</code> bodies fold too once <strong>Settings → Folding → Fold subqueries and CTEs</strong> is on. The
    fold commands (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>[</kbd> / <kbd>]</kbd>, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>[</kbd> / <kbd>]</kbd>)
    and the Command Palette's <em>Fold this block</em> / <em>Fold all blocks</em> work here as in any other file.
  </dd>
</dl>

<h2>Tabs</h2>
<ul>
  <li>A file opened from the <strong>Project</strong> tree or a <strong>Find in project</strong> hit joins the tab strip.</li>
  <li>A click switches tabs; the <strong>×</strong> closes one, and a neighbour takes the focus.</li>
  <li>A tab keeps its cursor, its scroll position and its <strong>undo history</strong> while it is open, so coming back to
    a file lands you where you left it and <kbd>Ctrl/Cmd</kbd> + <kbd>Z</kbd> still takes back what you typed there. That holds
    across switching to another project of the workspace and across closing Arbor: the cursor and scroll are part of the saved session, and the undo history is
    kept on disk — but only while the file is the same text it was, so a file changed outside Arbor in the meantime reopens without it. Closing the tab lets
    them go.</li>
  <li><strong>Drag a tab</strong> to reorder it: the tab you hold follows the pointer while the ones it passes slide aside, so
    what you see is the order you will get. <kbd>Esc</kbd> cancels.</li>
</ul>

<h2>Two editors side by side</h2>
<p>
  The editor splits in two, each side with its own tab strip. <strong>Drag a tab</strong> out of its strip: over a lone editor a
  <em>Split right</em> zone appears at its right edge, and over a split the other pane lights up — release to move the tab there.
  The same moves are in the command palette (<strong>Editor: move tab to the other pane</strong>, <strong>focus the other pane</strong>,
  <strong>close split</strong>). Drag the divider to resize it, or focus it and use <kbd>←</kbd> / <kbd>→</kbd>; double-click puts it back in the middle.
</p>
<ul>
  <li>A file is open on <strong>one side at a time</strong>, so moving a tab moves the file, and opening a file that is already open on the other
    side takes you to it — two views of one buffer would each keep their own undo history.</li>
  <li>The side with the caret is the one <kbd>Shift</kbd> + <kbd>F6</kbd>, <kbd>Alt</kbd> + <kbd>Enter</kbd>, the status bar and the palette commands act on.</li>
  <li>Closing the last tab of a side, or <strong>close split</strong>, gives you one editor again. The split — which tabs are on which side, and each side's active tab — is remembered across a restart; the divider's position is not.</li>
</ul>

<h2>Markdown</h2>
<p>
  A <code>.md</code> opens <strong>rendered</strong>, in the same live-preview editor Garrulus's notes use: headings are
  sized, links read as their titles, tables are tables, images and video appear, and fenced code is highlighted by language —
  including the ones this app is built around and no Markdown renderer has heard of: <code>dig</code>, <code>merula</code>,
  <code>wgsl</code>, <code>ron</code>.
</p>
<p>
  It is still the file and still an editor: put the caret on a line and that line shows its markup, so a typo is fixed where
  you found it. The button in the toolbar — or <em>Markdown: edit the source</em> in the command palette — switches to the
  code editor for when the markup itself is the work, and the choice is remembered.
</p>
<p>
  The <strong>source</strong> view colours its fences from the same vocabulary: a <code>bash</code>, <code>sh</code>,
  <code>zsh</code> or <code>console</code> block reads as shell in either view, a <code>bat</code>, <code>cmd</code> or
  <code>batch</code> one as Windows batch, and so do <code>java</code>, <code>xml</code>, <code>yaml</code>,
  <code>dockerfile</code> and the rest of what a README quotes.
</p>

<h3>Alerts</h3>
<p>An alert renders as a callout — a coloured band with an icon and a title:</p>
<pre><code>{@html highlightCode(`> [!WARNING]
> Deploying this on a Friday is how the weekend ends.`, 'markdown')}</code></pre>
<p>
  GitHub's five (<code>NOTE</code>, <code>TIP</code>, <code>IMPORTANT</code>, <code>WARNING</code>, <code>CAUTION</code>)
  and the Obsidian words that mean the same things (<code>info</code>, <code>hint</code>, <code>success</code>,
  <code>attention</code>, <code>danger</code>, <code>question</code>, <code>example</code>, <code>quote</code>) are
  recognised, in any case. Anything written after the marker becomes the callout's title.
</p>

<h3>Formatting</h3>
<p>
  In the live preview a thin strip above the text formats what the caret is in: bold, italic, strikethrough, highlight,
  inline code, a heading level, quote, bulleted / numbered / task list, link and code block. The buttons are
  <strong>toggles that follow the caret</strong> — bold is drawn pressed when the caret is inside bold text, and pressing it
  again takes the bold off. The same actions have chords: <kbd>Alt</kbd>+<kbd>B</kbd> bold, <kbd>Alt</kbd>+<kbd>I</kbd> italic,
  <kbd>Alt</kbd>+<kbd>S</kbd> strikethrough, <kbd>Alt</kbd>+<kbd>H</kbd> highlight, <kbd>Alt</kbd>+<kbd>C</kbd> code,
  <kbd>Alt</kbd>+<kbd>L</kbd> link, <kbd>Alt</kbd>+<kbd>Q</kbd> quote (again: callout, again: plain) and
  <kbd>Alt</kbd>+<kbd>T</kbd> task.
</p>

<h3>Tables</h3>
<p>
  <strong>A table stays a table.</strong> Click a cell and you edit that cell — only the cell you are in shows its markdown,
  everything around it stays rendered. The strip under the table adds and removes rows and columns and sets a column's
  alignment; <kbd>Tab</kbd> and <kbd>Enter</kbd> walk the grid and <kbd>Esc</kbd> leaves it. The toolbar's
  <strong>⊞</strong> inserts a new one — point at the grid to say how big.
</p>
<Callout variant="info" title="An edited table is normalised">
  Editing a table rewrites its markdown with one space each side of every cell, so a hand-aligned table loses its padding the
  first time it is edited here.
</Callout>

<h3>Links</h3>
<dl class="meta-grid">
  <dt>Following one</dt>
  <dd>
    <kbd>Ctrl</kbd> / <kbd>Cmd</kbd> + click — the gesture that follows a symbol in code. An <code>http</code> link opens in
    the browser; a path opens the file in a tab, resolved against the document's own folder, so <code>./notes/api.md</code>
    means the one beside it; a <code>#anchor</code> jumps to that heading, in this file or the one it opens. Bare URLs count,
    both <code>&lt;https://…&gt;</code> and one written on its own. A plain click puts the caret where you clicked, and the hand
    cursor appears only while the key is held, so it never promises a jump a click alone won't make.
  </dd>
  <dt>Writing one</dt>
  <dd>
    Typing <code>](</code> offers every file in the project, written relative to this document, and every heading in it —
    from the list the jump reads, so an id that is offered lands. Typing <code>#</code> first narrows it to the headings,
    each showing its title beside its id.
  </dd>
</dl>
<p>
  <strong>A heading needs no id: its text is one.</strong> Lower-cased, punctuation dropped, spaces turned into dashes —
  GitHub's rule, character for character, so an anchor copied from a table of contents generated there lands:
</p>
<table>
  <thead><tr><th>Heading</th><th>Answers to</th></tr></thead>
  <tbody>
    <tr><td><code>## Perché il CST</code></td><td><code>#perché-il-cst</code>, and <code>#perche-il-cst</code> — accents may be left out</td></tr>
    <tr><td><code>## Titolo</code>, twice</td><td><code>#titolo</code> and <code>#titolo-1</code></td></tr>
    <tr><td><code>## Pipelines — CI / CD</code></td><td><code>#pipelines--ci--cd</code>, and <code>#pipelines-ci-cd</code> without the doubled dashes</td></tr>
  </tbody>
</table>
<p>
  An underlined heading has an id like any other, a <code>path.md#anchor</code> works the same way in the file it opens, and a
  <code>#</code> comment inside a fenced code block is never mistaken for a heading.
</p>

<h3>Diagrams</h3>
<p>
  A <code>mermaid</code> fence is <strong>drawn</strong> — flowcharts, sequence diagrams, state machines — in the theme's own
  colours. The caret inside it brings the source back, <strong>highlighted</strong>: the arrows, the node labels and the
  diagram type each read apart. A <code>.mmd</code> file opens with the same colouring, and a diagram that does not parse says
  so where the picture would have been, in mermaid's words, naming the line.
</p>

<h3>Markdown in comments</h3>
<p>
  In <strong>Rust</strong> and <strong>Patina</strong> files, a run of whole-line <code>//</code>, <code>///</code> or <code>//!</code>
  comments with the same indentation is a Markdown document, drawn the way the Markdown editor draws one — headings, emphasis,
  lists, callouts, fenced code, diagrams and editable tables. The <code>//</code> shows only on the caret's line, and a table
  edited cell by cell keeps it when written back. A comment after code on the same line stays plain text.
</p>

<h2>Find and replace</h2>
<p>
  <kbd>Ctrl+F</kbd> opens a slim bar in the editor's top-right corner, over the code rather than above it. The word under a selection fills the field, every change
  re-runs the search and the editor jumps to the first match from the caret, and the counter inside the field says which match you are on (<code>3/8</code>).
  The three keys at the end of the field switch <strong>match case</strong>, <strong>whole word</strong> and <strong>regular expression</strong>.
</p>
<ul>
  <li><kbd>Enter</kbd> / <kbd>Shift+Enter</kbd> — next / previous match. <kbd>Esc</kbd> closes the bar and returns to the code.</li>
  <li><kbd>Alt+C</kbd>, <kbd>Alt+W</kbd>, <kbd>Alt+X</kbd> — match case, whole word, regular expression.</li>
  <li><kbd>Alt+P</kbd> — shows the replace row (<kbd>Ctrl+H</kbd> is the type hierarchy). There, <kbd>Enter</kbd> replaces the current match and <kbd>Ctrl+Enter</kbd> replaces all.</li>
  <li>The magnifier hands the query to <strong>Find in files</strong> (<kbd>Ctrl+Shift+F</kbd>).</li>
</ul>
<p>
  The other occurrences of a selected word are outlined too, so a variable's uses read at a glance without opening the bar.
</p>

<h2>The editor's context menu</h2>
<p>
  Every entry carries the colour of what it does — navigation, refactoring, generation, history. <strong>Refactor</strong> is one submenu with
  everything that can reshape the code at the caret or the selection: rename, the extract, inline and move refactorings, add parameter and
  convert case. A refactoring that cannot be done where the caret is stays in the list, greyed, with the reason — the same rows
  <kbd>Alt</kbd>+<kbd>Enter</kbd> shows. <strong>Generate</strong> is one submenu with every way to write code.
</p>

<h2>Folding</h2>
<p>
  Braced blocks — classes, methods, blocks — and block comments fold from the gutter chevrons, keeping the head line visible.
  In an indentation-delimited language like <code>.dig</code> the body folds from the end of its header line instead. Folding is
  computed live from the syntax tree, with no indexing needed.
</p>
<Callout variant="tip" title="Collapse the comments as a file opens">
  <strong>Settings → Editor → Folding</strong> can fold a file's block comments on opening — the licence header and the
  documentation above every method, which on a legacy file can be most of the screen. It is an opening state, not a rule:
  nothing folds again what you unfold. The same section turns the gutter off entirely.
</Callout>
<p>
  The <strong>import block</strong> folds as one region — collapsed it reads <code>import …</code> on the line of the first import — and
  starts collapsed when a file opens (<strong>Settings → Java → Editor aids → Fold imports by default</strong>). Whatever you fold or
  unfold stays exactly so, per tab, until the tab is closed. Opening a region animates the lines it uncovers, and the chevrons
  turn; both follow the application's animation setting.
</p>

<h2>What the surface shows</h2>
<div class="feature-grid">
  <div class="feature-card">
    <div class="fc-eyebrow">Settings → Editor → Appearance</div>
    <div class="fc-title">Appearance</div>
    <div class="fc-desc">The font size, the line-number gutter, the tint on the caret's line, word wrap, and spaces and tabs drawn as glyphs — each applied to the file already in front of you.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Palette → Convert Case · <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>W</kbd></div>
    <div class="fc-title">Convert case</div>
    <div class="fc-desc">Rewrite the selection, or the name at the caret (each cursor of a multi-cursor selection), as camelCase, PascalCase, snake_case, SCREAMING_SNAKE_CASE, kebab-case, lowercase, UPPERCASE or Title Case — from the palette, the editor's context menu (<strong>Refactor › Convert Case</strong>), or the shortcut, which moves it one step round the first five. Words break at separators, humps and the end of an acronym (<code>HTTPServer</code> → <code>http_server</code>); digits stay with their word. The result stays selected, so pressing again goes on. It is a text change, not a rename: use <em>Rename</em> to change a declared name everywhere.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Settings → Editor → Caret</div>
    <div class="fc-title">The caret</div>
    <div class="fc-desc">A two-pixel line in the theme's caret colour, with a hairline halo so it stands out from the tinted current line and the selection. You can make it a block or an underline, thin or thick, blink smoothly or not at all, and take the accent or a <code>#rrggbb</code> colour. Every cursor of a multi-cursor selection looks the same. The shared code editors elsewhere in the app use the default look.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Always on</div>
    <div class="fc-title">Rainbow brackets</div>
    <div class="fc-desc">Every <code>()</code>, <code>[]</code> and <code>&#123;&#125;</code> is tinted by nesting depth, a matching pair sharing a colour. Brackets inside strings and comments are left alone.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Settings → Editor → Indentation guides</div>
    <div class="fc-title">Indentation guides</div>
    <div class="fc-desc">A line per indent level, in the colour of the bracket that opens the block; the block the caret is in is fully highlighted.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Settings → Editor → Sticky scroll</div>
    <div class="fc-title">Sticky scroll</div>
    <div class="fc-desc">Scrolling into a long body pins the enclosing declarations — the class, then the method — to the top. Click a pinned line to jump back to it.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Settings → Editor → Scrollbar overview</div>
    <div class="fc-title">Scrollbar overview</div>
    <div class="fc-desc">Every error and warning is a bar at its place in the file. Hover to preview that spot, drag to scroll, click a mark to put the caret there ready for a quick fix.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">The top-right corner</div>
    <div class="fc-title">File health</div>
    <div class="fc-desc">The file's error and warning counts — a green check when it is clean — mirroring the marks on the overview strip.</div>
  </div>
</div>
<p>
  The overview marks include the <strong>compiler's</strong> errors and warnings, not only the live analysis: after a build,
  whatever <code>javac</code>, Maven or <code>cargo</code> reported for the open file is a mark on the strip and a squiggle on the
  line. A rebuild replaces them, so a fixed error clears its mark.
</p>

<h2>Indentation</h2>
<p>
  The footer shows the active indentation as <em>Spaces: N</em> or <em>Tab Size: N</em>. Click it — or focus it and press
  <kbd>↑</kbd>/<kbd>↓</kbd> — to switch between <strong>spaces and tabs</strong> and pick the <strong>tab width</strong>
  (2, 4 or 8). The change applies to the open editor at once.
</p>

<h3>Enter in Java</h3>
<p>
  <kbd>Enter</kbd> starts the new line where the code's structure puts it, in that same indentation, and drops the whitespace
  left around the break:
</p>
<table>
  <thead><tr><th>After</th><th>The new line</th></tr></thead>
  <tbody>
    <tr><td><code>&#123;</code></td><td>One level in. Between <code>&#123;</code> and <code>&#125;</code> the brace moves to a line of its own at the outer level.</td></tr>
    <tr><td>A finished statement, <code>&#125;</code>, an annotation</td><td>The same level as that statement.</td></tr>
    <tr><td>An unfinished statement — an operator, <code>=</code>, <code>-&gt;</code>, a call chain</td><td>Two levels in from where the statement starts, until its <code>;</code>.</td></tr>
    <tr><td>An open <code>(</code></td><td>Two levels in from the line of the parenthesis.</td></tr>
    <tr><td><code>if (…)</code>, <code>for (…)</code>, <code>while (…)</code>, <code>else</code> with no brace</td><td>One level in; after that single statement, back out.</td></tr>
    <tr><td><code>case X:</code>, <code>case X -&gt;</code></td><td>One level in from the label.</td></tr>
  </tbody>
</table>
<p>
  A blank line is indented for where it is, not copied from the line above. Typing <code>&#125;</code>, <code>)</code> or a
  <code>case</code> label at the start of a line moves it to its level — labels outdented from their statements or not, as
  <strong>Settings → Java → Code Style → Formatter</strong> says.
</p>
<p>
  In a comment, <kbd>Enter</kbd> after <code>/**</code> writes the closing <code>*/</code> below the caret, and inside a Javadoc
  or <code>/* */</code> each new line starts with an aligned <code>*</code>. Splitting a <code>//</code> comment starts the rest
  with <code>//</code> too. Inside a string or a text block, the line keeps its indentation.
</p>

<h2>Reformat</h2>
<p>
  <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>F</kbd> reformats the open file. A language with a <strong>language server</strong> is
  formatted by it — Rust by <code>rustfmt</code>, reading the project's own <code>rustfmt.toml</code> or <code>.prettierrc</code>,
  where the team and the CI read it from. <strong>Java</strong> is formatted by Bennu:
</p>
<ul>
  <li>every line re-indented to its nesting;</li>
  <li>trailing whitespace stripped;</li>
  <li>runs of blank lines collapsed.</li>
</ul>
<p>
  That is all it does until you ask for more: <strong>Settings → Java → Formatter</strong> has every option — braces, spacing,
  wrapping, imports, annotations, comments — with a live preview, a style per project, and detection from the code already there.
  With text selected the same key formats just the selection, and a file can be formatted when it is saved. The <em>Formatter</em>
  page of this documentation describes it all.
</p>
<Callout variant="info" title="Opt-in by design">
  Out of the box it never rewraps a long line, reorders anything, adds or removes braces, or changes the spacing inside an
  expression. Those are the rules that can be wrong — <code>a &lt; b</code> and <code>Map&lt;K, V&gt;</code> differ by context,
  <code>-1</code> and <code>a - 1</code> by parse — so each one is a choice you make. Comments and text blocks are left exactly as
  written, and a file that does not parse still formats.
</Callout>

<h2>Code written for you</h2>
<p>
  Whatever Bennu writes into a Java file follows <strong>Settings → Java → Code Style</strong>: Generate, code templates,
  quick fixes (<em>Create method</em>, <em>Add parameter</em>, a constructor for <code>final</code> fields), refactorings
  (<em>Extract variable</em>, <em>Extract method</em>, <em>Replace if chain with switch</em>), <em>Implement / Override</em>, the
  getters an interface's fields become, postfix templates, the members completion and ghost text offer (a constructor,
  <code>equals</code> included), short commands, the generators and the entity made from a table.
</p>
<ul>
  <li><strong>Final generated params and locals</strong> — parameters are <code>final</code> wherever a method has a body;
    an abstract or interface method's are not, since the modifier means nothing there.</li>
  <li><strong>Use Lombok val</strong> / <strong>Use var</strong> — a local that is introduced (<em>Extract variable</em>,
    <code>.var</code>, <code>.for</code>) is declared with <code>val</code> where the project has Lombok, <code>var</code> from Java 10,
    else its type. Where the type comes from what is expected of the value — <code>stream.collect(Collectors.toList())</code> —
    the type is written, because <code>var</code> would infer a different one.</li>
  <li><strong>Blank line between members</strong> — between the methods <em>Implement / Override</em> and the interface getters
    write, and between an entity's accessors.</li>
  <li><strong>Switch with return</strong> — in a project on Java 14 or later, <em>Replace if chain with switch</em> writes arrow arms,
    <code>case 1 -&gt; &#123; … &#125;</code>, with no <code>break</code>; before Java 14 it writes the colon form, which is all that compiles there.</li>
</ul>

<h2>Optimize imports</h2>
<p>
  <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>O</kbd> on a Java file drops the imports the file does not use and puts the rest in
  order: everything else first, then <code>javax</code> and <code>java</code>, then the static imports — alphabetical inside each
  group, a blank line between groups, duplicates collapsed, as one undo step.
</p>
<pre><code>{@html highlightCode(`import java.util.List;
import org.slf4j.Logger;
import static org.junit.Assert.assertEquals;
import com.acme.Order;
import java.util.List;`, 'java')}</code></pre>
<pre><code>{@html highlightCode(`import com.acme.Order;
import org.slf4j.Logger;

import java.util.List;

import static org.junit.Assert.assertEquals;`, 'java')}</code></pre>
<p>
  What counts as unused is the judgement the <code>unused-import</code> warning makes, so the command and the squiggle can never
  disagree — and it inherits that caution: an import named only in a Javadoc counts as used, and a <code>static</code> or wildcard
  import is never removed, only moved. It will not fold imports of one package into a wildcard, which can change what a simple name
  resolves to, and it will not add a missing import — that is <kbd>Alt</kbd> + <kbd>Enter</kbd>'s.
</p>
<Callout variant="info" title="A comment among the imports stops it">
  A comment sits above the import it was written for, and reordering would strand it above another — so such a file is left alone.
</Callout>
<h3>Over a whole project or module</h3>
<p>
  <em>Optimize imports in project…</em> in the command palette, or <em>Optimize imports…</em> in the right-click menu of a folder in
  the project tree (or of the tree's empty space, for the whole project), applies the same rule to every Java file under a folder.
  The dialog lists the files that would change and how many imports each loses; <em>Change…</em> narrows it to a module or any other
  folder. Nothing is written until <kbd>Ctrl</kbd> + <kbd>Enter</kbd>, a file that changed on disk since the list was built is
  skipped, and files with unsaved edits are left out and named. Build output and dependency folders are never entered.
</p>

<h2>Parameter and inlay hints</h2>
<p>
  <kbd>Ctrl</kbd>+<kbd>P</kbd> inside a call's argument list (or <em>Parameter info</em> in the command palette) shows a tooltip
  above the line with the <strong>signature</strong> and the argument you are on picked out, following the commas as you type.
  It never opens by itself; <kbd>Esc</kbd> closes it, and so does moving the caret out of the call. Bennu answers it for Java,
  the language server for everything else.
</p>
<p>
  It describes the <em>call</em>, not the declaration: the receiver's type arguments are filled in, so
  <code>Optional&lt;PathPattern&gt;.orElseThrow(…)</code> reads <code>: PathPattern</code> rather than <code>: T</code>. A type
  variable the receiver does not bind — one the call's own arguments decide — stays as written.
</p>
<p><strong>Inlay hints</strong> (Settings → Java → Editor aids) draw what the code does not say:</p>
<ul class="prop-list">
  <li><strong>Parameter names</strong><code>transfer(source: from, target: to, amount: 500)</code> — in front of each argument that does not already carry the name</li>
  <li><strong>Inferred types</strong>what a <code>var</code> or a Lombok <code>val</code> was inferred as</li>
  <li><strong>Lambda parameters</strong><code>rows.forEach(row: String -&gt; …)</code> — for one written without a type</li>
</ul>
<p>
  They are not part of the file: the caret cannot land in one, they are not copied with a selection, and no offset shifts. An
  argument that already says the name, a lambda or a long expression is left alone. <strong>Rest the pointer on a parameter
  name</strong> and it shows the type the parameter is declared with.
</p>
<p>
  The type hint includes the <strong>primitives</strong>, which are the hardest to work out from the line:
  <code>var n = path.indexOf('/')</code> is an <code>int</code>, <code>var half = a / 2</code> an <code>int</code> and not a
  <code>double</code>, <code>var c = chars[i]</code> a <code>char</code>. A type the engine cannot work out gets no hint rather
  than a guess — a hint reads as though the compiler had said it.
</p>
<p>
  An <strong>overloaded</strong> method still gets its names when the arguments settle which overload it is:
  <code>addAllowedMethod("*")</code> against <code>(HttpMethod)</code> and <code>(String)</code> is decided by the literal. When
  they do not — an argument whose type does not resolve, a <code>null</code> that fits both — the call gets no names, because a
  name from the wrong overload is a claim about the code that is not true.
</p>
<Callout variant="tip" title="A library's parameter names come from its sources">
  They appear once the sources are on disk — the JDK's own, and any dependency whose sources you fetched with the decompiled
  view's <em>Download sources</em>. A class file carries no parameter names unless compiled with <code>-parameters</code>, which
  almost no published jar is, and a decompiled stub's <code>arg0</code> is the decompiler's placeholder. Sources fetched while
  you work take effect at once, in every file that calls that library.
</Callout>

<h2>Emmet</h2>
<p>
  In JSP and HTML files, type an <strong>Emmet abbreviation</strong> and press <kbd>Tab</kbd> to expand it into markup. When the
  caret is not on a valid abbreviation, <kbd>Tab</kbd> indents as usual.
</p>
<table>
  <thead><tr><th>Typed</th><th>Becomes</th></tr></thead>
  <tbody>
    <tr><td><code>ul&gt;li.item*3</code></td><td>a list of three items</td></tr>
    <tr><td><code>div#app</code></td><td>a div with an id</td></tr>
    <tr><td><code>a[href]</code></td><td>a link</td></tr>
  </tbody>
</table>

<h2>Brackets and quotes</h2>
<p>
  <code>(</code>, <code>[</code> and <code>&#123;</code> insert their closing half when the caret is followed by whitespace, the end
  of the line or another closer; typing the closer over one steps past it, and <kbd>Backspace</kbd> between an empty pair
  removes both. The bracket matching the one at the caret is underlined.
</p>
<p><strong>With a selection</strong>, typing an opener wraps it instead of replacing it — and in Java that includes <code>&lt;</code>:</p>
<table>
  <thead><tr><th>Selected</th><th>Typed</th><th>Becomes</th></tr></thead>
  <tbody>
    <tr><td><code>String</code></td><td><code>&lt;</code></td><td><code>&lt;String&gt;</code></td></tr>
    <tr><td><code>a + b</code></td><td><code>(</code></td><td><code>(a + b)</code></td></tr>
    <tr><td><code>name</code></td><td><code>"</code></td><td><code>"name"</code></td></tr>
  </tbody>
</table>
<p>
  Without a selection <code>&lt;</code> is just typed: the same character opens a type argument list and a comparison, so there is
  no right closer to guess.
</p>
<p>In Java, <code>"</code> and <code>'</code> pair only where a literal can start:</p>
<ul>
  <li>in code — never inside a string, a character literal or a comment, where a quote is text;</li>
  <li>not straight after a letter, a digit or another quote, and only when what follows is whitespace, the end of the line, or
    <code>)</code> <code>]</code> <code>&#125;</code> <code>,</code> <code>;</code>.</li>
</ul>
<p>
  Typing the quote that closes the literal you are in steps over it, and <kbd>Backspace</kbd> inside an empty <code>""</code> or
  <code>''</code> removes both quotes. A third <code>"</code> after an empty <code>""</code> opens a <strong>text block</strong>,
  with the caret on its own indented line and the closing delimiter below it:
</p>
<pre><code>{@html highlightCode(`String html = """
        |
        """;`, 'java')}</code></pre>

<h2>Pasting into a string</h2>
<p>
  Paste inside a Java <code>"…"</code> and the text is <strong>escaped</strong> as it lands: quotes and backslashes are escaped,
  tabs become <code>\t</code>. Something that <strong>spans several lines</strong> becomes concatenated literals, one per line,
  aligned under the opening quote and joined with <code>+</code> — the shape you would have typed, since a <code>"…"</code>
  cannot span lines in Java:
</p>
<pre><code>{@html highlightCode(`String q = "SELECT *\\n" +
           "FROM \\"user\\"";`, 'java')}</code></pre>
<ul>
  <li>In a <strong>text block</strong> (<code>"""</code>) newlines stay newlines, pasted lines are indented to match the block, and
    only the quotes that would close it early are escaped.</li>
  <li>In a <code>'…'</code> character literal the text is escaped and never split.</li>
  <li>Everywhere else — in code, in a comment, just past the closing quote — a paste arrives exactly as it left.</li>
</ul>
<dl class="meta-grid">
  <dt>Past 500 lines</dt>
  <dd>Still escaped, no longer split: the newlines stay inline in one literal. A concatenation of thousands of pieces nests thousands of levels deep, more than the tools that read it can walk.</dd>
  <dt>Past 64&nbsp;KB</dt>
  <dd>Refused, with a note at the caret. That is the most a compiled string constant can hold however it is written — the compiler joins the pieces back into one constant — so no arrangement of that text would build.</dd>
</dl>

<h2>Git</h2>
<p>
  The editor's right-click menu has a <strong>Git</strong> submenu — Corvus answers all three, by file path, so the repository does not have to
  be open there. They are also in the Command Palette.
</p>

<h2>Git history of a file or a selection</h2>
<ul>
  <li><strong>Show History</strong> lists the commits that touched the file, newest first; the diff of the selected one is beside it. <kbd>↑</kbd> /
    <kbd>↓</kbd> walk the list.</li>
  <li><strong>Show History for Selection</strong> does the same for the lines you highlighted — git follows those lines through moves and
    renames, and each commit shows only what it did to them. It is greyed out until something is selected.</li>
</ul>

<h2>Git blame: who wrote each line</h2>
<ul>
  <li><strong>Annotate with Git Blame</strong> draws a slim colour bar per commit in the left margin, so a run of lines reads as one change. At the start of each run, the author and the age follow the code — and on the line the caret is on, whatever run it belongs
    to. Hover the bar for the whole commit; <strong>Editor → Commit message in Git Blame</strong> in the settings adds the subject to the text. <strong>Close Annotations</strong>
    removes it.</li>
</ul>
<p>
  All three read the <em>committed</em> file. Lines typed since the last commit have no author yet, and a selection is read by line number, so save and
  commit first if you have been editing. After committing, close and reopen the annotations to refresh them.
</p>
<h3>Problem markers</h3>
<p>
  A line with a problem is underlined, and hovering the underline says what is wrong. A marker in the gutter beside the line is optional
  (Settings › Editor › <strong>Show problem markers in the gutter</strong>, off by default): without it the gutter keeps the same width while errors come and
  go, and the line numbers reserve room for four digits so the text does not shift when a file crosses 100 or 1,000 lines.
</p>
<h2>TODO and FIXME in comments</h2>
<p>
  The words <code>TODO</code>, <code>FIXME</code>, <code>HACK</code>, <code>XXX</code>, <code>NOTE</code>, <code>BUG</code>, <code>OPTIMIZE</code> and
  <code>DEPRECATED</code> are bold and tinted in their own colour where they are written in a comment — in Java, JavaScript / TypeScript, Rust, XML / HTML /
  JSP, YAML, SQL, shell, properties and the other languages whose comments Bennu can read, and never inside a string. <code>TODO(name):</code> counts too.
  Each spot is also marked on the scrollbar overview, and optionally by a dot in the gutter.
</p>
<p>
  <strong>Settings › Editor › Comment markers</strong> switches this off, edits the list of words, decides whether case matters and turns the gutter dot on.
  The TODO tool window scans for the same words, so what is coloured is what it lists.
</p>
<h3>Change markers</h3>
<p>
  A thin bar beside the line numbers marks what differs from the last commit: green for lines you added, blue for lines you changed, a red
  wedge where lines were removed. Click one to see the block as it was against what is there now, <strong>Revert block</strong> to put the
  old text back (an added block is removed) or <strong>Copy old text</strong>. The buffer is only edited — save when you are happy.
  <kbd>Alt</kbd>+<kbd>F3</kbd> and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F3</kbd> jump to the next and previous change, also in the Command
  Palette (<em>Git: next change</em>, <em>Git: previous change</em>).
</p>
<p>
  The diff is asked of Corvus a moment after you stop typing, and not at all outside a repository, for an untracked file or one over 2&nbsp;MB.
  <strong>Editor → Change markers in the gutter</strong> in the settings turns the markers off; the editor then makes no such calls.
</p>

<h3>Changes panel</h3>
<p>
  Inside a repository the activity bar has a <strong>Changes</strong> button (<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd>, or <em>Git: show
  changes</em> in the Command Palette); a dot on it means there is something to commit. The panel is Corvus's staging list: Unstaged and Staged
  sections as a flat list or a folder tree, stage / unstage / discard per file, folder or all, and a commit box with <em>Amend last</em>.
  Click a file to see its change in the diff beside the list — Corvus's diff viewer: unified or split, full-file context, change-to-change navigation
  (<kbd>F3</kbd> / <kbd>Shift</kbd>+<kbd>F3</kbd>), and staging or unstaging single lines or hunks. Switching branches, pushing and resolving merge conflicts stay in Corvus — the
  <strong>Corvus</strong> button opens the project there.
</p>

<p>
  Inside a git repository the status bar names the current branch, with <kbd>↑</kbd> the commits you have not pushed and <kbd>↓</kbd> those you
  have not pulled. It is read-only — hover for the staged, modified and untracked counts, click to open the project in Corvus, where branches
  are switched. The names of changed files are coloured in the editor tabs and in the Problems panel as in the project tree: amber modified,
  green staged, blue untracked, red in conflict.
</p>

<h2>Saving</h2>
<p>
  <strong>Autosave is on by default</strong>: a changed file is written a short moment after you stop typing, when you switch tab,
  and when the window loses the focus. <kbd>Ctrl</kbd> + <kbd>S</kbd> still saves on demand, in the project's encoding — and a
  rename applies and saves its edits the same way. Turn autosave off in <strong>Settings → Editor → Autosave</strong> to save only
  on <kbd>Ctrl</kbd> + <kbd>S</kbd>; the choice persists.
</p>

<h2>Files changed outside Bennu</h2>
<p>
  Bennu watches the files you have open — another editor, a <code>git checkout</code>, a code generator, a build — and never
  writes over a change it did not make.
</p>
<div class="feature-grid two-col">
  <div class="feature-card">
    <div class="fc-eyebrow">No unsaved edits in the tab</div>
    <div class="fc-title">Picked up silently</div>
    <div class="fc-desc">There is nothing to lose and nothing to decide.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">Unsaved edits in the tab</div>
    <div class="fc-title">Bennu asks</div>
    <div class="fc-desc"><strong>Keep my edits</strong> overwrites the disk; <strong>Reload from disk</strong> discards yours; <em>Not now</em> defers the choice.</div>
  </div>
</div>
<p>
  While a file waits on that decision its tab is badged <strong>disk</strong> and <strong>autosave is paused for it</strong>, so an
  unattended timer cannot pick a side for you. Every other tab keeps autosaving.
</p>
<Callout variant="info" title="The save itself is guarded too">
  A write whose file moved underneath is <strong>refused</strong> rather than applied, and the toast says so — for
  <kbd>Ctrl</kbd> + <kbd>S</kbd>, autosave, save on tab switch, and the writes a <strong>Rename</strong> makes across files.
</Callout>
<p>
  A file <strong>deleted</strong> under an edited buffer is not a conflict: your buffer is the last copy, and saving recreates the file.
</p>
