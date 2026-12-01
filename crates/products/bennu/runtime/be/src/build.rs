//! `build` domain — `bennu_build` / `bennu_run` / `bennu_cancel_run` (docs §4 "il
//! fondo": the BUILD and RUN that make the Run/Debug buttons real + feed
//! `target/classes` to the index).
//!
//! ## Why the build is not just "run Maven"
//!
//! Maven's floor is seconds *with nothing to do*: every invocation starts a JVM, re-reads and
//! interpolates every pom in the reactor, re-resolves each module's plugins and re-runs its
//! up-to-date checks before concluding there was nothing to compile. An IDE feels instant
//! because it does not ask the build tool that question — it keeps its own model of what
//! changed and invokes a compiler only when something has.
//!
//! So this module does the same two things, in order:
//!
//! 1. [`crate::build_freshness`] — a few hundred `stat` calls over `src/main` and the poms of the
//!    module and the modules it is built from, against what each looked like at its last successful
//!    compile. Unchanged → no Maven at all. Changed in a way Maven's own incremental compile gets
//!    wrong (an upstream edit compiled by an earlier invocation, a deleted source, stale generated
//!    sources) → that module's output is wiped first, so the compile starts from nothing.
//! 2. `-pl <module> -am` — when it must compile, only the module being run and the ones it is
//!    built from, not the reactor.
//!
//! The run classpath follows the same graph ([`crate::reactor`]): the module's `target/classes`,
//! then the classes of the modules it is built from, then the dependencies — resolved from inside
//! the reactor, so a sibling is its `target/classes` and never a jar `mvn install` left in `~/.m2`.
//!
//! Note that `spring-boot:run` would be *slower*, not faster: it is `mvn compile` plus a
//! plugin to resolve, plus a lifecycle fork, plus a second JVM between us and the program —
//! which also puts a process between Stop and what it has to kill.
//!
//! - `bennu_build` compiles the project with the toolchain its manifest implies:
//!   * **Maven root** → **`mvn -q -o compile`** (offline, the project's JDK via
//!     `JAVA_HOME`); if the `mvn` launcher can't be spawned it falls back to **`javac`**
//!     over the Maven source roots.
//!   * **Cargo root** → **`cargo check --workspace --message-format=short`**. `check`
//!     and not `build`: what the button is for is *the diagnostics*, and `check` reaches
//!     them without linking — several times faster on a workspace, which is the
//!     difference between a usable button and one nobody presses. `short` is chosen for
//!     one concrete reason: it renders as `file:line:col: error[E0308]: message`, the
//!     same shape [`parse_diagnostics`] already reads for `javac`, so one parser serves
//!     both toolchains instead of two that drift.
//!
//!   Either way it captures stdout/stderr, streams the raw log as
//!   `arbor://bennu/build-output` events, and PARSES compiler error lines into structured
//!   [`BuildDiagnostic`]s. After a **successful** Java compile it triggers a re-index of
//!   the project (so `target/classes` output is reflected in completion); a Cargo project
//!   has no index to refresh.
//! - `bennu_run` launches **`java -cp <classpath> <mainClass>`** — classpath = the
//!   project's `target/classes` + the Phase-2 `.m2`-resolved dependency jars — and
//!   streams stdout/stderr as `arbor://bennu/run-output`, ending with an
//!   `arbor://bennu/run-exit`. Returns a [`RunHandle`] the FE uses to correlate the
//!   stream, to `bennu_run_input` (the child's stdin is a pipe, so the console can answer
//!   a prompt) and to `bennu_cancel_run` (which kills the tree — see there).
//!
//! Threading: build shells out via short-lived **NoWindow** children. The serve loop
//! dispatches each request on its own thread (see `arbor_ipc::serve_stdio`), so a
//! sync handler that blocks on a child never stalls the IPC read loop or other requests.
//! Run spawns a detached-from-the-handler background thread that owns the child + the two
//! reader threads, so the launching RPC returns immediately.
//!
//! The pure **error parser** ([`parse_diagnostics`]) is the unit-tested core; the
//! shell-out + streaming is the glue around it.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use arbor_ipc::prelude::EventSink;
use arbor_process_ext::prelude::NoWindowExt;
use bennu_classpath::prelude::{
    find_jdk_home, resolve_maven_classpath, MavenClasspath, MavenResolveOpts,
};
use bennu_core::prelude::BennuState;
use bennu_proto::prelude::{BuildDiagnostic, BuildResult, RunHandle};
use serde::Deserialize;
use serde_json::json;

use crate::build_freshness;
use crate::build_queue::{Kind as QueueKind, Served};
use crate::index_service::IndexService;
use crate::reactor::{self, ReactorModule};
use crate::log::{class_map, ClassMap, LogAnnotator};

/// The JDK level to resolve `JAVA_HOME` against as a LAST resort — when the project isn't open
/// and has no override, so nothing has read its pom (the target stack is JDK 8 —
/// Struts2/Entando). A project that declares its level gets that level; see
/// [`project_jdk_level`].
const DEFAULT_JDK: &str = "1.8";

// ── event topics (the wire contract for the FE) ────────────────────────────────

/// A line of build (mvn/javac) output.
pub(crate) const EVT_BUILD_OUTPUT: &str = "arbor://bennu/build-output";
/// The build finished — carries `ok` + the parsed diagnostic count.
const EVT_BUILD_DONE: &str = "arbor://bennu/build-done";
/// A line of run (java) output.
pub(crate) const EVT_RUN_OUTPUT: &str = "arbor://bennu/run-output";
/// The run process exited — carries the exit code.
const EVT_RUN_EXIT: &str = "arbor://bennu/run-exit";

// The single-run guard lives in `crate::build_queue`: builds, test runs and validations of a project take
// numbered tickets there instead of being refused while another is running.

// ── bennu_build ────────────────────────────────────────────────────────────────

/// Args for [`bennu_build`].
#[derive(Deserialize)]
pub struct BuildArgs {
    /// Absolute path to the project root (the dir holding the root `pom.xml`).
    pub root: String,
    /// Compile only this module (and the ones it is built from), relative to `root`. `None`
    /// = the whole reactor, which is what the Build button means.
    ///
    /// Set by the launch path, where the only compiled output that matters is the one the
    /// run's classpath uses. It is the difference between a launch waiting on every module
    /// in the project and one waiting on the module you are running.
    #[serde(default)]
    pub module: Option<String>,
}

/// Compile the project with the toolchain its manifest implies (see the module doc).
/// Streams the raw log as `arbor://bennu/build-output`, returns the parsed diagnostics,
/// and re-indexes a Java project on success. A *failed compile* is a normal result
/// carrying diagnostics — not an `Err` (which is reserved for "no compiler could run at
/// all").
#[arbor_rpc::handler]
fn bennu_build(ctx: &BennuState, args: BuildArgs) -> Result<BuildResult, String> {
    let outcome = compile_project(ctx, &args.root, args.module.as_deref(), &CargoFlavor::default())?.value;
    Ok(BuildResult { tool: outcome.tool, ok: outcome.ok, diagnostics: outcome.diagnostics })
}

/// The compile itself — everything [`bennu_build`] does, plus the raw log it discards.
///
/// Split out for the agent-facing facade, which has no build panel behind it and so needs the log
/// when the diagnostic parser recognised nothing. The handler stays the thin shape it was; the two
/// cannot diverge because there is only one of them.
///
/// Takes a ticket in the build queue first: builds of one project run one at a time, in the order they were
/// asked for, and a request for the same module queued before a build starts is served by that build —
/// every waiter gets the same outcome. `Served` says which tree it is about and who shared it.
pub(crate) fn compile_project(
    ctx: &BennuState,
    root_path: &str,
    module: Option<&str>,
    flavor: &CargoFlavor,
) -> Result<Served<CompileOutcome>, String> {
    let module = module.map(str::trim).filter(|m| !m.is_empty());
    let cargo = is_cargo_root(Path::new(root_path));
    if !flavor.is_plain() && !cargo {
        return Err("a build of the artifacts, or a check for another target, is for a Cargo project; this one is built by its own tool (Maven, Gradle or a Patina mod): use bennu_check".into());
    }
    let label = match (cargo, module) {
        (true, _) => cargo_line(module, flavor),
        (false, Some(module)) => format!("build {module}"),
        (false, None) => "build".to_string(),
    };
    // A build for another target or profile is another piece of work: never coalesced with a plain check.
    let class = format!("build:{}:{:?}:{}:{}", module.unwrap_or(""), flavor.mode, flavor.target.as_deref().unwrap_or(""), flavor.profile.as_deref().unwrap_or(""));
    crate::build_queue::coalesced(ctx.event_sink(), root_path, QueueKind::Build, class, &label, |o: &CompileOutcome| o.ok, || {
        compile_project_now(ctx, root_path, module, flavor)
    })
}

/// What a compile of a Cargo project is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CargoMode {
    /// `cargo check`: the diagnostics, nothing produced. What the Build button and `bennu_check` run.
    #[default]
    Check,
    /// `cargo build`: the artifacts, for `bennu_build`.
    Build,
}

/// How a Cargo project is compiled. The default is the check the Build button runs — `cargo check --all-targets`,
/// which produces nothing. A check for a `target` checks that triple (`cargo check --target …`, without the tests,
/// which would not compile for a wasm target). A build is the real thing — `cargo build` for that triple and
/// profile, whose artifacts land in `target/<triple>/<profile>/` (a `.wasm` for a wasm target).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CargoFlavor {
    pub(crate) mode: CargoMode,
    /// `--target <triple>`, e.g. `wasm32-wasip2`.
    pub(crate) target: Option<String>,
    /// `--profile <name>`; `release` is `--release`. A build only.
    pub(crate) profile: Option<String>,
}

/// A triple or a profile from a caller's words: blank means absent, and one word of letters, digits, `-`, `_` and
/// `.` is all that reaches cargo's command line.
fn cargo_word(what: &str, v: Option<&str>) -> Result<Option<String>, String> {
    match v.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(v) if v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) => Ok(Some(v.to_string())),
        Some(v) => Err(format!("`{v}` is not a {what}: one word of letters, digits, - _ .")),
    }
}

impl CargoFlavor {
    /// A check, for the host or for `target`.
    pub(crate) fn check(target: Option<&str>) -> Result<Self, String> {
        Ok(Self { mode: CargoMode::Check, target: cargo_word("target triple", target)?, profile: None })
    }

    /// A build, for the host or `target`, with the default profile or `profile`.
    pub(crate) fn build(target: Option<&str>, profile: Option<&str>) -> Result<Self, String> {
        Ok(Self { mode: CargoMode::Build, target: cargo_word("target triple", target)?, profile: cargo_word("profile name", profile)? })
    }

    /// The plain check of the Build button: every target, for the host. The only flavor a project of another build
    /// tool can be compiled with.
    pub(crate) fn is_plain(&self) -> bool {
        self.mode == CargoMode::Check && self.target.is_none()
    }

    /// The folder under the target directory the artifacts land in: `<triple>/<profile dir>` or `<profile dir>`.
    /// Cargo names the `dev` profile's folder `debug` and every other profile's after itself.
    pub(crate) fn artifact_subdir(&self) -> PathBuf {
        let profile = match self.profile.as_deref() {
            None | Some("dev") => "debug",
            Some(p) => p,
        };
        match &self.target {
            Some(t) => PathBuf::from(t).join(profile),
            None => PathBuf::from(profile),
        }
    }
}

/// The command line, as the queue and the progress line show it.
fn cargo_line(module: Option<&str>, flavor: &CargoFlavor) -> String {
    let mut line = match flavor.mode {
        CargoMode::Check => "cargo check".to_string(),
        CargoMode::Build => "cargo build".to_string(),
    };
    match module {
        Some(package) => line.push_str(&format!(" -p {package}")),
        None => line.push_str(" --workspace"),
    }
    if let Some(t) = &flavor.target {
        line.push_str(&format!(" --target {t}"));
    }
    match flavor.profile.as_deref() {
        Some("release") => line.push_str(" --release"),
        Some(p) => line.push_str(&format!(" --profile {p}")),
        None => {}
    }
    line
}

