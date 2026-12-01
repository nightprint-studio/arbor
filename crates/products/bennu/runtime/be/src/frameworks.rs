//! `frameworks` domain — the framework-extension host and its handlers.
//!
//! This module is the **only** place bennu-be knows Spring or JPA exist, and even here it knows
//! them by name rather than by shape: everything below goes through
//! [`ExtensionRegistry`](bennu_ext::prelude::ExtensionRegistry). Adding the second framework
//! cost exactly one entry in the vector [`FrameworkService::build`] hands the registry — which
//! was the claim the seam was built on, now tested.
//!
//! ## Lifecycle
//!
//! The model is built **lazily, once per project**, on the first query that needs it, and
//! rebuilt on demand (`bennu_spring_refresh`, which the frontend fires after the semantic
//! index finishes and after a save that could change the wiring). It is deliberately not
//! tied to `bennu_open_project`: the scan costs a walk plus a parse of the Spring-relevant
//! subset, and a project the user never asks a Spring question about should never pay it.
//!
//! Building holds no lock — the (possibly slow) walk happens outside the map's mutex, so a
//! concurrent request for another project is never blocked behind it. Two racing builds of
//! the same root would each produce the same model; the second simply replaces the first.
//!
//! ## Capability gating
//!
//! A registry is built from the project's capability bitset, so a project that is not a
//! Spring project carries no Spring extension at all and every query below answers empty
//! without touching a file. Same rule the UI follows when it hides a tool that could only
//! ever be empty.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use bennu_core::prelude::BennuState;
use bennu_bevy::prelude::BevyExtension;
use bennu_ext::prelude::{
    ExtAction, ExtEntry, ExtGutterMark, ExtHighlight, ExtHover, ExtIntention, ExtProblem, ExtStat,
    ExtTarget, ExtensionRegistry, FileCtx, FrameworkExtension, ProjectScan, ScannedFile,
};
use bennu_assertj::prelude::AssertJExtension;
use bennu_jakartaee::prelude::JakartaEeExtension;
use bennu_jaxrs::prelude::JaxRsExtension;
use bennu_mapstruct::prelude::MapStructExtension;
use bennu_mockito::prelude::MockitoExtension;
use bennu_mybatis::prelude::MyBatisExtension;
use bennu_project::prelude::normalize_newlines;
use bennu_proto::prelude::{CapabilitySet, CompletionItem, Diagnostic};
use bennu_fulcrum_i18n::prelude::FulcrumI18nExtension;
use bennu_i18n::prelude::MessagesExtension;
use bennu_jpa::prelude::JpaExtension;
use bennu_jsp::prelude::JspExtension;
use bennu_spring::prelude::SpringExtension;
use bennu_maven::prelude::MavenExtension;
use bennu_jackson::prelude::JacksonExtension;
use bennu_jakarta::prelude::ValidationExtension;
use bennu_scheduling::prelude::SchedulingExtension;
use bennu_toolconf::prelude::ToolConfExtension;
use bennu_xml::prelude::XmlExtension;
use serde::{Deserialize, Serialize};

use crate::index_service::resolve_index_encoding;

// Emmet for queries in Java: an abbreviation's expansion and completions at the caret.
mod jpa_abbrev;
// The Projection modal's three verbs: what is near, what a query holds, what would be written.
mod jpa_projection;
// Generate repository: its defaults, a derived method's signature, and the file through the template.
pub(crate) mod jpa_repository;

/// Directories never worth walking for framework config.
const SKIP_DIRS: &[&str] = &["target", "node_modules", ".git", ".idea", ".arbor"];

/// Cap on the files handed to an extension, per kind. A pathological tree (a checked-in
/// `node_modules`, a generated-sources explosion) must not turn one lazy build into a
/// minutes-long stall; the cap is far above any real project's Spring surface.
const MAX_FILES: usize = 20_000;

/// One project's active extensions, plus the direct handles to the two named ones.
///
/// The handles exist for the calls the generic trait has no verb for and should not grow one:
/// Spring's "resolve against this property file" is a setting, and JPA's generators produce
/// Java source. Neither is a question about a caret, which is what the trait models.
struct Slot {
    registry: ExtensionRegistry,
    /// What the registry was built from — kept so a later read of the build can tell whether the
    /// answer moved (see [`FrameworkService::reevaluate_capabilities`]).
    caps: CapabilitySet,
    spring: Option<Arc<SpringExtension>>,
    jpa: Option<Arc<JpaExtension>>,
    jsp: Option<Arc<JspExtension>>,
    fulcrum: Option<Arc<FulcrumI18nExtension>>,
    /// Kept for the DTO Lab, which has to interpolate messages with the bundles this found.
    jakarta: Option<Arc<ValidationExtension>>,
}

/// Process-wide extension host, one slot per project root.
pub struct FrameworkService {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    /// One build lock per root, so a cold slot is built ONCE. See [`FrameworkService::slot`].
    building: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// Every project root the shell has opened, normalised — see [`register_root`].
    roots: Mutex<Vec<String>>,
    /// Per-root coalescing state for [`FrameworkService::schedule_refresh`]: how many refreshes
    /// have been asked for, and whether a worker already owns the rebuild.
    refresh: Mutex<HashMap<String, Arc<RefreshState>>>,
}

/// The coalescing state of one root's background model refresh.
#[derive(Default)]
struct RefreshState {
    requested: std::sync::atomic::AtomicU64,
    running: std::sync::atomic::AtomicBool,
}

/// How long a refresh waits before running, absorbing the rest of a burst of saves.
///
/// A framework model is built from a walk of the whole project, so this is not a per-save cost that
/// can be paid eagerly. Long enough that applying a rename across four hundred files rebuilds once;
/// short enough that saving a file and looking at the yaml shows the new answer.
const FRAMEWORK_REFRESH_COALESCE_MS: u64 = 1500;

