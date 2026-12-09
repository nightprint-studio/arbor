<script lang="ts">
  /**
   * `.http` / `.rest` files: the syntax, how a buffer reads, what the rows above a request do, environments, and
   * writing a request from a Spring endpoint.
   */
  const OPTIONAL = [
    'GET {{host}}/orders',
    '  ?status={{status?}}              left out when there is no status',
    '  &page={{page ?? 0}}              0 when there is none',
    '  &size={{size:int ?? 20}}         must be a whole number',
    '  &sort={{sort | lower}}',
    '  #&debug=true                      switched off',
    'X-Trace: {{trace?}}                 no header at all without a trace',
  ].join('\n');

  const FILTERS = [
    '{{ name | upper | prefix("ID-") }}            ID-ANN',
    '{{ title | slug }}                            my-first-post',
    '{{ email | split("@") | first }}              ann',
    '{{ ids | sort | uniq | join(",") }}           1,2,3',
    '{{ password | sha256 }}                       hex digest',
    '{{ payload | hmac_sha256(secret, "base64") }} signature',
    '{{ "user:pass" | base64 }}                    dXNlcjpwYXNz',
    '{{ $isoTimestamp | sub("7d") }}               a week ago',
    '{{ login.response.body | jp("data.id") }}     a path out of JSON',
  ].join('\n');

  const LISTS = [
    '@tags = [red, green, blue]',
    '@filters = {status: open, owner: ann, page: }',
    '',
    'GET {{host}}/items',
    '  ?tag={{tags | repeat}}            ?tag=red&tag=green&tag=blue',
    '  &{{filters | query}}              &status=open&owner=ann   (page has no value: left out)',
    'X-Tags: {{tags | join(", ")}}       red, green, blue',
  ].join('\n');

  const JWT = [
    '@secret = my-signing-key',
    '@claims = {sub: ann, role: admin, iat: 1516239022}',
    '',
    '### Call with a signed token (HS256)',
    'GET {{host}}/me',
    'Authorization: Bearer {{ claims | jwt(secret) }}',
    '',
    '### Algorithm and a header field spelled out',
    'GET {{host}}/me',
    'Authorization: Bearer {{ claims | jwt(secret, "HS256", "{kid: k1}") }}',
    '',
    '### Unsigned, for a server that only decodes',
    'Authorization: Bearer {{ claims | jwt(secret, none) }}',
  ].join('\n');

  const DIRECTIVES_EX = [
    '@fragment json',
    'Content-Type: application/json',
    'Accept: application/json',
    '',
    '### Create an order',
    '@name create',
    '@if env != "prod"',
    '@let trace = $uuid',
    '@expect status == 201',
    '@retry 2 on 503 backoff 300ms',
    'POST {{host}}/orders',
    '@use json',
    '  @if token',
    'Authorization: Bearer {{token}}',
    'X-Trace: {{trace}}',
    '',
    '{ "id": "{{trace}}", "note": "{{note?}}" }',
    '',
    '### One request per user',
    '@for user in 1..5',
    'GET {{host}}/users/{{user}}',
  ].join('\n');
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
  <li><code>#</code> and <code>//</code> start a comment. <code>@name login</code> names a request, whose answer later requests read as
    <code>{'{{'}login.response.body.token{'}}'}</code>.</li>
</ul>

<h2>Values that may be missing</h2>
<p>
  Inside <code>{'{{ … }}'}</code> a name can say what to do when it has no value, what type it must have, and be reshaped by <strong>filters</strong> chained with <code>|</code> — the way a shell chains commands.
</p>
<pre><code>{OPTIONAL}</code></pre>
<ul>
  <li><code>{'{{x?}}'}</code> — <em>optional</em>: when <code>x</code> is not defined or is empty, the whole query parameter, header or JSON property that holds it is <strong>left out</strong>. Without <code>?</code> an undefined name stops the send and stays visible as <code>{'{{x}}'}</code>.</li>
  <li><code>{'{{x ?? 10}}'}</code> — <em>default</em>: the value to use when <code>x</code> has none.</li>
  <li><code>{'{{x:int}}'}</code> — <em>type</em>: <code>int</code>, <code>number</code>, <code>bool</code>, <code>date</code>, <code>datetime</code>, <code>uuid</code>, <code>string</code>. A value of another shape is an error, not a request that fails on the server.</li>
  <li><code>{'{{host ~ "/api/" ~ version}}'}</code> — <code>~</code> joins values and text.</li>
  <li><code>#</code> in front of a query or header line switches it off without deleting it; the HTTP panel shows the row with a checkbox.</li>
  <li>In a JSON body, a property whose value is an optional expression that has no value is removed, comma included.</li>
</ul>

<h2>Pipe filters</h2>
<p>
  <code>{'{{ name | upper | prefix("ID-") }}'}</code>: each filter takes the value so far and gives the next. An argument is a variable when one with that name exists, else the word itself; quote it to be sure. Completion offers every filter after the <code>|</code>, with what it takes.