/// The compile itself, with the turn already taken.
fn compile_project_now(
    ctx: &BennuState,
    root_path: &str,
    module: Option<&str>,
    flavor: &CargoFlavor,
) -> Result<CompileOutcome, String> {
    let sink = ctx.event_sink();
    let root = PathBuf::from(root_path);
    let module = module.map(str::trim).filter(|m| !m.is_empty());

    let outcome = if is_cargo_root(&root) {
        // Says what is running to whoever is waiting on the call — the only thing a caller with no
        // build panel would otherwise have during the minute this takes.
        sink.progress(&cargo_line(module, flavor), None, None);
        let (ok, raw) = run_cargo(&root, root_path, module, flavor)?;
        finish_compile("cargo", ok, raw, &sink, &root)
    } else if !root.join("pom.xml").is_file() && !is_gradle_root(&root) && crate::patina_intel::is_mod_root(&root) {
        // A Patina mod opened as the project: no Maven, Cargo or Gradle build, but a `manifest.ron` with `.ptn` sources. The real compiler
        // runs in the Patina package and its report becomes the parsed diagnostics; the output has already been streamed.
        let (ok, diagnostics) = crate::patina_intel::build_mod_root(ctx, &root)?;
        CompileOutcome { tool: "patina".into(), ok, diagnostics, raw: String::new() }
    } else if is_gradle_root(&root) {
        sink.progress(&format!("gradle {}", module.map(|m| format!("{m}:classes")).unwrap_or_else(|| "classes".to_string())), None, None);
        let (ok, raw) = run_gradle_compile(&root, module)?;
        finish_compile("gradle", ok, raw, &sink, &root)
    } else {
        compile_java(&root, root_path, module, &sink)?
    };

    sink.emit(EVT_BUILD_DONE, json!({
        "root": root_path,
        "tool": &outcome.tool,
        "ok": outcome.ok,
        "diagnostics": outcome.diagnostics.len(),
    }));

    // A clean Java compile means fresh `target/classes` — re-index so completion picks it
    // up. The reindex emits `arbor://bennu/index-progress` on the same sink. A Cargo
    // project has no symbol index (see `bennu_open_project`), so there is nothing to
    // refresh and asking would light an "Indexing…" status over an empty build.
    // …but not when nothing was compiled: re-indexing after a no-op costs the user a whole
    // index rebuild for nothing.
    //
    // A REFRESH, never the manual rebuild: that one drops the dependency jar list and makes
    // Maven resolve the whole tree again, which a compile — no pom touched — has no reason to
    // ask for. See `IndexService::refresh_after_compile`.
    if outcome.ok && outcome.tool != "cargo" && outcome.tool != "gradle" && outcome.tool != "patina" && outcome.tool != "up-to-date" {
        IndexService::global().refresh_after_compile(root_path, ctx.event_sink());
    }

    Ok(outcome)
}

/// Compile a Maven project's `module` (`None` = the whole reactor), or say it is up to date.
///
/// Nothing changed since the last successful compile → no Maven at all. This is the whole
/// difference between "press ▷ and wait" and "press ▷": Maven's floor is seconds even with nothing
/// to do, and the most common launch of all is the one where you have changed nothing.
///
/// Otherwise the plan's wiping happens first (see [`build_freshness`]), then `mvn compile`. A compile
/// that fails inside `target/generated-sources` — or on `duplicate class` — is the stale
/// annotation-processor output a manual `mvn clean` used to be needed for, so it is rebuilt from
/// nothing and compiled once more.
///
/// Only a Maven compile is recorded as compiled. The `javac` fallback writes to
/// `target/bennu-classes`, which no run classpath reads, so recording it would make the next launch
/// "up to date" against classes nobody rebuilt.
fn compile_java(
    root: &Path,
    root_path: &str,
    module: Option<&str>,
    sink: &Arc<dyn EventSink>,
) -> Result<CompileOutcome, String> {
    let mut assessment = build_freshness::assess(root, module);
    if !assessment.plan.needs_compile {
        sink.emit(EVT_BUILD_OUTPUT, json!({ "text": "Everything is up to date." }));
        return Ok(CompileOutcome {
            tool: "up-to-date".into(),
            ok: true,
            diagnostics: Vec::new(),
            raw: String::new(),
        });
    }

    let java_home = resolve_java_home(root_path);
    let mvn = resolve_mvn(root);
    let compile_planned = |plan: &build_freshness::Plan| {
        for line in build_freshness::apply(root, plan) {
            sink.emit(EVT_BUILD_OUTPUT, json!({ "text": line }));
        }
        compile(root, module, &mvn, java_home.as_deref(), sink)
    };

    let mut outcome = compile_planned(&assessment.plan)?;
    if !outcome.ok
        && outcome.tool == "mvn"
        && build_freshness::is_stale_generated_failure(&outcome.diagnostics, &outcome.raw)
    {
        sink.emit(
            EVT_BUILD_OUTPUT,
            json!({ "text": "The compile failed on output left by an earlier one — rebuilding from scratch and compiling again." }),
        );
        build_freshness::rebuild_all(&mut assessment);
        outcome = compile_planned(&assessment.plan)?;
    }
    if outcome.ok && outcome.tool == "mvn" {
        build_freshness::record_success(&assessment, true);
    }
    Ok(outcome)
}

/// Whether `root` is a Gradle build — a Maven root is never one, whatever else it holds.
pub(crate) fn is_gradle_root(root: &Path) -> bool {
    !root.join("pom.xml").is_file() && bennu_gradle::prelude::is_gradle_root(root)
}

/// Whether `root` is governed by Cargo — the same precedence `bennu-project`'s
/// `open_project` uses (Maven first: a polyglot root is the Java project).
pub(crate) fn is_cargo_root(root: &Path) -> bool {
    !root.join("pom.xml").is_file() && root.join("Cargo.toml").is_file()
}

// ── bennu_run ──────────────────────────────────────────────────────────────────

/// Args for [`bennu_run`].
#[derive(Deserialize)]
pub struct RunArgs {
    /// Absolute path to the project root.
    pub root: String,
    /// The fully-qualified main class to launch. Required — main-class *discovery*
    /// (scanning for `public static void main`) is `bennu_main_classes`; the FE passes
    /// the resolved class here.
    pub main_class: String,
    /// Program arguments passed to the main class (after the main class on the argv).
    #[serde(default)]
    pub args: Vec<String>,
    /// JVM arguments (`-Xmx…`, `-D…`) placed BEFORE `-cp`/main class. Optional +
    /// back-compatible — a caller passing only `{ root, main_class, args }` still works.
    #[serde(default)]
    pub vm_args: Option<Vec<String>>,
    /// The Maven module the class belongs to, relative to `root` (`services/core`). Empty /
    /// `None` = the root module.
    ///
    /// It decides the classpath, and on a multi-module project there is no useful default:
    /// the root of a reactor usually compiles nothing at all, so a run configured without a
    /// module got a classpath whose only entry did not exist and died on
    /// `ClassNotFoundException`.
    #[serde(default)]
    pub module: Option<String>,
    /// Working directory for the child. Empty / `None` = the module's directory (the project
    /// root when there is no module) — which is what a program reading `./config` expects.
    #[serde(default)]
    pub working_dir: Option<String>,
    /// Extra environment variables applied to the child (merged over the inherited env).
    #[serde(default)]
    pub env: Option<std::collections::HashMap<String, String>>,
    /// The Maven scope the dependencies are resolved at — `"runtime"` (what a packaged
    /// application sees), `"compile"`, `"test"`, or `""` for every scope.
    ///
    /// `None` from an older caller means **runtime**, not "every scope": the every-scope
    /// classpath is the *index's*, and launching with it puts test- and provided-scoped
    /// libraries in front of the JVM that Maven would never have supplied. See
    /// [`bennu_proto::prelude::RunConfig::classpath_scope`].
    #[serde(default)]
    pub classpath_scope: Option<String>,
    /// Launch under the debugger: the JVM gets the JDWP agent and connects back to a port
    /// opened here first (see [`crate::debug`]), and the session carries this run's id.
    #[serde(default)]
    pub debug: bool,
    /// Hold the VM before `main` until the debugger has attached and installed everything.
    ///
    /// Off unless the run configuration says otherwise, and deliberately: it is the only way to
    /// stop in start-up code, and it means every launch begins frozen. Without it a breakpoint
    /// the program has already run past is simply missed, which is the right trade for the
    /// launch you press fifty times a day.
    #[serde(default)]
    pub debug_suspend: bool,
}

/// Launch `java <vm_args…> -cp <target/classes:deps> <main_class> <args...>` and stream
/// its stdout/stderr as `arbor://bennu/run-output`, ending with `arbor://bennu/run-exit`.
/// VM args (when given) precede `-cp`; the working dir + extra env (when given) are
/// applied to the child. Returns immediately with the [`RunHandle`] correlating the
/// stream; the child runs on a background thread.
///
/// **stdin is a pipe**, not `/dev/null`: a console you cannot answer is not a console, and a
/// program that stops at a prompt with no way to reply looks hung. [`bennu_run_input`] writes
/// to it.
#[arbor_rpc::handler]
fn bennu_run(ctx: &BennuState, args: RunArgs) -> Result<RunHandle, String> {
    let root = PathBuf::from(&args.root);
    // The launch classpath is assembled from a Maven reactor (module outputs + `dependency:build-classpath`).
    // A Gradle build has its own tasks for this, and starting a JVM on a guessed classpath would die on a
    // `NoClassDefFoundError` far from the reason.
    if is_gradle_root(&root) {
        return Err("Launching a main class directly is not available for Gradle projects yet. \
                    Run the `run` or `bootRun` task from the Gradle window instead."
            .to_string());
    }
    let java_home = resolve_java_home(&args.root);
    let java = java_program(java_home.as_deref());
    // The module the class lives in, if any — an empty string is "the root", not a directory
    // called "".
    let module = args.module.as_deref().map(str::trim).filter(|m| !m.is_empty());
    // `None` is runtime, not every-scope: a caller that says nothing gets what Maven would give
    // it, which is the safe direction to default in.
    let scope = args.classpath_scope.as_deref().unwrap_or("runtime");
    // A classpath that could not be resolved is a refusal, not a launch: a JVM started without its
    // dependencies dies on `NoClassDefFoundError` far from the reason, which is Maven's.
    let RunClasspath { classpath, warnings } =
        run_classpath(&root, module, java_home.as_deref(), scope, Some(&ctx.event_sink()))?;

    // Working dir: an explicit non-empty override, else the module's own directory (the root
    // when there is none) — a program that reads `./config` means its module's.
    let cwd = match args.working_dir.as_deref() {
        Some(d) if !d.trim().is_empty() => PathBuf::from(d),
        _ => module.map(|m| root.join(m)).unwrap_or_else(|| root.clone()),
    };

    let mut cmd = Command::new(&java);
    cmd.current_dir(&cwd);

    // Under the debugger, the port has to be listening BEFORE the process exists: the agent
    // connects back during VM initialization and aborts the launch if nothing answers. A port
    // that cannot be bound degrades to an ordinary run — a program that starts without the
    // debugger beats one that does not start.
    let launch = args.debug.then(crate::debug::prepare).flatten();

    // VM args come BEFORE -cp / main class (JVM options must precede the class). The agent goes
    // in with them rather than beside them, so the command line the console prints is the whole
    // truth about what ran.
    let mut vm_args = args.vm_args.clone().unwrap_or_default();
    if let Some(l) = &launch {
        vm_args.insert(0, crate::debug::agent_arg(l.port, args.debug_suspend));
    }
    for a in &vm_args {
        cmd.arg(a);
    }
    // How the classpath reaches the JVM — see `classpath_form`. On a real dependency tree it
    // does NOT fit on the command line.
    let base = module.map(|m| root.join(m)).unwrap_or_else(|| root.clone());
    let cp_form = classpath_form(&base, &classpath, launching_jdk_major(&args.root));
    match &cp_form {
        ClasspathForm::Inline => {
            cmd.arg("-cp").arg(&classpath);
        }
        ClasspathForm::ArgFile(path) => {
            cmd.arg(format!("@{}", path.display()));
        }
        ClasspathForm::Environment => {
            // `-cp` would override it, so it is deliberately not passed.
            cmd.env("CLASSPATH", &classpath);
        }
    }
    cmd.arg(&args.main_class)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::piped());
    for a in &args.args {
        cmd.arg(a);
    }
    // Extra env merged over the inherited environment (later entries win by key). After the
    // classpath, so a configuration that sets CLASSPATH itself wins over ours — it asked.
    if let Some(env) = &args.env {
        for (k, v) in env {
            cmd.env(k, v);
        }
    }
    // A run child is console-less; suppress the window on Windows.
    cmd.no_window();

    let command =
        display_command(&java, &vm_args, &classpath, &cp_form, &args.main_class, &args.args);
    let root_for_debug = args.root.clone();
    let sink = ctx.event_sink();
    spawn_streamed(
        cmd,
        args.main_class.clone(),
        command,
        cwd.display().to_string(),
        &args.root,
        sink.clone(),
        // The debug session is keyed by the RUN id, so the console tab and the debugger are the
        // same thing to everything that has to correlate them (Stop, the frames panel, the
        // gutter) — which means it can only be started once the id exists.
        |run_id| {
            // What the classpath is missing goes at the top of the run's own console, above the
            // failure it may explain.
            for text in &warnings {
                sink.emit(EVT_RUN_OUTPUT, json!({ "run_id": run_id, "stream": "stderr", "text": text }));
            }
            if let Some(launch) = launch {
                crate::debug::start(run_id.to_string(), root_for_debug, launch, sink);
            }
        },
    )
    .map_err(|e| format!("spawn java ({java}): {e}"))
}

