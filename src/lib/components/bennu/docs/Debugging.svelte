<script lang="ts">
  /**
   * Debugging: starting a session and setting breakpoints, several sessions at once, Rust through a debug adapter and its
   * formatters, where a breakpoint can go (library sources included) and what its dot says, the list, muting, and conditions with pass counts, and swapping recompiled classes into the running program.
   */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
</script>

<span class="eyebrow">Build, run &amp; test</span>
<h1>Debugging</h1>

<p class="doc-lead">
  Stop the program where you want it and read what it is actually holding — Java over JDWP, Rust through a debug adapter, with the same panel and the same gestures for both.
</p>

<h2>Starting</h2>
<table>
  <thead><tr><th>Gesture</th><th>Does</th></tr></thead>
  <tbody>
    <tr><td><kbd>Shift</kbd> + <kbd>F9</kbd>, or 🐞 beside ▶</td><td>Launches the active configuration with a debugger attached</td></tr>
    <tr><td>A click in the left margin, outside the line numbers</td><td>Sets or clears a breakpoint</td></tr>
    <tr><td><kbd>Ctrl</kbd> + <kbd>F8</kbd></td><td>Sets or clears one on the caret's line</td></tr>
    <tr><td><kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>F8</kbd></td><td>The breakpoint list</td></tr>
  </tbody>
</table>
<p>
  Breakpoints belong to the <em>project</em>, not to a session: they are kept in <code>.arbor/bennu/config.toml</code> beside the run configurations, still there tomorrow, and a
  launch installs whatever is set. What happens once the program stops — frames, values, watches — is <strong>Frames, values &amp; watches</strong>.
</p>

<h3>Attaching to a running JVM</h3>
<p>
  A <strong>run configuration of the Attach to JVM kind</strong> debugs a program Bennu did not start — an application server, a service in a container with its debug port published. Start that JVM with
</p>
<pre><code>-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=*:5005</code></pre>
<p>
  (<code>suspend=y</code> makes it wait for the debugger before <code>main</code>; the older <code>-Xdebug -Xrunjdwp:…</code> spelling works too), then give the configuration the same <strong>port</strong>. The host is not a
  field: Bennu connects to <code>127.0.0.1</code> only, so a JVM on another machine needs an SSH tunnel to a local port.
</p>
<table>
  <thead><tr><th>Gesture</th><th>Does</th></tr></thead>
  <tbody>
    <tr><td>🐞 beside the configuration chip, which reads <em>Attach</em> for this kind, or <kbd>Shift</kbd> + <kbd>F9</kbd></td><td>Attaches; ▷ is off, since there is nothing to run</td></tr>
    <tr><td>Command palette › <em>Attach to JVM…</em></td><td>Attaches with the active Attach configuration, else the first one; with none, creates one on port 5005 and opens the editor</td></tr>
    <tr><td>The unplug button in the Run console header or in the debugger's controls, <em>Detach the debugger</em> in the palette or the ⋮ menu</td><td>Detaches; the program keeps running, with no debugger attached</td></tr>
  </tbody>
</table>
<p>
  The attach gets a console tab like a launch, and the session — starting, running, paused — is reported in the same panel with the same buttons. If nothing listens on the port, or what listens is not
  a Java debug port, the reason appears as a notification and in the tab.
</p>
<Callout variant="warning" title="Stop detaches; it never kills">
  The program was not started by Bennu, so Stop on an Attach tab, closing the tab and closing the window only let go of the debugger. A program stopped at a breakpoint at that moment is resumed.
</Callout>

<h3>More than one at once</h3>
<p>
  Several programs can be under the debugger together, each in its own console tab. A session and its tab are one thing, so the panel shows the one whose tab is in front, and moving
  along the strip moves the frames, variables and watches with it. What the VM made of each breakpoint is per session — two VMs on one project can disagree, one having loaded the class.
</p>
<Callout variant="tip" title="A stop pulls you to it">
  When a breakpoint fires in a program you were not reading, its tab comes forward with the window — having to hunt for which of three consoles it happened in would be the one case where
  the debugger makes you work for it.
</Callout>

<h2>Rust, and the debug adapter</h2>
<p>
  A Cargo configuration debugs too, in the same panel with the same keys. Underneath it differs: a JVM is debugged by <em>launching it differently</em> — an agent argument, and the VM
  connects back — while a native binary's debugger must be what <strong>starts</strong> the process. So a Rust debug launch:
