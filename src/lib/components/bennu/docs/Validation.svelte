<script lang="ts">
  /**
   * Validation and problems: what Bennu checks while you type, what it keeps quiet about, turning checks down, naming
   * conventions, validating a whole project, and the Problems panel.
   */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
  import { highlightCode } from '$lib/utils/highlight';
</script>

<span class="eyebrow">Editor</span>
<h1>Validation &amp; problems</h1>

<p class="doc-lead">
  The squiggles that appear while you type, before anything is compiled — what each check looks for, and what it deliberately stays quiet about.
</p>

<h2>Checked as you type</h2>
<p>
  Java files are checked <strong>as you type</strong>, without compiling: errors are red squiggles, warnings yellow — except a name that resolves to nothing (an unknown variable, method, class, field or import), which is painted <strong>red</strong> where it is written instead of underlined — and everything is listed in the
  Problems panel.
</p>
<Callout variant="info" title="Which files are checked, and by whom">
  Java, JSP and configuration XML are the files an analyzer understands; a <code>.dig</code>, TOML or SQL buffer is highlighted but not checked. A
  language a <strong>server</strong> serves — Rust, TypeScript, Svelte — is checked by that server, and its results land in the same Problems panel.
</Callout>
<p>
  It is a best-effort check that complements <strong>Build</strong>, which runs the real compiler. The compiler's own errors appear in the buffer too,
  marked <em>(build)</em> with what javac said — the symbol it could not find, the type it required against the one it found. They describe the file as
  the compiler read it, so editing it clears them and live validation covers the file until the next build.
</p>