/// Whether writing `file` can change what a framework model says.
///
/// The model is built from Java sources, bean/config XML, and the resource files a placeholder
/// resolves against. A `.md` or a `.png` cannot move any of it, and rebuilding for one would be a
/// whole-project scan bought with nothing.
fn affects_framework_model(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [".java", ".xml", ".yml", ".yaml", ".properties", ".jsp", ".ron", ".rs"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

impl FrameworkService {
    pub fn global() -> &'static FrameworkService {
        static INSTANCE: OnceLock<FrameworkService> = OnceLock::new();
        INSTANCE.get_or_init(|| FrameworkService {
            slots: Mutex::new(HashMap::new()),
            building: Mutex::new(HashMap::new()),
            roots: Mutex::new(Vec::new()),
            refresh: Mutex::new(HashMap::new()),
        })
    }

    /// The slot for `root`, building it if this is the first ask. `None` when the root
    /// isn't a directory we can read.
    ///
    /// **Single-flight.** Every request gets its own thread, and the editor asks four
    /// questions per keystroke — highlights, gutter, actions, diagnostics — all of which land
    /// here. With a cold slot each of them used to start its own build of the same model:
    /// four full walks-and-parses of the project, concurrently, none of them reusing the
    /// others' work, and every one of them repeated on the next keystroke because none had
    /// finished to populate the map yet. That is a backend that stops answering for minutes
    /// on a project that would take seconds to read once.
    ///
    /// So the first caller for a root takes that root's build lock and builds; the rest block
    /// on it and then find the finished slot in the map. Still built outside the `slots`
    /// mutex — holding that across a parse would serialise every OTHER project's queries too.
    fn slot(&self, root: &str) -> Option<Arc<Slot>> {
        // A framework question is a use of the project: it keeps it from being released as idle.
        crate::project_close::touch(root);
        let key = norm(root);
        if let Some(s) = self.cached(&key) {
            return Some(s);
        }

        let gate = {
            let mut map = self.building.lock().unwrap_or_else(|p| p.into_inner());
            Arc::clone(map.entry(key.clone()).or_default())
        };
        let _building = gate.lock().unwrap_or_else(|p| p.into_inner());
        // Re-check under the gate: whoever held it before us has just filled the map, and
        // rebuilding on top of their work is the very thing the gate is for.
        if let Some(s) = self.cached(&key) {
            return Some(s);
        }

        let slot = Arc::new(Self::build(&key)?);
        if let Ok(mut map) = self.slots.lock() {
            map.insert(key, Arc::clone(&slot));
        }
        Some(slot)
    }

    /// The already-built slot for a normalized key, if any.
    fn cached(&self, key: &str) -> Option<Arc<Slot>> {
        let map = self.slots.lock().ok()?;
        map.get(key).map(Arc::clone)
    }

    /// Release `root`'s extension models — the project was closed.
    ///
    /// A slot holds the Spring, JPA, JSP, i18n and validation models built from a walk of the whole
    /// project, and nothing used to remove one. The root also leaves the registered set, so a file
    /// under it stops resolving to a project that is no longer open.
    pub fn forget(&self, root: &str) {
        let key = norm(root);
        let slot = self.slots.lock().unwrap_or_else(|p| p.into_inner()).remove(&key);
        self.building.lock().unwrap_or_else(|p| p.into_inner()).remove(&key);
        self.refresh.lock().unwrap_or_else(|p| p.into_inner()).remove(&key);
        self.roots.lock().unwrap_or_else(|p| p.into_inner()).retain(|r| *r != key);
        spring_class_names().lock().unwrap_or_else(|p| p.into_inner()).remove(&key);
        // Outside every lock, for the same reason as the index service's: it can be the last `Arc`.
        drop(slot);
    }

    /// What each project's framework models hold, per extension — the memory breakdown's lines.
    ///
    /// A line with nothing in it is left out: every project carries the always-on extensions (XML,
    /// Maven, tool config), and a Rust project listing them all at zero would bury the lines that
    /// have something to say.
    pub fn memory_items(&self) -> Vec<arbor_be::prelude::MemoryItem> {
        use arbor_be::prelude::MemoryItem;
        // Snapshot the slots, then size them outside the map's lock: an extension's own locks are
        // taken while sizing, and the map must not wait behind them.
        let slots: Vec<(String, Arc<Slot>)> = self
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|(root, slot)| (root.clone(), Arc::clone(slot)))
            .collect();
        let mut items = Vec::new();
        for (root, slot) in slots {
            for (name, m) in slot.registry.memory() {
                if m.count == 0 && m.bytes.unwrap_or(0) == 0 {
                    continue;
                }
                let label = format!("{name} — {}", m.label);
                items.push(match m.bytes {
                    Some(bytes) if m.exact => MemoryItem::exact(&root, label, m.count, bytes),
                    Some(bytes) => MemoryItem::estimate(&root, label, m.count, bytes),
                    None => MemoryItem::counted(&root, label, m.count),
                });
            }
        }
        items
    }

    /// The slot for the project owning `file`, via the index service's root map.
    /// The project root that owns `file`: the **longest** registered root that is a prefix of it.
    ///
    /// Longest, because a multi-module reactor registers the parent and a nested module may be
    /// registered too, and the answer wanted is the innermost one.
    pub fn root_for_file(&self, file: &str) -> Option<String> {
        let path = Path::new(file);
        let roots = self.roots.lock().unwrap_or_else(|p| p.into_inner());
        roots
            .iter()
            // Component-wise, not textual: `/p/foo` must not be read as owning `/p/foobar`.
            .filter(|root| path.starts_with(Path::new(root)))
            .max_by_key(|root| root.len())
            .cloned()
    }

    fn slot_for_file(&self, file: &str) -> Option<Arc<Slot>> {
        let root = match self.root_for_file(file) {
            Some(root) => root,
            None => self.vantage_root(file)?,
        };
        self.slot(&root)
    }

    /// The project whose extensions answer for a file **no project owns**.
    ///
    /// There is exactly one file you reach that way on purpose: a pom in the local repository,
    /// arrived at by following a dependency out of your own. Until now it fell off the end of
    /// [`Self::root_for_file`] and every framework question about it answered nothing — so the
    /// jump landed you in a buffer where the coordinates were grey text, nothing hovered, and the
    /// dependency *it* declares could not be followed any further. One step in, and the tooling
    /// stopped.
    ///
    /// The honest vantage point is the project you came from: it is the one whose local
    /// repository, whose reactor and whose settings decide what those coordinates mean. So the
    /// answer is the project on screen, and the rule is narrow on purpose — a pom, and nothing
    /// else. A `.java` from a jar has its own path (`library_nav`), and a stray file outside every
    /// project is not a thing to guess a project for.
    fn vantage_root(&self, file: &str) -> Option<String> {
        vantage_of(file, crate::project::active_root())
    }

    /// Drop and rebuild `root`'s slot — the escape hatch behind `bennu_spring_refresh`.
    /// The user's pinned property file survives, because [`Self::build`] re-reads it from
    /// the config rather than from the slot being replaced.
    pub fn refresh(&self, root: &str) -> bool {
        let key = norm(root);
        let Some(slot) = Self::build(&key) else { return false };
        if let Ok(mut map) = self.slots.lock() {
            map.insert(key, Arc::new(slot));
        }
        true
    }

    /// The message bundles Bean Validation is redirected to in `root` — see
    /// [`ValidationExtension::redirected_bundles`]. Empty when the project has no Bean Validation, or
    /// reads only the specification's `ValidationMessages`.
    pub fn validation_bundles(&self, root: &str) -> Vec<String> {
        self.slot(root)
            .and_then(|slot| slot.jakarta.clone())
            .map(|ext| ext.redirected_bundles())
            .unwrap_or_default()
    }

    /// Every `@ConfigurationProperties` binding in `root`, each with its full key — what a
    /// configuration-properties template is rendered from. Empty without Spring.
    pub fn config_bindings(&self, root: &str) -> Vec<bennu_spring::prelude::ConfigBinding> {
        self.slot(root)
            .and_then(|slot| slot.spring.clone())
            .map(|ext| ext.model().config_bindings.clone())
            .unwrap_or_default()
    }

    /// Re-read `root`'s capabilities, and rebuild its slot when they changed.
    ///
    /// Called when the dependency tree lands. Detection reads that tree as well as the poms, and a
    /// slot built before the resolve — most are, since the resolve shells out to Maven — may have
    /// declined an extension whose evidence was three levels down in it. Nothing ever asked again:
    /// Bean Validation stayed off on a project that validates every form, until it was reopened.
    ///
    /// Only a slot that exists is re-read (one nobody has asked a framework question of reads the
    /// tree when it is first built), and only a changed answer pays for the rebuild, which is a
    /// whole-project scan. The evidence hits are left out of the comparison: a new reason for a
    /// capability that was already on changes nothing that runs.
    pub fn reevaluate_capabilities(&self, root: &str) {
        let key = norm(root);
        let Some(slot) = self.cached(&key) else { return };
        let fresh = crate::capabilities::project_capabilities(Path::new(&key));
        let flags = |c: &CapabilitySet| CapabilitySet { hits: Vec::new(), ..c.clone() };
        if flags(&fresh) != flags(&slot.caps) {
            self.refresh(&key);
        }
    }

    /// Rebuild the model for the project owning `file`, in the background and coalesced.
    ///
    /// The model was built ONCE, on the first question asked of it, and nothing ever invalidated
    /// it. So the count of who reads a configuration key, and the jump from a `@Value` to the yaml
    /// line it names, went on answering from the project as it was when it was opened: renaming a
    /// key left the old name still counted and the new one reading as unused, and no amount of
    /// editing changed that — only `bennu_spring_refresh`, or reopening the project.
    ///
    /// Coalesced onto one worker per root, and deliberately triggered by a WRITE rather than a
    /// keystroke: the scan reads the tree from disk, so an unsaved buffer would change nothing it
    /// could see. Same shape as the config-graph rebuild in `index_service`, for the same reason.
    pub fn schedule_refresh(&self, file: &str) {
        if !affects_framework_model(file) {
            return;
        }
        let Some(root) = self.root_for_file(file) else { return };
        // Nothing has ever asked this project a framework question → no model to keep fresh, and
        // building one now would be a whole-project scan nobody wanted.
        if self.cached(&norm(&root)).is_none() {
            return;
        }
        let state = {
            let mut map = self.refresh.lock().unwrap_or_else(|p| p.into_inner());
            Arc::clone(map.entry(norm(&root)).or_default())
        };
        state.requested.fetch_add(1, Ordering::SeqCst);
        if state.running.swap(true, Ordering::SeqCst) {
            return; // a worker owns it and will observe the newer `requested`
        }
        std::thread::spawn(move || {
            let svc = FrameworkService::global();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(
                    FRAMEWORK_REFRESH_COALESCE_MS,
                ));
                let target = state.requested.load(Ordering::SeqCst);
                svc.refresh(&root);
                // Saves that landed DURING the (slow) rebuild advanced `requested` past `target`
                // → go round again; otherwise try to retire the worker.
                if state.requested.load(Ordering::SeqCst) != target {
                    continue;
                }
                state.running.store(false, Ordering::SeqCst);
                // Close the lost-wakeup race: a save between the check above and this store bumps
                // `requested`, sees `running == true`, and returns trusting us.
                if state.requested.load(Ordering::SeqCst) == target
                    || state.running.swap(true, Ordering::SeqCst)
                {
                    break;
                }
            }
        });
    }

    /// Scan `root` and build its registry.
    fn build(root: &str) -> Option<Slot> {
        let path = Path::new(root);
        if !path.is_dir() {
            return None;
        }
        let caps = crate::capabilities::project_capabilities(path);

        let spring = Arc::new(SpringExtension::new());
        // The class-name lookup the project open registered — see `set_spring_class_names`.
        if let Some(source) = spring_class_names().lock().unwrap_or_else(|p| p.into_inner()).get(&norm(root)) {
            spring.set_class_names(Arc::clone(source));
        }
        // The pinned property file is a persisted setting, so it is applied BEFORE the
        // scan — the model is then built resolving against the file the user chose,
        // and a restart doesn't need the frontend to replay the choice.
        if let Some(f) = bennu_core::config::load().spring_property_files.get(root).cloned() {
            spring.set_active_property_file(Some(f));
        }
        let jpa = Arc::new(JpaExtension::new());
        let jsp = Arc::new(JspExtension::new());
        let fulcrum = Arc::new(FulcrumI18nExtension::new());
        let bevy = Arc::new(BevyExtension::new());
        let jakarta = Arc::new(ValidationExtension::new());
        // The whole registration surface. A further framework is one more entry here — and the
        // XML, JSP and message-bundle ones arriving as exactly that entry is the claim the seam
        // was built on, now made four times.
        let registry = ExtensionRegistry::new(
            vec![
                Arc::clone(&spring) as Arc<dyn FrameworkExtension>,
                Arc::clone(&jpa) as Arc<dyn FrameworkExtension>,
                Arc::new(XmlExtension::new()) as Arc<dyn FrameworkExtension>,
                // Beside the XML one, and answering the other half of a pom: the grammar says
                // which elements are legal, this says whether `org.acme:widget:1.4` exists on
                // this machine — which no schema can know.
                Arc::new(MavenExtension::new()) as Arc<dyn FrameworkExtension>,
                // And the other config files a JVM build reads, which look like every other
                // `.properties` in the tree and are not: `lombok.config` and
                // `junit-platform.properties` have a published vocabulary, and a version that
                // decides which half of it exists.
                Arc::new(ToolConfExtension::new()) as Arc<dyn FrameworkExtension>,
                // Bean Validation, which is a framework in its own right for one reason: a
                // constraint's message is resolved against a bundle the VALIDATOR chooses, not
                // the one the rest of the application reads — and the choice is regularly a
                // string literal inside a `@Bean`.
                Arc::clone(&jakarta) as Arc<dyn FrameworkExtension>,
                // What the application does on its own, at times nobody is watching — and the two
                // ways a job silently never runs.
                Arc::new(SchedulingExtension::new()) as Arc<dyn FrameworkExtension>,
                // What a DTO actually puts in its JSON. The failure mode here is absence, and the
                // first person to see it is on the other side of an HTTP call.
                Arc::new(JacksonExtension::new()) as Arc<dyn FrameworkExtension>,
                // A mapper's contract is property paths written as strings, which the compiler
                // checks only when the annotation processor runs.
                Arc::new(MapStructExtension::new()) as Arc<dyn FrameworkExtension>,
                // The two test libraries whose misuse compiles and fails at run time — or, for an
                // assertion that asserts nothing, never fails at all.
                Arc::new(MockitoExtension::new()) as Arc<dyn FrameworkExtension>,
                Arc::new(AssertJExtension::new()) as Arc<dyn FrameworkExtension>,
                // A mapper's SQL is one flat run of text to the XML grammar; this is what makes the
                // statement, its bindings and its dynamic tags read as what they are.
                Arc::new(MyBatisExtension::new()) as Arc<dyn FrameworkExtension>,
                // The container that wires CDI and EJB beans, and the servlets it deploys.
                Arc::new(JakartaEeExtension::new()) as Arc<dyn FrameworkExtension>,
                // JAX-RS resources, answering the bare `endpoints` catalog beside Spring and Struts.
                Arc::new(JaxRsExtension::new()) as Arc<dyn FrameworkExtension>,
                Arc::clone(&jsp) as Arc<dyn FrameworkExtension>,
                Arc::new(MessagesExtension::new()) as Arc<dyn FrameworkExtension>,
                // The fifth framework, and the first that is not Java's: a Cargo root with an
                // `i18n/` tree gets a registry where every Java extension declined.
                Arc::clone(&fulcrum) as Arc<dyn FrameworkExtension>,
                // The sixth, and the second whose evidence is a Cargo manifest rather than a pom:
                // the ECS declarations of a Bevy project and the systems that touch them.
                Arc::clone(&bevy) as Arc<dyn FrameworkExtension>,
            ],
            &caps,
        );
        // Nothing applies → no walk, no parse, no model.
        if registry.is_empty() {
            return Some(Slot { registry, caps, spring: None, jpa: None, jsp: None, fulcrum: None, jakarta: None });
        }

        // Reading the Java tree is by far the most expensive part of a scan, and the XML
        // extension has no use for it. Since that one applies to every project, skipping the
        // read when it is the *only* active extension is what keeps a plain Maven project from
        // paying a Spring-sized scan to get `pom.xml` completion.
        let wants_java =
            registry.ids().iter().any(|id| !matches!(*id, "xml" | "maven" | "toolconf" | "jsp" | "fulcrum.i18n" | "bevy" | "mybatis"));
        let java: Vec<ScannedFile> = if wants_java {
            let encoding = crate::index_service::encoding_plan(root);
            bennu_intel::prelude::read_java_sources(path, &encoding)
                .sources
                .into_iter()
                .take(MAX_FILES)
                // Normalized to LF for the same reason the config files are: every byte offset
                // this extension records for a Java file (a bound field's name, a `@Value` key)
                // is handed to the editor, whose buffer was normalized on read. Leave the `\r`s
                // in and a jump from a yaml usage lands one line late per preceding line — fine
                // at the top of a file, thirty lines off at the bottom of a real one.
                .map(|(path, text)| ScannedFile { path, text: normalize_newlines(&text) })
                .collect()
        } else {
            Vec::new()
        };
        // The `.rs` / `.ron` trees are only walked when something asked for them: on a Maven
        // project nothing does, and reading a checked-in vendor directory to find nothing is a
        // project scan spent on a feature that is off.
        let wants_sources =
            registry.ids().iter().any(|id| matches!(*id, "fulcrum.i18n" | "bevy"));
        let walked = collect_config_files(path, wants_sources);
        let descriptors = collect_descriptors(path);
        // Schemas only for a project with XML to describe. The collection reads the whole shared
        // schema cache — every grammar fetched or extracted for any project, 13 MB on a machine that
        // has opened a few Spring ones — and each project's catalogue holds its own copy of it, so a
        // Cargo project with no `.xml` anywhere was carrying all of it for nothing.
        let schemas = if walked.xml.is_empty() { Vec::new() } else { collect_schemas(path) };
        // Only walked when something asked for it: on a project with no tag libraries the JSP
        // extension is not in the registry, and opening every dependency jar to find nothing
        // would be a project scan spent on a feature that is off.
        let taglibs = match registry.ids().contains(&"jsp") {
            true => collect_taglibs(path),
            false => Vec::new(),
        };

        registry.reindex(&ProjectScan {
            root: path,
            java: &java,
            xml: &walked.xml,
            resources: &walked.resources,
            pages: &walked.pages,
            schemas: &schemas,
            descriptors: &descriptors,
            taglibs: &taglibs,
            rust: &walked.rust,
            ron: &walked.ron,
            shaders: &walked.shaders,
        });
        // Each extension keeps only what its own `applies` admitted it to; a handle to one the
        // registry dropped would be a model nobody ever fills.
        let active = registry.ids();
        Some(Slot {
            spring: active.contains(&"spring").then_some(spring),
            jpa: active.contains(&"jpa").then_some(jpa),
            jsp: active.contains(&"jsp").then_some(jsp),
            fulcrum: active.contains(&"fulcrum.i18n").then_some(fulcrum),
            jakarta: active.contains(&"jakarta.validation").then_some(jakarta),
            registry,
            caps,
        })
    }

    /// Apply the user's pinned property file to `root` (and remember it for rebuilds).
    fn pin_property_file(&self, root: &str, file: Option<String>) -> bool {
        match self.slot(root).and_then(|s| s.spring.clone()) {
            Some(ext) => {
                ext.set_active_property_file(file);
                true
            }
            None => false,
        }
    }
}

/// The buckets one walk of the project tree fills.
#[derive(Default)]
struct WalkedFiles {
    xml: Vec<ScannedFile>,
    resources: Vec<ScannedFile>,
    pages: Vec<ScannedFile>,
    /// Only filled when an extension asked for them — see [`collect_config_files`].
    rust: Vec<ScannedFile>,
    ron: Vec<ScannedFile>,
    /// `.wgsl` shaders. Walked with the Rust sources and for the same reason: they are the
    /// other half of a Bevy material, and nothing in a `.rs` says whether the two agree.
    shaders: Vec<ScannedFile>,
}

/// Whether a file name is a server-rendered page — the JSP family, including the `.tag` files
/// that are pages written as tags.
fn is_page_file(lower: &str) -> bool {
    [".jsp", ".jspf", ".jspx", ".tag", ".tagx"].iter().any(|e| lower.ends_with(e))
}

/// Whether a file name is a keyed resource: a `.properties` bundle or a YAML document.
///
/// Deliberately by extension alone. Naming the file is what tells you what it is FOR — Spring
/// configuration, a message bundle, a validator's messages — and that is each extension's
/// question, not the walk's.
fn is_resource_file(lower: &str) -> bool {
    // `.toml` is in the list because a fulcrum message bundle is one. It also sweeps up every
    // `Cargo.toml` in a workspace, which costs a read and nothing else: what a keyed resource is
    // FOR is each extension's question, and the i18n catalogue ignores anything outside an `i18n/`
    // directory.
    [".properties", ".yml", ".yaml", ".toml"].iter().any(|e| lower.ends_with(e))
}