</p>
<ol class="step-list">
  <li>Builds the target, its errors going to the console under the same tab — a failing build reads as one.</li>
  <li>Reads the executable's real path from cargo's own JSON. <code>target/debug/«name»</code> is wrong on any project configuring anything — a named profile, a <code>[[bin]]</code>
    named apart from its package, a <code>target-dir</code>, a cross target — and a test binary's name carries an unpredictable hash.</li>
  <li>Hands that path to a <strong>debug adapter</strong>.</li>
</ol>
<table>
  <thead><tr><th>Adapter, in order of preference</th><th>Why there</th></tr></thead>
  <tbody>
    <tr><td><strong>CodeLLDB</strong></td><td>It has <strong>Rust data formatters</strong>: a <code>Vec&lt;T&gt;</code> shows its elements, an <code>Option</code> <code>Some(3)</code>, a <code>String</code> its text. It ships as a VS Code extension, so the extension directory is searched as well as <code>PATH</code>.</td></tr>
    <tr><td><strong>lldb-dap</strong></td><td>LLVM's own, on most Macs without installing anything — Xcode's toolchain included, which no windowed app's <code>PATH</code> has. Its Rust formatters come from the toolchain (below).</td></tr>
    <tr><td><strong>GDB</strong></td><td>In DAP mode, GDB 14 or newer — the fallback on a Linux machine with no LLVM.</td></tr>
  </tbody>
</table>
<Callout variant="info" title="Pinning one">
  <strong>Settings → Java → Debugger</strong> can pin an adapter. A pinned one that is missing is reported, not quietly replaced: the three render values differently, and one you did not choose would
  make the variables panel disagree with itself between machines.
</Callout>

<h3>Why a <code>Vec</code> shows its elements</h3>
<p>
  Neither LLDB nor GDB knows Rust's types. Stopped on a <code>Vec&lt;Order&gt;</code>, an unconfigured LLDB shows <code>buf</code> → <code>inner</code> → <code>ptr</code> →
  <code>pointer</code> → an address — five clicks down to nothing. <code>String</code> is a byte buffer, <code>HashMap</code> a table's internals, <code>Option</code> a discriminant
  and a union, <code>Rc</code> a control block. One fix per adapter, applied for you:
</p>
<dl class="meta-grid">
  <dt>CodeLLDB</dt>
  <dd>Ships Rust formatters, and is told the source language so it uses them.</dd>
  <dt>lldb-dap</dt>
  <dd>Ships none — but the <strong>Rust toolchain does</strong>. <code>rust-lldb</code> is, entirely, a script loading two files from <code>lib/rustlib/etc</code> into a plain LLDB; Bennu loads the same two at launch. Without a toolchain, the variables tree says at the top what to install.</dd>
  <dt>GDB</dt>
  <dd>Reads the printers the binary names and understands Rust as a language, so it is left to its own auto-loading.</dd>
</dl>
<p>
  Formatters cover the standard library. A <code>struct</code> of your own has none anywhere, and LLDB's default prints <em>nothing</em> on its row. On <code>lldb-dap</code> Bennu turns
  on synthesised summaries — <code>{'{'}id:7, total:19.9{'}'}</code> — and where even that is unavailable the row says how many fields it holds.
</p>
<Callout variant="info" title="Two differences on a native session">
  A frame carries <strong>one name</strong> — <code>geode::mine::dig</code> — not a class and a method, since splitting it would invent nonsense on synthetic frames. And the session follows
  the <strong>thread that stopped</strong>; choosing among threads is not offered yet.
</Callout>

<h2>Breakpoints</h2>
<h3>Where one can go</h3>
<p>
  A Java breakpoint is a position in <em>bytecode</em>, so only a line compiling to some takes one. A package statement, an annotation, a class or method signature, a field with nothing to
  run, a comment or a lone brace compile to nothing, and the margin does not offer a breakpoint there — the faint dot under the pointer appears only on lines that can take one.
</p>
<ul>
  <li>A field <em>with</em> an initializer is offered, since its initializer runs; so is any statement.</li>
  <li>A breakpoint already set stays clickable when an edit makes its line unqualified — otherwise you could not remove it.</li>
  <li>Breakpoints follow their lines as you edit above them. One landing on a line with no code binds to the statement below, and the tooltip names the line it really stops on.</li>
  <li>A line inside an anonymous or nested class binds in that class, including one the program loads later.</li>
