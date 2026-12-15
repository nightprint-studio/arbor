/**
 * Bennu editor file-kind predicates — the single source of truth for "which editor
 * actions apply to this file".
 *
 * Used to gate the command palette, the editor context menu, and the keyboard
 * shortcuts so Bennu never *offers* (or fires) an action that's meaningless for the
 * open file: no "Generate…" / Java intentions on a `.jsp` or `.xml`, no go-to /
 * rename / find-usages on a plain `.txt` / `.md` / `.properties`. One place to
 * change if a new navigable file type is added.
 *
 * Two engines answer these questions now — Bennu's own Java analyzers and whatever language
 * server owns the file — so the predicates below are unions. Which engine replies is the
 * backend's business; whether an action is *offered* is this file's.
 */

import { bennuLspStore } from '$lib/stores/bennu/lsp.svelte';
import { isImageFile } from '$lib/utils/image-files';
import { isCargoManifest } from './cargo-toml-lang';

/** Lower-cased extension of `path` (without the dot), or '' when there is none. */
function ext(path: string | null | undefined): string {
  if (!path) return '';
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf('.');
  return dot >= 0 ? name.slice(dot + 1).toLowerCase() : '';
}

/** A `.java` source — the only kind that supports Generate + the Java intentions. */
export function isJavaFile(path: string | null | undefined): boolean {
  return ext(path) === 'java';
}

/** A JSP-family file (page / fragment / tag file). */
export function isJspFile(path: string | null | undefined): boolean {
  return ['jsp', 'jspf', 'tag', 'tagx'].includes(ext(path));
}

/** An XML-family config file (struts / spring / tiles / mybatis / validation / pom / tld …). */
export function isXmlFile(path: string | null | undefined): boolean {
  return ['xml', 'xsd', 'wsdl', 'xsl', 'xslt', 'tld', 'pom', 'iml', 'fxml'].includes(ext(path));
}

/** A Rust source. Served by a language server — see {@link isLspFile}. */
export function isRustFile(path: string | null | undefined): boolean {
  return ext(path) === 'rs';
}

/**
 * True when a **language server** is the engine for this file.
 *
 * Answered from the backend catalogue (cached in {@link bennuLspStore}) rather than from a list
 * here, because the user's own `[[lsp.servers]]` config can add a language the frontend has never
 * heard of — and a hard-coded list would then withhold go-to from a file that has it.
 *
 * Deliberately independent of whether the server is *running*: a `.rs` file is Rust's whether
 * rust-analyzer has finished starting or has crashed. Gating on liveness would make the actions
 * flicker in and out of the menus during startup, and would route the file to the Java engine in
 * the meantime.
 */
export function isLspFile(path: string | null | undefined): boolean {
  return bennuLspStore.servesFile(path);
}

/**
 * An image — opened as a **preview** rather than refused as binary.
 *
 * Re-exported from the shared list rather than spelled out again here: the set is not Bennu's, and
 * it had already been written three times in the app before the list existed.
 */
export { isImageFile };

/**
 * A web page — the one file kind whose preview is a **program** rather than a picture.
 *
 * Named here so the editor's Preview toggle, and the consent that gates it, key off one list.
 */
export function isHtmlFile(path: string | null | undefined): boolean {
  return ['html', 'htm', 'xhtml'].includes(ext(path));
}

/**
 * A script the Run console can launch — and the FE half of a list the backend also holds
 * (`run_script.rs::is_runnable_script`, which has the unit test pinning it). The two have to
 * agree: an arrow on a file nothing can run is a control that fails when pressed, and a missing
 * arrow on a file that runs fine is a feature nobody finds.
 *
 * Whether it can run *here* is a different question, and deliberately not asked until it is
 * pressed: a `.bat` on a Mac and a `.sh` on a Windows box without Git Bash are both refusals that
 * name what was missing, which teaches more than a greyed-out arrow.
 */
export function isRunnableScript(path: string | null | undefined): boolean {
  return ['sh', 'bash', 'bat', 'cmd', 'ps1'].includes(ext(path));
}

/**
 * A markdown document — the one file kind whose *rendering* is the point.
 *
 * A README is read far more often than it is edited, and what it says is in the rendering: a
 * table is a table, a link is its label, an alert is a coloured box. So it opens in the live
 * preview editor (`shared/ui/MarkdownEditor`) rather than in the code editor, with a toolbar
 * toggle back to the source for the times you are editing the markup itself.
 */