<h2>The checks</h2>
<h3>What the compiler would refuse</h3>
<ul class="prop-list">
  <li><strong>Syntax errors</strong>a malformed statement, a missing <code>;</code> or brace</li>
  <li><strong>Not a statement</strong><code>list.clear;</code> — the call's <code>()</code> forgotten — or <code>1 + 1;</code></li>
  <li><strong>Unknown method or field</strong>on the receiver's inferred type, so <code>s.lenght()</code> on a <code>String</code> is caught</li>
  <li><strong>Wrong argument count</strong>a call or <code>new</code> matching no overload; varargs understood</li>
  <li><strong>Wrong argument type</strong><code>foo(1)</code> where <code>foo</code> takes a <code>String</code> — only when a single overload is unambiguous. Generics are invariant: a <code>Page&lt;Dog&gt;</code> is not a <code>Page&lt;Cat&gt;</code> (nor a <code>Page&lt;Animal&gt;</code>), whether it is a variable, the result of a call to a method with no type variable of its own, or passed to a method of the same class</li>
  <li><strong>Unresolved import</strong>a type that does not exist; needs the classpath complete</li>
  <li><strong>Unresolved type</strong>in a declaration, <code>extends</code>, generics or <code>catch</code> — an annotation counts, and so does a nested type through its outer (below)</li>
  <li><strong>Type incompatibility</strong>an impossible cast, or a value of the wrong type assigned or returned — <code>int x = "1";</code>, <code>int y = "1" + 1;</code></li>
  <li><strong>Missing or wrong return</strong>a non-<code>void</code> method that can finish without returning, a value from a <code>void</code> method, a bare <code>return;</code> where a value is needed</li>
  <li><strong>Inheritance</strong>extending a <code>final</code> class, a record, an enum or an interface; implementing a non-interface; leaving an inherited <code>abstract</code> method unimplemented</li>
  <li><strong>Constructors</strong>two with one signature, and a subclass constructor that must call <code>super(…)</code> because the superclass has no no-arg one</li>
  <li><strong>Final</strong>reassigning a <code>final</code> that already has a value, or overriding a <code>final</code> method; a <code>final</code> field assigned once across <code>if</code>/<code>else</code> is fine</li>
  <li><strong>Duplicates</strong>two fields, parameters, locals in a block or types in a scope with one name — and a lambda parameter shadowing a name in scope (a field may be shadowed)</li>
  <li><strong>Unreachable code</strong>after a line that always returns, throws, breaks or continues</li>
  <li><strong>Switch</strong>on <code>long</code>, <code>float</code>, <code>double</code> or <code>boolean</code>, and a switch <em>expression</em> arm that yields nothing</li>
  <li><strong>Case labels</strong>a number or string for an enum selector, a name that is no constant of that enum, a literal of the wrong family on a <code>String</code> or boxed-integer selector</li>
  <li><strong>Lambdas</strong>a parameter count not matching the functional interface, or a target that is not one; modifying a captured local inside</li>
  <li><strong>Declarations and modifiers</strong>an <code>abstract</code> method in a concrete class, <code>default</code> outside an interface, illegal combinations, an abstract record or one with instance fields, an enum constant needing a constructor</li>
  <li><strong>Misplaced annotations</strong><code>@Override</code> on a field</li>
  <li><strong>Lombok misuse</strong>a class annotation on an interface, <code>@Getter(lazy = true)</code> on a field that is not <code>private final</code> or has no value, and <code>@NoArgsConstructor</code> over a <code>final</code> field with no value (javac: <em>variable not initialized in the default constructor</em>) — unless it is <code>force = true</code>; <code>@Value</code> makes every field <code>final</code>, so it counts too</li>
  <li><strong>File name and package</strong>a <code>public</code> class not matching its file, or a <code>package</code> not matching its folder — with <kbd>Alt</kbd> + <kbd>Enter</kbd> to set the package or move the file; <code>package-info.java</code> and <code>module-info.java</code> held to their shapes</li>
  <li><strong>Java version</strong>a feature newer than the target level — records, sealed types, <code>var</code>, text blocks, switch arrows, lambdas; a <code>String</code> selector needs 7, <code>yield</code> 14, type patterns, <code>when</code> guards and <code>case null</code> 21; a Lombok <code>var</code> is allowed below 10</li>
  <li><strong>Generics</strong><code>new List&lt;String&gt;[]</code>, <code>new T()</code>, generics in <code>instanceof</code> or <code>catch</code>, <code>this</code>/<code>super</code> in a static context</li>
  <li><strong>Type arguments</strong>the wrong count — <code>List&lt;String, Integer&gt;</code>, <code>Map&lt;String&gt;</code>; the diamond, wildcards and raw types are fine</li>
  <li><strong>Erasure clash</strong><code>f(List&lt;String&gt;)</code> beside <code>f(List&lt;Integer&gt;)</code></li>
  <li><strong>Duplicate interface</strong>listed twice, or twice with different type arguments</li>
  <li><strong>Cyclic inheritance</strong>a type that extends or implements itself, transitively</li>
  <li><strong><code>@Override</code> overriding nothing</strong>a name found nowhere in a fully known hierarchy — usually a signature typo</li>
  <li><strong><code>super.method()</code></strong>calling a method no superclass has</li>
  <li><strong>Exceptions</strong>an unreachable <code>catch</code>, a multi-catch listing a type with its supertype, a try-with-resources resource that is not <code>AutoCloseable</code></li>
  <li><strong>Enum switch exhaustiveness</strong>a switch expression over an enum missing constants and a <code>default</code> — naming the missing ones</li>
</ul>

<h3>Warnings</h3>
<ul class="prop-list">
  <li><strong>Imports</strong>unused or duplicate, and a redundant wildcard — <code>import java.lang.*;</code>, or one on the file's own package</li>
  <li><strong>Constructor lookalike</strong>a method named like its class — a constructor written with a return type, which Java silently treats as a method</li>
  <li><strong>Suspicious code</strong>a variable assigned to itself, a constant division or modulo by zero, strings compared with <code>==</code>, switch fall-through, a <code>return</code>/<code>break</code>/<code>continue</code> in <code>finally</code>, a stray <code>;</code></li>
</ul>