</ul>

<h3>In a library's source</h3>
<p>
  A dependency opened with its <strong>downloaded sources</strong>, or a JDK class, takes breakpoints like your own code: the margin, <kbd>Ctrl</kbd> + <kbd>F8</kbd>, conditions
  and pass counts. The breakpoint is remembered by its <em>class</em> — <code>org.springframework.web.client.RestClient</code>, line 118 — so it is kept with the project and
  installed on every launch, hollow until the program loads that class.
</p>
<ul>
  <li>When one stops the program, the frame selected is that library line, not the nearest frame of your own code.</li>
  <li>The breakpoint list shows it by class and package, marked <em>library</em>; choosing it reopens the source.</li>
</ul>
<Callout variant="info" title="Not in a decompiled view">
  A class with no sources opens as signatures rebuilt from bytecode, whose line numbers are Bennu's rather than the class's — so its margin offers nothing. <em>Download sources</em>
  replaces it with the real file, and breakpoints can be set from then on. They stop on the lines of the version on the classpath: sources of another version put them on the wrong statements.
</Callout>

<h3>What the dot says</h3>
<table>
  <thead><tr><th>Dot</th><th>Means</th></tr></thead>
  <tbody>
    <tr><td><strong>Solid</strong></td><td>The VM accepted it; the program will stop there.</td></tr>
    <tr><td><strong>Hollow</strong></td><td>The class is not loaded yet — resolves itself the moment the program touches it.</td></tr>
    <tr><td><strong>Grey outline</strong></td><td>Disabled. Right-click a breakpoint to disable one you will want back in ten minutes.</td></tr>
    <tr><td><strong>A ring</strong></td><td>It carries a condition or a pass count — below.</td></tr>
    <tr><td><strong>A sparkle</strong></td><td>Set by Imber, the assistant — see <em>Imber debugging</em> below. Fainter while its class is not loaded, grey when disabled.</td></tr>
  </tbody>
</table>

<h3>The list, exceptions and muting</h3>
<p>
  <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>F8</kbd> lists every breakpoint in the project, grouped by file, with a switch to disable and a bin to remove. It is also where to add an
  <strong>exception breakpoint</strong>, which stops where a throwable is <em>thrown</em> rather than caught — the only way to see the state that produced it, with no line to click.
</p>
<p>
  The ⊘ in the debugger's controls <strong>mutes</strong> every breakpoint: they stay set and listed, and the program runs to its end at full speed. Muting lasts for the session — a
  debugger silently ignoring your breakpoints tomorrow would be a trap. It works on both kinds of session: a JVM's breakpoints are uninstalled from the VM, a native session's removed from
  the adapter and put back on unmute. Either way the list is untouched.
</p>

<h3>Several threads stopped at once</h3>
<p>
  A breakpoint stops the whole program by default. Turn on <strong>Suspend only this thread</strong> in the Breakpoints list and a hit stops just the thread that reached it: the others keep running and can stop too, each as a stop of its own.
  The stop you are looking at is one; the others are listed under the frames and a click switches to one, after which the frames, variables, steps and resume follow it. Resume lets the current stop go and moves on to the next waiting one.
  A stop that was hit while another was still open is labelled <em>Leftover stop</em>, so it is not taken for a new breakpoint. Removing a breakpoint resumes the threads that were parked on it, but never the stop you are looking at.
  While the whole program is suspended and more stops are waiting, a step is refused until they are done, because nothing can run.
</p>

<h3>Why it stopped</h3>
<p>
  Above the frames the stop says whether it is a new breakpoint, a step or a leftover, and, when the breakpoint has a condition, the condition and what it read (<code>total = 250</code>), so a stop the condition should not have allowed shows at once. A condition that could not be evaluated says so and stops anyway.
</p>

<h3>Stepping</h3>
<p>
  <em>Step into</em> does not stop in a record's accessor (<code>id() {'{'} return id; {'}'}</code>): it steps out and goes on, the way it already passes through library code. A step can also read <strong>what the method it leaves returned</strong> — the last method that returned during the step — shown with the stop; it costs time on a step over heavy code, so it is asked for, not on by default, and needs a VM that supports it.