/// Whether a file is a fulcrum i18n **document**: a `.md` somewhere under an `i18n` directory.
///
/// The wiki texts live there since the engine moved them into the i18n tree, and the catalogue needs
/// them to declare `wiki:<key>`. Only under `i18n/`: reading every README of a workspace to throw it
/// away would be a scan spent on nothing.
fn is_i18n_document(path: &Path, lower: &str) -> bool {
    lower.ends_with(".md")
        && path.components().any(|c| c.as_os_str() == "i18n")
}

/// Walk the project for the file kinds an extension is handed: XML (any of them — the extension
/// decides which are its own), property resources, and pages.
fn collect_config_files(root: &Path, wants_sources: bool) -> WalkedFiles {
    let mut out = WalkedFiles::default();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(p);
                }
                continue;
            }
            let lower = name.to_ascii_lowercase();
            // EVERY `.properties` / `.yml`, not only the `application*` ones Spring reads: which
            // of them are configuration is Spring's rule, and it applies it itself. A
            // `messages_it.properties` is a resource too, and the extension that wants it should
            // not have to ask the host to widen a filter written for somebody else.
            let bucket = if lower.ends_with(".xml") {
                &mut out.xml
            } else if is_resource_file(&lower) || is_i18n_document(&p, &lower) {
                &mut out.resources
            } else if is_page_file(&lower) {
                &mut out.pages
            } else if wants_sources && lower.ends_with(".rs") {
                &mut out.rust
            } else if wants_sources && lower.ends_with(".ron") {
                &mut out.ron
            } else if wants_sources && lower.ends_with(".wgsl") {
                &mut out.shaders
            } else {
                continue;
            };
            if bucket.len() >= MAX_FILES {
                continue;
            }
            // Config files are read as UTF-8 (with a lossy fallback): XML declares its own
            // encoding and Spring reads `.properties` as ISO-8859-1 historically, but a
            // mis-decoded byte in a value is far less costly here than dropping the file.
            //
            // Line endings are normalized to LF — NOT cosmetic. Every byte offset this
            // extension produces (a property key's span, a `<bean>` element's position) is
            // handed to the editor, whose buffer went through the same normalization on
            // read. Leave the `\r`s in and a go-to lands one byte late per preceding line:
            // fine at the top of a file, a line off by line thirty.
            if let Ok(bytes) = std::fs::read(&p) {
                let text = normalize_newlines(&String::from_utf8_lossy(&bytes));
                bucket.push(ScannedFile { path: p, text });
            }
        }
    }
    out
}

/// The framework descriptor files for `root`: the ones its **dependencies** ship inside their
/// jars, plus the ones the project writes for itself.
///
/// This is where a Spring project's real property vocabulary comes from — every starter on the
/// classpath packages a description of the keys it accepts, so the union of the jars is exactly
/// the set of properties this project can legally set, at the versions it actually depends on.
///
/// Two deliberate restraints:
///
/// - **Maven is never run from here.** Only the jar list the index service has already resolved
///   is read ([`cached_dep_jars`]). A property hover must not be able to trigger a multi-second
///   dependency resolve; when the list is not there yet the extension falls back to what it
///   knows on its own, and the next refresh picks the jars up.
/// - **The result is cached against the jar list.** Opening a few hundred archives is cheap but
///   not free, and a refresh (which the frontend fires after every index build) would otherwise
///   redo it every time. Keying on the jar list means a changed dependency set gets a fresh
///   read, and nothing else does.
///
/// [`cached_dep_jars`]: crate::dep_classpath::cached_dep_jars
fn collect_descriptors(root: &Path) -> Vec<ScannedFile> {
    use bennu_spring::prelude::{ADDITIONAL_METADATA_ENTRY, METADATA_ENTRY};

    let jars = crate::dep_classpath::cached_dep_jars(root);
    let mut out = descriptor_cache(&jars);

    // The project's own generated / hand-written metadata, which describes the keys of its own
    // `@ConfigurationProperties`. Present only when the annotation processor is on the build,
    // and worth having when it is: those are the keys nothing else can document.
    for rel in [
        format!("target/classes/{METADATA_ENTRY}"),
        format!("src/main/resources/{ADDITIONAL_METADATA_ENTRY}"),
    ] {
        let path = root.join(&rel);
        if let Ok(text) = std::fs::read_to_string(&path) {
            out.push(ScannedFile { path, text });
        }
    }
    out
}

/// Entry names that are a grammar. Nothing else opens jars looking for these, so the test is
/// here rather than in the reader.
fn is_schema_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".dtd") || lower.ends_with(".xsd")
}

/// Cap on the grammars (schemas, tag libraries) taken from any one jar. A framework ships a
/// handful (one per version it has published); a jar with hundreds is a generated artifact, and
/// reading all of them would cost a project scan for nothing.
const MAX_GRAMMARS_PER_JAR: usize = 32;

/// The `.xsd` / `.dtd` files this project can resolve a document against.
///
/// Two sources, and the second is the one that makes the feature work at all:
///
/// - **the project's own**, wherever they sit in the tree — a vendored schema, a hand-written
///   one beside the file that uses it;
/// - **the ones inside the dependency jars.** A document names its schema by URL, and fetching
///   it is out of the question; but frameworks ship their own grammar in their own artifact
///   (`struts2-core.jar` carries `struts-2.5.dtd`, `spring-beans.jar` carries every
///   `spring-beans.xsd` ever published), so the file the URL names is usually already on the
///   machine. Matching it by name is [`bennu_xml`]'s job; finding it is this one.
///
/// Same two restraints as [`collect_descriptors`]: Maven is never run from here, and the
/// jar-sourced half is cached against the jar list.
fn collect_schemas(root: &Path) -> Vec<ScannedFile> {
    let mut out = schema_cache(&crate::dep_classpath::cached_dep_jars(root));

    // Everything already in the cache: the jar entries extracted earlier, and anything
    // downloaded by [`bennu_xml_fetch_schema`]. The second is the point — once a schema nobody
    // ships has been fetched, the document that named it stops being answered by a fallback and
    // starts being answered by the real thing.
    let mut stack = vec![arbor_core::prelude::bennu_data_dir().join("schemas"), root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(p);
                }
                continue;
            }
            if !is_schema_entry(&name) || out.len() >= MAX_FILES {
                continue;
            }
            // The jar-extracted half is already in `out` under the same path; reading it twice
            // would give the catalog two entries with the same name and the same content.
            if out.iter().any(|f| f.path == p) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p) {
                // Lossy and newline-normalized, like every other file handed across the seam:
                // the offsets a go-to reports are into this text.
                let text = normalize_newlines(&String::from_utf8_lossy(&bytes));
                out.push(ScannedFile { path: p, text });
            }
        }
    }
    out
}

/// The jar-sourced schemas for a jar list, read once per distinct list.
fn schema_cache(jars: &[PathBuf]) -> Vec<ScannedFile> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Arc<Vec<ScannedFile>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    let key = jar_set_key(jars);
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(&key) {
            return hit.as_ref().clone();
        }
    }
    let read: Vec<ScannedFile> = bennu_classpath::prelude::read_jar_entries_matching(
        jars,
        |name| is_schema_entry(name),
        MAX_GRAMMARS_PER_JAR,
    )
    .into_iter()
    .map(|r| {
        // A schema shipped by a framework of that era is as likely to be Latin-1 as UTF-8 —
        // decoded by the one rule that reads every jar entry (`jar_entry_text`), so a `<xs:documentation>`
        // with an accent in it is not a row of replacement characters when someone opens it.
        let text = normalize_newlines(&crate::dep_classpath::jar_entry_text(&r.bytes));
        // Unlike the Spring descriptors, a schema is something the user will want to *open*:
        // ctrl+clicking the URL a document names it by is the first thing anyone tries. So it is
        // materialised into the cache and identified by that real path, rather than by the
        // `<jar>!/<entry>` display form which nothing can open. Falls back to the display form
        // when the cache is not writable — a go-to that does nothing is better than a crash.
        let path =
            cache_jar_entry("schemas", &r.jar, &r.entry, &text).unwrap_or_else(|| PathBuf::from(&r.id));
        ScannedFile { path, text }
    })
    .collect();

    let shared = Arc::new(read);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&shared));
    }
    shared.as_ref().clone()
}

/// A jar entry that is a tag-library descriptor. The spec puts them under `META-INF`, and
/// nothing else in a jar is a `.tld`, so the extension is the whole test.
fn is_taglib_entry(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".tld")
}

/// The `.tld` files this project can resolve a `<%@ taglib %>` against.
///
/// Same two sources and the same restraints as [`collect_schemas`], for the same reason: the
/// library a page declares by `uri="/struts-tags"` is not in the project at all, it is inside
/// `struts2-core.jar`, and that is where 90% of the tags in a legacy page come from.
///
/// Jar-sourced ones are **materialised into the cache** and identified by that real path,
/// because Ctrl+click on a `uri` is the whole point and `<jar>!/<entry>` opens nothing.
fn collect_taglibs(root: &Path) -> Vec<ScannedFile> {
    let mut out = taglib_cache(&crate::dep_classpath::cached_dep_jars(root));

    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(p);
                }
                continue;
            }
            if !is_taglib_entry(&name) || out.len() >= MAX_FILES {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p) {
                let text = normalize_newlines(&String::from_utf8_lossy(&bytes));
                out.push(ScannedFile { path: p, text });
            }
        }
    }
    out
}

/// The jar-sourced tag libraries for a jar list, read once per distinct list.
fn taglib_cache(jars: &[PathBuf]) -> Vec<ScannedFile> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Arc<Vec<ScannedFile>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    let key = jar_set_key(jars);
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(&key) {
            return hit.as_ref().clone();
        }
    }
    let read: Vec<ScannedFile> = bennu_classpath::prelude::read_jar_entries_matching(
        jars,
        |name| is_taglib_entry(name),
        MAX_GRAMMARS_PER_JAR,
    )
    .into_iter()
    .map(|r| {
        // A TLD of that era is as likely to be Latin-1 as UTF-8, and its `<description>`s are
        // what the hover shows — decoded by the one rule that reads every jar entry.
        let text = normalize_newlines(&crate::dep_classpath::jar_entry_text(&r.bytes));
        let path =
            cache_jar_entry("taglibs", &r.jar, &r.entry, &text).unwrap_or_else(|| PathBuf::from(&r.id));
        ScannedFile { path, text }
    })
    .collect();

    let shared = Arc::new(read);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&shared));
    }
    shared.as_ref().clone()
}

/// The jar-sourced descriptors for a jar list, read once per distinct list.
fn descriptor_cache(jars: &[PathBuf]) -> Vec<ScannedFile> {
    use bennu_spring::prelude::{ADDITIONAL_METADATA_ENTRY, METADATA_ENTRY};

    static CACHE: OnceLock<Mutex<HashMap<u64, Arc<Vec<ScannedFile>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    let key = jar_set_key(jars);
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(&key) {
            return hit.as_ref().clone();
        }
    }
    let read: Vec<ScannedFile> = bennu_classpath::prelude::read_jar_entries(
        jars,
        &[METADATA_ENTRY, ADDITIONAL_METADATA_ENTRY],
    )
    .into_iter()
    // `id` is `<jar>!/<entry>` — a display identity, not a path to open. The extension only
    // ever matches on it, and it is what a hover shows as the provenance of a key.
    // These two are JSON, which is UTF-8 by specification — but they go through the same decode as
    // everything else read out of a jar, because "the one that is different" is how a rule stops
    // being one.
    .map(|r| ScannedFile { path: PathBuf::from(r.id), text: crate::dep_classpath::jar_entry_text(&r.bytes) })
    .collect();

    let shared = Arc::new(read);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&shared));
    }
    shared.as_ref().clone()
}

// ── Fetching a schema nobody ships ───────────────────────────────────────────

#[derive(Deserialize)]
pub struct FetchSchemaArgs {
    /// The `http(s)` location a document named its schema by.
    pub url: String,
}

/// A schema is XML or a DTD; either way it is small. Anything past this is not the file we
/// asked for — most likely a captive portal or an error page — and writing it into the catalog
/// would give every document that names that URL a grammar made of HTML.
const MAX_SCHEMA_BYTES: usize = 4 * 1024 * 1024;

/// Download the schema a document names, cache it, and return where it landed.
///
/// The alternative was opening the URL in a browser, and this is better for a reason that has
/// nothing to do with convenience: **a downloaded schema joins the catalog.** A `pom.xml` whose
/// grammar is the built-in table stops being answered by a curated approximation and starts
/// being answered by the real Maven schema, with its own documentation and its own enumerations.
/// Reading the file was never the point; having it was.
///
/// Fetched **only when the user asks** — this is the far end of a ctrl+click, never something a
/// scan does on its own. Cached by URL, so asking twice costs nothing and works offline after.
#[arbor_rpc::handler]
async fn bennu_xml_fetch_schema(_ctx: &BennuState, args: FetchSchemaArgs) -> Result<String, String> {
    let url = args.url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("that is not a downloadable schema location".to_string());
    }
    let path = remote_schema_path(&url).ok_or("could not work out where to cache that")?;
    if path.is_file() {
        return Ok(norm(&path.to_string_lossy()));
    }

    let resp = arbor_core::prelude::client()
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("could not reach {url} — {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{url} answered {}", resp.status()));
    }
    let text = resp.text().await.map_err(|e| format!("could not read {url} — {e}"))?;
    if text.len() > MAX_SCHEMA_BYTES {
        return Err(format!("{url} returned {} bytes — that is not a schema", text.len()));
    }
    // A schema starts with markup. Anything else is a login page or an error document dressed
    // as a 200, and caching it would poison every document that names this URL.
    if !text.trim_start().starts_with('<') {
        return Err(format!("{url} did not return a schema"));
    }

    let parent = path.parent().ok_or("bad cache path")?;
    tokio::fs::create_dir_all(parent).await.map_err(|e| format!("create cache dir: {e}"))?;
    tokio::fs::write(&path, normalize_newlines(&text))
        .await
        .map_err(|e| format!("write cache: {e}"))?;
    Ok(norm(&path.to_string_lossy()))
}