<h3>Details worth knowing</h3>
<dl class="meta-grid">
  <dt>Static imports</dt>
  <dd>A member brought in with <code>import static</code> and used unqualified — <code>PI</code>, <code>max(a, b)</code> — resolves to its type; a name no static import supplies is still caught.</dd>
  <dt>An annotation's import</dt>
  <dd><code>@SpringBootApplication</code> with no import is the same "cannot find symbol" — the easiest to leave behind, since the code around it still reads correctly.</dd>
  <dt>A name has to be in scope, not merely to exist</dt>
  <dd>
    Four things put a simple name in scope: an <code>import</code> of it, a wildcard over its package, the file's own package, and
    <code>java.lang</code>. So <code>String</code> and the throwables need no import, while <code>Set</code>, <code>List</code> and every other
    <code>java.util</code> name do — and so does a class of <em>this project</em> that lives in another package, however findable it is elsewhere.
    A name none of the four reaches reads as "cannot resolve", and <kbd>Alt</kbd> + <kbd>Enter</kbd> offers the import.
  </dd>
  <dt>A class at the left of <code>::</code></dt>
  <dd>
    <code>.map(GComuni::getCodistat)</code> with no such class in scope is "cannot resolve", on the name, like <code>new GComuni()</code>,
    and <kbd>Alt</kbd> + <kbd>Enter</kbd> offers the import. Only a name written like a class is judged — an upper-case initial and a lower-case letter
    somewhere — and never one the file also uses as a value, so <code>list::add</code>, <code>this::run</code>, <code>LOGGER::info</code>
    and <code>String[]::new</code> stay silent.
  </dd>
  <dt>A nested type through its outer</dt>
  <dd><code>Cfg.MyProva</code> where <code>Cfg</code> declares no <code>MyProva</code> is caught, judged only when the qualifier is a type <em>this project declares</em> — so <code>com.acme.Foo</code> and a library's <code>Map.Entry</code> are left as written. <kbd>Alt</kbd> + <kbd>Enter</kbd> offers the import.</dd>
  <dt>Types</dt>
  <dd>Reference types are compared only between concrete classes, never second-guessing interface or generic code; boxing and widening are allowed. A <strong>fluent chain</strong> is checked — <code>Optional.ofNullable(repo.kind()).orElse(null)</code> returned as an <code>Integer</code> is caught — unless it is handed a lambda or method reference, whose type Bennu does not infer.</dd>
</dl>
<Callout variant="tip" title="Silent rather than wrong">
  The checks that lean on the standard library and the dependencies — unknown members, argument counts, unresolved types, compatibility, inheritance, lambda
  targets — run once a JDK is available and stay silent about anything they cannot resolve with certainty. They never report a false error.
</Callout>

<h2>While a member does not parse</h2>
<p>
  A file being typed usually has one member that does not parse yet, and the rest is checked normally. The error is charged to the <strong>member it landed
  in</strong> — method, constructor, field, initialiser — and everything outside it is validated as if the file were whole, nested classes below included.
</p>
<p>
  Inside that member you get the syntax error and nothing else: recovery reads what it can as code, so a half-closed string literal would turn its own contents
  into a page of undefined symbols. When no member can be blamed — an unbalanced brace at class level, changing what every member below is nested in — the
  whole file falls back to its syntax error alone.
</p>

<h2>Data flow</h2>
<p>Three checks follow a <em>value</em> through a method rather than reading a declaration:</p>
<ul>
  <li>a member reached on a local that is definitely <code>null</code>;</li>
  <li>a null check whose answer is already known;</li>
  <li>a value assigned to a local and overwritten before anything reads it.</li>
</ul>
<Callout variant="info" title="Deliberately narrow">
  It reads a method's statements in order and <strong>forgets everything at the first branch</strong> — an <code>if</code>, a loop, a <code>try</code>, a
  <code>switch</code> — and tracks <strong>locals only</strong>, since another method could change a field between two lines. It misses more than it finds, and
  that is the trade: a wrong flow analysis accuses working code of throwing, with no way for the reader to see why.
