//! A service a run launched saying it is up: `Started OrderApplication in 4.2 seconds`, `Server startup in 1200 ms`.
//!
//! Read off the run's own console, once per run, and announced as `arbor://bennu/run-ready` — what "dimmi quando il
//! microservizio è partito" waits for. Only the banners the usual servers print are known; a program that prints
//! none of them is never "ready", which is right: there is nothing to tell it from one still starting.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use arbor_ipc::prelude::EventSink;
use serde_json::{json, Value};

/// The run said it is up — carries `run_id`, `root`, `label`, `command`.
pub(crate) const EVT_RUN_READY: &str = "arbor://bennu/run-ready";

/// The pieces a start-up banner is made of: every one of a row must be on the line.
const BANNERS: &[&[&str]] = &[
    // Spring Boot: `Started OrderApplication in 4.2 seconds (process running for 5.1)`
    &["Started ", " in ", " seconds"],
    // Tomcat: `Server startup in 1234 ms` / `Server startup in [1234] milliseconds`
    &["Server startup in"],
    // Quarkus: `… started in 1.2s. Listening on: http://localhost:8080`
    &["started in", "Listening on"],
    // Micronaut: `Startup completed in 812ms. Server Running: http://localhost:8080`
    &["Startup completed in"],
    // Jetty: `Started Server@1a2b3c{STARTING}[11.0.15,sto=0] @1234ms` / `Started oejs.Server@…`
    &["Started ", "Server@"],
    // WildFly: `WFLYSRV0025: WildFly Full 30.0.0.Final … started in 4321ms`
    &["WFLYSRV0025"],
    // Vite / Next.js: `VITE v5.0.0  ready in 300 ms`, `✓ Ready in 1.2s`
    &["ready in ", "ms"],
    &["Ready in "],
];

/// Whether `line` is a server saying it has started.
pub(crate) fn says_started(line: &str) -> bool {
    BANNERS.iter().any(|parts| parts.iter().all(|p| line.contains(p)))
}

/// One run's watch on its own console: announces the first banner, never a second.
pub(crate) struct Readiness {
    said: AtomicBool,
    payload: Value,
}

impl Readiness {
    pub(crate) fn new(run_id: &str, root: &str, label: &str, command: &str) -> Arc<Self> {
        Arc::new(Self {
            said: AtomicBool::new(false),
            payload: json!({ "run_id": run_id, "root": root, "label": label, "command": command }),
        })
    }

    /// The run's label, as it was started.
    pub(crate) fn label(&self) -> &str {
        self.payload.get("label").and_then(Value::as_str).unwrap_or("")
    }

    pub(crate) fn line(&self, text: &str, sink: &dyn EventSink) {
        if !self.said.load(Ordering::Relaxed) && says_started(text) && !self.said.swap(true, Ordering::Relaxed) {
            sink.emit(EVT_RUN_READY, self.payload.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::says_started;

    #[test]
    fn the_usual_servers_are_heard_starting() {
        assert!(says_started("2026-11-30 INFO  o.a.OrderApplication : Started OrderApplication in 4.215 seconds (process running for 5.1)"));
        assert!(says_started("INFO: Server startup in 1234 ms"));
        assert!(says_started("org.apache.catalina.startup.Catalina.start Server startup in [2311] milliseconds"));
        assert!(says_started("orders 1.0 on JVM (powered by Quarkus 3.6) started in 1.204s. Listening on: http://localhost:8080"));
        assert!(says_started("Startup completed in 812ms. Server Running: http://localhost:8080"));
        assert!(says_started("  VITE v5.0.0  ready in 300 ms"));
    }

    #[test]
    fn ordinary_lines_are_not() {
        assert!(!says_started("Started building the project"));
        assert!(!says_started("[INFO] BUILD SUCCESS"));
        assert!(!says_started("Tests run: 12, Failures: 0"));
    }
}