</p>

<h2>Swapping recompiled classes</h2>
<p>
  Edit a method, build, and the running program can take the new code without a restart. The <strong>⚡ hot swap</strong> button in the debug controls shows how many classes were recompiled since the session began; its menu lists them one by one, and a click on <em>Swap N classes now</em> hands the new bytes to the VM. Nothing happens until you press it.
</p>
<ul>
  <li><strong>swap</strong> — only method bodies changed: the VM takes it. Calls already running finish on the old code; the next call runs the new.</li>
  <li><strong>restart</strong> — the VM cannot take it, and the row says why: a method or field added or removed, a changed signature, modifier, superclass or interface. A new lambda counts as a new method. A stock JDK refuses all of these; the menu names the limit before you press anything.</li>
  <li><strong>on load</strong> — a new class, or one the program has not loaded yet: it starts from the new file, there is nothing to swap.</li>
</ul>
<p>
  The comparison is of the class files in the project's build folders (<code>target/classes</code>, <code>build/classes</code>) against what they held when the session started, moved forward by each swap. A rebuild that writes identical bytes changes nothing.
</p>
<h3>Tomcat, a jar, a JVM you attached to</h3>
<p>
  A <strong>Tomcat started by Bennu with reloading on</strong> reloads the application by itself when a class changes, so the button only reports and does not swap. Everything else — a jar launched from Bennu, a JVM you attached to — is treated as a plain remote JVM: swapping goes through the debugger. A session on a native program has nothing to swap.
</p>

<h2>Conditions, and stopping every Nth time</h2>
<p>
  Right-click a breakpoint → <em>Add condition…</em>, or use the breakpoint list, where each has a condition field and a pass count. A breakpoint with either is drawn ringed — a
  breakpoint that does not stop is the most expensive thing to misread in a debugger, and "it has a condition" is usually the answer.
</p>
<p>
  <strong>Stop on every Nth hit</strong> counts <em>after</em> the condition — "the third time <code>i&nbsp;&gt;&nbsp;5</code>" — the only reading that composes. The count restarts each
  launch, and the list shows how many times each breakpoint has stopped the program: also the quickest answer to "is this line even running".
</p>
<Callout variant="warning" title="A condition costs what it costs">
  The VM stops every time the line is reached, the condition is evaluated in that frame, and the program is let go when it does not hold — as in every debugger. On a line run a million
  times, it is slow.
</Callout>

<h3>What a Java condition may say</h3>
<p>A <strong>boolean expression</strong> over the paths a watch takes — comparisons, arithmetic, <code>&amp;&amp;</code>, <code>||</code>, <code>!</code>, <code>? :</code> and parentheses. Strings compare by their text, other objects by identity, and a boxed <code>Integer</code> or <code>Boolean</code> reads as its primitive:</p>
<table>
  <thead><tr><th>Condition</th><th>Note</th></tr></thead>
  <tbody>
    <tr><td><code>i &gt; 5</code>, <code>count == 0</code>, <code>ratio &lt; 0.5</code></td><td>—</td></tr>
    <tr><td><code>order.customer.name == "acme"</code>, <code>items[2].price &gt; 0</code></td><td>Fields and subscripts</td></tr>
    <tr><td><code>items[i].price &gt; 0</code>, <code>items.length &gt; 3</code></td><td>A subscript may itself be an expression; an array has <code>length</code></td></tr>
    <tr><td><code>i + 1 == n</code>, <code>total % 100 == 0</code>, <code>price * qty &gt; 1000</code></td><td>Arithmetic as Java computes it: <code>int</code> and <code>long</code> wrap around, integer division truncates, a <code>char</code> is a number, and dividing by zero is an error that stops the program</td></tr>
    <tr><td><code>label + "!" == "ok!"</code></td><td><code>+</code> joins strings; an object is not joined, because that is <code>toString()</code></td></tr>
    <tr><td><code>order != null &amp;&amp; order.total &gt; 100</code></td><td><code>&amp;&amp;</code> and <code>||</code> short-circuit, so the left guards the right</td></tr>
    <tr><td><code>done</code>, <code>!order.paid</code></td><td>A path alone must be a boolean</td></tr>
    <tr><td><code>status == Status.ACTIVE</code>, <code>limit &lt; Limits.MAX</code></td><td>Enum constants and static fields, named as the source file names them: its imports, its package and the classes around it are consulted, and a fully qualified name works too. The class has to be loaded and initialized — not yet, and the condition says so</td></tr>
    <tr><td><code>status.name == "ACTIVE"</code></td><td>Also fine: every enum constant carries its <code>name</code></td></tr>
  </tbody>