/// Spawn `cmd` and stream it to the Run console — the one place a child becomes a *run*.
///
/// Everything the console needs is set up here: both pipes pumped on their own threads, the child
/// registered so Stop can kill its tree and the console can answer a prompt on its stdin, and the
/// exit event emitted when it goes.
///
/// Shared rather than written twice because the two callers differ only in how they build a command
/// line: [`bennu_run`] launches a JVM, [`crate::cargo_cmd`] launches a cargo subcommand. Everything
/// after the spawn — cancellation, input, the tab lifecycle, the log annotation — has to behave
/// *identically* for both, and "nearly identically" is what two copies of this would drift into.
///
/// `label` fills the [`RunHandle::main_class`] slot: for a JVM it is the main class, for a cargo
/// command the command itself. `after_register` runs once the run id exists and before the child is
/// pumped, for whatever has to be keyed by it.
///
/// The child must already have its three pipes set to [`Stdio::piped`]; without them the console has
/// nothing to show and nothing to write to.
pub(crate) fn spawn_streamed<F: FnOnce(&str)>(
    mut cmd: Command,
    label: String,
    command_line: String,
    working_dir: String,
    root: &str,
    sink: Arc<dyn EventSink>,
    after_register: F,
) -> Result<RunHandle, String> {
    // Its own process group, so Stop reaches whatever this child starts rather than only the
    // handle we hold. See `child::own_group`.
    crate::child::own_group(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;

    let run_id = next_run_id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdin = child.stdin.take();

    let child = Arc::new(Mutex::new(child));
    RunRegistry::global().register(&run_id, child.clone(), stdin);
    // The output is also kept here (bounded), so the assistant can read what the user ran.
    let console = crate::run_console::begin(root, &run_id, &label, &command_line);
    // A service it launches announces itself once it is up; watches wait on that, and on the end.
    let ready = crate::run_ready::Readiness::new(&run_id, root, &label, &command_line);
    let ended = json!({ "root": root, "label": label, "command": command_line });
    after_register(&run_id);

    // Resolved once for the whole run, not once per line: the class index answers "which file
    // declares com.acme.Order" for every frame of every trace this program prints. Empty for a
    // project with no Java index, which costs nothing.
    let classes = class_map(root);

    let run_id_thread = run_id.clone();
    let child_thread = child.clone();
    std::thread::Builder::new()
        .name(format!("bennu-run-{run_id}"))
        .spawn(move || {
            // Pump both pipes on their own threads so a chatty stderr can't deadlock a
            // full stdout pipe (or vice-versa).
            let mut pumps = Vec::new();
            if let Some(out) = stdout {
                pumps.push(spawn_pump(
                    out,
                    "stdout",
                    run_id_thread.clone(),
                    sink.clone(),
                    classes.clone(),
                    console.clone(),
                    ready.clone(),
                ));
            }
            if let Some(err) = stderr {
                pumps.push(spawn_pump(err, "stderr", run_id_thread.clone(), sink.clone(), classes, console.clone(), ready));
            }
            // POLLED, not `wait()`: the canceller needs the same handle to kill the tree, and
            // a thread parked inside `wait()` holds the lock for the entire run.
            let code = loop {
                let status = {
                    let mut guard = child_thread.lock().unwrap_or_else(|p| p.into_inner());
                    guard.try_wait()
                };
                match status {
                    Ok(Some(s)) => break s.code(),
                    Ok(None) => std::thread::sleep(Duration::from_millis(80)),
                    Err(_) => break None,
                }
            };
            for p in pumps {
                let _ = p.join();
            }
            RunRegistry::global().finish(&run_id_thread);
            console.finish(code);
            let mut exit = ended;
            exit["run_id"] = json!(run_id_thread);
            exit["code"] = json!(code);
            sink.emit(EVT_RUN_EXIT, exit);
        })
        .map_err(|e| format!("spawn run thread: {e}"))?;

    Ok(RunHandle { run_id, main_class: label, command: command_line, working_dir })
}

/// The spawned command as one display line. Arguments containing spaces are quoted.
///
/// How the classpath appears depends on how it was passed, because the point of the line is
/// to be the truth about what ran: an **argument file** is named, and that line really is
/// pasteable; an inline one is abbreviated to a count, since a resolved `~/.m2` classpath is
/// tens of thousands of characters and would bury everything anyone reads.
fn display_command(
    java: &str,
    vm_args: &[String],
    classpath: &str,
    form: &ClasspathForm,
    main_class: &str,
    args: &[String],
) -> String {
    let entries = classpath.split(if cfg!(windows) { ';' } else { ':' }).count();
    let plural = if entries == 1 { "y" } else { "ies" };
    let mut parts: Vec<String> = vec![quoted(java)];
    parts.extend(vm_args.iter().map(|a| quoted(a)));
    match form {
        ClasspathForm::Inline => {
            parts.push("-cp".to_string());
            parts.push(format!("<classpath: {entries} entr{plural}>"));
        }
        ClasspathForm::ArgFile(p) => parts.push(format!("@{}", p.display())),
        ClasspathForm::Environment => {
            parts.push(format!("<classpath: {entries} entr{plural}, via CLASSPATH>"))
        }
    }
    parts.push(main_class.to_string());
    parts.extend(args.iter().map(|a| quoted(a)));
    parts.join(" ")
}

/// Wrap in double quotes when the token contains whitespace.
fn quoted(s: &str) -> String {
    if s.contains(char::is_whitespace) { format!("\"{s}\"") } else { s.to_string() }
}

/// Args for [`bennu_cancel_run`].
#[derive(Deserialize)]
pub struct CancelRunArgs {
    /// The run id returned by `bennu_run`.
    pub run_id: String,
}

/// Kill a live run — **the process tree**, not just the handle. Returns `true` when a run
/// was killed, `false` when the id is unknown or it had already finished.
///
/// This used to remove the id from a set of live ids and return `true`, killing nothing: the
/// panel said "stopped" and the JVM went on running, holding its port and writing to its
/// files, with no way left to stop it short of Task Manager. Stop now means stop.
#[arbor_rpc::handler]
fn bennu_cancel_run(_ctx: &BennuState, args: CancelRunArgs) -> Result<bool, String> {
    let Some(child) = RunRegistry::global().child_of(&args.run_id) else { return Ok(false) };
    let mut child = child.lock().unwrap_or_else(|p| p.into_inner());
    crate::child::kill_tree(&mut child);
    Ok(true)
}

/// Kill every live run and its whole tree — the backend is going away, and a service it started must
/// not outlive it. The same path as Stop ([`bennu_cancel_run`]), over all of them.
pub(crate) fn kill_all_runs() {
    let children: Vec<Arc<Mutex<Child>>> = RunRegistry::global()
        .live
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .values()
        .map(|r| r.child.clone())
        .collect();
    for child in children {
        let mut child = child.lock().unwrap_or_else(|p| p.into_inner());
        crate::child::kill_tree(&mut child);
    }
}

/// Args for [`bennu_run_input`].
#[derive(Deserialize)]
pub struct RunInputArgs {
    /// The run id returned by `bennu_run`.
    pub run_id: String,
    /// One line to feed the program. The newline is added here — the console sends what was
    /// typed, and "did the caller include the terminator" is exactly the kind of question a
    /// wire contract should not have.
    pub text: String,
}

/// Write a line to a live run's stdin. `Err` when the run is unknown or has already exited —
/// which the console reports, because typing into a dead process and seeing nothing happen
/// is indistinguishable from the program ignoring you.
#[arbor_rpc::handler]
fn bennu_run_input(_ctx: &BennuState, args: RunInputArgs) -> Result<(), String> {
    let Some(stdin) = RunRegistry::global().stdin_of(&args.run_id) else {
        return Err("that run is no longer live".to_string());
    };
    let mut guard = stdin.lock().unwrap_or_else(|p| p.into_inner());
    let Some(pipe) = guard.as_mut() else { return Err("that run has no input pipe".to_string()) };
    writeln!(pipe, "{}", args.text).map_err(|e| format!("write to the program's input: {e}"))?;
    pipe.flush().map_err(|e| format!("flush the program's input: {e}"))
}

// ── compile (mvn → javac fallback) ─────────────────────────────────────────────

/// The outcome of a compile: the tool that ran, whether it exited 0, and the parsed
/// diagnostics. The raw log is streamed as events (not carried here).
#[derive(Clone)]
pub(crate) struct CompileOutcome {
    pub(crate) tool: String,
    pub(crate) ok: bool,
    pub(crate) diagnostics: Vec<BuildDiagnostic>,
    /// The compiler's own output, kept rather than only streamed.
    ///
    /// The panel reads the `build-output` events and needs nothing here; a caller with no panel —
    /// an agent — has no other way to see a failure the diagnostic parser did not recognise, and
    /// "the build failed, no further information" is the least useful answer a build can give.
    pub(crate) raw: String,
}

/// Run `mvn -q -o compile`; if the launcher can't be spawned, fall back to `javac`.
/// Streams each captured line as a `build-output` event. `Err` only when neither tool
/// could run.
fn compile(
    root: &Path,
    module: Option<&str>,
    mvn_path: &str,
    java_home: Option<&Path>,
    sink: &Arc<dyn EventSink>,
) -> Result<CompileOutcome, String> {
    match run_mvn_compile(root, module, mvn_path, java_home) {
        Ok((ok, raw)) => Ok(finish_compile("mvn", ok, raw, sink, root)),
        Err(spawn_err) => {
            let (ok, raw) = run_javac(root, java_home)
                .map_err(|javac_err| format!("mvn: {spawn_err}; javac: {javac_err}"))?;
            Ok(finish_compile("javac", ok, raw, sink, root))
        }
    }
}

/// Stream the raw log line-by-line, parse it, and assemble the outcome.
///
/// The log is interpreted on the way out, the same way a run's output is: Maven's
/// `[ERROR]`s, the absolute paths in a compiler diagnostic and the qualified names in a
/// plugin's stack trace are all worth reading as what they are, and the parsed diagnostics
/// above the log only cover the compiler's own lines.
fn finish_compile(
    tool: &str,
    ok: bool,
    raw: String,
    sink: &Arc<dyn EventSink>,
    root: &Path,
) -> CompileOutcome {
    let mut log = LogAnnotator::for_root(&root.display().to_string());
    for line in raw.lines() {
        sink.emit(EVT_BUILD_OUTPUT, log.line(line));
    }
    CompileOutcome {
        tool: tool.to_string(),
        ok,
        diagnostics: parse_diagnostics(&raw),
        raw,
    }
}

/// `cargo check --all-targets --message-format=short` in `root`, over `package` or the whole workspace — or, for a
/// [`CargoFlavor`] with a target or a profile, `cargo build` for that triple and profile (no `--all-targets`: the
/// artifacts are wanted, and the tests would not build for a wasm target anyway).
///
/// `--all-targets` so the tests (`cfg(test)`), examples and benches are checked too: it is what the language
/// server checks, and without it a build answered "ok" while the Problems view listed errors in the tests —
/// two answers to "does it compile" that disagreed.
///
/// `--workspace` when no package is named, because the root of a Cargo workspace is a
/// *virtual* manifest with no code of its own: without it, pressing Build on a workspace
/// checks nothing and reports success, which is the worst possible answer. `--color=never` so ANSI escapes don't end
/// up rendered as garbage in the build log.
///
/// `Err` only when the launcher can't be spawned (no `cargo` on `PATH`) — there is no
/// fallback compiler to try, unlike the `mvn` → `javac` path: `rustc` invoked by hand
/// cannot resolve a single dependency, so offering it would produce a wall of
/// unresolved-import errors that say nothing about the code.
fn run_cargo(root: &Path, root_path: &str, package: Option<&str>, flavor: &CargoFlavor) -> Result<(bool, String), String> {
    let launcher = cargo_launcher();
    let mut cmd = Command::new(&launcher);
    cmd.current_dir(root).arg(match flavor.mode {
        CargoMode::Check => "check",
        CargoMode::Build => "build",
    });
    // One package instead of the workspace when the caller named one. On a workspace of twenty
    // crates that is the difference between a check you wait out and one you read — and after
    // editing a single crate it is also the only part of the answer that changed.
    match package {
        Some(package) => cmd.arg("-p").arg(package),
        None => cmd.arg("--workspace"),
    };
    if flavor.is_plain() {
        cmd.arg("--all-targets");
    } else {
        // Another target, or a build for its artifacts: the library and binaries, not the tests — which for a wasm
        // target would not even compile.
        if let Some(t) = &flavor.target {
            cmd.arg("--target").arg(t);
        }
        match flavor.profile.as_deref() {
            Some("release") => cmd.arg("--release"),
            Some(p) => cmd.arg("--profile").arg(p),
            None => &mut cmd,
        };
    }
    cmd.arg("--message-format=short").arg("--color=never");
    // A conversation that builds apart compiles into a target directory of its own.
    crate::build_queue::apply_target_dir(&mut cmd, root_path);
    cmd.no_window();
    let out = cmd
        .output()
        .map_err(|e| format!("spawn cargo ({}): {e}", launcher.to_string_lossy()))?;
    Ok((out.status.success(), merge_output(&out.stdout, &out.stderr)))
}

/// `gradle classes` in `root`, over `module` (a directory relative to the root) or the whole build.
///
/// Compiles the main sources only, like `mvn compile`: what the Build button is for is the diagnostics,
/// and the test sources are `gradle testClasses` away. Offline unless downloads are allowed, the same
/// switch the Maven compile obeys.
fn run_gradle_compile(root: &Path, module: Option<&str>) -> Result<(bool, String), String> {
    let launcher = crate::gradle::find_gradle_launcher(root);
    let task = match module {
        Some(rel) => {
            let prefix = crate::gradle::module_prefix(&format!(":{}", rel.trim_matches('/').replace('/', ":")))?;
            format!("{prefix}:classes")
        }
        None => "classes".to_string(),
    };
    let mut cmd = Command::new(&launcher);
    cmd.current_dir(root).arg("--console=plain");
    if !crate::dep_classpath::auto_download() {
        cmd.arg("--offline");
    }
    cmd.arg(task);
    cmd.no_window();
    let out = cmd.output().map_err(|e| format!("spawn gradle ({launcher}): {e}"))?;
    Ok((out.status.success(), merge_output(&out.stdout, &out.stderr)))
}

/// What an offline Maven says when the artifact IS on disk but was recorded as fetched from another
/// repository id — the enhanced local repository manager's `_remote.repositories` check. Typical of
/// a private snapshot registry, and of a `~/.m2` another tool (IntelliJ's bundled Maven, a different
/// `settings.xml`) filled.
fn offline_refused_known_jar(log: &str) -> bool {
    log.contains("has not been downloaded from it before")
}

/// Whether the failure is Maven being **offline** and missing something — the cases where going
/// online can help, as opposed to a compile error or a broken pom.
fn offline_was_the_problem(log: &str) -> bool {
    offline_refused_known_jar(log)
        || log.contains("in offline mode")
        || (log.contains("Could not resolve dependencies") && log.contains("offline"))
}

/// `mvn compile`, escalating only as far as the failure demands.
///
///   1. **Offline** (`-o`): the fast path, and the one that never touches the network.
///   2. **Offline, ignoring where each jar was fetched from** (`IGNORE_REPO_ORIGIN_ARG`, which turns off the enhanced local repository
///      manager) — when Maven refuses a jar it *has*. Still no network; this is what lets a project
///      whose `~/.m2` was filled by IntelliJ build here, where before it failed with a message about
///      a download that was never needed.
///   3. **Online**, when `maven_auto_download` allows it and Maven is still short of something — the
///      same switch the editor's own resolve obeys.
fn run_mvn_compile(
    root: &Path,
    module: Option<&str>,
    mvn_path: &str,
    java_home: Option<&Path>,
) -> Result<(bool, String), String> {
    let (ok, log) = mvn_compile_once(root, module, mvn_path, java_home, &["-o"])?;
    if ok || !offline_was_the_problem(&log) {
        return Ok((ok, log));
    }
    if offline_refused_known_jar(&log) {
        let (ok, retry) = mvn_compile_once(root, module, mvn_path, java_home, &["-o", bennu_classpath::prelude::IGNORE_REPO_ORIGIN_ARG])?;
        if ok || !offline_was_the_problem(&retry) {
            return Ok((ok, retry));
        }
    }
    if crate::dep_classpath::auto_download() {
        return mvn_compile_once(root, module, mvn_path, java_home, &[]);
    }
    Ok((false, log))
}

fn mvn_compile_once(
    root: &Path,
    module: Option<&str>,
    mvn_path: &str,
    java_home: Option<&Path>,
    flags: &[&str],
) -> Result<(bool, String), String> {
    let mut cmd = Command::new(mvn_path);
    cmd.current_dir(root).arg("-q").arg("compile").arg("--batch-mode");
    cmd.args(flags);
    // Scope the reactor when we know which module is about to run. `mvn compile` at the root
    // of a large reactor costs tens of seconds with NOTHING to do — Maven still scans every
    // pom, resolves every module's plugins and runs each one's up-to-date checks. `-pl` cuts
    // that to the module, `-am` keeps the ones it is built from, which is exactly the set the
    // run's classpath needs compiled.
    if let Some(m) = module {
        cmd.arg("-pl").arg(m).arg("-am");
    }
    if let Some(jh) = java_home {
        cmd.env("JAVA_HOME", jh);
    }
    cmd.no_window();
    let out = cmd.output().map_err(|e| format!("spawn mvn ({mvn_path}): {e}"))?;
    Ok((out.status.success(), merge_output(&out.stdout, &out.stderr)))
}

/// javac fallback: compile every `.java` under the source roots to `target/bennu-classes`
/// and capture the output. Classpath is best-effort (project sources only — the mvn path
/// gets the full dep classpath); its purpose is to still surface *syntax/type* errors as
/// diagnostics when Maven isn't available.
fn run_javac(root: &Path, java_home: Option<&Path>) -> Result<(bool, String), String> {
    let javac = javac_program(java_home);
    let mut sources = Vec::new();
    for sr in source_roots(root) {
        collect_java(&sr, &mut sources);
    }
    if sources.is_empty() {
        return Err(format!("no .java sources under {}", root.display()));
    }
    let out_dir = root.join("target").join("bennu-classes");
    let _ = std::fs::create_dir_all(&out_dir);

    let mut cmd = Command::new(&javac);
    cmd.current_dir(root)
        .arg("-d")
        .arg(&out_dir)
        .arg("-encoding")
        .arg("UTF-8");
    for s in &sources {
        cmd.arg(s);
    }
    cmd.no_window();
    let out = cmd.output().map_err(|e| format!("spawn javac ({javac}): {e}"))?;
    Ok((out.status.success(), merge_output(&out.stdout, &out.stderr)))
}

// ── getting a very long classpath to the JVM ───────────────────────────────────

/// How the classpath is handed over.
enum ClasspathForm {
    /// `-cp <classpath>` on the command line. Short ones, and the readable case.
    Inline,
    /// `@<file>` — a JDK 9+ argument file holding the `-cp`.
    ArgFile(PathBuf),
    /// The `CLASSPATH` environment variable, for a JDK 8 that has no argument files.
    Environment,
}

/// Past this many characters the classpath does not go on the command line.
///
/// Windows caps a whole command line at 32767 characters and fails the spawn with
/// `os error 206` — "the filename or extension is too long", which names neither the
/// classpath nor the limit and is why this took a report to find. A resolved `~/.m2`
/// classpath on a Spring project is hundreds of jars and passes that on its own. The
/// threshold is well under the cap because the command line also carries the JDK path, the VM
/// arguments, the main class and the program arguments.
const MAX_INLINE_CLASSPATH: usize = 8_000;

/// Decide how to pass `classpath`, writing the argument file if that is the answer.
///
/// An **argument file** is the JDK's own remedy (`java @file`, JDK 9+) and costs nothing but a
/// small write. Paths go in with forward slashes: the JVM accepts them on Windows, and a
/// backslash inside an argument file is an escape character — `C:\lib\x.jar` would arrive as
/// `C:libx.jar` and the run would die on a classpath that looks correct in every log.
///
/// A **JDK 8** has no argument files, so its classpath goes in the environment instead, which
/// the launcher reads when `-cp` is absent. That is the older, blunter tool: it caps out too,
/// just not on the same budget as the command line.
fn classpath_form(base: &Path, classpath: &str, major: u32) -> ClasspathForm {
    if classpath.len() <= MAX_INLINE_CLASSPATH {
        return ClasspathForm::Inline;
    }
    if major < 9 {
        return ClasspathForm::Environment;
    }
    let dir = base.join("target");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("bennu-run.args");
    let body = format!("-cp \"{}\"\n", classpath.replace('\\', "/"));
    match std::fs::write(&path, body) {
        Ok(()) => ClasspathForm::ArgFile(path),
        // Nowhere to write it — the environment is the remaining option, and a run that might
        // work beats one that certainly will not.
        Err(_) => ClasspathForm::Environment,
    }
}

/// The major version of the JDK a launch will actually use — which is the one that decides
/// whether argument files exist.
///
/// The project's declared level is the question; the INSTALLED JDK that answers it is what
/// matters, and the two differ whenever the exact level isn't installed. `jdk_status` resolves
/// it the same way the classpath tier does, so a project declaring 21 on a machine that only
/// has 17 is read as 17 — still an argument file, and still correct.
pub(crate) fn launching_jdk_major(root: &str) -> u32 {
    let level = project_jdk_level(root);
    bennu_classpath::prelude::jdk_status(&level)
        .resolved_major
        .unwrap_or_else(|| jdk_major(&level))
}

/// The major version of a language-level string (`"1.8"` → 8, `"21"` → 21). `0` when it is
/// not a version we recognise, which reads as "older than 9" and takes the conservative path.
fn jdk_major(level: &str) -> u32 {
    let v = level.trim();
    let head = v.strip_prefix("1.").unwrap_or(v);
    head.split(['.', '_', '-']).next().and_then(|s| s.parse().ok()).unwrap_or(0)
}

// ── "has anything changed since the last compile" ──────────────────────────────
//
// The model lives in `build_freshness`: per module, what its inputs and its upstream modules' code
// looked like at its last successful compile. It is kept between sessions — the first launch of a
// session used to run Maven with nothing changed — but never taken on faith: the inputs are stat'ed
// again, and a record is adopted only while `target/classes` still holds the newest class the compile
// recorded, so a `mvn clean` or a build run outside the editor voids it. The cost of being wrong is a
// run against stale classes, the single most confusing failure a build system can produce.

/// Compile `root` unless nothing changed since its last successful compile.
///
/// For the DTO Lab, which loads the project's classes from `target/classes`: answering from classes
/// older than the source would describe code that is not there any more, which is worse than waiting
/// for a compile. The no-op case is checked here rather than left to [`compile_project`], which would
/// print "Everything is up to date." into the Build panel on every question the lab asks.
pub(crate) fn ensure_compiled(ctx: &BennuState, root: &str) -> Result<(), String> {
    if !build_freshness::assess(Path::new(root), None).plan.needs_compile {
        return Ok(());
    }
    let outcome = compile_project(ctx, root, None, &CargoFlavor::default())?.value;
    if outcome.ok {
        return Ok(());
    }
    let first = outcome
        .diagnostics
        .iter()
        .find(|d| d.severity == "error")
        .map(|d| match (&d.file, d.line) {
            (Some(file), Some(line)) => format!(": {file}:{line} {}", d.message),
            _ => format!(": {}", d.message),
        })
        .unwrap_or_default();
    Err(format!("The project does not compile, so its classes cannot be loaded{first}"))
}

/// The classpath the DTO Lab loads `root` from — the run classpath at every scope, so test-scoped
/// libraries are there too — and a token that changes whenever what it holds could have: a different
/// list, or a new successful compile.
pub(crate) fn lab_classpath(root: &str) -> (String, String) {
    use std::hash::{Hash, Hasher};
    let path = Path::new(root);
    // The lab degrades rather than refuses: it loads project classes, and a missing library shows
    // up as that class failing to load, which the lab reports on its own.
    let classpath = run_classpath(path, None, None, "", None)
        .map(|c| c.classpath)
        .unwrap_or_else(|_| join_classpath(&[build_freshness::classes_dir(path, "")]));
    let generation = build_freshness::generation(path);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    classpath.hash(&mut hasher);
    generation.hash(&mut hasher);
    (classpath, format!("{:016x}", hasher.finish()))
}

/// Forget what is known about a project's compiled state and its launch classpaths, so the next
/// build runs Maven and the next launch resolves again. Called when the index is rebuilt: the
/// moment the user has told us not to trust what we remember.
pub(crate) fn forget_build_stamp(root: &str) {
    build_freshness::forget(Path::new(root));
    run_deps_cache().lock().unwrap_or_else(|p| p.into_inner()).retain(|(r, _, _), _| r != root);
    // …and what an earlier session stored. Marked as read so it is not loaded back.
    hydrated_roots().lock().unwrap_or_else(|p| p.into_inner()).insert(root.to_string());
    crate::run_deps_store::remove(root);
}

// ── run classpath ──────────────────────────────────────────────────────────────

/// A launch classpath, and what is worth saying about it in the run's console.
pub(crate) struct RunClasspath {
    /// OS-separated, ready for `-cp`.
    pub(crate) classpath: String,
    /// Entries Maven named and could not find, or a resolve Maven reported errors on. The launch
    /// goes ahead — an optional library missing need not matter — and the console says so first.
    pub(crate) warnings: Vec<String>,
}

/// The run classpath for a launch in `module` (`None` = the root module). `Err` when the dependencies
/// could not be resolved at all, which the launch reports instead of starting a JVM without them.
///
/// Order ([`assemble_classpath`]): **the module's own `target/classes`**, then the classes of the
/// modules it is built from, then the dependencies.
///
/// Only the modules it is **built from** — not every module of the reactor. A sibling nobody
/// depends on brings its own `application.yml`, `spring.factories` and `@Component`s into a JVM that
/// never asked for them, and the application then starts differently here than when packaged.
///
/// The dependencies depend on the scope asked for:
///
///   * **every scope** (`""`) — the index's own list, already in memory and free. It is what
///     completion and navigation resolve against, so the run agrees with the editor.
///   * **a narrower scope** — a resolve of its own, [`resolve_run_deps`]: from inside the reactor, so
///     a sibling module is its `target/classes` rather than whatever `mvn install` last put in
///     `~/.m2` — or nothing at all, when it was never installed.
///
/// Either way a jar that IS a reactor module's artifact is swapped for that module's classes
/// ([`reactor::substitute_sibling_artifacts`]): a copy frozen at the last `package` holds the
/// classes of sources that have since been edited, renamed or deleted.
pub(crate) fn run_classpath(
    root: &Path,
    module: Option<&str>,
    java_home: Option<&Path>,
    scope: &str,
    sink: Option<&Arc<dyn EventSink>>,
) -> Result<RunClasspath, String> {
    let rel = module.map(reactor::normalize_rel).unwrap_or_default();
    let modules = reactor::load(root);
    let classes_of = |m: &str| {
        let dir = build_freshness::classes_dir(root, m);
        dir.is_dir().then_some(dir)
    };
    // Nearest first: `web → core → model` is the order Maven lists them in.
    let upstream: Vec<PathBuf> =
        reactor::upstream_of(&modules, &rel).iter().rev().filter_map(|m| classes_of(m.as_str())).collect();

    let index_jars = if scope.is_empty() {
        IndexService::global().dep_jars_of(&root.display().to_string())
    } else {
        Vec::new()
    };
    let (deps, warnings) = if index_jars.is_empty() {
        let resolved = resolve_run_deps(root, &rel, &modules, java_home, scope, sink)?;
        let warnings = resolved.warnings();
        (resolved.entries, warnings)
    } else {
        (index_jars.into_iter().map(PathBuf::from).collect(), Vec::new())
    };
    let deps = reactor::substitute_sibling_artifacts(deps, &modules, classes_of);

    let own = build_freshness::classes_dir(root, &rel);
    Ok(RunClasspath { classpath: join_classpath(&assemble_classpath(own, upstream, deps)), warnings })
}

/// Put a classpath in launch order: `own`, then `upstream`, then `deps`, each entry once, at its
/// first position — so the launched module's classes win a name collision, and a sibling Maven also
/// listed among the dependencies is not there twice.
fn assemble_classpath(own: PathBuf, upstream: Vec<PathBuf>, deps: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::with_capacity(1 + upstream.len() + deps.len());
    for entry in std::iter::once(own).chain(upstream).chain(deps) {
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

/// Join classpath entries with the OS separator.
fn join_classpath(entries: &[PathBuf]) -> String {
    let sep = if cfg!(windows) { ";" } else { ":" };
    entries.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(sep)
}

/// A launch's resolved dependencies.
#[derive(Clone)]
struct RunDeps {
    /// Every existing entry, jars and directories, in Maven's order.
    entries: Vec<PathBuf>,
    /// Entries Maven named that are not on disk.
    missing: Vec<PathBuf>,
    /// Whether Maven exited cleanly.
    mvn_ok: bool,
}

impl RunDeps {
    fn warnings(&self) -> Vec<String> {
        /// Enough names to recognise the problem; the rest is a count.
        const NAMED: usize = 5;
        let mut out = Vec::new();
        if !self.missing.is_empty() {
            let names: Vec<String> = self
                .missing
                .iter()
                .take(NAMED)
                .map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
                .collect();
            let more = self.missing.len().saturating_sub(NAMED);
            out.push(format!(
                "Classpath incomplete: {} entr{} could not be found in the local repository and are not on it — {}{}. \
                 Run the Maven tool window's resolve with downloads allowed, or `mvn dependency:resolve`.",
                self.missing.len(),
                if self.missing.len() == 1 { "y" } else { "ies" },
                names.join(", "),
                if more > 0 { format!(" and {more} more") } else { String::new() },
            ));
        } else if !self.mvn_ok {
            out.push(
                "Maven reported errors while resolving the classpath; the program may be missing classes."
                    .to_string(),
            );
        }
        out
    }
}

/// Resolve the dependencies of a launch in `rel` (empty = the root module) at `scope` — cached, see
/// [`run_deps_cache`].
///
/// A module the reactor lists is resolved **from inside the reactor**, so its siblings arrive as their
/// `target/classes`. If that fails the module is tried on its own, which still works when its siblings
/// have been installed; if both fail, the reactor's error is the one reported, since it is the
/// launch's real configuration. A module outside the reactor, or a single-module project, is resolved
/// in its own directory.
fn resolve_run_deps(
    root: &Path,
    rel: &str,
    modules: &[ReactorModule],
    java_home: Option<&Path>,
    scope: &str,
    sink: Option<&Arc<dyn EventSink>>,
) -> Result<RunDeps, String> {
    let base = if rel.is_empty() { root.to_path_buf() } else { root.join(rel) };
    let dir = if base.join("pom.xml").is_file() { base.clone() } else { root.to_path_buf() };
    if !dir.join("pom.xml").is_file() {
        // No Maven project to ask: the compiled output is the whole classpath.
        return Ok(RunDeps { entries: Vec::new(), missing: Vec::new(), mvn_ok: true });
    }

    let key = (root.display().to_string(), rel.to_string(), scope.to_string());
    let fingerprint = poms_fingerprint(root, modules, &base);
    hydrate_run_deps(&key.0);
    if let Some(hit) = run_deps_cache().lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        // The poms say whether the answer could have changed; the entries say whether it is still
        // on disk (a purged `~/.m2`, a sibling's `target/` cleaned in a terminal).
        if hit.fingerprint == fingerprint && hit.deps.entries.iter().all(|e| e.exists()) {
            return Ok(hit.deps.clone());
        }
    }

    let label = if rel.is_empty() { "the project".to_string() } else { rel.to_string() };
    if let Some(sink) = sink {
        sink.progress(&format!("Resolving the run classpath of {label} (mvn dependency:build-classpath)"), None, None);
    }
    let mut opts = MavenResolveOpts::default();
    opts.mvn_path = resolve_mvn(root);
    opts.offline = true;
    opts.scope = (!scope.is_empty()).then(|| scope.to_string());
    opts.java_home = java_home.map(Path::to_path_buf);

    let in_reactor =
        !rel.is_empty() && root.join("pom.xml").is_file() && modules.iter().any(|m| m.rel == rel);
    let resolve = |opts: &mut MavenResolveOpts| {
        if in_reactor {
            opts.reactor_module = Some(rel.to_string());
            resolve_maven_classpath(root, opts).or_else(|reactor_err| {
                opts.reactor_module = None;
                resolve_maven_classpath(&dir, opts).map_err(|_| reactor_err)
            })
        } else {
            resolve_maven_classpath(&dir, opts)
        }
    };
    let to_deps = |resolved: MavenClasspath| RunDeps {
        entries: resolved.entries,
        // A directory is not a missing jar: it is a sibling's classes, already in `entries`.
        missing: resolved.unresolved.into_iter().filter(|p| !p.is_dir()).collect(),
        mvn_ok: resolved.mvn_ok,
    };

    // Offline first: it is the fast path and the common one. A jar it cannot find — or a resolve it
    // cannot finish — is not the end of the launch when the user has allowed downloads
    // (`maven_auto_download`, the same switch the editor's own resolve obeys): the launch goes
    // online once, which fetches what is missing into `~/.m2`, instead of starting a JVM that dies
    // on a `NoClassDefFoundError` with the remedy in a warning above it. Before this the run was
    // the one place that ignored the switch, so a project the editor had happily resolved could
    // still refuse to start.
    let incomplete_of = |r: &Result<MavenClasspath, String>| match r {
        Ok(r) => !r.mvn_ok || r.unresolved.iter().any(|p| !p.is_dir()),
        Err(_) => true,
    };
    let mut first = resolve(&mut opts);
    // Still offline, but no longer strict about which repository id a jar came from: a `~/.m2` that
    // IntelliJ (or another `settings.xml`) filled holds jars strict Maven refuses to use offline
    // ("has not been downloaded from it before"). Costs nothing when the strict answer was complete,
    // and avoids the network when it was not.
    if incomplete_of(&first) {
        opts.ignore_repo_origin = true;
        let lenient = resolve(&mut opts);
        if !incomplete_of(&lenient) || first.is_err() && lenient.is_ok() {
            first = lenient;
        }
        opts.ignore_repo_origin = false;
    }
    let incomplete = incomplete_of(&first);
    let resolved = if incomplete && crate::dep_classpath::auto_download() {
        if let Some(sink) = sink {
            sink.progress(
                &format!("Downloading the dependencies {label} is missing (mvn dependency:build-classpath)"),
                None,
                None,
            );
        }
        opts.offline = false;
        match resolve(&mut opts) {
            Ok(online) => Ok(online),
            // The online attempt failing says less than the offline one if that produced anything.
            Err(online_err) => first.map_err(|_| online_err),
        }
    } else {
        first
    }
    .map_err(|e| format!("Could not resolve the run classpath of {label}: {e}"))?;

    let deps = to_deps(resolved);
    // Only a complete answer is kept. An incomplete one is asked again next launch — the missing jar
    // may be downloaded by then — rather than served until the pom is next edited.
    if deps.mvn_ok && deps.missing.is_empty() {
        let root_key = key.0.clone();
        run_deps_cache()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key, CachedRunDeps { fingerprint, deps: deps.clone() });
        persist_run_deps(&root_key);
    }
    Ok(deps)
}

/// The projects whose stored resolutions have been read this session.
fn hydrated_roots() -> &'static Mutex<HashSet<String>> {
    static HYDRATED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    HYDRATED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Load what an earlier session resolved for `root` into the cache, once per session. Nothing
/// stored is trusted any more than a fresh answer: the lookup that follows still checks the poms'
/// fingerprint and that every entry exists (see [`crate::run_deps_store`]).
fn hydrate_run_deps(root: &str) {
    if !hydrated_roots().lock().unwrap_or_else(|p| p.into_inner()).insert(root.to_string()) {
        return;
    }
    let stored = crate::run_deps_store::load(root);
    let mut cache = run_deps_cache().lock().unwrap_or_else(|p| p.into_inner());
    for s in stored {
        cache.entry((root.to_string(), s.rel, s.scope)).or_insert(CachedRunDeps {
            fingerprint: s.fingerprint,
            deps: RunDeps { entries: s.entries, missing: Vec::new(), mvn_ok: true },
        });
    }
}

/// Write everything cached for `root` to disk — only complete answers ever reach the cache.
fn persist_run_deps(root: &str) {
    let stored: Vec<crate::run_deps_store::StoredDeps> = run_deps_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .filter(|((r, _, _), _)| r == root)
        .map(|((_, rel, scope), cached)| crate::run_deps_store::StoredDeps {
            rel: rel.clone(),
            scope: scope.clone(),
            fingerprint: cached.fingerprint,
            entries: cached.deps.entries.clone(),
        })
        .collect();
    crate::run_deps_store::save(root, &stored);
}

/// A hash of every pom that can change a module's resolved classpath: the reactor's (a sibling's
/// new dependency is this module's new transitive one; a parent's managed version is everyone's)
/// and the module's own when the reactor does not list it. Stats only.
fn poms_fingerprint(root: &Path, modules: &[ReactorModule], base: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut poms: Vec<PathBuf> = modules
        .iter()
        .map(|m| if m.rel.is_empty() { root.join("pom.xml") } else { root.join(&m.rel).join("pom.xml") })
        .collect();
    poms.push(base.join("pom.xml"));
    poms.sort();
    poms.dedup();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for pom in poms {
        pom.hash(&mut hasher);
        if let Ok(md) = std::fs::metadata(&pom) {
            md.len().hash(&mut hasher);
            md.modified().ok().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// A cached [`RunDeps`] and the [`poms_fingerprint`] it was resolved under.
struct CachedRunDeps {
    fingerprint: u64,
    deps: RunDeps,
}

/// The launch dependencies resolved so far, per (root, module, scope).
///
/// The first ▷ of a configuration pays Maven once; every one after it is instant until a pom of the
/// reactor changes — any of them, not only the module's own, since a sibling's new dependency is
/// this module's new transitive one.
fn run_deps_cache() -> &'static Mutex<HashMap<(String, String, String), CachedRunDeps>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, String, String), CachedRunDeps>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Every module directory of the Maven reactor rooted at `root`, absolute, in declaration
/// order and including nested ones.
///
/// Reads only `pom.xml` files (never walks the tree), so it costs one small read per module.
/// Bounded by [`MAX_MODULES`] against a pom that declares itself as its own module.
pub(crate) fn module_dirs(root: &Path) -> Vec<PathBuf> {
    /// Enough for the largest legacy reactor and small enough that a cycle stops quickly.
    const MAX_MODULES: usize = 300;

    let mut out: Vec<PathBuf> = Vec::new();
    let mut queue: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = queue.pop() {
        if out.len() >= MAX_MODULES {
            break;
        }
        let Ok(xml) = std::fs::read_to_string(dir.join("pom.xml")) else { continue };
        for name in bennu_project::prelude::parse_pom(&xml).modules {
            let name = name.trim();
            // `.` / `..` / empty name a directory that is not a new module. Skipped by NAME
            // rather than by comparing the joined paths, because `a/b/.` and `a/b` are
            // different `PathBuf`s and the walk would keep finding "new" modules.
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            let child = dir.join(name);
            if child == dir || out.contains(&child) {
                continue; // a module reachable by two paths
            }
            // A declared module whose directory is gone is not a module to build or scan. Skipped
            // quietly: the broken reactor is announced once, by `project_health`.
            if !child.is_dir() {
                continue;
            }
            out.push(child.clone());
            queue.push(child);
        }
    }
    out
}

// ── the PURE error parser (unit-tested; no I/O) ────────────────────────────────

/// Parse `javac` / `mvn` / `cargo` compiler output into structured [`BuildDiagnostic`]s.
///
/// Recognised shapes (Windows drive-letter aware — a `C:\` colon is never the
/// `file:line` separator):
/// - javac: `Path.java:12: error: cannot find symbol`
/// - javac line:col: `Path.java:12:7: error: ';' expected`
/// - javac warning: `Path.java:3: warning: [deprecation] ...`
/// - mvn compiler-plugin: `[ERROR] /abs/Foo.java:[45,17] cannot find symbol`
/// - rustc (`--message-format=short`): `src/lib.rs:12:5: error[E0308]: mismatched types`
///
/// The rustc form is the javac form with a lint code bracketed onto the severity, which
/// is why one parser covers both: the `[E0308]` is moved into the message (`E0308:
/// mismatched types`) so the code stays visible without inventing a field for it.
///
/// mvn often echoes the same javac error both raw and wrapped in `[ERROR]`; identical
/// diagnostics are de-duped.
///
/// javac's CONTINUATION lines are folded into the diagnostic they belong to. `cannot find symbol`
/// on its own says nothing — the name it could not find is on the `symbol:` line underneath, and
/// the place it looked on the `location:` line. Reading the output one line at a time dropped both,
/// so the marker in the buffer read `cannot find symbol  (build)` and left the reader to go and
/// find out which symbol.
pub fn parse_diagnostics(raw: &str) -> Vec<BuildDiagnostic> {
    let mut out: Vec<BuildDiagnostic> = Vec::new();
    let mut seen = HashSet::new();
    // The diagnostic the next continuation line belongs to. `None` after a line that was not a
    // diagnostic, and after a DUPLICATE one — mvn echoes each javac error twice, continuations and
    // all, and appending the echo's would say everything twice.
    let mut open: Option<usize> = None;
    for line in raw.lines() {
        if let Some(d) = parse_line(line) {
            let key = (d.file.clone(), d.line, d.col, d.message.clone());
            if seen.insert(key) {
                out.push(d);
                open = Some(out.len() - 1);
            } else {
                open = None;
            }
            continue;
        }
        match (open, continuation(line)) {
            (Some(i), Some(text)) => append_continuation(&mut out[i].message, &text),
            // A line that is neither a diagnostic nor a continuation ends the group: javac prints
            // the offending source line and a `^` caret between them, and the next error's
            // continuations must not land on this one.
            (_, None) => {}
            (None, Some(_)) => {}
        }
    }
    out
}

/// javac's continuation keys, normalised to `key: value` with single spaces. `None` for anything
/// else — the echoed source line, the `^` caret, blank lines, and every other build-tool line.
///
/// A closed set rather than "any indented line": build output is full of indented text, and
/// swallowing it would turn one unreadable message into a longer one.
fn continuation(line: &str) -> Option<String> {
    const KEYS: &[&str] = &["symbol", "location", "required", "found", "reason"];
    let (_, body) = strip_mvn_prefix(line.trim_end());
    // Indentation is what marks it as belonging to the line above; javac uses two spaces.
    if !body.starts_with(' ') && !body.starts_with('\t') {
        return None;
    }
    let body = body.trim();
    let (key, value) = body.split_once(':')?;
    let key = key.trim();
    if !KEYS.contains(&key) {
        return None;
    }
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        return None;
    }
    Some(format!("{key}: {value}"))
}

/// Fold one continuation into a message, on one line — a lint tooltip renders its text in a single
/// block, so a newline here would come out as a space anyway and read as a run-on.
///
/// `cannot find symbol` + `symbol: method build()` reads as `cannot find symbol: method build()`,
/// because repeating the word is what makes the pair look like two separate facts.
fn append_continuation(message: &mut String, text: &str) {
    if let Some(sym) = text.strip_prefix("symbol: ") {
        if message.ends_with("cannot find symbol") {
            message.push_str(": ");
            message.push_str(sym);
            return;
        }
    }
    message.push_str(" · ");
    message.push_str(text);
}

fn parse_line(line: &str) -> Option<BuildDiagnostic> {
    let (mvn_sev, body) = strip_mvn_prefix(line.trim());
    parse_bracketed(body, mvn_sev).or_else(|| parse_javac(body, mvn_sev))
}

/// Strip a `[ERROR]`/`[WARNING]`/`[INFO]` mvn prefix, returning the implied severity (if
/// the prefix named one) + the remaining body.
fn strip_mvn_prefix(line: &str) -> (Option<&'static str>, &str) {
    for (tag, sev) in
        [("[ERROR]", Some("error")), ("[WARNING]", Some("warning")), ("[INFO]", None)]
    {
        if let Some(rest) = line.strip_prefix(tag) {
            return (sev, rest.trim_start());
        }
    }
    (None, line)
}

/// `<file>:[line,col] message` (maven-compiler-plugin form).
fn parse_bracketed(body: &str, mvn_sev: Option<&'static str>) -> Option<BuildDiagnostic> {
    let lb = body.find(":[")?;
    let rb_rel = body[lb + 2..].find(']')?;
    let inside = &body[lb + 2..lb + 2 + rb_rel];
    let mut nums = inside.split(',');
    let line = nums.next()?.trim().parse::<u32>().ok()?;
    let col = nums.next().and_then(|c| c.trim().parse::<u32>().ok());
    let file = body[..lb].trim().to_string();
    let message = body[lb + 2 + rb_rel + 1..].trim().to_string();
    Some(BuildDiagnostic {
        file: non_empty(file),
        line: Some(line),
        col,
        severity: mvn_sev.unwrap_or("error").to_string(),
        message,
    })
}

/// `<file>:line[:col]: severity: message` (javac form). Drive-letter aware.
fn parse_javac(body: &str, mvn_sev: Option<&'static str>) -> Option<BuildDiagnostic> {
    let (file, after) = split_file_at_line_colon(body)?;
    let bytes = after.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let line = after[..i].parse::<u32>().ok()?;
    let mut rest = &after[i..];
    let mut col = None;
    if let Some(r) = rest.strip_prefix(':') {
        let cb = r.as_bytes();
        let mut j = 0;
        while j < cb.len() && cb[j].is_ascii_digit() {
            j += 1;
        }
        if j > 0 {
            col = r[..j].parse::<u32>().ok();
            rest = &r[j..];
        }
    }
    let rest = rest.strip_prefix(':')?.trim_start();
    let (severity, message) = split_severity(rest, mvn_sev);
    Some(BuildDiagnostic { file: non_empty(file.to_string()), line: Some(line), col, severity, message })
}

/// Split `severity: message` off the front; else the mvn-implied severity (or "error").
///
/// The severity may carry a bracketed lint code (`error[E0308]:` from rustc), which is
/// folded into the message as `E0308: …` — the code is the most searchable part of a Rust
/// diagnostic and dropping it would make the Problems row less useful than the raw log.
fn split_severity(rest: &str, mvn_sev: Option<&'static str>) -> (String, String) {
    for word in ["error", "warning", "note"] {
        let Some(after) = rest.strip_prefix(word) else { continue };
        // `error: msg`
        if let Some(msg) = after.strip_prefix(':') {
            return (word.to_string(), msg.trim().to_string());
        }
        // `error[E0308]: msg`
        if let Some((code, msg)) = after
            .strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .and_then(|(code, tail)| tail.strip_prefix(':').map(|msg| (code, msg)))
        {
            return (word.to_string(), format!("{code}: {}", msg.trim()));
        }
    }
    (mvn_sev.unwrap_or("error").to_string(), rest.to_string())
}

/// Split `body` at the `:` before the line-number digits; a `<letter>:\` / `<letter>:/`
/// drive prefix is part of the file, not a separator.
fn split_file_at_line_colon(body: &str) -> Option<(&str, &str)> {
    let bytes = body.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b != b':' {
            continue;
        }
        let is_drive = i == 1
            && bytes[0].is_ascii_alphabetic()
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'\\' || bytes[i + 1] == b'/');
        if is_drive {
            continue;
        }
        if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            return Some((&body[..i], &body[i + 1..]));
        }
    }
    None
}