/// Where a downloaded schema is cached: `<data dir>/schemas/remote/<host>/<url path>`.
///
/// The host is kept so two projects naming `schema.xsd` at different addresses do not collide,
/// and the file keeps its own name so the catalog's file-name match finds it without knowing it
/// was downloaded.
fn remote_schema_path(url: &str) -> Option<PathBuf> {
    let after_scheme = url.split_once("://")?.1;
    let (host, path) = after_scheme.split_once('/')?;
    let mut out = arbor_core::prelude::bennu_data_dir().join("schemas").join("remote");
    out.push(sanitize(host.split(':').next().unwrap_or(host)));
    // Query strings and fragments are not part of the file's identity for our purposes, and
    // they are exactly the characters a filesystem refuses.
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let mut any = false;
    for segment in path.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..") {
        any = true;
        out.push(sanitize(segment));
    }
    any.then_some(out)
}

/// Keep what a filesystem is happy with; everything else becomes `_`.
fn sanitize(segment: &str) -> String {
    segment
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect()
}

/// Write a jar-shipped grammar into the bennu cache and return where it landed.
///
/// `<data dir>/<kind>/<jar file name>/<entry path>` — the jar's name is kept in the path so two
/// artifacts shipping `struts-2.5.dtd` do not overwrite each other, and so the tab title a user
/// ends up looking at says which dependency it came from.
///
/// `kind` separates the two things extracted this way (`schemas`, `taglibs`) so a cache sweep can
/// speak about one of them.
///
/// Idempotent: a file inside a jar cannot change without the jar changing, so an existing file
/// of the same length is left alone rather than rewritten on every project scan.
fn cache_jar_entry(kind: &str, jar: &Path, entry: &str, text: &str) -> Option<PathBuf> {
    let jar_name = jar.file_name()?.to_str()?;
    let mut path = arbor_core::prelude::bennu_data_dir().join(kind).join(jar_name);
    for segment in entry.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..") {
        path.push(segment);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() as usize == text.len()) {
        return Some(path);
    }
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, text).ok()?;
    Some(path)
}

