<script lang="ts">
  /** Short command — what it is, how the field works, how it is taught and tuned. */
  import Callout from '$lib/components/shared/ui/Callout.svelte';
</script>

<span class="eyebrow">Short command</span>
<h1>Short commands: how they work</h1>

<p class="doc-lead">
  How the short command works: a few words typed where the caret is — <code>lista messaggi bozza a11</code>, <code>metodo che conta i messaggi per stato</code>,
  <code>apri vulnerabilità</code> — read into code, a query method or an IDE action. No model: a small Italian and English dictionary, the
  project's declarations and what is in scope.
</p>

<p>What a command can say, by kind:</p>
<ul>
  <li><a href="#commands-code">Code from words</a> — expressions, methods, streams on a list, query methods, objects, guards.</li>
  <li><a href="#commands-actions">Actions and refactorings</a> — palette entries, refactorings, replacements, changes to many declarations, sequences and macros.</li>
  <li><a href="#commands-questions">Questions about the project</a> — what it has, counted, listed and grouped (classes, methods, endpoints, files…), forms, Spring, JPA, Struts, libraries, the profiler, git.</li>
  <li><a href="#commands-data">Data</a> — rows, counts and checks read from the project's database.</li>
  <li><a href="#commands-watches">Watches</a> — something to wait for, and what to do then.</li>
</ul>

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
</dl>
<p>
  A command can also be written as a comment, as a step of what you are about to write: <code>// lista messaggi bozza e raggruppali per
  mittente</code>. With the caret on that line, <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>K</kbd> opens the field with the comment in it, and the
  code takes the comment's place.
</p>
<p>
  Shorthands work as in a quick note: <code>x</code> is <em>per</em>, <code>nn</code> <em>non</em>, <code>cn</code> <em>con</em>,
  <code>k</code> <em>che</em>, <code>tt</code> <em>tutti</em>, <code>msg</code> <em>messaggio</em>. A command with no verb that starts with
  <code>tutti</code> / <code>tutte</code> is a <code>lista</code>.
</p>

<h2>Suggestions while typing</h2>
<p>
  While a word is being typed, the words that finish it show under the field — the values of the fields the command already named
  first (by their name, by the Italian word for them — <code>bozza</code> for <code>DRAFT</code> — and by the code an enum constant
  carries), then fields, services, variables, and verbs for the first word. The ones starting with what you typed come first, then
  the ones a letter off. With nothing typed yet, commands that fit where the caret is. <kbd>Ctrl</kbd>+<kbd>Space</kbd> shows them
  at once. <kbd>Tab</kbd> or <kbd>↵</kbd> takes the one marked (<kbd>↑</kbd> <kbd>↓</kbd> move it); <kbd>Ctrl</kbd>+<kbd>↵</kbd> runs the
  command anyway; <kbd>Esc</kbd> hides them.
</p>
<p>
  In a question about the project the field offers what can follow: after <code>endpoint con</code> an annotation, a parameter, a type;
  after <code>@</code> the annotations the project uses; after <code>di tipo</code> or <code>in</code> its classes and roles; after
  <code>package</code> its packages. While such a question is typed, the badge counts what it finds (<code>⌕ 12</code>) once the project's
  code has been read — never before — and the line under the field says what it understood and the count's answer.
</p>

<h2>Dictating a command</h2>
<p>
  <em>Short command: dictate it</em> in the palette listens (pressed again, it stops) and puts what you said in the field at the caret,
  read like typed words: <code>avvisami quando finisce la build</code>.
</p>

<h2>What can I ask? (cosa puoi fare)</h2>
<p>
  <code>cosa puoi fare?</code> (or <em>Short command: what can I ask?</em> in the palette) lists examples of everything the field can be
  asked, written with the project's own names — a service, an entity, an enum of it. <kbd>↑</kbd> <kbd>↓</kbd> and <kbd>↵</kbd> type one
  into the field, to send it or change it first.
</p>

<h2>Questions about the IDE</h2>
<p>
  <code>come rinomino un metodo?</code>, <code>dove vedo i problemi</code>, <code>help formattazione</code>: a command that asks (it ends
  with <code>?</code>, starts with <code>come</code>, <code>dove</code>, <code>perché</code>, or with <code>help</code> / <code>aiuto</code>) is
  answered from this manual and Arbor's: the three sections that answer best, each with the lines that say most, show under the field.
  A question about a key (<code>con quale tasto rinomino?</code>, <code>shortcut for format</code>) shows the line with the key, and the
  key itself beside the title; a <code>cos'è …</code> / <code>what is …</code> shows the section's opening sentence. Inflected forms
  (<code>rinominando</code>, <code>rinominare</code>) find what the base word does.
  <kbd>↵</kbd> moves onto them, <kbd>↑</kbd> <kbd>↓</kbd> pick one, <kbd>↵</kbd> opens its page; <kbd>Tab</kbd> opens the first. Italian
  words are looked for in English too.
</p>
<p>
  A question without those words is recognised too: <code>non capisco le macro</code>, <code>cm faccio a vedere gli errori</code>. Besides
  its readers, the field has a small model, built into Bennu and trained on thousands of example sentences, that tells what kind of request
  a sentence is: code, a question about the manual or about the project, an action, a watch, several steps, data. It is robust to typos,
  chat shorthand (<code>x</code>, <code>nn</code>, <code>qnd</code>, <code>xké</code>), missing articles and accents. It only picks the
  kind of reading; names, values and code always come from the readers.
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
  field does not take — with the words that would work, a click away. When no reader understood the sentence, the field also says what it
  looks like (<em>Sembra una domanda sul progetto</em>), in the editor and in the field of any other window: a question for the manual
  goes to the manual, an action goes to the actions, and a question about the project names the words it could not read.