fn non_empty(s: String) -> Option<String> {
    if s.is_empty() { None } else { Some(s) }
}

// ── run registry (cancellation + input) ────────────────────────────────────────

/// A live run the rest of the domain can reach: the handle to kill and the pipe to write to.
///
/// Both are shared with the run thread rather than owned by it. The thread used to own the
/// `Child` outright and park inside `wait()`, which is why cancellation could only ever be
/// bookkeeping — there was no handle left to kill with.
struct LiveRun {
    child: Arc<Mutex<Child>>,
    /// `None` once the pipe is dropped. Behind its own lock so a write doesn't queue behind
    /// the poll loop holding the child.
    stdin: Arc<Mutex<Option<ChildStdin>>>,
}

/// The live `bennu_run` children, by run id.
struct RunRegistry {
    live: Mutex<HashMap<String, LiveRun>>,
}

impl RunRegistry {
    fn global() -> &'static RunRegistry {
        static REG: OnceLock<RunRegistry> = OnceLock::new();
        REG.get_or_init(|| RunRegistry { live: Mutex::new(HashMap::new()) })
    }

    fn register(&self, run_id: &str, child: Arc<Mutex<Child>>, stdin: Option<ChildStdin>) {
        if let Ok(c) = child.try_lock() {
            crate::child::track(&c);
        }
        self.live.lock().unwrap_or_else(|p| p.into_inner()).insert(
            run_id.to_string(),
            LiveRun { child, stdin: Arc::new(Mutex::new(stdin)) },
        );
    }

    fn finish(&self, run_id: &str) {
        let gone = self.live.lock().unwrap_or_else(|p| p.into_inner()).remove(run_id);
        if let Some(run) = gone {
            crate::child::untrack(&run.child);
        }
    }

    fn child_of(&self, run_id: &str) -> Option<Arc<Mutex<Child>>> {
        self.live.lock().unwrap_or_else(|p| p.into_inner()).get(run_id).map(|r| r.child.clone())
    }

    fn stdin_of(&self, run_id: &str) -> Option<Arc<Mutex<Option<ChildStdin>>>> {
        self.live.lock().unwrap_or_else(|p| p.into_inner()).get(run_id).map(|r| r.stdin.clone())
    }
}