/// An order-independent key for a jar set (FNV-1a over the sorted paths).
fn jar_set_key(jars: &[PathBuf]) -> u64 {
    let mut names: Vec<String> = jars.iter().map(|j| j.to_string_lossy().into_owned()).collect();
    names.sort();
    let mut hash: u64 = 0xcbf29ce484222325;
    for n in names {
        for b in n.as_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}

fn norm(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_string()
}

/// A file query, in the shape every positional handler below takes.
#[derive(Deserialize)]
pub struct FileArgs {
    /// Absolute path to the file (used to find the owning project AND to route by kind).
    pub file: String,
    /// The live buffer. Absent → read from disk, so a panel can ask about a file that
    /// isn't open.
    #[serde(default)]
    pub source: Option<String>,
    /// Caret byte offset, for the positional queries. Ignored by the rest.
    #[serde(default)]
    pub offset: usize,
}

impl FileArgs {
    /// The buffer to answer against: the live text when the editor sent it, else the file.
    ///
    /// Normalized to LF on the disk path, like every other file this seam hands an extension. Every
    /// offset an extension reports is handed to the editor, whose buffer went through the same
    /// normalization on read — leave the `\r`s in and a squiggle drifts one byte per preceding
    /// line, which on a CRLF page reads as a warning a line or two below the thing it is about.
    fn text(&self) -> Option<String> {
        match &self.source {
            Some(s) => Some(s.clone()),
            None => Some(normalize_newlines(&String::from_utf8_lossy(
                &std::fs::read(&self.file).ok()?,
            ))),
        }
    }
}

/// Run `f` with the registry owning `args.file` and a context over its text.
fn with_file<T: Default>(
    args: &FileArgs,
    f: impl FnOnce(&ExtensionRegistry, &FileCtx<'_>) -> T,
) -> T {
    with_slot(args, FrameworkService::global().slot_for_file(&args.file), f)
}

/// [`with_file`] for what only **reads** a buffer — its colours and its hover cards — which a class
/// opened from a jar gets too.
///
/// A library view belongs to no project, so [`with_file`] answers nothing for it, and a repository
/// from a dependency showed its `@Query` as one flat string. Its vantage point is the project on
/// screen, whose frameworks are the ones that put the library on the classpath. Narrow on purpose:
/// diagnostics, gutter counts, completions and toolbar actions stay off a file that cannot be
/// edited and whose problems are not yours to fix.
fn with_file_to_read<T: Default>(
    args: &FileArgs,
    f: impl FnOnce(&ExtensionRegistry, &FileCtx<'_>) -> T,
) -> T {
    let service = FrameworkService::global();
    let slot = service.slot_for_file(&args.file).or_else(|| {
        crate::index_service::library_view_of(&args.file)?;
        service.slot(&crate::project::active_root()?)
    });
    with_slot(args, slot, f)
}

fn with_slot<T: Default>(
    args: &FileArgs,
    slot: Option<Arc<Slot>>,
    f: impl FnOnce(&ExtensionRegistry, &FileCtx<'_>) -> T,
) -> T {
    let Some(slot) = slot else {
        return T::default();
    };
    if slot.registry.is_empty() {
        return T::default();
    }
    let Some(text) = args.text() else { return T::default() };
    let path = PathBuf::from(&args.file);
    let ctx = FileCtx { path: &path, source: &text };
    f(&slot.registry, &ctx)
}

/// Remember that `root` is an open project, so every caret-based query in this module can find it.
///
/// ## Why this exists at all
///
/// The lookup used to ask the **Java symbol index** which project owned a file, and that index is
/// only ever populated for a Java project — `bennu_open_project` returns early on any other kind. So
/// on a Cargo root every one of these queries answered "no project owns this file" and therefore
/// "no framework applies", silently: the fulcrum i18n extension's hover, go-to, completion,
/// diagnostics and markup colouring were all dead on exactly the projects it was written for, while
/// the Labels panel worked because a catalog is asked for **by root** and never went through here.
///
/// The framework host is not the Java indexer and must not depend on its bookkeeping. Registered for
/// every project kind, and never removed: a tab from a project you have switched away from is still
/// open, and its file still has to resolve.
/// Give a project's Spring model the beans its **allowlisted dependencies** declare.
///
/// A no-op when Spring is not among the project's extensions, which is the ordinary case for a
/// project that has no Spring: the allowlist is a setting and nothing stops it being set.
pub fn set_spring_library_beans(root: &str, beans: Vec<bennu_spring::prelude::BeanDef>) {
    if let Some(ext) = FrameworkService::global().slot(root).and_then(|s| s.spring.clone()) {
        ext.set_library_beans(beans);
    }
}

/// Hand the Spring extension the project's classpath type names.
///
/// The seam exists because the two halves of the answer live on opposite sides of it: the
/// extension knows that `@ConditionalOnClass(name = "…")` holds a type name, and only the index
/// knows what type names there are. Installed once per root when its index comes up — and the
/// lookup is the same one "Import class" uses, so a class completes here exactly when it would
/// complete anywhere else.
pub fn set_spring_class_names(root: &str, source: std::sync::Arc<dyn bennu_spring::prelude::ClassNameSource>) {
    let key = norm(root);
    spring_class_names().lock().unwrap_or_else(|p| p.into_inner()).insert(key.clone(), Arc::clone(&source));
    // Only a model that already exists is handed it now. This used to go through `slot`, which
    // BUILDS the model — and it is called from every project open, so opening a workspace built the
    // whole framework model (a tree walk, every schema, the Bevy and fulcrum scans) of every member,
    // on screen or not. A model built later picks the source up in `build`.
    if let Some(ext) = FrameworkService::global().cached(&key).and_then(|s| s.spring.clone()) {
        ext.set_class_names(source);
    }
}

/// Each project's class-name source for the Spring extension, kept until its model is built.
fn spring_class_names(
) -> &'static Mutex<HashMap<String, Arc<dyn bennu_spring::prelude::ClassNameSource>>> {
    static SOURCES: OnceLock<Mutex<HashMap<String, Arc<dyn bennu_spring::prelude::ClassNameSource>>>> =
        OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The rule behind [`FrameworkService::vantage_root`], with the project on screen passed in.
///
/// Pure so it can be tested without moving the backend's idea of which project is open — a global
/// a test sets is a global every other test in the binary then races.
fn vantage_of(file: &str, active: Option<String>) -> Option<String> {
    let name = Path::new(file).file_name()?.to_string_lossy().to_string();
    if !bennu_maven::prelude::is_pom(&name) {
        return None;
    }
    active.map(|root| norm(&root))
}

pub fn register_root(root: &str) {
    let key = norm(root);
    if key.is_empty() {
        return;
    }
    let service = FrameworkService::global();
    let mut roots = service.roots.lock().unwrap_or_else(|p| p.into_inner());
    if !roots.iter().any(|r| *r == key) {
        roots.push(key);
    }
}

/// Build `root`'s extension slot now, on a thread of its own.
///
/// The slot — the Spring, JPA, JSP, i18n and validation models, read from a walk of the whole project — is built
/// by whoever asks first, and the first to ask is the first file validated: on a real project that was several
/// seconds (4.8 s to 13 s measured on a 1,000-file Maven project, depending on what else was running) added to
/// that one answer, after which every file answered in tens of milliseconds. Starting it when the project opens
/// moves the same work to where nobody is waiting; a validation that arrives while it runs queues on the build
/// gate (see `FrameworkService::slot`) and waits for what is already underway rather than starting its own.
pub fn warm_in_background(root: &str) {
    let root = root.to_string();
    let started = std::thread::Builder::new().name("framework-warm".into()).spawn(move || {
        let t = std::time::Instant::now();
        if FrameworkService::global().slot(&root).is_some() && std::env::var_os("BENNU_PROFILE").is_some() {
            eprintln!("bennu-profile framework slot warmed in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        }
    });
    if let Err(e) = started {
        eprintln!("bennu-be: framework warm-up thread did not start ({e}); the first question builds the slot");
    }
}

/// The fulcrum i18n extension owning `file`, when the project has one.
///
/// Same exception the `Slot` doc describes: the i18n editor panel asks a question in fulcrum's own
/// vocabulary — a parsed markup tree, a stylesheet, the same label in the other languages — which
/// the seam has no verb for and should not grow one for. `None` on any project that is not a fulcrum
/// one, so the handler answers "nothing here" without touching a file.
pub fn fulcrum_of_file(file: &str) -> Option<Arc<FulcrumI18nExtension>> {
    FrameworkService::global().slot_for_file(file)?.fulcrum.clone()
}

/// The tag-library catalog of the project `file` belongs to, when the JSP extension applies to
/// it and found libraries to resolve.
///
/// The model tab's one dependency on the project. Every other JSP answer travels the
/// `FrameworkExtension` seam because it is *about a caret*; a model of the whole page is not,
/// and inventing a trait method that only one framework could implement would be the wrong
/// generalisation of exactly one case.
pub fn taglib_catalog_for(file: &str) -> Option<Arc<bennu_jsp::prelude::TaglibCatalog>> {
    FrameworkService::global().slot_for_file(file)?.jsp.as_ref()?.resolved()
}

/// Framework-contributed diagnostics for a file. Called by the `intel` domain as part of
/// `bennu_diagnostics` (so squiggles arrive through the one pipe the editor already
/// listens to) and exposed here for a panel that wants them on their own.
pub fn diagnostics_for(file: &str, source: Option<&str>) -> Vec<Diagnostic> {
    let args = FileArgs { file: file.to_string(), source: source.map(str::to_string), offset: 0 };
    let mut out = with_file(&args, |r, ctx| r.diagnostics(ctx));
    out.extend(library_converter_diagnostics(&args));
    out
}

/// `@Convert(converter = X.class)` where `X` lives in a **library**: the JPA model only holds the
/// project's own converters, so it cannot judge this one. The classpath can — the converter's
/// `AttributeConverter<A, D>` is in its class file, with the arguments it inherits through a base
/// class already bound — so the comparison with the field's type is made here, with the model's own
/// rule ([`bennu_jpa::prelude::attribute_mismatch`]). Anything that does not resolve stays silent.
fn library_converter_diagnostics(args: &FileArgs) -> Vec<Diagnostic> {
    use bennu_java::prelude::{walk, Import, TypeRef};

    if !args.file.to_ascii_lowercase().ends_with(".java") {
        return Vec::new();
    }
    let Some(slot) = FrameworkService::global().slot_for_file(&args.file) else { return Vec::new() };
    let Some(jpa) = slot.jpa.as_ref() else { return Vec::new() };
    let Some(text) = args.text() else { return Vec::new() };
    // Cheap reject before any parse: most files carry no `@Convert`.
    if !text.contains("@Convert") {
        return Vec::new();
    }
    let Some(facts) = bennu_jpa::prelude::scan_java(&args.file, &text) else { return Vec::new() };
    let unit = bennu_jpa::prelude::JavaUnit { facts, text };
    let uses = bennu_jpa::prelude::external_convert_uses(&jpa.model(), &unit);
    if uses.is_empty() {
        return Vec::new();
    }
    let Some(resolver) = crate::index_service::IndexService::global().caret_resolver_for(&args.file) else {
        return Vec::new();
    };
    let imports: Vec<Import> = unit
        .facts
        .imports
        .iter()
        .map(|i| match i.strip_suffix(".*") {
            Some(package) => Import { span: None, path: package.to_string(), star: true, static_: false },
            None => Import { span: None, path: i.clone(), star: false, static_: false },
        })
        .collect();

    let mut out = Vec::new();
    for u in uses {
        let binary = if u.converter.contains('.') {
            Some(u.converter.replace('.', "/")).filter(|b| resolver.members_of(b).is_some())
        } else {
            resolver.resolve_simple_name(&u.converter, &imports)
        };
        let Some(binary) = binary else { continue };
        let found = walk(&*resolver, &TypeRef::simple(binary), |a| {
            let name = a.ty.binary_name.as_str();
            (name.ends_with("/persistence/AttributeConverter")).then(|| a.ty.clone())
        })
        .found;
        // Raw (`implements AttributeConverter`) says nothing about the types.
        let Some([attribute, _column]) = found.as_ref().map(|t| t.type_args.as_slice()).and_then(|a| <&[TypeRef; 2]>::try_from(a).ok()) else {
            continue;
        };
        let attribute_simple = attribute.binary_name.rsplit(['/', '$']).next().unwrap_or(&attribute.binary_name);
        if !bennu_jpa::prelude::attribute_mismatch(&u.field_type, attribute_simple) {
            continue;
        }
        let converter_simple = u.converter.rsplit('.').next().unwrap_or(&u.converter);
        out.push(Diagnostic {
            message: bennu_jpa::prelude::mismatch_message(converter_simple, attribute_simple, &u.field, &u.field_type),
            severity: "error".to_string(),
            code: bennu_jpa::prelude::MISMATCH_CODE.to_string(),
            start: u.start,
            end: u.end,
        });
    }
    out
}

/// Framework-contributed Alt+Enter offers at a caret. Called by the `intentions` domain, so a
/// framework's fixes arrive in the same popup — and the same round trip — as the language's own.
///
/// `problems` are the diagnostics the editor is showing under the caret; each extension picks out
/// its own codes.
pub fn intentions_for(
    file: &str,
    source: &str,
    offset: usize,
    problems: &[ExtProblem],
) -> Vec<ExtIntention> {
    with_file(
        &FileArgs { file: file.to_string(), source: Some(source.to_string()), offset },
        |r, ctx| r.intentions(ctx, offset, problems),
    )
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// Spans of framework syntax to colour (property placeholders, SpEL, path variables).
#[arbor_rpc::handler]
fn bennu_ext_highlights(_ctx: &BennuState, args: FileArgs) -> Result<Vec<ExtHighlight>, String> {
    Ok(with_file_to_read(&args, |r, ctx| r.highlights(ctx)))
}

/// Framework diagnostics for a file, on their own (the editor gets these merged into
/// `bennu_diagnostics`).
#[arbor_rpc::handler]
fn bennu_ext_diagnostics(_ctx: &BennuState, args: FileArgs) -> Result<Vec<Diagnostic>, String> {
    Ok(with_file(&args, |r, ctx| r.diagnostics(ctx)))
}

/// Gutter marks (bean / injection / endpoint) for a file.
#[arbor_rpc::handler]
fn bennu_ext_gutter(_ctx: &BennuState, args: FileArgs) -> Result<Vec<ExtGutterMark>, String> {
    Ok(with_file(&args, |r, ctx| r.gutter(ctx)))
}

/// Go-to targets at a caret. Several means the frontend shows a picker.
#[arbor_rpc::handler]
fn bennu_ext_navigate(_ctx: &BennuState, args: FileArgs) -> Result<Vec<ExtTarget>, String> {
    let offset = args.offset;
    Ok(with_file(&args, |r, ctx| r.navigate(ctx, offset)))
}

/// Hover card at a caret, when a framework knows something the language doesn't.
#[arbor_rpc::handler]
fn bennu_ext_hover(_ctx: &BennuState, args: FileArgs) -> Result<Option<ExtHover>, String> {
    let offset = args.offset;
    Ok(with_file_to_read(&args, |r, ctx| r.hover(ctx, offset)))
}

/// Framework completion candidates at a caret (property keys, bean names, classes).
#[arbor_rpc::handler]
fn bennu_ext_completion(_ctx: &BennuState, args: FileArgs) -> Result<Vec<CompletionItem>, String> {
    let offset = args.offset;
    Ok(with_file(&args, |r, ctx| r.completions(ctx, offset)))
}

/// The continuation that certainly follows the caret, drawn as ghost text and accepted with
/// Tab. `None` — the normal answer — leaves the editor alone.
#[arbor_rpc::handler]
fn bennu_ext_inline_hint(_ctx: &BennuState, args: FileArgs) -> Result<Option<String>, String> {
    let offset = args.offset;
    Ok(with_file(&args, |r, ctx| r.inline_hint(ctx, offset)))
}

/// What the active frameworks offer to write into this file.
///
/// The toolbar is contributed, not enumerated: an extension returns an action only when the
/// buffer can take it, so the answer to "what kind of file is this" and "what buttons should
/// there be" is one question asked once. Nothing here generates — choosing an action opens the
/// form, and the form calls the generator.
#[arbor_rpc::handler]
fn bennu_ext_actions(_ctx: &BennuState, args: FileArgs) -> Result<Vec<ExtAction>, String> {
    Ok(with_file(&args, |r, ctx| r.actions(ctx)))
}

/// A configuration key rendered as the environment variable that overrides it, in each
/// paste-ready form.
///
/// Read-only by design: the frontend shows this, and the user copies whichever line they
/// need. Writing an override into the file would be the opposite of the point — the whole
/// reason to ask is that the value is going to live somewhere else.
///
/// Needs no model, only the buffer, so it answers for any Spring property file whether or
/// not the project has been indexed yet.
#[derive(Serialize, Default)]
pub struct EnvVarView {
    pub key: String,
    pub value: String,
    pub name: String,
    /// `[label, text]` pairs — `.env`, shell, `docker run`, compose.
    pub forms: Vec<[String; 2]>,
}

#[arbor_rpc::handler]
fn bennu_spring_env_var(_ctx: &BennuState, args: FileArgs) -> Result<Option<EnvVarView>, String> {
    let source = match &args.source {
        Some(s) => s.clone(),
        None => normalize_newlines(&String::from_utf8_lossy(
            &std::fs::read(&args.file).map_err(|e| e.to_string())?,
        )),
    };
    let path = args.file.replace('\\', "/");
    Ok(bennu_spring::prelude::env_var_at(&path, &source, args.offset).map(|v| EnvVarView {
        key: v.key,
        value: v.value,
        name: v.name,
        forms: v.forms.into_iter().map(|(label, text)| [label, text]).collect(),
    }))
}

// ── JPA generation ───────────────────────────────────────────────────────────
//
// The form is thin on purpose: everything it needs to render — which entities exist, which
// properties each has, which keywords are on offer — comes from here, and everything it
// produces goes back through one verb. Nothing is written to disk by either call; the frontend
// applies the result the same way it applies any other edit, so a generation is undoable like
// any other edit rather than being a special case.

/// What the query-builder form renders itself from.
#[derive(Serialize, Default)]
pub struct JpaFormModel {
    /// Every entity, with the property paths a query can address.
    pub entities: Vec<JpaEntityView>,
    /// The repositories that already exist, so the form can offer to add to one.
    pub repositories: Vec<JpaRepoView>,
    /// `[verb, what it does]`.
    pub subjects: Vec<[String; 2]>,
    /// The comparison vocabulary, each with how many arguments it binds.
    pub keywords: Vec<JpaKeywordView>,
    /// `[event, when it fires]` — the seven JPA lifecycle callbacks.
    pub lifecycle: Vec<[String; 2]>,
    /// The relation annotations an attribute may carry.
    pub relations: Vec<String>,
    /// The queries the project already has — a repository `@Query`, a named query — so a projection
    /// can be made from one that exists instead of from text pasted in.
    pub queries: Vec<JpaExistingQuery>,
}

/// A query the project already holds, offered as the source of a projection.
#[derive(Serialize, Default)]
pub struct JpaExistingQuery {
    /// What to call it in a list: `OrderRepository.findOpen`, or the named query's own name.
    pub label: String,
    /// `@Query`, `@NamedQuery`, `@NamedNativeQuery`, `orm.xml` …
    pub kind: String,
    pub text: String,
    pub native: bool,
    /// The entity of the repository it is written in, empty for a named query.
    pub entity: String,
    pub file: String,
}

#[derive(Serialize, Default)]
pub struct JpaEntityView {
    pub fqcn: String,
    pub simple: String,
    pub file: String,
    /// `entity` | `embeddable` | `mapped-superclass`. Sent rather than filtered on: an
    /// attribute can be added to any of the three, a repository only to the first, and which
    /// rule applies is the form's business.
    pub kind: String,
    /// `@Table(name = …)`, empty when defaulted — what a connected database is asked for columns of.
    pub table: String,
    /// Property paths, one level of relations followed — `total`, `customer.name`.
    pub properties: Vec<JpaPropertyView>,
    /// Whether a repository already manages it.
    pub has_repository: bool,
}

#[derive(Serialize, Default)]
pub struct JpaPropertyView {
    pub path: String,
    pub type_text: String,
}

/// One comparison keyword the form offers.
///
/// `args` is the half that was missing and the reason the form could not say *what* a condition
/// compares against: `Between` binds two parameters, `IsNull` binds none, and everything else
/// binds one. Without it the form showed "not equal to" and left the reader to guess the rest of
/// the sentence.
#[derive(Serialize, Default)]
pub struct JpaKeywordView {
    /// `""` is plain equality.
    pub keyword: String,
    pub label: String,
    /// How many bound arguments it consumes.
    pub args: usize,
    /// Whether the single argument it binds is a **collection** (`In` / `NotIn`), which the
    /// generated parameter says by being plural.
    pub collection: bool,
}

#[derive(Serialize, Default)]
pub struct JpaRepoView {
    pub fqcn: String,
    pub simple: String,
    pub entity: String,
    pub file: String,
}

#[derive(Deserialize)]
pub struct JpaAuditArgs {
    pub root: String,
    /// The repository file as the editor holds it — the audit reads the live text, not the disk.
    pub file: String,
    pub source: String,
}

/// One repository method compared with the projection it returns.
#[derive(Serialize, Default)]
pub struct JpaAuditView {
    pub method: String,
    pub projection: String,
    pub native: bool,
    pub rows: Vec<JpaAuditRowView>,
}

#[derive(Serialize, Default)]
pub struct JpaAuditRowView {
    /// `getCreatedAt`; empty for a column no getter reads.
    pub getter: String,
    pub property: String,
    pub getter_type: String,
    /// As the query writes it; empty when there is none.
    pub column: String,
    pub column_type: String,
    /// `ok` | `info` | `warning`.
    pub level: String,
    pub code: String,
    pub message: String,
    pub fix: Option<JpaAuditFixView>,
}

#[derive(Serialize, Default)]
pub struct JpaAuditFixView {
    pub label: String,
    pub edits: Vec<JpaAuditEditView>,
}

/// Byte offsets into the text that was sent, in the shape the editor's edit helper takes.
#[derive(Serialize, Default)]
pub struct JpaAuditEditView {
    pub start: usize,
    pub end: usize,
    pub new_text: String,
}

/// Every `@Query` method of a repository file, compared with the projection it returns.
///
/// The same comparison the editor's diagnostics are made from — this is its table form, with the rows
/// that are fine and the fixes spelled out, for the modal that shows them before anything is changed.
#[arbor_rpc::handler]
fn bennu_jpa_projection_audit(_ctx: &BennuState, args: JpaAuditArgs) -> Result<Vec<JpaAuditView>, String> {
    let Some(ext) = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()) else {
        return Ok(Vec::new());
    };
    let model = ext.model();
    let path = args.file.replace('\\', "/");
    Ok(bennu_jpa::prelude::projection_audits(&model, &path, &args.source)
        .into_iter()
        .map(|a| JpaAuditView {
            method: a.method,
            projection: a.projection,
            native: a.native,
            rows: a
                .rows
                .into_iter()
                .map(|r| JpaAuditRowView {
                    getter: r.getter,
                    property: r.property,
                    getter_type: r.getter_type,
                    column: r.column,
                    column_type: r.column_type,
                    level: r.level.as_str().to_string(),
                    code: r.code.to_string(),
                    message: r.message,
                    fix: r.fix.map(|f| JpaAuditFixView {
                        label: f.label,
                        edits: f
                            .edits
                            .into_iter()
                            .map(|e| JpaAuditEditView { start: e.start, end: e.end, new_text: e.text })
                            .collect(),
                    }),
                })
                .collect(),
        })
        .collect())
}

/// Everything the JPA generation form needs, in one call.
#[arbor_rpc::handler]
fn bennu_jpa_form_model(_ctx: &BennuState, args: RootArgs) -> Result<JpaFormModel, String> {
    let Some(ext) = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()) else {
        return Ok(JpaFormModel::default());
    };
    let m = ext.model();
    Ok(JpaFormModel {
        entities: m
            .entities
            .iter()
            .map(|e| JpaEntityView {
                fqcn: e.fqcn.clone(),
                simple: e.simple.clone(),
                file: e.file.clone(),
                kind: e.kind.clone(),
                table: e.table.clone(),
                has_repository: !m.repositories_of(&e.simple).is_empty(),
                properties: property_paths(&m, e),
            })
            .collect(),
        repositories: m
            .repositories
            .iter()
            .map(|r| JpaRepoView {
                fqcn: r.fqcn.clone(),
                simple: r.simple.clone(),
                entity: r.entity.clone(),
                file: r.file.clone(),
            })
            .collect(),
        subjects: bennu_jpa::prelude::QUERY_SUBJECTS
            .iter()
            .map(|(a, b)| [a.to_string(), b.to_string()])
            .collect(),
        keywords: bennu_jpa::prelude::QUERY_KEYWORDS
            .iter()
            .map(|(keyword, label)| JpaKeywordView {
                keyword: keyword.to_string(),
                label: label.to_string(),
                args: bennu_jpa::prelude::keyword_args(keyword),
                collection: bennu_jpa::prelude::keyword_binds_collection(keyword),
            })
            .collect(),
        lifecycle: bennu_jpa::prelude::LIFECYCLE_EVENTS
            .iter()
            .map(|(a, b)| [a.to_string(), b.to_string()])
            .collect(),
        relations: bennu_jpa::prelude::RELATIONS.iter().map(|r| r.to_string()).collect(),
        queries: existing_queries(&m),
    })
}

/// Every query the model holds the text of: the `@Query` of each repository method, and each named
/// query whose text could be read. A projection is made from the select list, so one that is not a
/// select is offered all the same — choosing it is what reports that it has no columns to name.
fn existing_queries(m: &bennu_jpa::prelude::JpaModel) -> Vec<JpaExistingQuery> {
    let mut out: Vec<JpaExistingQuery> = Vec::new();
    for repo in &m.repositories {
        for method in &repo.methods {
            let Some(query) = &method.query else { continue };
            out.push(JpaExistingQuery {
                label: format!("{}.{}", repo.simple, method.name),
                kind: "@Query".to_string(),
                text: query.text.clone(),
                native: query.native,
                entity: repo.entity.clone(),
                file: repo.file.clone(),
            });
        }
    }
    for named in m.named_queries.iter().filter(|q| !q.query.trim().is_empty()) {
        out.push(JpaExistingQuery {
            label: named.name.clone(),
            kind: named.origin.clone(),
            text: named.query.clone(),
            native: named.native,
            entity: String::new(),
            file: named.file.clone(),
        });
    }
    out
}

/// One mapped field, as the database check needs it: the column it names, not the path a query
/// would address it by.
#[derive(Serialize, Default)]
pub struct PersistenceFieldView {
    pub name: String,
    pub type_text: String,
    /// `@Column(name = …)` when written; empty means the provider's naming strategy decides, and
    /// the check applies the default one (see the frontend's `entity-check`).
    pub column: String,
    pub is_id: bool,
    /// A relation owns a join column the field name says nothing about — left out of the
    /// comparison rather than guessed at.
    pub is_relation: bool,
    /// A to-one relation that holds the foreign key: it owns a column even though `is_relation`.
    pub owns_column: bool,
    /// `@JoinColumn(name = …)` of such a relation; empty when the provider defaults it.
    pub join_column: String,
    /// Stored through an `AttributeConverter` (`@Convert`, or an auto-applied one): its Java type
    /// says nothing about the column's.
    pub converted: bool,
    /// An embedded object — its columns belong to the embeddable, not to one named after the field.
    pub embedded: bool,
    pub line: u32,
}

#[derive(Serialize, Default)]
pub struct PersistenceEntityView {
    pub fqcn: String,
    pub simple: String,
    /// `@Table(name = …)`, empty when defaulted.
    pub table: String,
    /// The entity whose table this one is stored in, when that is not the entity itself — a subclass
    /// in a `SINGLE_TABLE` hierarchy (the default) lives in its root's table, whatever its own name.
    /// Empty otherwise.
    pub table_owner: String,
    /// Other classes write to the same table (a single-table root with subclasses, or one of them),
    /// so a column no field of *this* class names is not evidence of a gap.
    pub table_shared: bool,
    pub kind: String,
    pub file: String,
    pub line: u32,
    pub fields: Vec<PersistenceFieldView>,
}

/// A `@Query(nativeQuery = true)` — SQL for the database, which is what Picus can check.
#[derive(Serialize, Default)]
pub struct NativeQueryView {
    pub repository: String,
    pub method: String,
    pub text: String,
    pub file: String,
    pub line: u32,
    /// Byte span of the literal's contents, so a result can land on the query.
    pub start: usize,
    pub end: usize,
    pub named_params: Vec<String>,
    pub positional_params: Vec<u32>,
}

#[derive(Serialize, Default)]
pub struct PersistenceModel {
    /// The project has JPA / Hibernate at all — the Database window offers entity tooling only then.
    pub jpa: bool,
    pub entities: Vec<PersistenceEntityView>,
    pub native_queries: Vec<NativeQueryView>,
}

/// What a project's persistence layer declares, for checking against a live schema.
///
/// The JPA crate deliberately knows nothing about a database (see its `model` docs); the other half
/// of the comparison is Picus's, and the frontend does the joining. Empty for a project with no
/// JPA extension, like every other framework query.
#[arbor_rpc::handler]
fn bennu_persistence_model(_ctx: &BennuState, args: RootArgs) -> Result<PersistenceModel, String> {
    let Some(ext) = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()) else {
        return Ok(PersistenceModel::default());
    };
    let m = ext.model();
    let entities = m
        .entities
        .iter()
        // An `@Embeddable` is stored inside another entity's table; its fields are not a table.
        .filter(|e| e.kind != "embeddable")
        .map(|e| {
            let (owner, table_shared) = m.table_owner(e);
            let inherited = owner.fqcn != e.fqcn;
            PersistenceEntityView {
            fqcn: e.fqcn.clone(),
            simple: e.simple.clone(),
            // A subclass stored in its root's table takes the root's `@Table`; its own, if any, is
            // ignored by the provider under `SINGLE_TABLE`.
            table: if inherited { owner.table.clone() } else { e.table.clone() },
            table_owner: if inherited { owner.simple.clone() } else { String::new() },
            table_shared,
            kind: e.kind.clone(),
            file: e.file.clone(),
            line: e.line,
            fields: m
                .fields_of(e)
                .into_iter()
                .filter(|f| !f.transient)
                .map(|f| PersistenceFieldView {
                    name: f.name.clone(),
                    type_text: bennu_jpa::prelude::simple_name(&f.type_text).to_string(),
                    column: f.column.clone(),
                    is_id: f.is_id,
                    is_relation: f.is_navigable(),
                    owns_column: f.owns_column,
                    join_column: f.join_column.clone(),
                    converted: f.converted,
                    embedded: f.embedded
                        || m.entity(&f.type_text).is_some_and(|e| e.kind == "embeddable"),
                    line: f.line,
                })
                .collect(),
            }
        })
        .collect();
    let native_queries = m
        .repositories
        .iter()
        .flat_map(|r| {
            r.methods.iter().flat_map(move |method| {
                let main = method.query.as_ref().filter(|q| q.native);
                // The count query is SQL too, and is checked on its own: a column renamed in one
                // and not the other is exactly the slip a page-and-total pair invites.
                let count = main.and_then(|q| q.count.as_deref()).map(|c| (format!("{} (count)", method.name), c));
                main.map(|q| (method.name.clone(), q)).into_iter().chain(count).map(move |(name, q)| NativeQueryView {
                    repository: r.simple.clone(),
                    method: name,
                    text: q.text.clone(),
                    file: r.file.clone(),
                    line: method.line,
                    start: q.start,
                    end: q.end,
                    named_params: q.named_params.clone(),
                    positional_params: q.positional_params.clone(),
                })
            })
        })
        .collect();
    Ok(PersistenceModel { jpa: true, entities, native_queries })
}

/// One native SQL string in a Java buffer, by byte span of its contents.
#[derive(Serialize)]
pub struct NativeSqlSpan {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// The native SQL strings in the live buffer of a Java file, so the editor can have a database check
/// them where they are written. Empty for a file outside a JPA project, like every framework query.
#[arbor_rpc::handler]
fn bennu_native_sql_sites(_ctx: &BennuState, args: FileArgs) -> Result<Vec<NativeSqlSpan>, String> {
    let Some(slot) = FrameworkService::global().slot_for_file(&args.file) else {
        return Ok(Vec::new());
    };
    if slot.jpa.is_none() {
        return Ok(Vec::new());
    }
    let source = match args.source {
        Some(s) => s,
        None => std::fs::read_to_string(&args.file).map_err(|e| e.to_string())?,
    };
    // A literal that is one piece of a `"select a " + "from t"` is not a statement on its own, and a
    // database asked about half of one would reject it: those are left unchecked.
    // Quotes are stripped from the edges first, so a text block (`"""`) reads like a plain literal.
    let is_piece = |start: usize, end: usize| {
        source[end..].trim_start_matches('"').trim_start().starts_with('+')
            || source[..start].trim_end().trim_end_matches('"').trim_end().ends_with('+')
    };
    Ok(bennu_jpa::prelude::native_sites(&args.file, &source)
        .into_iter()
        .filter(|q| !is_piece(q.start, q.end))
        .map(|q| NativeSqlSpan { start: q.start, end: q.end, text: q.text })
        .collect())
}

/// The property paths a query may address on `entity`: its own fields, plus one level through
/// each relation.
///
/// One level, not all of them: two is already a list nobody scrolls, and a deeper path is
/// something you type rather than pick. Transient fields are excluded — they are mapped by
/// nothing and cannot appear in a query at all.
fn property_paths<'a>(
    model: &'a bennu_jpa::prelude::JpaModel,
    entity: &'a bennu_jpa::prelude::Entity,
) -> Vec<JpaPropertyView> {
    let mut out = Vec::new();
    for f in model.fields_of(entity) {
        if f.transient {
            continue;
        }
        out.push(JpaPropertyView {
            path: f.name.clone(),
            type_text: bennu_jpa::prelude::simple_name(&f.type_text).to_string(),
        });
        if !f.is_navigable() {
            continue;
        }
        let Some(target) = model.entity(&f.target) else { continue };
        if target.fqcn == entity.fqcn {
            continue;
        }
        for nested in model.fields_of(target) {
            if nested.transient || nested.is_navigable() {
                continue;
            }
            out.push(JpaPropertyView {
                path: format!("{}.{}", f.name, nested.name),
                type_text: bennu_jpa::prelude::simple_name(&nested.type_text).to_string(),
            });
        }
    }
    out
}

/// What the form asks to generate.
#[derive(Deserialize)]
pub struct JpaGenerateArgs {
    pub root: String,
    /// `repository` | `projection` | `projection-query` | `query-method` | `attribute` |
    /// `named-query` | `lifecycle` | `modify-method`.
    pub kind: String,
    /// The entity, by fully-qualified or simple name.
    pub entity: String,
    /// For `repository`: the base interface to extend. Defaults to the one the project's
    /// repositories extend most.
    #[serde(default)]
    pub base: Option<String>,
    /// For `repository`: its package. Defaults to the one the project's convention gives.
    #[serde(default)]
    pub package: Option<String>,
    /// For `repository`: extend `JpaSpecificationExecutor` too.
    #[serde(default)]
    pub specification: bool,
    /// For `repository`: annotate it `@Repository`.
    #[serde(default)]
    pub annotate: bool,
    /// For `repository`: derived query methods, by name.
    #[serde(default)]
    pub methods: Vec<String>,
    /// The name being given: the projection interface, the named query, the callback method.
    #[serde(default)]
    pub name: Option<String>,
    /// For `projection`: the property paths to expose.
    #[serde(default)]
    pub fields: Vec<String>,
    /// For `projection` (nested), `query-method` and `modify-method`: the repository to write
    /// into.
    #[serde(default)]
    pub repository: Option<String>,
    /// For `query-method`: the built query.
    #[serde(default)]
    pub query: Option<JpaQuerySpecArgs>,
    /// For `attribute`: the field being added.
    #[serde(default)]
    pub attribute: Option<JpaAttributeArgs>,
    /// For `modify-method`: the bulk write being added.
    #[serde(default)]
    pub modify: Option<JpaModifyArgs>,
    /// For `lifecycle`: which callback (`PrePersist`, …).
    #[serde(default)]
    pub event: Option<String>,
    /// For `named-query`: the JPQL. Empty gets a `select … from … ` skeleton. For
    /// `projection-query`: the query (JPQL or native SQL) whose select list becomes the properties.
    #[serde(default)]
    pub text: Option<String>,
    /// Source root for a generated file. Defaults to `<root>/src/main/java`.
    #[serde(default)]
    pub source_root: Option<String>,
    /// The buffer a file is open in, as `[path, live text]`.
    ///
    /// Used instead of what is on disk whenever the insertion targets that path. An offset
    /// computed from a stale disk copy lands somewhere else entirely in a buffer with unsaved
    /// edits, and "generate into the file I am looking at" is the normal case, not the rare one.
    #[serde(default)]
    pub open: Option<[String; 2]>,
}

/// The field an "add attribute" form collected. Mirrors `bennu_jpa`'s `AttributeSpec`.
#[derive(Deserialize, Default)]
pub struct JpaAttributeArgs {
    pub name: String,
    /// The field's type, or — for a relation — the entity on the other end.
    #[serde(default)]
    pub type_text: String,
    /// How the value is mapped: `base` (or empty), `enum`, `embedded`, `lob`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub column: String,
    /// `nullable = false` is written when this is off.
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub length: Option<u32>,
    /// A field initializer, written as given.
    #[serde(default)]
    pub default_value: String,
    /// Bean Validation constraints, unqualified (`NotNull`, `Size`, `Email`).
    #[serde(default)]
    pub validation: Vec<String>,
    /// `""` for a plain column, else one of the four relation annotations.
    #[serde(default)]
    pub relation: String,
    /// `Set` (default) | `List` | `Map` — how a to-many relation is held.
    #[serde(default)]
    pub collection: String,
    #[serde(default)]
    pub mapped_by: String,
    #[serde(default)]
    pub lazy: bool,
    /// `cascade = {…}` members, unqualified.
    #[serde(default)]
    pub cascade: Vec<String>,
    #[serde(default)]
    pub orphan_removal: bool,
    #[serde(default)]
    pub accessors: bool,
}

/// The bulk write an "add modify method" form collected.
#[derive(Deserialize, Default)]
pub struct JpaModifyArgs {
    #[serde(default)]
    pub name: String,
    /// `true` for a delete, `false` for an update.
    #[serde(default)]
    pub delete: bool,
    #[serde(default)]
    pub assignments: Vec<String>,
    #[serde(default)]
    pub conditions: Vec<JpaConditionArgs>,
    #[serde(default)]
    pub returns_count: bool,
}

#[derive(Deserialize, Default)]
pub struct JpaQuerySpecArgs {
    /// A hand-written name instead of the derived one. Empty = derived, which is the default
    /// and the safer one.
    #[serde(default)]
    pub name: String,
    /// Write the `@Query` out even though the derived name would resolve on its own.
    #[serde(default)]
    pub with_query: bool,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub distinct: bool,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub conditions: Vec<JpaConditionArgs>,
    /// `[path, "desc"|"asc"]`.
    #[serde(default)]
    pub order_by: Vec<[String; 2]>,
    /// What the finder hands back: `optional` (default) | `single` | `list` | `page` | `slice` |
    /// `stream`. Replaces the old `many` + `paged` pair, which could not express half of them.
    #[serde(default)]
    pub returns: String,
    /// Take a `Sort` parameter. Dropped on a paged method, whose `Pageable` already carries one.
    #[serde(default)]
    pub sorted: bool,
    #[serde(default)]
    pub projection: String,
}

#[derive(Deserialize, Default)]
pub struct JpaConditionArgs {
    pub path: String,
    #[serde(default)]
    pub keyword: String,
    #[serde(default)]
    pub ignore_case: bool,
    #[serde(default)]
    pub or: bool,
    /// A value fixed in the query rather than a parameter the caller passes.
    #[serde(default)]
    pub value: Option<String>,
}

/// What a generation produced — both destinations, when both are honest.
#[derive(Serialize, Default)]
pub struct JpaGenerated {
    /// A file to create: `[path, content]`. Absent when this can only go inside an existing file.
    pub file: Option<[String; 2]>,
    /// Text to splice into an existing file.
    pub insertion: Option<JpaInsertion>,
    /// What the form shows in its preview pane.
    pub preview: String,
    /// The `alter table` the change implies, for the preview's second tab. Empty when there is
    /// none to write honestly — everything that is not a column on this entity's own table.
    ///
    /// A starting point rather than a migration: no dialect, no back-fill for a `not null` added
    /// to a populated table. It is here because the field and the column are one decision made in
    /// two places, and the second place is usually a file somebody writes later from memory.
    pub ddl: String,
}

#[derive(Serialize)]
pub struct JpaInsertion {
    pub file: String,
    /// Byte offset in that file's CURRENT text.
    pub offset: usize,
    pub text: String,
    /// Other insertions the text needs in the same file — its `import` lines — at offsets in the same
    /// current text. Applied together with the main one, as one edit.
    pub imports: Vec<JpaInsertionPart>,
}

/// One more insertion belonging to a [`JpaInsertion`].
#[derive(Serialize)]
pub struct JpaInsertionPart {
    pub offset: usize,
    pub text: String,
}

/// One wire condition → the generator's own. Two forms need it identically; a third would have
/// been the third copy.
fn condition_of(c: JpaConditionArgs) -> bennu_jpa::prelude::Condition {
    bennu_jpa::prelude::Condition {
        path: c.path,
        keyword: c.keyword,
        ignore_case: c.ignore_case,
        or: c.or,
        value: c.value.filter(|v| !v.trim().is_empty()),
    }
}

/// Generate anything the toolbar offers: a repository, a projection, a query method, an entity
/// attribute, a named query, a lifecycle callback, or a bulk modify method. Returns text; writes
/// nothing.
#[arbor_rpc::handler]
fn bennu_jpa_generate(_ctx: &BennuState, args: JpaGenerateArgs) -> Result<JpaGenerated, String> {
    use bennu_jpa::prelude as jpa;

    let ext = FrameworkService::global()
        .slot(&args.root)
        .and_then(|s| s.jpa.clone())
        .ok_or("this project has no JPA on its classpath")?;
    let model = ext.model();
    let entity = model
        .entity(&args.entity)
        .ok_or_else(|| format!("no entity called `{}`", args.entity))?;
    let source_root = args
        .source_root
        .clone()
        .unwrap_or_else(|| format!("{}/src/main/java", norm(&args.root)));

    // The text an insertion offset is computed against: the live buffer when the target file is
    // the one open in the editor, what is on disk otherwise. Never the frontend's word for a
    // file it is not showing.
    let text_of = |file: &str| -> Option<String> {
        if let Some([path, text]) = &args.open {
            if norm(path).eq_ignore_ascii_case(&norm(file)) {
                return Some(normalize_newlines(text));
            }
        }
        std::fs::read_to_string(file).ok().map(|t| normalize_newlines(&t))
    };

    // Filled by the arms that have a second view of their result. Declared here because the match
    // below is an expression producing the `Generated`, and only one arm has anything to say.
    let mut ddl = String::new();

    // The repository the result goes into, with its text.
    let repo = args.repository.as_ref().and_then(|fqcn| {
        let r = model.repositories.iter().find(|r| &r.fqcn == fqcn || &r.simple == fqcn)?;
        Some((r.clone(), text_of(&r.file)?))
    });

    let generated = match args.kind.as_str() {
        "repository" => jpa_repository::generate(
            &args.root,
            &model,
            entity,
            &jpa::RepositoryOptions {
                base: args.base.clone().unwrap_or_default(),
                package: args.package.clone().unwrap_or_default(),
                name: args.name.clone().unwrap_or_default(),
                specification: args.specification,
                annotate: args.annotate,
                methods: args.methods.clone(),
            },
            &source_root,
            &text_of,
        )?,
        "projection" => jpa::projection(
            &model,
            entity,
            args.name.as_deref().unwrap_or("Projection"),
            &args.fields,
            repo.as_ref().map(|(r, t)| (r, t.as_str())),
            &source_root,
        ),
        "projection-query" => jpa::projection_from_query(
            &model,
            entity,
            args.name.as_deref().unwrap_or("Projection"),
            args.text.as_deref().unwrap_or(""),
            repo.as_ref().map(|(r, t)| (r, t.as_str())),
            &source_root,
        )?,
        "query-method" => {
            let (r, text) = repo.as_ref().ok_or("a query method needs a repository to live in")?;
            let q = args.query.unwrap_or_default();
            jpa::query_method(
                &model,
                r,
                text,
                &jpa::QuerySpec {
                    name: q.name,
                    with_query: q.with_query,
                    subject: q.subject,
                    distinct: q.distinct,
                    limit: q.limit,
                    conditions: q.conditions.into_iter().map(condition_of).collect(),
                    order_by: q
                        .order_by
                        .into_iter()
                        .map(|[path, dir]| (path, dir == "desc"))
                        .collect(),
                    returns: jpa::ReturnShape::parse(&q.returns),
                    sorted: q.sorted,
                    projection: q.projection,
                },
            )
        }
        "attribute" => {
            let a = args.attribute.unwrap_or_default();
            if a.name.trim().is_empty() {
                return Err("an attribute needs a name".to_string());
            }
            let text = text_of(&entity.file)
                .ok_or_else(|| format!("could not read {}", entity.file))?;
            let spec = jpa::AttributeSpec {
                    name: a.name,
                    type_text: if a.type_text.trim().is_empty() {
                        "String".to_string()
                    } else {
                        a.type_text
                    },
                    kind: a.kind,
                    column: a.column,
                    optional: a.optional,
                    unique: a.unique,
                    length: a.length,
                    default_value: a.default_value,
                    validation: a.validation,
                    relation: a.relation,
                    collection: a.collection,
                    mapped_by: a.mapped_by,
                    lazy: a.lazy,
                    cascade: a.cascade,
                    orphan_removal: a.orphan_removal,
                    accessors: a.accessors,
            };
            // The one generator with a second view of its result: the column it implies.
            ddl = jpa::attribute_ddl(entity, &spec);
            jpa::entity_attribute(entity, &text, &spec)
        }
        "named-query" => {
            let text = text_of(&entity.file)
                .ok_or_else(|| format!("could not read {}", entity.file))?;
            jpa::named_query(
                entity,
                &text,
                &jpa::NamedQuerySpec {
                    name: args.name.clone().unwrap_or_default(),
                    query: args.text.clone().unwrap_or_default(),
                },
            )
        }
        "lifecycle" => {
            let event = args.event.as_deref().unwrap_or("PrePersist");
            if !jpa::LIFECYCLE_EVENTS.iter().any(|(e, _)| *e == event) {
                return Err(format!("`{event}` is not a JPA lifecycle callback"));
            }
            let text = text_of(&entity.file)
                .ok_or_else(|| format!("could not read {}", entity.file))?;
            jpa::lifecycle_callback(entity, &text, event, args.name.as_deref().unwrap_or_default())
        }
        "modify-method" => {
            let (r, text) = repo.as_ref().ok_or("a modify method needs a repository to live in")?;
            let m = args.modify.unwrap_or_default();
            if !m.delete && m.assignments.is_empty() {
                return Err("an update needs at least one property to set".to_string());
            }
            jpa::modify_method(
                &model,
                r,
                text,
                &jpa::ModifySpec {
                    name: m.name,
                    delete: m.delete,
                    assignments: m.assignments,
                    conditions: m.conditions.into_iter().map(condition_of).collect(),
                    returns_count: m.returns_count,
                },
            )
        }
        other => return Err(format!("unknown generation kind `{other}`")),
    };

    Ok(JpaGenerated {
        file: generated.file.map(|f| [f.path, f.content]),
        insertion: generated.insertion.map(|i| {
            // Every type the inserted code names and the file does not reach yet — `Optional`, `Page`,
            // `@Param`, an enum of the entity's — or the file stops compiling.
            let imports = text_of(&i.file)
                .and_then(|source| jpa::inserted_imports(&model, Some(entity), &source, &i.text, &|f: &str| text_of(f)))
                .map(|(offset, text)| vec![JpaInsertionPart { offset, text }])
                .unwrap_or_default();
            JpaInsertion { file: i.file, offset: i.offset, text: i.text, imports }
        }),
        preview: generated.preview,
        ddl,
    })
}

/// Args for the project-scoped handlers.
#[derive(Deserialize, schemars::JsonSchema)]
pub struct CatalogArgs {
    /// Absolute project root.
    pub root: String,
    /// Catalog kind, optionally namespaced by extension id (`"spring.beans"`, `"beans"`).
    pub kind: String,
    /// At most this many rows, then one closing `truncated` row saying how many were left out.
    /// Unlimited when absent, which is what the editor's panels rely on.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// `rows` cut to `limit`, with a final row of kind `truncated` that says so — a list that quietly
/// ends early reads as the whole answer.
fn limit_rows(mut rows: Vec<ExtEntry>, limit: Option<usize>) -> Vec<ExtEntry> {
    let Some(limit) = limit.filter(|l| rows.len() > *l) else { return rows };
    let total = rows.len();
    rows.truncate(limit);
    rows.push(ExtEntry {
        id: "truncated".to_string(),
        primary: format!("Truncated: {limit} of {total} rows shown — pass a larger `limit` or none"),
        kind: "truncated".to_string(),
        ..ExtEntry::default()
    });
    rows
}

/// The rows of one catalog — what every framework list panel (Beans, Endpoints) reads.
#[arbor_rpc::handler(mcp(
    name = "bennu_catalog",
    title = "List a framework catalog",
    safety = read,
    description = "List one catalog of things a framework contributes to this project. \
Call bennu_frameworks first and read the kinds off it rather than guessing: every stat \
it reports carries the `catalog` kind it drills into, so that list is always the live \
one. The usual kinds are \"beans\" (Spring beans, with their classes), \"endpoints\" \
(the HTTP or Struts actions the project serves), \"mappers\" (MyBatis), \"entities\" \
and \"repositories\" (JPA), \"properties\" and \"injections\" (Spring), \"keys\" \
(i18n bundles), \"taglibs\" (JSP) — and on a Bevy project \"components\" (each ECS \
type with the systems that read and write it), \"systems\", and \"conflicts\". \
\"conflicts\" is the one worth asking for by name: pairs of systems that can never run \
at the same time because they contend over the same component or resource, each tagged \
with whether anything in the project orders them — an `unordered` pair is a frame-order \
dependency nobody wrote down, and the commonest source of a Bevy bug that only appears \
sometimes. It is a NEGATIVE claim, so it holds even though only this project's own \
sources were read: no system added later can un-conflict a pair. A kind no active \
extension provides comes back empty rather than as an error. Prefix a kind with its \
extension when two provide the same name (\"spring.beans\"). A big project has thousands of \
rows: pass `limit` (about 200) — the list then ends with a row of kind \"truncated\" saying how \
many were left out.",
))]
fn bennu_ext_catalog(_ctx: &BennuState, args: CatalogArgs) -> Result<Vec<ExtEntry>, String> {
    let limit = args.limit;
    catalog_rows(args).map(|rows| limit_rows(rows, limit))
}

fn catalog_rows(args: CatalogArgs) -> Result<Vec<ExtEntry>, String> {
    // The same spelling `FrameworkService::slot` keys by: the index service looks a root up by its
    // exact string, so a slash or trailing-separator mismatch would find no config graph and the
    // Struts rows would come back empty while the slot itself was fine.
    let root = norm(&args.root);
    // One catalog is contributed by the HOST rather than by an extension: the beans an
    // allowlisted dependency declares are read out of jars, and the classpath and the
    // allowlist are the host's, not the Spring extension's — which sees this project's
    // sources and nothing else. Answered before the registry because no extension claims
    // this kind, so falling through would return an empty list rather than the answer.
    if args.kind == crate::library_beans::CATALOG_KIND {
        return Ok(crate::library_beans::catalog_entries(&root));
    }
    if args.kind == crate::struts_endpoints::CATALOG_KIND {
        return Ok(crate::struts_endpoints::catalog_entries(&root));
    }
    let mut rows = FrameworkService::global()
        .slot(&root)
        .map(|s| s.registry.catalog(&args.kind))
        .unwrap_or_default();
    // A BARE kind is the concept, not one framework's version of it — so the host's own
    // contributions join it too. `endpoints` is the case that matters: a half-migrated legacy
    // application answers URLs through both Struts actions and `@GetMapping`s, and a panel that
    // showed one of them would be lying about the other.
    if args.kind == "endpoints" {
        rows.extend(crate::struts_endpoints::catalog_entries(&root));
    }
    Ok(rows)
}

/// Args for [`bennu_ext_overview`] / [`bennu_spring_refresh`].
#[derive(Deserialize, schemars::JsonSchema)]
pub struct RootArgs {
    /// Absolute path to the project root.
    pub root: String,
}

/// What the frontend needs to decide whether to offer the framework tooling at all.
#[derive(Serialize, Default)]
pub struct ExtOverview {
    /// Ids of the extensions active for this project (`["spring"]`).
    pub extensions: Vec<String>,
    /// Whether every active extension has finished building its model.
    pub ready: bool,
    /// Headline counts, in display order.
    pub stats: Vec<ExtStat>,
    /// The property files the project declares, and which one resolves first.
    pub property_files: Vec<PropertyFileInfo>,
    pub active_property_file: Option<String>,
}

/// One `application*.yml` / `.properties`, for the picker.
#[derive(Serialize)]
pub struct PropertyFileInfo {
    /// Absolute path, forward-slashed.
    pub path: String,
    /// File name (`application-dev.yml`).
    pub name: String,
    /// Profile from the name, empty for the base file.
    pub profile: String,
    /// How many keys it declares.
    pub keys: usize,
}

/// The framework overview for a project: which extensions are active, their headline
/// counts, and the property-file picker's contents. Empty (not an error) for a project no
/// extension applies to — the frontend hides the tooling on that.
#[arbor_rpc::handler(mcp(
    name = "bennu_frameworks",
    title = "See which frameworks a project is built on",
    safety = read,
    description = "Report which frameworks Bennu recognises in a project and how much of each it found: Struts actions, Spring beans and properties, MyBatis mappers, JSP taglibs, Bevy systems. This is the fastest way to learn what an unfamiliar codebase actually is, and it is worth calling before reading source in a legacy enterprise project — in those stacks the behaviour lives in XML configuration rather than in the Java, so the file you would have opened first is often not where the answer is. An empty result means no extension recognised the project, not that the project is broken. If `ready` is false the scan is still running and the counts will grow.",
))]
fn bennu_ext_overview(_ctx: &BennuState, args: RootArgs) -> Result<ExtOverview, String> {
    let Some(slot) = FrameworkService::global().slot(&args.root) else {
        return Ok(ExtOverview::default());
    };
    let mut out = ExtOverview {
        extensions: slot.registry.ids().into_iter().map(str::to_string).collect(),
        ready: slot.registry.is_ready(),
        stats: slot.registry.stats(),
        ..ExtOverview::default()
    };
    // The host's own contribution (see `bennu_ext_catalog`). Present only when the allowlist
    // matched something that actually declares beans, so a project that configured nothing —
    // or configured a coordinate that turns out to have none — gets no button rather than a
    // door onto an empty list.
    let root = norm(&args.root);
    if let Some(stat) = crate::library_beans::stat(&root) {
        out.stats.push(stat);
    }
    // Likewise the Struts actions: the config graph is the index build's, so the count comes
    // from there rather than from an extension. `root` is normalised like the slot's key.
    if let Some(stat) = crate::struts_endpoints::stat(&root) {
        out.stats.push(stat);
    }
    if let Some(ext) = &slot.spring {
        let model = ext.model();
        out.property_files = model
            .props
            .files()
            .iter()
            .map(|f| PropertyFileInfo {
                path: f.path.clone(),
                name: f.name.clone(),
                profile: f.profile.clone(),
                keys: f.entries.len(),
            })
            .collect();
        out.active_property_file = model.props.active_path().map(str::to_string);
    }
    Ok(out)
}