export function isMarkdownFile(path: string | null | undefined): boolean {
  return ['md', 'markdown', 'mdown', 'mkd'].includes(ext(path));
}

/** A geode `.dig` mole script. Highlighted and folded from its grammar; everything else —
 *  completion, hover, go-to, diagnostics — comes from **nd-dig-lsp**, so it reaches the
 *  navigation and diagnostics sets through {@link isLspFile} like any other served language,
 *  and only once the user has that server registered. */
export function isDigFile(path: string | null | undefined): boolean {
  return ext(path) === 'dig';
}

/**
 * True when Bennu's **Java analyzers** understand the file at all — Java (symbols), JSP
 * (page vars + action refs + includes), and config XML (`class="…"` / bean ids / mapper
 * statements). This is the one list; the two predicates below name the two things callers
 * actually want to know, so the set can grow in a single place.
 *
 * `.sql` and the plain text kinds are out: they are *edited* in Bennu (highlighted) but no
 * analyzer in `bennu-be` can say anything about them. `.rs` and `.dig` are out of *this* set too
 * — nothing Java can read either — but they reach the unions below through {@link isLspFile},
 * because a language server can; so is a `Cargo.toml`, which has its own validator.
 */
function isAnalyzedFile(path: string | null | undefined): boolean {
  return isJavaFile(path) || isJspFile(path) || isXmlFile(path);
}

/**
 * True when the file supports semantic navigation — go-to declaration, find usages,
 * rename, file structure.
 *
 * Either engine qualifies: the Java analyzers for a `.java`/`.jsp`/config XML, a language
 * server for anything it serves — which now includes `.dig` when geode's **nd-dig-lsp** is
 * registered, and does not when it is not. That is the whole reason {@link isLspFile} asks the
 * backend catalogue instead of a list here: a go-to that silently does nothing is worse than an
 * action that is not offered, and only the catalogue knows which of the two this file is.
 */
export function supportsCodeNav(path: string | null | undefined): boolean {
  return isAnalyzedFile(path) || isLspFile(path) || isWgslFile(path) || isPatinaFile(path);
}

/** A Patina mod script (`.ptn`). Navigation and diagnostics come from the `language-intel`
 *  extension that serves the extension, through the backend's `patina_intel` route — not a
 *  language server, so {@link isLspFile} never claims it. Without the package installed the
 *  backend answers empty, which is the honest answer for a language nobody installed. */
export function isPatinaFile(path: string | null | undefined): boolean {
  return ext(path) === 'ptn';
}

/** A WGSL shader.
 *
 *  In the navigation and diagnostics sets **whether or not** a language server is installed,
 *  which is what makes it different from every other non-Java entry here: the backend answers
 *  for a shader either way — `wgsl-analyzer` when it is there, and naga plus its own scanner
 *  when it is not. Gating this on {@link isLspFile} would withhold find-usages from a file
 *  that has it. */
export function isWgslFile(path: string | null | undefined): boolean {
  return ext(path) === 'wgsl';
}

/** A RON file. In the diagnostics set only: the backend checks its brackets and syntax, and — when
 *  the file names a Rust type with a `ron-studio:` directive — its fields against that type. There
 *  is no navigation to offer, so it stays out of {@link supportsCodeNav}. */
export function isRonFile(path: string | null | undefined): boolean {
  return ext(path) === 'ron';
}

/**
 * A **build-tool configuration file with a documented vocabulary** — `lombok.config`,
 * `junit-platform.properties` and `struts.properties`.
 *
 * By name and not by extension, because that is the only thing that separates them from the
 * hundred other `.properties` in a legacy tree. The backend's `toolconf` extension keys on exactly
 * these names, and this predicate has to stay in step with it: a name here that the backend does
 * not own costs a round trip per keystroke for an empty answer, and one it owns that is missing
 * here means the squiggles never arrive.
 *
 * Its own predicate rather than a clause inside {@link supportsDiagnostics}, because the editor
 * asks the same question twice — *does this file have diagnostics* and *does the request need the
 * live buffer* — and the answer is yes to both for the same reason: the check is computed from the
 * text, so sending the file from disk would squiggle the version you already fixed.
 */