/// A monotonically-increasing, process-unique run id (`run-<n>-<nanos>`), no `uuid` dep.
fn next_run_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("run-{n}-{nanos}")
}

// ── streaming pump ─────────────────────────────────────────────────────────────

/// Spawn a thread that reads `reader` line-by-line, **interprets** each line and emits it as
/// a `run-output` event tagged with the stream name. Lossy on non-UTF-8 (a run's stdout is
/// text).
///
/// The interpretation ([`LogAnnotator`]) travels with the line rather than being done in the
/// frontend: the level, the URLs and the paths are the same work whoever does them, and the
/// stack frames are not — resolving `com.acme.Order` to a file needs the class index, which
/// lives here. Each pump gets its own annotator (level inheritance is per stream) over the
/// shared class map.
fn spawn_pump<R: std::io::Read + Send + 'static>(
    reader: R,
    stream: &'static str,
    run_id: String,
    sink: Arc<dyn EventSink>,
    classes: ClassMap,
    console: Arc<crate::run_console::ConsoleRun>,
    ready: Arc<crate::run_ready::Readiness>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut log = LogAnnotator::new(classes);
        let buf = BufReader::new(reader);
        for line in buf.lines().map_while(Result::ok) {
            ready.line(&line, sink.as_ref());
            let mut payload = log.line(&line);
            if let Some(text) = payload.get("text").and_then(|t| t.as_str()) {
                console.push(if stream == "stderr" { bennu_live::prelude::Stream::Stderr } else { bennu_live::prelude::Stream::Stdout }, text);
            }
            if let Some(map) = payload.as_object_mut() {
                map.insert("run_id".into(), json!(run_id));
                map.insert("stream".into(), json!(stream));
                // which run, in words — what a watch on a log line names it by
                map.insert("label".into(), json!(ready.label()));
            }
            sink.emit(EVT_RUN_OUTPUT, payload);
        }
    })
}