</Callout>
<p>Three more follow the code across a branch or a loop, each only where the code in front of you proves it (warnings):</p>
<ul>
  <li><strong>A loop that never ends</strong> (<code>infinite-loop</code>) — its condition reads only locals the loop never assigns
    (<code>while (i &lt; n) &#123; total += prices[i]; &#125;</code>), or a <code>while (true)</code> with no call in it and nothing that leaves.
    A loop that can <code>break</code> out (to itself or further), <code>return</code>, <code>throw</code> or exit is never flagged; nor one
    whose condition reads a field (a stop flag set by another thread) or calls something.</li>
  <li><strong>A branch that never runs</strong> (<code>dead-branch</code>) — an <code>if</code> the condition around it contradicts
    (<code>if (x &gt; 5) &#123; if (x &lt; 3) … &#125;</code>, on a local compared with numbers and not assigned in between; also an
    <code>else</code> that the outer condition makes unreachable), a condition repeated in an <code>else if</code> chain, <code>a &amp;&amp; !a</code>.
    Conditions with a call or a field are never judged.</li>
  <li><strong>A local that may be <code>null</code></strong> (<code>possible-null-dereference</code>) — checked for <code>null</code> and then used
    on the path where it was (<code>if (o == null) &#123; log… &#125; o.getId();</code>), taken from <code>orElse(null)</code> and used unchecked,
    or a <code>@Nullable</code> parameter used without any check. A null case that returns, throws, continues or assigns it, or a check
    again before the use (<code>!= null</code>, <code>requireNonNull</code>, <code>Optional.ofNullable</code>), silences it.</li>
</ul>

<h2>Code that compiles and is wrong anyway</h2>
<p>
  Warnings for the mistakes that compile, run, and often work in a test — each a check of its own, so each can be turned off or
  raised to an error under <strong>Inspections</strong> (below). Each speaks only where the code proves it: a type that cannot be
  inferred, a name whose declaration is not in the file, a value handed to a call that might take care of it — and it says nothing.
</p>
<ul>
  <li><strong>Objects compared with <code>==</code></strong> (<code>object-reference-equality</code>) — two <code>String</code>s, boxed numbers,
    <code>BigDecimal</code>s, dates, <code>UUID</code>s compared by reference: <code>Integer</code> <code>127 == 127</code> holds and
    <code>128 == 128</code> does not. A primitive on one side (the other is unboxed), <code>null</code>, enums and the project's own classes
    are fine. <code>BigDecimal.equals</code> (<code>bigdecimal-equals</code>) is said too: it compares the scale, <code>1.0</code> is not
    <code>1.00</code> — <code>compareTo</code> compares the value.</li>
  <li><strong>A result thrown away</strong> (<code>ignored-result</code>) — <code>name.trim();</code>, <code>total.add(tax);</code>,
    <code>date.plusDays(1);</code> on an immutable value; <code>opt.map(…);</code> or a stream left without a terminal operation.</li>
  <li><strong><code>equals</code> without <code>hashCode</code></strong> (<code>equals-without-hashcode</code>), or the other way round, in one
    class: equal objects land in different buckets of a <code>HashMap</code>. Records, enums and Lombok's <code>@Data</code> /
    <code>@Value</code> / <code>@EqualsAndHashCode</code> are left out.</li>
  <li><strong>A resource never closed</strong> (<code>unclosed-resource</code>) — a file stream, a socket, a JDBC connection or statement,
    <code>Files.lines</code> opened into a local outside a try-with-resources, with no <code>close()</code>, not returned, not stored in a
    field and not handed to any call (a wrapper or a helper may close it).</li>
  <li><strong>An exception swallowed</strong> (<code>swallowed-exception</code>) — an empty <code>catch</code>, or one that only calls
    <code>printStackTrace()</code>. A comment inside it, or a variable named <code>ignored</code> / <code>expected</code>, says it is on
    purpose.</li>
  <li><strong>A collection changed while it is walked</strong> (<code>concurrent-modification</code>) — <code>list.remove(x)</code> inside
    <code>for (… : list)</code>, or a map changed while its keys are walked. Not when the loop is left right after, nor for a
    concurrent collection (<code>CopyOnWriteArrayList</code>, <code>ConcurrentHashMap</code>).</li>
  <li><strong>A format and its arguments that disagree</strong> (<code>format-arguments</code>) — <code>String.format</code>,
    <code>printf</code>, <code>formatted</code> (too few arguments throw); a logger's <code>&#123;&#125;</code> (one value more is the exception,
    and is fine); <code>MessageFormat.format</code>'s <code>&#123;0&#125;</code>, including the apostrophe trap: in
    <code>"l'ordine &#123;0&#125;"</code> the apostrophe opens a quoted part and <code>&#123;0&#125;</code> is printed as written — <code>l''ordine</code>
    is right.</li>
  <li><strong>A lock that is not one</strong> (<code>suspicious-lock</code>) — <code>synchronized</code> on a string literal, a
    <code>String</code> or boxed field (shared, interned), a field that is not <code>final</code>, or a <code>new Object()</code> made in
    place.</li>
</ul>

<h2>Broken characters</h2>
<p>
  Two encoding checks ride the ordinary validation, in <strong>any</strong> text file rather than only the ones an
  analyzer understands — a message bundle, a code template, a <code>.sql</code>, a README — because they are about bytes
  and not about a language. <code>encoding.mojibake</code> flags text that was UTF-8 and got read as Windows-1252, and
  carries the correct character as a one-click fix. <code>encoding.undecodable</code> flags a byte that could not be read
  at all, and has no fix by nature: the answer is to reload the file in the encoding it is written in. See
  <strong>Encodings</strong>.
</p>

<h2>Turning a check down</h2>
<p>
  Under Project Configuration → <strong>Inspections</strong> every check has a severity — <strong>error</strong>, <strong>warning</strong>,
  <strong>weak</strong> or <strong>off</strong>. That is a policy over <em>kinds</em>: "this project does not care about unused imports". For one place, the
  source says so:
</p>
<pre><code>{@html highlightCode(`@SuppressWarnings("unused-import")
class LegacyImporter { … }`, 'java')}</code></pre>
<pre><code>{@html highlightCode(`import com.acme.Old;   // bennu:ignore unused-import`, 'java')}</code></pre>
<p>
  The annotation covers the declaration it sits on; the comment covers its own line, or the line below it. A comment naming no code silences
  everything on the line it covers. Javac's vocabulary — <code>unused</code>,
  <code>fallthrough</code>, <code>all</code> — is honoured where it overlaps, so a legacy file already carrying it need not say it twice.
</p>

<h2>Naming conventions</h2>
<p>
  Declarations can be checked against how they are meant to be spelled, and every name that breaks the rule is flagged. It is
  <strong>off until you turn it on</strong>, per kind of declaration — nothing is assumed about a project that never asked.
</p>
<p>
  It is set at <strong>two levels</strong>. <strong>Settings → Editor → Naming</strong> is your answer for every project: adopt a convention once instead of
  retyping it into every checkout. <strong>Project Configuration → Naming</strong> is what one project spells differently — and each row there says whether the
  value it shows is the project's or came from your profile, with <em>Back to your profile</em> to hand a language back. A project that must not be judged by your
  conventions at all turns <em>Start from your profile</em> off and is read by itself alone.
</p>
<p>
  The two are merged per target rather than per language, so pinning <code>constant</code> in one project keeps your <code>type</code> and <code>method</code>
  answers. <em>Never check</em> globs add up — both levels are naming a place that should not be judged — and exceptions apply in order, the project's after yours.
</p>
<div class="feature-grid two-col">
  <div class="feature-card">
    <div class="fc-eyebrow">Bennu's own parser</div>
    <div class="fc-title">Java</div>
    <div class="fc-desc">Every declaration is seen, locals and parameters included.</div>
  </div>
  <div class="feature-card">
    <div class="fc-eyebrow">The language server's outline</div>
    <div class="fc-title">TypeScript, JavaScript, Rust</div>
    <div class="fc-desc">Types and their members only — locals and parameters are not in an outline, so those rows are greyed out. The server must be installed.</div>
  </div>
</div>
<p>
  Pick a convention for each kind — types, methods, fields, constants, parameters, locals, type parameters, enum constants, package segments — or leave it at
  <code>any</code>, which checks nothing. <em>Use the standard convention</em> fills in what the community uses — for Java <code>PascalCase</code> types,
  <code>camelCase</code> members, <code>UPPER_SNAKE_CASE</code> constants. The conventions are a fixed list, not patterns you write, and that is what makes the
  fix possible: a pattern can refuse a name, a convention can <em>build</em> the right one. Code templates build names with the same conventions — see
  <strong>Template reference</strong>.
</p>
<p>
  A violation is a <strong>weak warning</strong> — its own level, drawn faintly and grouped apart in Problems. A name breaking a house style is true, but it is not
  a defect.
</p>

<h3>Fixing names</h3>
<p>
  <kbd>Alt</kbd> + <kbd>Enter</kbd> on a name offers <em>Rename to <code>theRightName</code></em>. A Java local or parameter is renamed straight away, since nothing
  outside its file can refer to it. Anything a caller could use — a method, a field, a type, and everything in a server-read language — opens the rename preview
  with the name filled in. A rename does not rewrite JSP, OGNL or reflection strings, which is exactly why those fixes ask first.
</p>
<p>
  For more than a couple, <em>Fix naming in file</em> and <em>Fix naming in project</em> in the command palette. They are <strong>always there</strong> — the
  continuous check does not have to be switched on, and no convention has to be configured first.
</p>
<ol class="step-list">
  <li><strong>The rule.</strong> With a convention configured the fix uses it. Without one it uses what the project's code already does, kind by kind — a kind needs
    at least eight names that only one spelling fits, and 60% of them agreeing — and the language's standard wherever the code is inconclusive. The review says which it
    is (<em>configured</em>, <em>detected</em> or <em>standard</em>), lists the rules with where each came from, and lets you switch between them: choosing another
    plans the fix again.</li>
  <li>The review opens at once and fills in as the plan is built, with progress — and a <strong>Stop</strong> that still hands you what it had.</li>
  <li>Argue with it: <strong>group</strong> by file, by kind or not at all; switch a <strong>kind</strong> off or pick it <em>only</em>; untick a <strong>group</strong>
    or a single name; <strong>filter</strong> by name or file; select all, none or invert. Each row shows the old and the new name with the changed characters marked,
    its kind, and how many places it rewrites. The pane under the list shows the declaration line, the files the rename reaches and an editor for the name — type
    your own and it is written everywhere (a type's file is renamed to match). <em>Go to declaration</em> steps the review aside and a toast brings it back as it was.
    The footer always counts what Apply will do — nothing out of sight is still applied — and the list is windowed, so thousands of names scroll like a handful.</li>
  <li>The <strong>Left alone</strong> tab lists what the fix will not touch, grouped by reason.</li>
  <li>Apply — a long list asks you to confirm the count first. Nothing was written before, and the whole fix is a single Undo after.</li>
</ol>
<p>
  Keyboard: <kbd>↑</kbd> <kbd>↓</kbd> move, <kbd>Space</kbd> ticks, <kbd>F2</kbd> edits the name, <kbd>F</kbd> filters, <kbd>A</kbd> / <kbd>N</kbd> / <kbd>I</kbd>
  select all / none / invert, <kbd>Ctrl</kbd> + <kbd>Enter</kbd> applies, <kbd>Esc</kbd> closes.
</p>
<Callout variant="warning" title="What a bulk fix refuses">
  Two names in a file becoming the same name; a spelling already used there — how a bulk fix turns compiling code into two members with one signature; a method
  overriding something from a dependency, whose name a jar fixes; a field or getter whose <code>@JsonProperty</code>, <code>@Column</code> or similar annotation
  has no explicit name, so renaming it would change the JSON, XML or column other systems read; a package, whose name is its directory; and a file whose bytes are
  not valid in the project's declared encoding, where the editor and the index read it differently. Every refusal is listed with its reason. Names that JSP, OGNL
  or reflection reach by string are <em>not</em> detected — that is the case the rename preview exists for.
</Callout>
<p>
  Never reported: <strong>generated code</strong> — build output, <code>@Generated</code>, a "do not edit" banner — constructors (their type is reported instead),
  <code>@Override</code> methods (the supertype's name), and platform names like <code>serialVersionUID</code>. Add your own path globs under <em>Never check</em>.
</p>
<p>
  A project rarely has one convention, so a subtree can have its own. Under <em>Exceptions</em>, name one, give it path globs, and set the conventions that apply
  inside — <strong>only</strong> those are replaced. Test sources are the usual case: <code>test00_invalid_ragioneSociale</code> mixes camelCase and snake_case on
  purpose, and an exception setting <em>method</em> to <code>any</code> under <code>**/src/test/**</code> stops reporting it while keeping the type and constant rules
  that <em>Never check</em> would drop. When two exceptions claim a file, the later one wins.
</p>

<h2>Validating the whole project</h2>
<p>
  The checks normally run on the file you are editing. To run them over <strong>every</strong> <code>.java</code> file at once, in a Maven project:
</p>
<ol class="step-list">
  <li>Open the chevron of the <strong>Build</strong> split button.</li>
  <li>Pick <em>Validate (no compile)</em> — or make it the default, so <kbd>Ctrl</kbd> + <kbd>F9</kbd> runs it.</li>
  <li>The Build window reports timing — total, average per file, the slowest file with a fast, normal or slow verdict — and every problem lands in
    <strong>Problems</strong>, grouped by file.</li>
</ol>
<p>
  <strong>Errors decide the verdict; warnings never do.</strong> A run with warnings only reads as <em>passed</em>, the counts coloured for what they are — red
  errors, yellow warnings, grey when there are none. A build and a validation cannot run at the same time.
</p>
<dl class="meta-grid">
  <dt>Cached</dt>
  <dd>Each file's result is kept against the exact project types it depends on, so an unchanged project validates instantly again, and after an edit only the changed file — and whatever its types touched — is checked.</dd>
  <dt>Warmed up</dt>
  <dd>The cache fills in the background right after indexing, so the first validation is already instant. <strong>Settings → Java → Validate project on open</strong> turns that off.
    It shows as <em>Analyzing project</em> in the Jobs panel, and <strong>Cancel</strong> there stops it for real — a build or a validation of the same project waits for it, so a pass that is too slow is not something to sit behind.
    A validation that has waited more than five minutes for it gives up and says so, rather than staying on <em>Compiling…</em>. If one file stays in validation for more than twenty seconds, the job's output and a notification name it.</dd>
  <dt>A background citizen</dt>
  <dd>At most about half the cores by default, so the editor stays responsive. <strong>Settings → Java → Validation CPU threads</strong> caps it (1 for single-threaded); its sibling <strong>Indexing CPU threads</strong> caps the index build and the reference walk, serial by default. <strong>Cancel</strong> on the "Validating…" status stops a sweep.</dd>
</dl>

<h2>The Problems panel</h2>
<p>
  A tree grouped <strong>by severity</strong> — <strong>Errors</strong> and <strong>Warnings</strong> at the top, then <strong>Weak warnings</strong> such as naming
  and the informational levels — each split by source: a JDK node, an Encoding node, one node per file. A file with errors and warnings appears under both, with just
  that severity's rows, and every node collapses.
</p>
<ul>
  <li>It follows <strong>the file you are editing</strong> live: a fixed problem disappears, a new one appears, and that file's entry stays right after you switch away.</li>
  <li>Once <em>Validate (no compile)</em> has run, <strong>saving</strong> refreshes the whole panel quietly — so a fix that resolves an error in a <em>different</em>
    file clears there too.</li>
</ul>
<Callout variant="info" title="It is not a Java panel">
  Whatever a <strong>language server</strong> reports lands here too — rust-analyzer's <code>cargo check</code>, TypeScript's, Svelte's, Angular's on a template —
  including for files you have never opened, arriving as each check finishes, with nothing to run or arm.
</Callout>
<p>
  <strong>Only this project's files.</strong> A server reports on the whole crate graph it built, which for a <code>path</code> dependency means files of another
  repository; those are real and not yours to fix from here, so they are left out — open that project to see them. The same rule drops a registry checkout and, when
  a session sits on an outer workspace, that workspace's other members.
</p>
<p>
  The sources are kept apart on purpose: a polyglot repository can have a Java half just validated and a Rust half being checked, and either replacing the other would
  make a <code>cargo check</code> quietly erase a validation depending on which finished last.
</p>

<h3>Machine-generated expressions</h3>
<p>
  Everything that reasons about <em>types</em> — hover, the checks comparing types, completion after a dot — walks the expression it looks at, and nesting is that
  walk's cost. A generated concatenation of thousands of pieces, an unrolled query builder or a generated messages class nests one level per piece.
</p>
<Callout variant="info" title="Past about 128 levels">
  Bennu stops descending and answers <em>unknown</em> for that expression: its hover says nothing and the type checks skip it — <strong>only there</strong>. Syntax
  checks, the outline, find usages and go-to are unaffected, and hand-written code never reaches the limit: a long fluent chain is tens of levels, not hundreds.
</Callout>
