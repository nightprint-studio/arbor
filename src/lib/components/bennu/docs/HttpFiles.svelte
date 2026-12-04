<script lang="ts">
  /**
   * `.http` / `.rest` files: the syntax, how a buffer reads, what the rows above a request do, environments, and
   * writing a request from a Spring endpoint.
   */
</script>

<span class="eyebrow">Spring</span>
<h1>HTTP files</h1>

<p class="doc-lead">
  A <code>.http</code> (or <code>.rest</code>) file is a list of requests written as text, kept in the repository next to the code that answers them. Bennu edits it as a
  list of requests rather than as plain text, and sends each one through the same engine Hirundo uses.
</p>

<h2>Writing requests</h2>
<pre><code>@host = http://localhost:8080

### Login
POST {'{{'}host{'}}'}/auth/login
Content-Type: application/json

{'{'} "user": "ann", "password": "{'{{'}$uuid{'}}'}" {'}'}

### List orders
GET {'{{'}host{'}}'}/api/orders
  ?status=open
  &amp;page=1
Accept: application/json</code></pre>
<ul>
  <li>A request is a method and a URL, then headers, a blank line and a body. <code>###</code> separates requests, and what follows it on the line is the request's name.</li>
  <li><code>@name = value</code> defines a variable for the whole file; <code>{'{{'}name{'}}'}</code> uses it, in the URL, a header or the body. Dynamic ones such as
    <code>{'{{'}$uuid{'}}'}</code> are produced on each send.</li>
  <li>A long query can continue on the next lines, indented, each starting with <code>?</code> or <code>&amp;</code>.</li>
  <li>In a body, a line starting with <code>&lt;</code> reads the body from a file; one starting with <code>&gt;</code> hands the response to a handler or saves it to a file.</li>
  <li><code>#</code> and <code>//</code> start a comment. <code># @name login</code> names a request, whose answer later requests read as
    <code>{'{{'}login.response.body.token{'}}'}</code>.</li>
</ul>

<h2>How the buffer reads</h2>
<ul>
  <li><strong>Each request is a block.</strong> Its lines are tinted, with an edge coloured by the verb — green <code>GET</code>, blue <code>POST</code>, amber
    <code>PUT</code>, purple <code>PATCH</code>, red <code>DELETE</code> — and the <code>###</code> line, which carries the name, is the strongest band.</li>
  <li><strong>The URL is coloured part by part:</strong> scheme, host, each path segment, the <code>?</code>, every query key and every value, and the
    <code>{'{{'}variables{'}}'}</code> and <code>{'{'}pathVariables{'}'}</code> in a colour of their own. A parameter is told from its neighbour at a glance.</li>
  <li><strong>Folding.</strong> The gutter folds a whole request (from its <code>###</code> line), the headers (from the request line) and a body (from its first line). Fold all
    requests to see the file as a table of contents.</li>
</ul>

<ul>
  <li><strong>The resolved URL</strong> is written after the request line, in a small grey tag (<code>→ http://localhost:8080/api/orders/42</code>), once the variables the file defines
    are filled in — also through variables that use other variables. It is left out while a variable is still missing, since an environment's values are not known to the editor.</li>
  <li>A <code>@variable</code> and its uses are coloured wherever they appear: in the URL, in headers, in a body and in the value of another variable.</li>
</ul>

<h2>The toolbar</h2>
<p>
  On the file's own bar: <strong>Write a request from a Spring endpoint</strong> (the same list as the HTTP panel's <em>From endpoint</em>) and <strong>Run the request at the caret</strong>.
</p>

<h2>Settings</h2>
<p>
  <strong>Settings › HTTP files</strong> chooses what is drawn: the tinted request blocks, the URL colours, the resolved URL, and each row above a request (Run, last answer, cURL,
  Spring handler, usages) one by one. Nothing here changes how a request is sent.
</p>

<h2>The rows above a request</h2>
<p>
  The same grey rows Bennu draws above a Java method:
</p>
<ul>
  <li><strong>▶ Run</strong> sends the request. <kbd>Ctrl</kbd> + <kbd>Enter</kbd> does the same from the caret, and so does the ▶ in the gutter.</li>
  <li><strong>The last answer</strong> — <code>200 · 61 ms</code> — appears beside it once the request has been run from this file, and updates on each run.</li>
  <li><strong>cURL</strong> copies the request as a <code>curl</code> command, with the file's own variables filled in; one that comes from an environment or is dynamic stays as
    <code>{'{{'}name{'}}'}</code>, so what is still missing is visible.</li>
  <li><strong>⇢ OrderController.get</strong> appears when the method and path match a Spring endpoint of the project (a variable stands for one segment); press it to open the handler.</li>
  <li><strong>N usages</strong> over a <code>@variable</code> or a request named with <code># @name</code> counts where <code>{'{{'}…{'}}'}</code> uses it in the file. Press it to jump
    (one use) or to list them (several), like the count over a Java member.</li>
</ul>

<h2>Hover on a variable</h2>
<p>
  Over a <code>{'{{'}variable{'}}'}</code>, a card says where it comes from: a <strong>file variable</strong> with its value (masked when the name suggests a token or a password),
  an <strong>environment variable</strong> with the environment's name, a <strong>dynamic</strong> one with what it produces, the <strong>response</strong> of a named request, or
  <strong>undefined</strong> — which is also why that request cannot be sent.
</p>

<h2>Environments and the response</h2>
<p>
  Beside the file, <code>http-client.env.json</code> defines environments, and the HTTP panel on the right picks one; its variables are offered by completion and fill the
  <code>{'{{'}…{'}}'}</code> they name. An environment that looks like production is <strong>protected</strong>: a <code>POST</code>, <code>PUT</code>,
  <code>PATCH</code> or <code>DELETE</code> asks for confirmation first. The panel shows the response (pretty, raw, headers, tests), the history of what was sent, and
  <strong>Run all</strong> for every request of the file in order.
</p>

<h2>A request from an endpoint</h2>
<p>
  <strong>From endpoint</strong> in the HTTP panel — or <em>HTTP: Write a request from a Spring endpoint</em> in the command palette — opens a list of the project's Spring
  endpoints. Type to filter by path, controller or handler; <kbd>Enter</kbd> writes the request at the end of the open file and puts the caret on it:
</p>
<ul>
  <li>the method and the full path — class and method mappings joined, with the constants they use (<code>BASE_PATH + "orders"</code>) already evaluated, wherever in the project they are declared. A constant that cannot be read (one from a library, say) stays as a variable named after it, <code>{'{{Api.BASE}}'}</code>, for you to define;</li>
  <li>path variables as <code>{'{{'}id{'}}'}</code>, required query parameters as <code>?name=</code>, <code>Accept</code> from what the handler produces, and a JSON body when it takes one;</li>
  <li><code>@baseUrl</code> is added at the top when neither the file nor an environment defines it.</li>
</ul>
<p>
  The same request can be written from the <code>⇢</code> in the gutter of the controller itself, where it can also be run straight away.
</p>