// ── program / path resolution ──────────────────────────────────────────────────

/// Resolve `JAVA_HOME` for the project: [its own JDK level](project_jdk_level) → an installed
/// JDK home. `None` when no JDK of that level is installed — the child then inherits the
/// ambient `JAVA_HOME` / `PATH`, which on a developer machine is very likely the right one.
///
/// It used to read ONLY the config override and default to JDK 8 whenever there wasn't one —
/// so a project declaring Java 21 in its pom had `JAVA_HOME` forced to an installed JDK 8 and
/// Maven answered `invalid target release: 21`, on a machine whose own `JAVA_HOME` was 21.
/// Two resolutions of the same question, and the build used the one that never looked at the
/// project.
///
/// The `None` matters as much as the match: falling back to *some other* JDK when the requested
/// one is absent (as this did, to 8) guarantees a wrong compile with a confusing error, whereas
/// deferring to the environment at least fails the way running `mvn` by hand would.
pub(crate) fn resolve_java_home(root: &str) -> Option<PathBuf> {
    let version = project_jdk_level(root);
    let home = find_jdk_home(&version);
    if home.is_none() {
        // Not fatal — the child inherits the ambient JAVA_HOME — but worth a line, because the
        // failure it leads to (a version error from javac) never names the JDK that caused it.
        eprintln!("bennu-be: no installed JDK for level {version:?}; leaving JAVA_HOME to the environment");
    }
    home
}

