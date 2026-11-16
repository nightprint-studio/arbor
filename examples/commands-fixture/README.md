# commands-fixture

> A small, neutral Java 21 project for measuring Bennu's short commands through the real pipeline — sources read
> from disk, Lombok, a dependency jar in the index, static factories, habits counted over files, labels — with a
> list of phrases and the answers a careful developer would write.

## What is in it

```mermaid
flowchart LR
    LIB["lib — commands-fixture-lib.jar<br/>lib.filter: PredicateFilter, ExactFilter, LikeFilter, NotFilter<br/>lib.model.Channel<br/>org.springframework.data.domain: Pageable, Page (stand-ins)"]
    APP["app — package shop<br/>model, filter (Lombok @Builder), service, repository<br/>report: classes that already write the calls<br/>web.Screen: where commands are typed"]
    M2["~/.m2/repository/fixture/commands"]
    BENCH["m19_fixture (bennu-be)"]
    LIB -->|"mvn install"| M2
    M2 -->|"dependency, read by Bennu's classpath"| APP
    APP -->|"opened as the app opens it"| BENCH
    CASES["cases.txt"] --> BENCH
```

Bennu opens **`app` alone**, the way a project that consumes a company jar is opened: `app` has no parent and
finds the library in the local repository, so the library's types come from the jar and not from sources.

## Build

```sh
cd examples/commands-fixture
mvn -o -q install
```

> [!IMPORTANT] `install`, not just `package`
> `package` builds both modules, but Bennu's classpath reads the dependency from `~/.m2`: without the install the
> library types are unresolved and every filter and enum of the jar is missing from the answers. The install writes
> three small artifacts under `~/.m2/repository/fixture/commands`.

> [!WARNING] The plugin versions are pinned to what was offline on the machine
> `-o` fails on any plugin (or plugin dependency) that was never downloaded. The poms pin compiler 3.15.0,
> resources 3.5.0, jar 3.5.0, surefire 3.5.6, install 3.1.2 and Lombok 1.18.38; on another machine, run once
> without `-o` or pick the versions that are there.

## Run

```sh
cargo test --release -p bennu-be m19_fixture -- --ignored --nocapture
```

`BENNU_FIXTURE` overrides the `app` root, `BENNU_FIXTURE_CASES` the cases file. The run prints the library types it
loaded, then `ok` / `MISS` per phrase with what came back, the totals per category, and `fixture: N of M`.

## Adding a case

One line in `cases.txt`, under the `## category` it belongs to:

```text
ordini in bozza e applicativo portale => .stato(exact_value(OrderState.BOZZA)) && .applicativo(exact_value(Channel.PORTALE))
```

| term | holds when |
|---|---|
| `text` | the code contains it, whitespace ignored (questions filled with their first option) |
| `!text` | the code does not contain it — silence passes |
| `ASK` | the answer is code that asks a question |
| `SILENT` | no answer, or a silent one |
| `action:<id>` | the answer is an IDE action whose first hit has this id |

> [!IMPORTANT] Write what a developer would want, not what Bennu says
> The point of the file is to be wrong about Bennu where Bennu is wrong. An expected answer copied from today's
> output measures nothing.

The phrase is typed at the `// CARET` line of `app/src/main/java/shop/web/Screen.java`, inside a method that has
`Order ordine` as parameter and `ordiniService`, `vwOrdiniFullRepository`, `customerService` as fields. A case that
needs something else in scope needs a new field there — and a class in `report/` that uses it, if the case relies on
a habit.