</p>
<pre><code>{FILTERS}</code></pre>
<ul>
  <li><strong>Text</strong> — <code>upper</code> <code>lower</code> <code>capitalize</code> <code>trim</code> <code>replace(a, b)</code> <code>remove(x)</code> <code>tr(abc, xyz)</code> <code>prefix</code> <code>suffix</code> <code>left(n)</code> <code>right(n)</code> <code>substr(from, len)</code> <code>pad_left(n, c)</code> <code>pad_right(n, c)</code> <code>slug</code> <code>snake</code> <code>kebab</code> <code>camel</code> <code>length</code> <code>then(yes, no)</code> <code>default(x)</code></li>
  <li><strong>Lines and words</strong> — <code>lines</code> <code>words</code> <code>head(n)</code> <code>tail(n)</code> <code>cut(i, sep)</code> <code>grep(x)</code> <code>grep_v(x)</code> <code>split(sep)</code></li>
  <li><strong>Lists</strong> — <code>join(sep)</code> <code>csv</code> <code>repeat</code> <code>indexed</code> <code>first</code> <code>last</code> <code>nth(i)</code> <code>take(n)</code> <code>skip(n)</code> <code>count</code> <code>sort</code> <code>uniq</code> <code>compact</code> <code>reverse</code> <code>sum</code></li>
  <li><strong>Maps</strong> — <code>query</code> <code>keys</code> <code>values</code> <code>pick(a, b)</code> <code>omit(a)</code> <code>merge(map)</code> <code>get(k)</code> <code>compactmap</code></li>
  <li><strong>Encoding</strong> — <code>urlencode</code> <code>urldecode</code> <code>base64</code> <code>base64url</code> <code>unbase64</code> <code>hex</code> <code>unhex</code> <code>json</code> <code>html</code></li>
  <li><strong>Hashes</strong> — <code>sha256(enc)</code> <code>hmac_sha256(key, enc)</code></li>
  <li><strong>Tokens</strong> — <code>jwt(key, alg, header)</code> <code>jwt_payload</code> <code>jwt_header</code></li>
  <li><strong>Numbers</strong> — <code>add</code> <code>sub</code> <code>mul</code> <code>div</code> <code>mod</code> <code>abs</code> <code>round</code> <code>floor</code> <code>ceil</code> <code>min</code> <code>max</code></li>
  <li><strong>Dates</strong> — <code>date(fmt)</code> <code>epoch</code> <code>iso</code>; <code>add</code> and <code>sub</code> take durations: <code>{'{{$isoTimestamp | sub("7d")}}'}</code></li>
  <li><strong>JSON</strong> — <code>jp(path)</code> reads a path out of a JSON text; <code>pretty</code> <code>minify</code></li>
</ul>

<h2>Lists and maps</h2>
<p>
  A list is written as text — <code>[a, b, c]</code> or <code>a,b,c</code> — and a map as <code>{'{a: 1, b: 2}'}</code> or <code>a=1&amp;b=2</code>; they live in a variable like any value. What they become depends on the filter:
</p>
<pre><code>{LISTS}</code></pre>
<ul>
  <li><code>{'{{tags | join(",")}}'}</code> — one value: <code>a,b,c</code>.</li>
  <li><code>{'{{tags | repeat}}'}</code> as the whole value of a query parameter — one row per item: <code>tag=a&amp;tag=b</code>; <code>indexed</code> gives <code>tag[0]=a&amp;tag[1]=b</code>.</li>
  <li><code>{'{{filters | query}}'}</code> as a whole query line — one parameter per entry of the map, the ones with no value left out. <code>pick</code>, <code>omit</code> and <code>merge</code> shape the map first.</li>
</ul>

<h2>Bearer tokens and JWTs</h2>
<p>
  <code>jwt</code> signs the map in front of it: <code>{'{{ claims | jwt(key, alg, header) }}'}</code>. The key is the only argument that is required; the algorithm is <code>HS256</code> unless said, or <code>none</code> for an unsigned token; <code>header</code> adds fields to the JWT header (<code>{'{kid: k1}'}</code>). A value in quotes is a string; a bare number, <code>true</code> or <code>null</code> is JSON.
</p>
<pre><code>{JWT}</code></pre>
<p>
  A key is text unless it starts with <code>hex:</code> or <code>base64:</code>, which stand for the bytes they spell — for a secret that is itself a digest. <code>sha256("key")</code> gives exactly that spelling, and a filter argument may be an expression of its own, so it fits in the call: <code>{'{{ claims | jwt(chiave | sha256("key")) }}'}</code>. Expiry and issue time are plain claims, in seconds: <code>{'{iat: 1700000000, exp: 1700003600}'}</code>; build them with <code>$timestamp</code> and <code>add</code> in a <code>@let</code> (see the example above).
</p>
<p>
  <code>jwt_payload</code> and <code>jwt_header</code> read a token back as JSON, ready for <code>jp</code>: <code>{'{{login.response.body.token | jwt_payload | jp("sub")}}'}</code>. The signature is not checked.
</p>