</p>

<Callout variant="warning" title="Deleting with nothing to narrow it">
  A delete whose filter has no value deletes everything. It is shown in red with a low confidence, and <kbd>Tab</kbd> does not take it:
  <kbd>Ctrl</kbd>+<kbd>↵</kbd> does, on purpose.
</Callout>

<h2>Teaching a word</h2>
<p>
  <code>pratica è Fascicolo</code>, <code>sosp significa SOSPESA_TEMP</code>: on <kbd>↵</kbd> the word means that name in this project,
  in every command. Words, rules and templates of your own: <a href="#commands-code">Code from words</a>.
</p>

<h2>The Short commands window</h2>
<p>
  The project's words, rules and templates can be read and edited without opening their files: <em>Short commands: words, rules and
  templates…</em> in the palette opens the <em>Short commands</em> window. Its sections are grouped by what you are doing, and
  <kbd>Alt</kbd> + <kbd>1</kbd> … <kbd>8</kbd> pick them in order. Every list has a filter (<kbd>Ctrl</kbd> + <kbd>F</kbd> or <kbd>/</kbd>,
  <kbd>Esc</kbd> clears it) that says how many rows it lets through. <kbd>F1</kbd>, or <em>How it works</em>, takes the tour; it also opens
  by itself the first time.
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
  <em>Inspect</em> and <em>Try</em> (calls with variables as arguments are not templates); <em>Learned</em> the words corrections taught and
  the commands left without an answer.
</p>
<p>
  <strong>Tune.</strong> <em>Reasoning</em> sets how the calls a command could be are ranked, for the project or the profile: a quick
  profile (Cautious asks more, Bold guesses more), how close two answers must be to become a question, the least confidence an answer
  needs to be shown, and the weight of each criterion — Bennu's order by default. <em>Measure</em> makes commands from the project's
  own calls at the moment you press it, nothing stored, and shows how many come back right, asked, silent or wrong, with the tuning in
  use beside the one being edited. <em>Learn from the project</em>, beside the learned weights, teaches them from the project's own
  calls: half of a sample teach (the call the project wrote, over the one ranked above it), the other half judge, and the result is
  kept — and the learned weights switched on — only when more come back right there and none more wrong; the card says how it went
  either way. Each call is asked several ways: the command made from it, the same said otherwise (another verb for the same thing,
  in English, with a typing error), and what the project's own comments right above it say (<code>// recupera le comunicazioni in
  bozza</code>; commented-out code and <code>TODO</code> notes are not taken) — a ranking that only answered the words it was made from
  would have learned the probe, not the project. Your corrections are learned with these and count double. Weights set by hand are
  never replaced. Three criteria read the command through the dictionaries — <em>Method words, other forms</em> (<i>inviate</i> for
  <code>invia</code>), <em>Verb fits</em>, <em>Number fits</em> (a plural asked of a method that gives a list) — and weigh nothing until
  corrections or the project teach them. <em>Settings</em> holds the field's switches.
</p>

<h2>What makes it surer</h2>
<p>
  With <em>Learn from corrections</em> on (Settings › Completion › Learning), what you do with an answer counts: kept as it was, changed,
  or dismissed. The kinds of answer you keep come first next time; a value you change into another (<code>DRAFT</code> into
  <code>SENT</code>) teaches the project that the command's word means the other one. Of several actions, the one picked is offered first
  for the same words next time; and words not understood, then said again differently and used, mean the second wording from then on.
  The commands that got no answer are listed in <em>What Bennu has learned</em>, under <em>Commands not understood</em>.
  <em>Short commands: forget the remembered answers</em> forgets what was picked.
</p>
<p>
  Typing errors are corrected only when one word is clearly meant, and each correction costs confidence; codes with digits
  (<code>a12</code>) are never corrected, only suggested. A word of no language written for a whole field name — <code>tipcom</code> for
  <code>tipologiaComunicazione</code>, the start of each of its parts — names that field. Between methods that do the same thing, the one
  the project calls most — in this file first — is chosen, and the reasons say so. Streams are closed the way the project closes them
  (<code>.toList()</code> or <code>collect(Collectors.toList())</code>).
</p>

<h2>Outside the editor, in any window</h2>
<p>
  <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>8</kbd> (or <em>Command field…</em> in the palette) opens the same reader in any Arbor window —
  Corvus, Picus, the launcher — for everything that needs no caret: <a href="#commands-watches">watches</a>
  (<code>avvisami quando la pipeline di main fallisce</code>), several actions in a row (<code>fetch e poi pull</code>),
  <a href="#commands-questions">questions about the project and its history</a>, git in words, the manual, and the window's own actions
  by their name. What it reads as is a row: <kbd>↵</kbd> starts it, <kbd>↑</kbd> <kbd>↓</kbd> pick among several, <kbd>↑</kbd> in the
  empty field brings back the last command. Code is written only in Bennu's editor. Outside Bennu the steps of a sequence run one after
  the other, without waiting for what a step started.
</p>
