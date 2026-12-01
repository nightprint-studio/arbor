<script lang="ts">
  /** Short command — something to wait for, and what to do then. */
</script>

<span class="eyebrow">Short command</span>
<h1>Short commands: watches</h1>

<p class="doc-lead">
  A watch waits for something and then acts: the field shows <code>◷</code> and what was understood, <kbd>↵</kbd> starts it, and Arbor
  keeps it from there. In Bennu's editor or, outside it, in the command field of any window (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>8</kbd>).
  How the field works: <a href="#commands">Short commands</a>.
</p>

<h2>Notified when a build or a run ends</h2>
<p>
  A Maven goal, a test, a program of this window: <code>avvisami quando finisce la clean install</code>, <code>dimmi quando fallisce il
  test</code>, <code>notify me when the build ends</code>. The words after the verb are looked for in the run's name and command line;
  <code>la build</code> or <code>il comando</code> is any run. A service it launched saying it is up (Spring Boot, Tomcat, Quarkus,
  Micronaut, Jetty, WildFly, Vite): <code>dimmi quando il microservizio ordini è partito</code>.
</p>

<h2>A line in the log, a run too long</h2>
<p>
  <code>avvisami se nel log compare OutOfMemory</code>, <code>quando il log di OrdiniApplication dice Started</code>,
  <code>avvisami se la build dura più di 10 minuti</code> (taken off, unfired, when it ends in time).
</p>

<h2>A merge request and its pipeline</h2>
<p>
  Closed, merged, or its pipeline finished: <code>quando la MR 12 è chiusa fai il merge della 13</code>, <code>avvisami quando la pipeline
  della MR 7 finisce</code>. The repository must be open in Corvus for the merge request to be checked (once a minute).
</p>

<h2>A time</h2>
<p>
  <code>ricordami alle 18 di fare il push</code>, <code>tra mezz'ora avvisami</code>, <code>domani alle 9:30 …</code>,
  <code>ogni lunedì alle 9 fai la clean install</code>, <code>ogni 10 minuti …</code>.
</p>

<h2>The world</h2>
<p>
  <code>quando la pipeline di main fallisce</code>, <code>quando qualcuno commenta la MR 12</code>, <code>quando qualcuno pusha su
  develop</code> (the remote is fetched every few minutes), <code>quando localhost:8080/health risponde</code>, <code>quando cambia
  application.yml</code> — only what happens after the watch is made counts.
</p>

<h2>What to do then</h2>
<p>
  A notification (the default; <code>ricordami di …</code> gives its text), a merge (<code>fai il merge della 13</code>), or any action of
  the palette said as you would say it in the field (<code>esegui la clean install</code>; see
  <a href="#commands-actions">Actions and refactorings</a>). Either half can come first: <code>fai la clean install quando la MR 12 è
  chiusa</code>. The notification shows in this window, and from the system when Arbor is not in front.
</p>

<h2>Keeping and cancelling watches</h2>
<p>
  Watches on a run end with the session; those on a merge request or a time are kept across restarts. <em>Watches…</em> in the palette
  lists them all, with what each waits for and will do; <kbd>↑</kbd> <kbd>↓</kbd> and <kbd>↵</kbd> cancel one.
</p>

<h2>While you were away (Mentre eri via)</h2>
<p>
  What fired while Arbor was in the background is listed once when you come back, under <em>Mentre eri via</em>.
</p>