export function isToolConfigFile(path: string | null | undefined): boolean {
  const name = (path ?? '').split(/[\\/]/).pop()?.toLowerCase() ?? '';
  return (
    name === 'lombok.config'
    || name === 'junit-platform.properties'
    || name === 'struts.properties'
  );
}

/**
 * Extensions whose files are text somebody writes prose into.
 *
 * They reach {@link supportsDiagnostics} for **one** contributor — the encoding check — which is
 * about bytes rather than about a language, so no analyzer needs to understand the file for it to
 * have something true to say. A legacy tree keeps almost all of its accented text in exactly these:
 * message bundles, templates, SQL seed data, a README.
 */
const PROSE_EXTS = new Set([
  'properties', 'txt', 'md', 'sql', 'yml', 'yaml', 'json', 'csv', 'tsv', 'tab', 'jinja', 'jinja2', 'j2',
  'ini', 'conf', 'env', 'ftl', 'vm', 'css', 'js', 'ts',
]);

/**
 * True when it is worth asking `bennu_diagnostics` about the file.
 *
 * Nearly the same set as {@link supportsCodeNav}, and named separately because the *reason* differs:
 * navigation is hidden for lack of an index, whereas a validation request for a file no engine
 * understands would spend a round-trip per keystroke on an answer that can only be empty.
 *
 * A **`Cargo.toml`** is in this set and not in the navigation one, which is the difference the two
 * names exist for: the manifest schema has plenty to say about whether the file is right, and
 * nothing to say about going to a declaration in it.
 *
 * The **prose kinds** are here for the encoding check alone. That check is not about a language —
 * it reports a character the file was not written with — so "no engine understands this file" stops
 * being a reason to skip it: a corrupted `è` in a message bundle is exactly the case, and the file
 * used to be asked nothing at all. The request rides the idle debounce and the scan is linear, so
 * the cost is one round trip per pause in typing.
 */
export function supportsDiagnostics(path: string | null | undefined): boolean {
  return isAnalyzedFile(path) || isLspFile(path) || isCargoManifest(path) || isWgslFile(path)
    || isPatinaFile(path) || isRonFile(path) || isToolConfigFile(path) || PROSE_EXTS.has(ext(path));
}

/**
 * True when the file's diagnostics come from a language server rather than from Bennu's own
 * validators.
 *
 * The distinction the editor needs for its **debounce**: the Java path runs a fast syntactic
 * pass and then a slower resolver-backed one, because both are computed on demand. A server's
 * diagnostics are *pushed* — they already exist by the time they are asked for — so a
 * server-backed file wants one cheap read, not a two-tier schedule.
 */
export function hasPushedDiagnostics(path: string | null | undefined): boolean {
  // A manifest is computed on demand from the buffer, like the Java path — so it wants the ordinary
  // debounce and not the single cheap read a server-backed file wants.
  // A shader is computed on demand too, unless a server took it over — and when one has,
  // `isLspFile` is already true, so this needs no second clause.
  return !isAnalyzedFile(path) && !isCargoManifest(path) && isLspFile(path);
}

/**
 * Whether `path` is a **test source** — Maven's `src/test`, Cargo's `tests` / `benches`.
 *
 * One definition, because two surfaces answer the same question about the same file: the project
 * tree tints a test root green, and the editor's tab strip marks a tab holding one. A second copy
 * of these patterns is a second place for `src/test/kotlin` to be forgotten.
 *
 * Deliberately about the PATH and not about the file's contents: a class under `src/test` is a test
 * source whether or not it declares a single `@Test` — fixtures, builders and base classes are test
 * code too, and they are exactly what you want to see marked when you are reading a failure.
 */
export function isTestSource(path: string | null | undefined): boolean {
  if (!path) return false;
  const p = path.replace(/\\/g, '/');
  return /\/src\/test(\/|$)/.test(p) || /\/(tests|benches)(\/|$)/.test(p);
}

/**
 * A Spring **configuration file** — `application.yml`, `bootstrap.properties`, `application-dev.yaml` —
 * the files a `@ConfigurationProperties` class can be written from.
 *
 * By name, as the backend decides it, because every other `.yml` in a project — a CI pipeline, a Compose
 * file — holds nothing a class could bind.
 */
export function isSpringConfigFile(path: string | null | undefined): boolean {
  const name = (path ?? '').split(/[\\/]/).pop() ?? '';
  return /^(application|bootstrap).*\.(ya?ml|properties)$/i.test(name);
}