/// The Java language level the project at `root` targets, from the open project's slot — the
/// same answer the index was built with and the titlebar badge shows (override → pom
/// `maven.compiler.release`/`source`/`target` → `java.version` → the compiler plugin). Falls
/// back to the config override, then to the target stack's JDK 8, for the window where no slot
/// exists yet.
fn project_jdk_level(root: &str) -> String {
    if let Some(v) = IndexService::global().jdk_version_of(root).filter(|v| !v.is_empty()) {
        return v;
    }
    let cfg = bennu_core::config::load();
    cfg.jdk_overrides.get(root).cloned().unwrap_or_else(|| DEFAULT_JDK.to_string())
}

/// The `mvn` launcher for `root` — the SAME resolution the dependency tier uses
/// ([`crate::dep_classpath::find_mvn_launcher`]): `PATH` preferring the Windows batch
/// launchers, then the well-known install dirs, then the project's `mvnw`.
///
/// It used to return the bare `"mvn"`, and on Windows that is not a launcher: Maven ships
/// `mvn.cmd`, and `Command::new("mvn")` only ever locates `mvn.exe`. The spawn therefore
/// failed on every Windows machine — invisibly, because [`compile`] treats a failed spawn as
/// "fall back to `javac`". The Build button appeared to work while quietly compiling without
/// the dependency classpath, and the bug only surfaced from the test runner, which has no
/// fallback to hide behind. Two ways of finding the same program, one of them wrong.
pub(crate) fn resolve_mvn(root: &Path) -> String {
    crate::dep_classpath::find_mvn_launcher(root)
}

/// The `cargo` launcher: `cargo` on `PATH`. A rustup install puts it there on every
/// platform, so unlike `mvn` there is no per-OS launcher name to resolve.
// Resolved, not taken from `PATH`: see `cargo_cmd::cargo_launcher`.
use crate::cargo_cmd::cargo_launcher;

/// The `javac` program under `JAVA_HOME/bin`, else `javac` on `PATH`.
fn javac_program(java_home: Option<&Path>) -> String {
    bin_under(java_home, "javac").unwrap_or_else(|| "javac".to_string())
}

/// The `java` program under `JAVA_HOME/bin`, else `java` on `PATH`.
pub(crate) fn java_program(java_home: Option<&Path>) -> String {
    bin_under(java_home, "java").unwrap_or_else(|| "java".to_string())
}

fn bin_under(java_home: Option<&Path>, tool: &str) -> Option<String> {
    let jh = java_home?;
    let exe = if cfg!(windows) { format!("{tool}.exe") } else { tool.to_string() };
    let p = jh.join("bin").join(exe);
    p.is_file().then(|| p.display().to_string())
}

// ── fs helpers ─────────────────────────────────────────────────────────────────

/// The Maven-standard source roots that exist under `root`; falls back to `root` itself
/// for a non-standard layout.
fn source_roots(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for rel in ["src/main/java", "src/main/resources"] {
        let p = root.join(rel);
        if p.is_dir() {
            out.push(p);
        }
    }
    if out.is_empty() {
        out.push(root.to_path_buf());
    }
    out
}

/// Recursively collect `.java` files under `dir`, skipping `target` / hidden dirs.
fn collect_java(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "target" || name.starts_with('.') {
                continue;
            }
            collect_java(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("java") {
            out.push(p);
        }
    }
}