<h2>The answer of an earlier request</h2>
<p>
  A request named with <code>@name login</code> keeps its last answer; later requests read it as <code>{'{{login.response.body.token}}'}</code>, <code>{'{{login.response.status}}'}</code>, <code>{'{{login.response.headers.Location}}'}</code> or <code>{'{{login.response.time}}'}</code>. Run the named request first (or <strong>Run all</strong>); the answer stays until Arbor is closed.
</p>

<h2>Directives</h2>
<p>
  A line that starts with <code>@</code> and a keyword — no <code>#</code> in front — changes what the request does. A <code>#</code> in front still works (<code># @name login</code>), but other tools treat the other directives as unknown lines, which is harmless.
</p>
<pre><code>{DIRECTIVES_EX}</code></pre>
<ul>
  <li>A directive acts on <strong>the request of its block</strong> — the lines under a <code>###</code> title, up to the next one. Above the first <code>###</code> there is no request, so only variables (<code>@name = value</code>) and <code>@fragment</code> blocks belong there; a <code>@let</code> or <code>@if</code> put there is flagged, and what it defines is not seen by the requests below.</li>
  <li><code>@name</code> · <code>@doc</code> — the request's name, and a line of notes.</li>
  <li><code>@if condition</code> · <code>@unless condition</code> — above a request: send only when it holds. Above a query or header line: the line only counts when it holds. Conditions compare (<code>== != &lt; &lt;= &gt; &gt;=</code>, <code>contains</code>, <code>startswith</code>, <code>endswith</code>), combine (<code>and or not</code>, parentheses) or test a name alone (<code>@if token</code>: it has a value).</li>
  <li><code>@for id in 1,2,3</code> — send once per value; <code>1..5</code> is a range, <code>@users.csv</code> reads a value per line from a file beside the .http file, <code>{'{{ids}}'}</code> reads a list. Several <code>@for</code> lines multiply. At most 500 passes.</li>
  <li><code>@let name = {'{'} … {'}'}</code> — a map or list may be written over several lines: open the bracket, put one entry per line, close it. The lines are joined as one; a bracket that is never closed leaves the line as written. The same goes for a file variable, <code>@claims = {'{'} … {'}'}</code>.</li>
  <li><code>@let name = expression</code> — a value computed <strong>once per pass</strong> and available as <code>{'{{name}}'}</code>: <code>@let trace = $uuid</code> keeps the same id in the URL, a header and the body, and across the passes of a series it is a new one for each.</li>
  <li><code>@expect status == 201</code> — an assertion on the answer, the same ones as Hirundo's tests (<code>header.x contains …</code>, <code>body.id exists</code>, <code>time &lt; 500ms</code>); <code>status 201</code> is short for <code>status == 201</code>. The results show in the panel's Tests tab.</li>
  <li><code>@timeout 5s</code> · <code>@no-redirect</code> · <code>@insecure</code> — how this request is sent.</li>
  <li><code>@retry 3 on 502,503 backoff 500ms</code> — try again, up to 3 more times, when the answer has one of those statuses (any 5xx and a failed connection when none is given), waiting 500 ms, then 1000, and so on.</li>
  <li><code>@env staging</code> — run in that environment whatever the panel has selected.</li>
  <li><code>@fn name(value, other) = expression</code> — a function of your own, called after a pipe like any filter: <code>{'{{ claims | name(chiave) }}'}</code> runs the expression with <code>value</code> = what is on the left of the <code>|</code> and <code>other</code> = the argument. It takes at least one parameter, and the call must give exactly as many values (the one on the left included). The expression is written like the inside of a <code>{'{{ }}'}</code>, may use the file's variables and other functions, and its parameters win over variables of the same name. Define it anywhere in the file; a built-in filter of the same name is the one that runs. Example: <code>{'@fn bearer(claims, key) = claims | jwt(key | sha256("key"))'}</code>, then <code>{'Authorization: Bearer {{ claims | bearer(chiave) }}'}</code>.</li>
  <li><code>@fragment name</code> · <code>@use name</code> — a block written once and added where used: its header and body lines, and its directives too (<code>@let</code>, <code>@expect</code>, <code>@timeout</code>…). A <code>@let</code> that every endpoint needs — the bearer token, say — lives in one fragment with the <code>Authorization</code> line, and each request just says <code>@use auth</code>. The fragment's own variables are not checked: they come from the requests that use it.</li>
</ul>
<p>
  The dynamic variables are <code>$uuid</code>, <code>$timestamp</code>, <code>$isoTimestamp</code>, <code>$date</code>, <code>$time</code>, <code>$epochMs</code>, <code>$randomInt</code>, <code>$random.integer(a, b)</code>, <code>$random.hex(n)</code> and <code>$random.string(n)</code>. Each is produced once per send; use <code>@let</code> to keep one.
</p>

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
  <li><strong>N usages</strong> over a <code>@variable</code> or a request named with <code>@name</code> counts where <code>{'{{'}…{'}}'}</code> uses it in the file. Press it to jump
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