/// Rebuild a project's framework model. Cheap to call — the frontend fires it after the
/// semantic index lands and after saving a file that could change the wiring.
#[arbor_rpc::handler]
fn bennu_spring_refresh(_ctx: &BennuState, args: RootArgs) -> Result<bool, String> {
    Ok(FrameworkService::global().refresh(&args.root))
}

/// Args for [`bennu_spring_set_property_file`].
#[derive(Deserialize)]
pub struct SetPropertyFileArgs {
    pub root: String,
    /// Absolute path of the file to resolve against first. `None` / empty clears the pin
    /// and falls back to the profile-less files.
    #[serde(default)]
    pub file: Option<String>,
}

/// Pin which `application*.yml` a project's `${…}` placeholders resolve against.
///
/// A launch-time choice the sources cannot reveal, so it is the user's to make. Persisted
/// per project in the bennu config (`spring_property_files`), applied to the live model
/// immediately — no reindex, since it changes no facts, only which file answers first.
#[arbor_rpc::handler]
fn bennu_spring_set_property_file(
    _ctx: &BennuState,
    args: SetPropertyFileArgs,
) -> Result<bool, String> {
    let chosen = args.file.filter(|f| !f.is_empty());
    let mut cfg = bennu_core::config::load();
    let key = norm(&args.root);
    match &chosen {
        Some(f) => {
            cfg.spring_property_files.insert(key, f.replace('\\', "/"));
        }
        None => {
            cfg.spring_property_files.remove(&key);
        }
    }
    bennu_core::config::save(&cfg)?;
    Ok(FrameworkService::global().pin_property_file(&args.root, chosen))
}