fn merge_output(stdout: &[u8], stderr: &[u8]) -> String {
    let mut s = String::from_utf8_lossy(stdout).into_owned();
    if !stderr.is_empty() {
        if !s.is_empty() && !s.ends_with('\n') {
            s.push('\n');
        }
        s.push_str(&String::from_utf8_lossy(stderr));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_and_a_build_say_what_they_run_and_where_a_build_lands() {
        let check = CargoFlavor::default();
        assert!(check.is_plain());
        assert_eq!(cargo_line(Some("app"), &check), "cargo check -p app");
        let wasm_check = CargoFlavor::check(Some("wasm32-wasip2")).unwrap();
        assert!(!wasm_check.is_plain());
        assert_eq!(cargo_line(None, &wasm_check), "cargo check --workspace --target wasm32-wasip2");
        let wasm = CargoFlavor::build(Some(" wasm32-wasip2 "), Some("release")).unwrap();
        assert_eq!(cargo_line(None, &wasm), "cargo build --workspace --target wasm32-wasip2 --release");
        assert_eq!(wasm.artifact_subdir(), PathBuf::from("wasm32-wasip2").join("release"));
        assert_eq!(CargoFlavor::build(None, Some("dev")).unwrap().artifact_subdir(), PathBuf::from("debug"));
        assert!(CargoFlavor::build(Some("x; rm -rf /"), None).is_err());
        assert!(CargoFlavor::check(Some(" ")).unwrap().is_plain());
    }

    #[test]
    fn parses_plain_javac_error() {
        let d = parse_diagnostics("src/main/java/it/foo/Bar.java:12: error: cannot find symbol");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some("src/main/java/it/foo/Bar.java"));
        assert_eq!(d[0].line, Some(12));
        assert_eq!(d[0].severity, "error");
        assert_eq!(d[0].message, "cannot find symbol");
    }

    /// `cannot find symbol` on its own names nothing. javac puts the name on the next line and the
    /// place it looked on the one after, and reading the output line by line dropped both — the
    /// marker in the buffer said `cannot find symbol  (build)` and left the reader to go and find
    /// out which symbol.
    #[test]
    fn javac_continuation_lines_are_folded_into_their_diagnostic() {
        let raw = "Foo.java:12: error: cannot find symbol\n\
                   \x20       Arrays.asList(xs)\n\
                   \x20       ^\n\
                   \x20 symbol:   variable Arrays\n\
                   \x20 location: class Foo\n";
        let d = parse_diagnostics(raw);
        assert_eq!(d.len(), 1, "the source echo and the caret are not diagnostics: {d:?}");
        assert_eq!(
            d[0].message,
            "cannot find symbol: variable Arrays · location: class Foo"
        );
    }

    /// mvn echoes each javac error twice — raw, then wrapped in `[ERROR]` — continuations and all.
    /// The duplicate is dropped, and so are ITS continuations: appending them to the surviving copy
    /// would say everything twice.
    #[test]
    fn a_duplicated_diagnostics_continuations_are_not_appended_twice() {
        let raw = "Foo.java:12: error: cannot find symbol\n\
                   \x20 symbol:   variable Arrays\n\
                   [ERROR] Foo.java:12: error: cannot find symbol\n\
                   [ERROR]   symbol:   variable Arrays\n";
        let d = parse_diagnostics(raw);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].message, "cannot find symbol: variable Arrays");
    }

    /// Only javac's own continuation keys are absorbed. Build output is full of indented text, and
    /// swallowing it would turn one unreadable message into a longer one.
    #[test]
    fn indented_build_noise_is_not_absorbed() {
        let raw = "Foo.java:12: error: cannot find symbol\n\
                   \x20 at org.apache.maven.Something.run(Something.java:1)\n\
                   \x20 Downloading from central: https://repo/x.jar\n";
        let d = parse_diagnostics(raw);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].message, "cannot find symbol");
    }

    /// The `required` / `found` pair, which is the other message javac splits across lines.
    #[test]
    fn a_type_mismatch_keeps_both_halves() {
        let raw = "Foo.java:4: error: incompatible types\n\
                   \x20 required: int\n\
                   \x20 found: java.lang.String\n";
        let d = parse_diagnostics(raw);
        assert_eq!(
            d[0].message,
            "incompatible types · required: int · found: java.lang.String"
        );
    }

    #[test]
    fn parses_javac_warning() {
        let d = parse_diagnostics(
            "Foo.java:3: warning: [deprecation] Thread.stop() in Thread has been deprecated",
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, "warning");
        assert_eq!(d[0].line, Some(3));
        assert!(d[0].message.contains("deprecation"));
    }

    #[test]
    fn parses_javac_line_col() {
        let d = parse_diagnostics("Foo.java:12:7: error: ';' expected");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].line, Some(12));
        assert_eq!(d[0].col, Some(7));
        assert_eq!(d[0].message, "';' expected");
    }

    #[test]
    fn parses_mvn_bracketed_error() {
        let d = parse_diagnostics(
            "[ERROR] /home/u/proj/src/main/java/Foo.java:[45,17] cannot find symbol",
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some("/home/u/proj/src/main/java/Foo.java"));
        assert_eq!(d[0].line, Some(45));
        assert_eq!(d[0].col, Some(17));
        assert_eq!(d[0].severity, "error");
        assert_eq!(d[0].message, "cannot find symbol");
    }

    #[test]
    fn parses_windows_drive_path() {
        let d = parse_diagnostics(
            r"C:\Sviluppo\proj\src\Foo.java:88: error: incompatible types: int cannot be converted to String",
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some(r"C:\Sviluppo\proj\src\Foo.java"));
        assert_eq!(d[0].line, Some(88));
        assert!(d[0].message.contains("incompatible types"));
    }

    #[test]
    fn parses_windows_drive_bracketed() {
        let d = parse_diagnostics(r"[ERROR] C:\proj\src\main\java\it\Foo.java:[10,5] ';' expected");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some(r"C:\proj\src\main\java\it\Foo.java"));
        assert_eq!(d[0].line, Some(10));
        assert_eq!(d[0].col, Some(5));
    }

    #[test]
    fn dedups_double_reported() {
        let d = parse_diagnostics(
            "Foo.java:12: error: cannot find symbol\n\
             [ERROR] Foo.java:12: error: cannot find symbol",
        );
        assert_eq!(d.len(), 1, "identical diagnostic should be de-duped");
    }

    #[test]
    fn parses_rustc_short_format() {
        let d = parse_diagnostics(
            "crates/products/bennu/be/src/build.rs:12:5: error[E0308]: mismatched types",
        );
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some("crates/products/bennu/be/src/build.rs"));
        assert_eq!(d[0].line, Some(12));
        assert_eq!(d[0].col, Some(5));
        assert_eq!(d[0].severity, "error");
        // The lint code is kept — it is the searchable half of a Rust diagnostic.
        assert_eq!(d[0].message, "E0308: mismatched types");
    }

    #[test]
    fn parses_rustc_warning_without_a_code() {
        let d = parse_diagnostics("src/lib.rs:7:9: warning: unused variable: `x`");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, "warning");
        assert_eq!(d[0].line, Some(7));
        assert_eq!(d[0].message, "unused variable: `x`");
    }

    #[test]
    fn ignores_cargo_summary_lines() {
        // Cargo's own chatter carries no `file:line`, so it must not become a diagnostic
        // pinned to nowhere.
        let d = parse_diagnostics(
            "    Checking bennu-project v0.3.0 (/p/crates/products/bennu/project)\n\
             error: could not compile `bennu-project` (lib) due to 1 previous error\n\
             warning: `bennu-be` (lib) generated 3 warnings",
        );
        assert!(d.is_empty(), "no source:line → no diagnostics, got {d:?}");
    }

    #[test]
    fn ignores_non_diagnostic_lines() {
        let d = parse_diagnostics(
            "[INFO] Building proj 1.0\n\
             [INFO] BUILD FAILURE\n\
             Downloading from central: https://repo/foo.jar\n\
             [INFO] Total time: 3.2 s",
        );
        assert!(d.is_empty(), "no source:line lines → no diagnostics, got {d:?}");
    }

    #[test]
    fn run_classpath_puts_target_classes_first() {
        // No mvn / no deps needed: a nonexistent project has no pom to resolve, so the
        // classpath is just target/classes — which is what we assert leads.
        let root = Path::new(if cfg!(windows) { r"C:\definitely\missing\proj" } else { "/definitely/missing/proj" });
        let cp = run_classpath(root, None, None, "runtime", None).unwrap().classpath;
        let sep = if cfg!(windows) { ";" } else { ":" };
        let first = cp.split(sep).next().unwrap();
        assert!(first.ends_with("classes"), "target/classes must lead: {cp}");
    }

    /// The module's own output leads. The bug this guards: on a reactor the root compiles
    /// nothing, so a classpath built from the root alone contains one directory that does not
    /// exist.
    #[test]
    fn run_classpath_leads_with_the_module() {
        let root = Path::new(if cfg!(windows) { r"C:\definitely\missing\proj" } else { "/definitely/missing/proj" });
        let cp = run_classpath(root, Some(r"services\core\"), None, "runtime", None).unwrap().classpath;
        let sep = if cfg!(windows) { ";" } else { ":" };
        let entries: Vec<&str> = cp.split(sep).collect();
        assert!(
            entries[0].replace('\\', "/").ends_with("services/core/target/classes"),
            "the launched module's classes must lead: {cp}",
        );
    }

    /// Own classes, then the modules it is built from, then the dependencies — and a sibling Maven
    /// also listed among the dependencies keeps its earlier place instead of appearing twice.
    #[test]
    fn assemble_classpath_orders_and_deduplicates() {
        let p = |s: &str| PathBuf::from(s);
        let cp = assemble_classpath(
            p("/p/web/target/classes"),
            vec![p("/p/core/target/classes"), p("/p/model/target/classes")],
            vec![p("/m2/spring.jar"), p("/p/core/target/classes"), p("/m2/jackson.jar")],
        );
        assert_eq!(
            cp,
            vec![
                p("/p/web/target/classes"),
                p("/p/core/target/classes"),
                p("/p/model/target/classes"),
                p("/m2/spring.jar"),
                p("/m2/jackson.jar"),
            ]
        );
    }

    /// Missing jars are named in the run's console; a clean resolve says nothing.
    #[test]
    fn run_deps_warn_about_what_is_missing() {
        let clean = RunDeps { entries: vec![], missing: vec![], mvn_ok: true };
        assert!(clean.warnings().is_empty());
        let partial = RunDeps {
            entries: vec![],
            missing: (0..7).map(|i| PathBuf::from(format!("/m2/lib-{i}.jar"))).collect(),
            mvn_ok: true,
        };
        let w = partial.warnings();
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("7 entries"), "{w:?}");
        assert!(w[0].contains("lib-0.jar") && w[0].contains("and 2 more"), "{w:?}");
        let failed = RunDeps { entries: vec![], missing: vec![], mvn_ok: false };
        assert_eq!(failed.warnings().len(), 1);
    }

    /// A reactor is walked through its poms, and a pom naming itself as a module cannot
    /// spin the walk.
    #[test]
    fn module_dirs_reads_the_reactor_and_survives_a_cycle() {
        let dir = std::env::temp_dir().join(format!("bennu-reactor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, xml: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("pom.xml"), xml).unwrap();
        };
        // root → core, web; web → api (nested); api names itself (the cycle).
        write("", "<project><modules><module>core</module><module>web</module></modules></project>");
        write("core", "<project></project>");
        write("web", "<project><modules><module>api</module></modules></project>");
        write("web/api", "<project><modules><module>.</module></modules></project>");

        let mods = module_dirs(&dir);
        let rel: std::collections::HashSet<String> = mods
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert!(rel.contains("core"), "{rel:?}");
        assert!(rel.contains("web"), "{rel:?}");
        assert!(rel.contains("web/api"), "the walk must descend into nested modules: {rel:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The console's first line: pasteable, and with the classpath summarised rather than
    /// spelled out — a resolved `~/.m2` classpath is tens of thousands of characters.
    #[test]
    fn display_command_is_readable_and_pasteable() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let cp = format!("target/classes{sep}/home/u/.m2/a.jar{sep}/home/u/.m2/b.jar");
        let line = display_command(
            "/opt/jdk21/bin/java",
            &["-Xmx512m".into()],
            &cp,
            &ClasspathForm::Inline,
            "com.acme.App",
            &["--port".into(), "input file.txt".into()],
        );
        assert_eq!(
            line,
            "/opt/jdk21/bin/java -Xmx512m -cp <classpath: 3 entries> com.acme.App --port \"input file.txt\"",
        );
        // The jar paths themselves must not be in there — that is the whole point.
        assert!(!line.contains(".m2"), "the classpath must be summarised: {line}");
    }

    /// A build is evidence about the modules it compiled, and not about their neighbours.
    ///
    /// The failure this pins was a `ClassNotFoundException` at launch with no explanation: a
    /// `-pl a -am` compile counted for the whole project, so running `b` afterwards skipped Maven
    /// entirely and started a JVM against a `b/target/classes` that had never been written.
    #[test]
    fn one_modules_build_does_not_answer_for_another() {
        let dir = std::env::temp_dir().join(format!(
            "bennu-stamp-module-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, text: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        };
        write("pom.xml", "<project><modules><module>a</module><module>b</module></modules></project>");
        write("a/pom.xml", "<project><artifactId>a</artifactId></project>");
        write("b/pom.xml", "<project><artifactId>b</artifactId></project>");
        write("a/src/main/java/A.java", "class A {}\n");
        write("b/src/main/java/B.java", "class B {}\n");
        std::fs::create_dir_all(dir.join("a/target/classes")).unwrap();

        let root = dir.display().to_string();
        forget_build_stamp(&root);
        build_freshness::record_success(&build_freshness::assess(&dir, Some("a")), true);

        assert!(!build_freshness::assess(&dir, Some("a")).plan.needs_compile, "`a` was compiled and nothing changed");
        assert!(
            build_freshness::assess(&dir, Some("b")).plan.needs_compile,
            "`b` has never been compiled — launching it must build it first",
        );

        // Rebuilding the index forgets every module.
        forget_build_stamp(&root);
        assert!(build_freshness::assess(&dir, Some("a")).plan.needs_compile);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A short classpath stays on the command line, where it is readable.
    #[test]
    fn a_short_classpath_goes_inline() {
        let dir = std::env::temp_dir();
        assert!(matches!(classpath_form(&dir, "a.jar;b.jar", 21), ClasspathForm::Inline));
    }

    /// A long one on a modern JDK becomes an argument file — with FORWARD slashes, because a
    /// backslash inside an argument file is an escape character and `C:\lib\x.jar` would
    /// arrive as `C:libx.jar`.
    #[test]
    fn a_long_classpath_becomes_an_argfile_with_forward_slashes() {
        let base = std::env::temp_dir().join(format!("bennu-argfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let long = std::iter::repeat(r"C:\Users\u\.m2\repository\org\acme\lib.jar")
            .take(400)
            .collect::<Vec<_>>()
            .join(";");
        assert!(long.len() > MAX_INLINE_CLASSPATH);

        match classpath_form(&base, &long, 21) {
            ClasspathForm::ArgFile(p) => {
                let body = std::fs::read_to_string(&p).unwrap();
                assert!(body.starts_with("-cp \""), "the file holds the -cp: {body:.40}");
                assert!(!body.contains('\\'), "backslashes would be read as escapes");
                assert!(body.contains("C:/Users/u/.m2/repository/org/acme/lib.jar"));
            }
            _ => panic!("a classpath over the limit must not go on the command line"),
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A JDK 8 has no argument files, so the same classpath goes to the environment.
    #[test]
    fn a_long_classpath_on_java_8_goes_to_the_environment() {
        let dir = std::env::temp_dir();
        let long = "x".repeat(MAX_INLINE_CLASSPATH + 1);
        assert!(matches!(classpath_form(&dir, &long, 8), ClasspathForm::Environment));
    }

    #[test]
    fn jdk_major_reads_both_spellings() {
        assert_eq!(jdk_major("1.8"), 8);
        assert_eq!(jdk_major("8"), 8);
        assert_eq!(jdk_major("21"), 21);
        assert_eq!(jdk_major("21.0.6"), 21);
        // Unrecognised reads as "older than 9" — the conservative path.
        assert_eq!(jdk_major("toolchains"), 0);
    }

    #[test]
    fn quoting_only_kicks_in_for_whitespace() {
        assert_eq!(quoted("-Xmx512m"), "-Xmx512m");
        assert_eq!(quoted("C:/Program Files/jdk/bin/java.exe"), "\"C:/Program Files/jdk/bin/java.exe\"");
    }
}