</table>
<Callout variant="info" title="Deliberately not Java">
  A condition quietly answering something adjacent to what you typed swallows the stop, with nothing on screen. So <strong>method calls</strong> — <code>list.size() &gt; 3</code> runs
  application code inside a paused program — along with casts, <code>instanceof</code>, <code>new</code>, lambdas, assignments, <code>++</code> and the bitwise operators are refused by name as you
  type, not approximated. So are a condition that reads nothing from the program (<code>true</code>, <code>1 == 1</code>) and one that is a number rather than a yes or no (<code>i + 1</code>).
</Callout>
<p>
  When a condition cannot be answered at a hit — a null halfway down the path, a field missing on this subclass — the program <strong>stops anyway</strong> and the breakpoint says why. A bug in
  a condition is only visible from where it happened; running on would turn a typo into a breakpoint that never fires and never explains itself.
</p>

<h3>On a Rust session</h3>
<p>
  The condition is the <strong>debug adapter's</strong> own expression language, sent untouched — it has a real evaluator and documentation, and a subset reimplemented here would be worse and
  disagree with all you have read about LLDB or GDB. What it may say is CodeLLDB's, lldb-dap's or GDB's documentation; the status bar names which is driving.
</p>
<ul>
  <li>Bennu <strong>cannot check it as you type</strong> — it has no parser for a language it does not own — so a mistake shows after launch, as an unverified breakpoint with the adapter's
    complaint in its tooltip.</li>
  <li>The <strong>pass count</strong> goes as that adapter's hit-condition expression, <code>%3</code> for every third, which not all read alike: a breakpoint stopping every time is the adapter
    not doing it. An adapter declaring it supports neither has the field dropped instead, because a request setting a file's breakpoints sets <em>all</em> of them.</li>
</ul>

<h2>Logpoints</h2>
<p>
  A breakpoint with a <strong>log message</strong> does not stop the program: each hit prints the message to the run console and the program goes on. It is how to watch a line in a loop or a
  request handler without freezing it. The message is plain text with <code>{'{'}path{'}'}</code> placeholders — <code>order {'{'}order.id{'}'} has {'{'}items[0].qty{'}'} lines</code> — read from the frame the way a
  watch is read (a name, <code>.field</code>, <code>[0]</code>), and <code>{'{{'}</code> / <code>{'}}'}</code> are literal braces. A placeholder that cannot be read prints the reason in its place rather than
  nothing. Common JDK types print as values — a <code>BigDecimal</code> as <code>123.45</code>, a date as ISO text, an enum as its name, a list as <code>ArrayList(size=3)</code> — and any other object as <code>Type@id</code>; use a longer path to print one of its fields. A condition and a pass count apply first, so a logpoint can say "only when <code>total &gt; 100</code>". Imber can set them too (below); the breakpoint list marks them <em>logpoint</em>.
</p>

<h2>Imber debugging</h2>
<p>
  With the <em>Debugger</em> group of tools on (Settings › Imber), Imber, the assistant, can debug a Java program the way you would, on the very session this panel shows: it sets breakpoints and logpoints, launches or attaches (each asks first), waits for a stop, reads the stack and values, steps and lets go. You watch the same stop and can take over with the buttons you already have.
</p>
<ul>
  <li><strong>Its breakpoints are yours to control.</strong> They are drawn with a sparkle in the gutter, badged <em>Imber</em> in the list, and you can disable or delete them like any other.</li>
  <li><strong>When the program stops while Imber is not waiting</strong>, Bennu takes a snapshot itself and shows a card in the conversation with <em>Send to Imber now</em>.</li>
  <li><strong>Changing the program</strong> is a separate switch, off by default, with no undo; every change is listed in the Debug panel as an <em>Imber action</em>.</li>
</ul>
<p>
  The full description (what each tool does, what asks, session lifetime, snapshots, the mutate tools) is on the page <strong>Imber: Debugging with Imber</strong>.
</p>