/// The typed models behind the catalogs, for the tools that need more than a display row
/// (`crate::model_tools`). Same slot, same lifetime rules as the handlers above.
pub(crate) fn spring_model_of(root: &str) -> Option<Arc<bennu_spring::prelude::SpringModel>> {
    FrameworkService::global().slot(root)?.spring.as_ref().map(|s| s.model())
}

/// The JPA model of a project, when the JPA extension is active.
pub(crate) fn jpa_model_of(root: &str) -> Option<Arc<bennu_jpa::prelude::JpaModel>> {
    FrameworkService::global().slot(root)?.jpa.as_ref().map(|j| j.model())
}

/// The rows of one catalog kind, exactly as `bennu_catalog` answers (host-contributed kinds included).
pub(crate) fn catalog_of(root: &str, kind: &str) -> Vec<ExtEntry> {
    catalog_rows(CatalogArgs { root: root.to_string(), kind: kind.to_string(), limit: None }).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_normalization_is_stable_across_separators() {
        assert_eq!(norm(r"C:\p\proj\"), "C:/p/proj");
        assert_eq!(norm("/p/proj"), "/p/proj");
    }

    #[test]
    fn a_limited_catalog_says_it_was_cut() {
        let rows = vec![ExtEntry::default(); 5];
        let cut = limit_rows(rows.clone(), Some(2));
        assert_eq!(cut.len(), 3);
        assert_eq!(cut[2].kind, "truncated");
        assert_eq!(limit_rows(rows.clone(), None).len(), 5);
        assert_eq!(limit_rows(rows, Some(5)).len(), 5);
    }

    /// The registry is what makes a caret query work on a **non-Java** project, and the bug it fixes
    /// was silent: the lookup used to go through the Java symbol index, which `bennu_open_project`
    /// only populates for a Java kind, so on a Cargo root every query here answered "no project owns
    /// this file" and therefore "no framework applies".
    #[test]
    fn a_registered_root_owns_its_files_and_the_innermost_one_wins() {
        // Distinct paths, so this does not depend on what another test registered.
        let outer = "/reg-test/workspace";
        let inner = "/reg-test/workspace/crates/thing";
        register_root(outer);
        register_root(inner);
        // Registering twice must not double up — a re-open of the same project is ordinary.
        register_root(outer);

        let svc = FrameworkService::global();
        assert_eq!(
            svc.root_for_file("/reg-test/workspace/content/core/i18n/en/menu.toml").as_deref(),
            Some(outer),
        );
        // The innermost registered root wins: a nested crate is its own project to anything asking.
        assert_eq!(
            svc.root_for_file("/reg-test/workspace/crates/thing/src/lib.rs").as_deref(),
            Some(inner),
        );
        // A prefix that is not a path prefix is not a match — `/reg-test/workspace` must not be read
        // as owning `/reg-test/workspace-other`.
        assert!(svc.root_for_file("/reg-test/workspace-other/src/lib.rs").is_none());
        assert!(svc.root_for_file("/reg-test/elsewhere/a.toml").is_none());
    }

    /// Following a dependency lands you in `~/.m2`, which is under no project — and until the
    /// vantage rule that meant the Maven extension answered nothing there, so the jump worked once
    /// and then the trail went cold.
    #[test]
    fn a_pom_outside_every_project_is_answered_from_the_project_on_screen() {
        let here = Some("/p/orders".to_string());
        let library = "/home/me/.m2/repository/org/springframework/spring-core/5.3.20/spring-core-5.3.20.pom";
        assert_eq!(vantage_of(library, here.clone()).as_deref(), Some("/p/orders"));
        // A pom by its real name too — a checkout somebody opened a file from, not a repository.
        assert_eq!(vantage_of("/elsewhere/pom.xml", here.clone()).as_deref(), Some("/p/orders"));
    }

    #[test]
    fn nothing_else_outside_a_project_gets_a_vantage() {
        let here = Some("/p/orders".to_string());
        // A source file from a jar has its own path, and a stray file is not worth guessing about.
        assert!(vantage_of("/elsewhere/src/Main.java", here.clone()).is_none());
        assert!(vantage_of("/elsewhere/notes.txt", here.clone()).is_none());
        // The name has to BE a pom, not merely mention one.
        assert!(vantage_of("/elsewhere/pom.xml.bak", here).is_none());
        // And with no project open there is no vantage to lend.
        assert!(vantage_of("/elsewhere/pom.xml", None).is_none());
    }

    #[test]
    fn only_markdown_under_an_i18n_directory_is_a_walked_document() {
        let md = |p: &str| is_i18n_document(Path::new(p), &p.to_ascii_lowercase());
        assert!(md("/p/presentazione/i18n/it/wiki/zaino.md"));
        assert!(!md("/p/README.md"));
        assert!(!md("/p/docs/design.md"));
        assert!(!md("/p/i18n/it/menu.toml"));
    }

    #[test]
    fn config_walk_splits_xml_from_property_resources_and_skips_build_output() {
        let dir = std::env::temp_dir().join(format!("bennu-spring-walk-{}", std::process::id()));
        let res = dir.join("src/main/resources");
        let target = dir.join("target/classes");
        std::fs::create_dir_all(&res).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(res.join("beans.xml"), "<beans/>").unwrap();
        std::fs::write(res.join("application.yml"), "a: 1").unwrap();
        std::fs::write(res.join("messages.properties"), "x=1").unwrap();
        std::fs::write(res.join("home.jsp"), "<html/>").unwrap();
        std::fs::write(target.join("application.yml"), "a: 2").unwrap();

        let walked = collect_config_files(&dir, true);
        let (xml, resources) = (&walked.xml, &walked.resources);
        assert_eq!(xml.len(), 1);
        assert_eq!(resources.len(), 2, "a message bundle is a resource; Spring filters its own");
        assert_eq!(walked.pages.len(), 1, "a page is neither xml nor a resource");
        assert!(resources.iter().any(|r| r.path.ends_with("application.yml")));
        assert!(
            !resources.iter().any(|r| r.path.to_string_lossy().contains("target")),
            "build output must not shadow the real config"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_files_are_normalized_to_lf_so_offsets_match_the_editor() {
        // The regression this guards: a CRLF `application.properties` gave every key an
        // offset one byte too large per preceding line, and go-to landed a line late.
        let dir = std::env::temp_dir().join(format!("bennu-spring-crlf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("application.properties"), "a=1\r\nb=2\r\nc=3\r\n").unwrap();

        let walked = collect_config_files(&dir, true);
        let text = &walked.resources[0].text;
        assert!(!text.contains('\r'), "the editor's buffer has no CR either");
        assert_eq!(text.find("c=3"), Some(8), "3 lines of 4 bytes, not of 5");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_root_that_is_not_a_directory_yields_no_slot() {
        assert!(FrameworkService::build("/definitely/not/a/real/root").is_none());
    }
}
