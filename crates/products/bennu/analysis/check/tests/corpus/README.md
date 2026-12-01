# bennu-check differential corpus

A Maven project of small Java files, compiled by the **real javac**, whose output is the oracle
`bennu-check` is measured against. The validator's contract is *zero false positives*: when unsure,
stay silent. A unit test written against a mock resolver cannot prove that; javac over real code can.

- **Negatives** (`*Ok.java`) must compile cleanly. Any Bennu **error** on them is a false positive and
  fails the test. They are the point of the corpus: legal code a naive checker would flag.
- **Positives** (`*Bad.java`) carry one javac error per marked line. A Bennu miss there is *not* a
  failure; it is scored as coverage.
- **Clean modules** (`clean8`, `clean21`) hold realistic, legal, tricky code with no markers. javac
  reports nothing on them, so **any** Bennu diagnostic there, error *or warning*, is a false positive
  and fails the test. See [Clean modules](#clean-modules).

Where Bennu currently stands against the corpus (coverage, triaged false positives): [STATUS.md](STATUS.md).

## Layout

```
tests/corpus/
  pom.xml                  aggregator: compiler settings + the `oracle` profile
  java8/  pom.xml          maven.compiler.release = 8
          src/main/java/corpus/<category>/*.java
          expected.txt     javac golden file (generated, committed)
  java8isolated/           release 8, cases that poison javac for their neighbours (a supertype cycle)
  java8syntax/             release 8, parse errors, one per file (see below)
  java11/ java15/ java17/  release 11 / 15 / 17: the version gates (see below); java17 also `corpus.modern`
          pom.xml, src/main/java/corpus/version/*.java, expected.txt
  infer/   pom.xml         release 21, legal code: the type-inference cases (see below), not scored for errors
  java21/ pom.xml          maven.compiler.release = 21: var, records, sealed, switch/patterns, text blocks
          src/main/java/corpus/<category>/*.java
          expected.txt
  clean8/  pom.xml         release 8, legal code only: must compile with zero diagnostics
           src/main/java/corpus/<category>/**/*.java
           expected.txt    header only (anything below it is a corpus bug)
  clean21/ pom.xml         release 21, legal code only
  lombok8/ pom.xml         release 8, legal code only, Lombok on the classpath + annotation processing
           src/main/java/corpus/<category>/**/*.java
           expected.txt
  lombok8bad/ pom.xml      release 8, Lombok on the classpath: the mistakes only Lombok makes possible (marked lines,
           src/main/java/corpus/lombokbad/*.java   like `java8`): a `withX()` with no `@With`, a generated
           expected.txt    getter of a type the interface does not allow
  refresh-expected.ps1     regenerate the golden files (Windows PowerShell 5.1+)
  refresh-expected.sh      the same, POSIX shell; both write byte-identical output
```

The package segment after `corpus` is the **category** the report groups by (`corpus.args` → `args`,
`corpus.imports.lib` → `imports`). A case that compiles at level 8 goes in `java8`; only cases that
need a newer language feature go in `java21`.

### Version-gate modules

`java11`, `java15` and `java17` exist for one reason: a language feature is available from a given release
(`source/version.rs`), and only javac at *that* `--release` can say whether Bennu's threshold is right. Each
module holds a `Gate<N>Bad` (features newer than N, flagged with `feature.not.supported.in.source[.plural]`)
and a `Gate<N>Ok` (everything N already allows, plus restricted identifiers used as plain names).

| module | allows (Ok) | rejects (Bad) |
|---|---|---|
| java11 | `var` (also in lambda parameters), private interface methods, diamond with anonymous class, effectively-final resources | multiple case labels, arrow rules, switch expressions, records, `instanceof` patterns, `sealed` |
| java15 | + switch rules / expressions / `yield`, multiple labels, text blocks | records, `instanceof` patterns, `sealed` |
| java17 | + records, `sealed`/`non-sealed`/`permits`, `instanceof` patterns, local records/enums/interfaces | pattern `switch`, record patterns, `case null` |

javac reports a source-level error **once per file and feature**, so a `Bad` file uses each feature exactly
once, and Bennu (which flags every occurrence) is only scored fairly under that rule. Two things cannot be
expressed as a corpus case: a **text block** (the error sits on the opening `"""` line, which cannot carry a
trailing marker comment) and `yield` inside a colon `switch` (javac turns it into an unrelated syntax error).
Both stay covered by the unit tests in `source/version.rs`.

### The syntax module

`java8syntax` holds one **parse error per file** (lexical errors, a missing token, a statement in the wrong
place). It is a module of its own so a broken file cannot disturb the semantic cases around it, and so each
marker stays unambiguous. javac's parser recovers differently from tree-sitter: where javac reports a cascade
(a second error far from the first), the case is written on one line so both land on the same line, and a
shape that always cascades is left out. Three kinds of case need a Bennu check of their own because
tree-sitter reads them as legal — the lexer errors javac raises (`source/literals.rs`: `int` too large, a
float out of range, an illegal escape) and the shapes the forgiving grammar accepts (`source/grammar_gaps.rs`:
`assert`/`enum` as a name, a modifier on a local, a declaration as an `if` body, a method with no return
type). Not in the corpus, because Bennu reports the error on another line than javac and the scoring
correctly calls that a false positive: an unclosed string literal and an instance initializer in an
interface. `this = null` is not either: tree-sitter fails to parse it, and a file that does not parse is
checked for syntax only.

### The inference corpus

`infer/` is a different kind of test: **what type does Bennu give an expression?** Each case is a declaration
whose line ends in `// infer`, with the declared type being exactly the type of its initializer:

```java
Optional<Integer> mapped = Optional.of("a").map(String::length); // infer
```

javac compiles the module without a diagnostic (it is a clean module of `refresh-expected`), so every
expectation is assignable in real Java. `tests/infer_corpus.rs` asks `bennu-java` for the initializer's type and
compares it with the declared type resolved the way Bennu resolves any written type.

* `// infer` — Bennu must give exactly that type. Silence or any other answer fails the test.
* `// infer?` — a known gap. Never a failure, but listed in the report (`target/tmp/bennu-infer-corpus.md`) as
  silent, *arguments unsettled* (`List<T>` for `List<String>`) or wrong, and reported as "now exact" once it is
  right so the `?` can go.

A declaration is only a fair case when the initializer has a type of its own: a lambda, a method reference or
`Function.identity()` takes its type from the target, so those are declared without a marker and used by the
cases after them. Run: `cargo test -p bennu-intel --test infer_corpus -- --nocapture`.

### The real-code sweep

A corpus written by hand only finds what its author thought of. `tests/real_code_sweep.rs` is the other
measure: unpack the sources of a library that needs only the JDK (`*-sources.jar` in `~/.m2` — commons-lang3,
commons-collections4 …), and every **error** Bennu reports on it is a false positive, because the library
compiles. It is opt-in (`BENNU_SWEEP_ROOT=<dir>`, layout in the file header) and never fails; it prints the
false positives per check. It found the bugs a hand-written case does not: a nested type sharing a simple name
with another, `T[]` read through a type argument, a `final` declared inside a loop.

The Rust side lives in `crates/products/bennu/analysis/intel/tests/check_corpus.rs` (+ `check_corpus_support/`).
`lombok8` also needs Lombok's jar in `~/.m2` (`mvn compile`, i.e. the refresh script, downloads it); without it that module is skipped with a reason.
It needs the real-JDK resolver (classpath reader, persisted index, `IndexResolver`, project indexer).
Those are `bennu-intel` dependencies, not `bennu-check` ones.

## Markers

A trailing comment on the line javac is expected to report:

```java
api.one(1, 2); // error: compiler.err.cant.apply.symbol
switch (value) { case 1: break; } // error: compiler.err.feature.not.supported.in.source.plural compiler.err.constant.label.not.compatible
```

- `// error:` or `// warn:`, then one or more full javac keys (`compiler.err.…` / `compiler.warn.…`),
  separated by spaces or commas. List every key javac reports on that line.
- Markers are the author's **guess**. javac is the truth: the refresh script prints every disagreement.
- `*Ok.java` and support files carry no markers.

## Refreshing the golden files

Needs the system `mvn` on `PATH` and a JDK 21 on `JAVA_HOME` (nothing is bundled). From this directory:

```powershell
powershell -ExecutionPolicy Bypass -File .\refresh-expected.ps1       # or: .\refresh-expected.ps1 -SkipMaven
```
```sh
bash refresh-expected.sh                                               # or: bash refresh-expected.sh --skip-maven
```

The script runs `mvn -B -P oracle -fae clean compile`, which forks javac with:

| option | why |
|---|---|
| `-XDrawDiagnostics` | `File.java:LINE:COL: compiler.err.key: args`, machine-readable |
| `-Xmaxerrs 100000 -Xmaxwarns 100000` | never truncate at 100 |
| `-XDshould-stop.ifError=FLOW` | keep running flow analysis (definite assignment, exceptions, missing return, exhaustiveness) even when attribution errors exist; javac skips it otherwise. JDK 9+ spelling; not verified on this machine |
| `-Xlint:-options` | silence the positionless "release 8 is obsolete" warning |
| `-Xstdout target/javac-raw.txt` | javac's own transcript, independent of how the plugin re-prints it |
| `<fork>true</fork>` | `-Xstdout` only captures javac's log; in-process the plugin swallows diagnostics through a listener |
| `<failOnError>false</failOnError>`, `-fae` | the corpus fails on purpose; keep both modules going |

It then writes `<module>/expected.txt` (`relative/path/File.java:LINE:COL: compiler.err.key`, sorted,
UTF-8 without BOM). If `javac-raw.txt` is missing it falls back to `[ERROR] path:[line,col] key` lines in
the Maven log. Finally it prints every **CORPUS CASE IS WRONG** row: a marker javac did not confirm, or a
javac diagnostic without a marker. For the clean modules it prints every javac diagnostic as **CLEAN
MODULE DOES NOT COMPILE - corpus bug**, and **CLEAN MODULE NOT VERIFIED** when there is no javac
transcript or no compiled class. Exit code 1 when there is any. Fix the case or the marker, then re-run
with `-SkipMaven` / `--skip-maven`.

Raw diagnostics name the file without its directory, so **file names must be unique within a module**
(the script refuses to attribute an ambiguous name).

## Opening it in IntelliJ

Open `tests/corpus/pom.xml` as a Maven project. The `oracle` profile is off by default, so IntelliJ
compiles normally and shows the same red lines javac reports. Every `*Bad.java` is red by design.

## Running the differential test

```sh
cargo test -p bennu-intel --test check_corpus -- --nocapture
```

It indexes each module against the machine's JDK, validates every file, and compares with
`expected.txt`. It skips (and says why) when no JDK resolves or a golden file is missing.

To see what Bennu says on a file the report names, set `BENNU_CORPUS_DUMP` to part of its path. Every
diagnostic of the matching files is printed, warnings included, as `dump file:line severity [code]
message`:

```sh
BENNU_CORPUS_DUMP=args/ArgsCtorBad cargo test -p bennu-intel --test check_corpus -- --nocapture
```

- Matching is on **file + line**, never column. A Bennu diagnostic claims the whole line range of its
  enclosing statement, because javac and Bennu can point at different lines of one multi-line call.
- The javac-key → Bennu-check mapping is `bennu_check::javac` (`coverage(key)`), the same table the
  langtools and `javac_diff` harnesses use.
- **FAILS** on false positives: a Bennu error where javac reports no error, or any Bennu diagnostic
  (error or warning, any code) on a clean module.
- Writes a markdown report to `CARGO_TARGET_TMPDIR/bennu-check-corpus.md` (with this workspace's target
  redirect: `src-tauri/target/tmp/`). It contains: summary; false positives; clean modules (files, lines,
  false positives, and javac diagnostics that would mean the corpus is broken); mislabeled (both complain,
  but Bennu's check is not mapped to javac's key); coverage by category (`hit/mapped`); coverage by
  javac key; the list of misses; marker/golden disagreements (stale golden file or wrong marker).

## Adding a case

1. Pick the category package and module (level 8 unless the case needs 21).
2. Add the failing shape to a `*Bad.java` with a marker, and its near-identical legal twin to the
   matching `*Ok.java`. Add tricky legal shapes to `*Ok.java` too.
3. Keep javac from cascading:
   - never make a support file (`*Api`, `*Types`, `ImportLib`, …) erroneous;
   - one error **class** per file: structure, annotation, attribution and flow errors live in separate
     files, because an error of one kind can hide another kind in the same class;
   - parse errors (`implements` on an interface) go alone in their own file;
   - put a switch, a flow-checked method or a constructor on **one line** when javac reports at a closing
     brace or reports selector and label separately;
   - spaces, not tabs (javac columns expand tabs).
4. Run the refresh script, fix every CORPUS CASE IS WRONG row, commit the golden file with the case.

## Clean modules

The error modules are tiny isolated files; real code is not. `clean8` / `clean21` hold files of ~100-300
lines that **combine** features the way production code does (a lambda inside an anonymous class inside a
generic inner class calling an overload chosen by boxing), with classes referencing each other across
files and packages. javac compiles them silently, so the test treats every Bennu diagnostic on them as a
false positive, warnings included.

Rules for adding code:

1. Legal Java only, JDK-only, no markers. Level 8 code goes in `clean8`; anything needing 9+ goes in
   `clean21`. Check API availability per release (`List.of`, `Optional.isEmpty`, `String.isBlank` are
   not in 8).
2. Nothing a correct lint may flag either: no unused locals or private members, no dead stores, no real
   switch fall-through, no stray `;`, no `==` on string literals. Suppressions are not applied by the
   validator the test calls, so `@SuppressWarnings` does not help.
3. Nothing javac warns about by default: no for-removal APIs, no `null` or non-`Object[]` arrays passed
   to an `Object...` parameter, no `synchronized` on value-based classes. Raw types and unchecked calls are
   fine (javac only prints a non-located note).
4. Keep file names unique within the module, then run the refresh script: `expected.txt` must stay
   header-only. Commit it with the code.

| module | category | files | lines | covers |
|---|---|---:|---:|---|
| clean8 | `overloads` | 2 | 256 | strict/loose/varargs phases, `null`, boxing vs widening, zero varargs, `Runnable`/`Callable` and `Function`/`Consumer` selection, every method-reference form |
| clean8 | `generics` | 4 | 561 | Stream/Collectors inference (`groupingBy`, `toMap`, `reducing`, `partitioningBy`, `collectingAndThen`), `Comparable<? super T>`, intersection bounds, generic `throws`, capture helpers, self-typed builders, members substituted through 2+ levels, covariant returns, explicit type arguments |
| clean8 | `structure` | 6 | 615 | comments ahead of `this(…)` / `super(…)` (not "statements before", which is Java 25), inner classes and `Outer.this`, local/anonymous classes capturing effectively-final locals, shadowing, initializers, same-named field and methods, labels, enums with constant bodies/abstract methods/constructors, default/static interface methods, `Object` methods on interfaces, `X.super.m()`, protected access across packages |
| clean8 | `flow` | 4 | 830 | finals assigned on every branch/switch arm/try, `while (true)` + `break`, labeled `break`/`continue`, stacked case labels, try-with-resources, multi-catch, precise rethrow, methods ending in `throw` or an infinite loop; the near misses of `infinite-loop` / `dead-branch` / `possible-null-dereference` (a field stop flag, `while (true)` around a call, a local changed between two checks, a disjunction, a call repeated in an `else if`, a null case that leaves, assigns or is checked again); and of the hygiene checks (values compared with `equals`, results kept, `equals` with `hashCode`, resources closed or handed on, exceptions handled, collections changed through an iterator or a concurrent one, formats that agree, `MessageFormat` with `''`, real locks) |
| clean8 | `exceptions` | 1 | 150 | declared, caught, wrapped, narrowed by overrides, functional interfaces with `throws`, `throws X` inferred from lambdas |
| clean8 | `legacy` | 8 | 448 | `Vector`, `Hashtable`, `Enumeration`, raw collections with casts, anonymous raw `Comparator`s, `StringBuffer`, JDBC interfaces, DAO/service layering, snake_case, static single and on-demand imports, `java.util.*` + `java.awt.*` disambiguated by a single-type import |
| clean8 | `service` | 2 | 156 | the reported `Optional<Delegate>` service: presence guard, `get()` chains, the leading-comma three-argument call |
| clean8 | `sweep` | 14 | ~330 | **reductions of false positives found by the real-code sweep** (`intel/tests/real_code_sweep.rs`, Guava / Spring / commons): a nested type inherited several files up while an unrelated type of the same name sorts later (`Cell`, `Entry`, `Entries`), a functional interface that redeclares its parent's method with other type letters, constructors of mixed visibility called with `null`, `Queue<byte[]>`, enum constants with bodies and with `super`, a package-private superclass field that must not shadow the enclosing class's own. Each file is the smallest program that reproduced the report, so the sweep needs running only now and then |
| clean8gaps | — | 1 | ~25 | the known false positives, one reduction per file; see "Known gaps" at the end |
| clean8 | `legacy` (C-style) | 2 | ~330 | `String names[]` fields, parameters and locals, `int m()[]`, `int a, b[]`, raw `Vector`/`Hashtable`/`Enumeration`, `new Integer(5)`, anonymous classes, labels, string `switch` with fall-through, `String.format` with a conditional argument |
| clean8 | `statics` | 7 | 239 | single and on-demand static imports of fields and methods, enum constants (imported and as `switch` labels), interface constants, a nested class's statics by their full path, statics inherited across packages, an own method hiding an on-demand import, a local with the name of an imported method, JDK statics (`Collectors`, `Comparator.comparing`, `emptyList`, `TimeUnit`, `StandardCharsets`) whose type arguments come from the target |
| lombok8 | `lombok` | 11 | 285 | the constructors `@With`/`@Builder` call and a lazy getter, `@Data`, `@Value` + `@Builder(toBuilder)` + `@Singular` + `@With`, `@Builder.Default`, fluent `@Accessors`, `@RequiredArgsConstructor`/`@NonNull`, `@Log`'s `log`, `val`, `@SneakyThrows`/`@Cleanup`, `@Delegate`, a `@SuperBuilder` hierarchy — all read through the members they generate |
| clean21 | `records` | 2 | 212 | compact canonical and delegating constructors, static factories, generic records, records implementing interfaces, a record nested in a record, local records/enums/interfaces |
| clean21 | `sealed` | 6 | 248 | sealed interface and abstract sealed class, final/sealed/non-sealed subclasses across files, exhaustive pattern switches without `default`, nested record patterns, guards |
| clean21 | `modern` | 3 | 401 | switch expressions (arrows, `yield`, colon groups), qualified enum labels, `case null`, pattern scope out of negated `if`/`while`, `var` and `var` lambda parameters, text blocks, private interface methods, effectively-final resources, anonymous diamond, `Stream.toList()` |
| clean21 | `generics` | 1 | 83 | generic records, generic sealed interface matched exhaustively, bounds with `var` |
| clean21 | `overloads` | 1 | 106 | overloads with `var` lambda arity, record constructor references, `Interface.super::m` |
| clean21 | `structure` | 1 | 135 | generic inner class with anonymous diamond and lambda, inner-class diamond creation, local class capturing `var`s, enum with abstract methods in a record |
| clean21 | `service` | 2 | 123 | the reported service with `var`, `isEmpty()`, record patterns on the result |

## Coverage so far

Marked error lines per category (each `*Bad.java` has a clean `*Ok.java` twin):

| module | category | error lines | covers |
|---|---|---:|---|
| java8 | `resolve` | 46 | unresolved variable / method / type / supertype / import (`cant.resolve*`, `doesnt.exist`, `cant.deref`) |
| java8 | `args` | 41 | arity, argument types, conversions, constructors, anonymous classes, `super(…)`/`this(…)` |
| java8 | `overload` | 10 | strict/loose/varargs phases, boxing, widening, `null`, `ref.ambiguous` |
| java8 | `lambda` | 16 | lambda arity/return, overload selection, method references in calls and assignments |
| java8 | `mref` | 11 | unknown, arity, static-vs-instance, constructor refs, ambiguous refs |
| java8 | `generic` | 66 | generic arguments, arity, bounds, assignment, explicit type args, static type-var use, reification, wildcards, raw types (negatives), unresolved type params |
| java8 | `scope` | 15 | inherited / default / static members, static imports, nested and inner types, shadowing |
| java8 | `imports` | 30 | single static, static on-demand, on-demand, nested type imports; ambiguity (project and JDK) and its shadowing negatives |
| java8 | `annotation` | 36 | `@Target`, unknown/missing/duplicate elements, non-constant and ill-typed values, illegal member types, header clauses |
| java8 | `inherit` | 62 | final, class/interface kind, unimplemented abstract, weaker access, override rules, duplicates/erasure, super constructors, modifiers |
| java8 | `flow` | 46 | effectively-final captures, final assignment, definite assignment, missing return, unreported checked exceptions |
| java8 | `condition` | 9 | non-boolean conditions and logical operands |
| java8 | `cast` | 34 | inconvertible casts and assignments, lossy conversions, boxing mismatches |
| java8 | `switches` | 15 | selector types, duplicate/non-constant/qualified/ill-typed labels |
| java8 | `reported` | 2 | the reported `Optional<Delegate>` wrong-third-argument call, one-line and as formatted |
| java8 | `ctorcall` | ~25 | `super(…)`/`this(…)` placement and recursion, reading `this` before `super`, enum/qualified/throwing constructors; `super.m()` / `super.f` / `X.super.m()` misuse and legal forms |
| java8 | `inherit` (cycles) | 3 | `cyclic.inheritance` for classes and interfaces, and the self-referencing generics that are legal |
| java8 | `switches` (constants) | 8 | duplicates through constants and folding, out-of-range / mistyped / non-constant labels, and the legal classic shapes (fall-through, narrow selectors, scope across cases) |
| java11 / java15 / java17 | `version` | see above | one boundary per module |
| java21 | `patterns` | 6 | `instanceof` binding scope, redeclaration, incompatible and unchecked types |
| java21 | `modern` | 15 | records, `var`, patterns, switch expressions, text blocks in calls |
| java21 | `inherit` | 7 | sealed hierarchies, extending a record, record modifiers |
| java21 | `records` | ~20 | instance fields/initializers, accessors, canonical/compact/non-canonical constructors, `super(…)` in a record, `extends Record`, illegal component names/modifiers, local records reaching locals |
| java21 | `flow` | 4 | captures through `var`, pattern variables, switch arms |
| java21 | `switches` | ~32 | selectors and constant labels, exhaustiveness, `yield`/`break`/`return`, dominance, duplicates, guards, unconditional patterns, label combinations, mixed colon/arrow |
| java21 | `reported` | 1 | the reported call with records and `var` |

## Waves

- [x] **Wave 1**: resolution, arguments, overloads, lambdas, generics in calls, scope, the reported case
- [x] **Assignment / casts**: incompatible assignments, casts, lossy conversion, boxing (`cast`, `generic`)
- [x] **Structure**: final/abstract/override/access-on-override/duplicates/modifiers (`inherit`), annotations
- [x] **Flow**: definite assignment, finals, captures, missing return, checked exceptions
- [x] **Level 21**: records, sealed, switch expressions and patterns, exhaustiveness
- [ ] **Access and static context**: private/protected/package access (`report.access`, `not.def.public*`),
      instance members from static contexts (`non-static.cant.be.ref`), `this`/`super` in static context,
      static interface method called through an instance
- [ ] **Instantiation**: `new` on abstract classes/interfaces (`abstract.cant.be.instantiated`), enums
- [ ] **Reachability and statements**: unreachable code, `break`/`continue` outside loops and unknown
      labels, `return` value from `void` / missing value, not-a-statement, dead `catch`
      (`except.never.thrown.in.try`), multi-catch of related types, non-`AutoCloseable` resources
- [ ] **instanceof**: inconvertible `instanceof` operands, pattern variables at level 8
- [x] **Version-gated features**: the `java11` / `java15` / `java17` modules (text blocks and colon `yield`
      stay in `source/version.rs` unit tests; `var` at level 8 and `_` at 21 are not covered)
- [ ] **Cross-file hierarchy**: overrides, erasure clashes and abstract methods inherited across files
      and generic supertypes; interface/abstract-class diamonds
- [ ] **Enums**: constructors, constant bodies, `switch` on enums from another package
- [x] **Lombok**: the `lombok8` clean module (Lombok as annotation processor, jar from `~/.m2`)
- [ ] **Other dependencies**: Spring, JUnit, Mockito — the same `libs` mechanism, one module per library set

## Known gaps

Legal code Bennu still gets wrong, and what is not yet reduced to a case.

**Reproduced, in `clean8gaps/`.** The module is javac-clean like `clean8`, but `intel/tests/check_corpus.rs`
(`known_gaps_are_still_gaps`) expects every file listed in `KNOWN_GAP_FILES` to still draw a diagnostic and
never fails the build for it. When a file goes quiet the test fails and says to move it to `clean8`.

| file | Bennu says | why |
|---|---|---|
| `InheritedBeforeEnclosing.java` | `instantiate-abstract` on `new Entries()` | a member type INHERITED by a nested class is in a more inner scope than the enclosing class's own member types (JLS 6.4.1); Bennu takes the enclosing one (Guava `Multimaps.java:1533`) |

**Seen on real code, not yet reduced** (run the sweep: `BENNU_SWEEP_ROOT=… cargo test -p bennu-intel --test real_code_sweep -- --nocapture`):

- collections4 `AbstractPatriciaTrie.firstEntry` / `lastEntry`: `weaker-access-override` on a method that is not an override of the public one.
- collections4 `CellExtractor`: "private interface methods require Java 9" — the sweep assumes level 8; the project is 9+. A harness setting (`level`), not a bug.
- Spring modules swept one by one report `argument-type` where an argument's class lives in a sibling module the sweep does not carry; a missing classpath should make a check abstain, and here one does not (`SpelEvaluationException(ex, …)` in `spring-expression`).
- Guava `Maps.java:3867` (`override-overrides-nothing` on an anonymous `EntrySet`) no longer reproduces in isolation; `sweep/AnonymousOverCollidingName.java` guards the reduction.
- Some syntax errors still read "Syntax error near …" (`foo(1, ;`, `case` outside a `switch`) instead of javac's own wording.
- An error shown in the Problems panel but not underlined in the editor: reported, not reproduced. Both read the same diagnostics from the backend.
