//! Arbor — Tauri shell entry point.
//!
//! Today `src-tauri` is the **broker + UI container** for the products
//! (Corvus/Git, merula/Music, the File Explorer, …) and is moving toward a
//! JetBrains-Toolbox-like **launcher** (see `window/launcher.rs`). The heavy
//! lifting lives in submodules:
//!
//! - [`app_state`] — the process-wide [`AppState`] managed by Tauri.
//! - [`setup`] — Tauri builder construction + first-run wiring.
//! - [`handlers`] — the `invoke_handlers!` command-registration macro.
//! - [`window`] — the native window lifecycles.
//!
//! [`run`] just stitches those together.

mod app_ctx;
mod attention;
mod app_state;
mod error;
mod handlers;
// merula is fully out-of-process (state + audio substrate in `merula-core`, served
// by the `merula-be` child). The shell keeps only the facade-free launcher-boot
// legacy-storage migration.
mod merula_boot;
mod process_ext;
mod platform;
mod efficiency;
mod taskbar_icon_refresh;
mod git;
mod ide;
mod commands;
mod auth;
mod plugin;
mod config;
mod profile;
mod terminal;
mod jobs;
mod plugin_assets;
mod plugin_host_commands;
mod plugin_logs;
// The effects a wasm extension's host calls turn into. `arbor-plugin-wasm` owns the rules —
// which package may reach what, and in which order — and none of the reaching; this is the
// half that touches the keychain and the network.
mod plugin_wasm;
// Routing a call to the wasm extension that provides the requested interface, and reporting
// plainly when none does.
mod ext;
mod pipeline;
mod git_provider;
mod provider_connect;
mod branding;
mod deep_link;
mod studio;
mod marketplace;
mod ipc;
// The AI tool surface (MCP): the loopback endpoint, the permission model that gates it,
// and the log of what it did. The protocol itself is `arbor-mcp`; this is the half that
// knows what Arbor is and what the user allowed.
mod mcp;
mod native_menu;
mod setup;
mod window;
mod watch;

pub use app_state::AppState;

// ---------------------------------------------------------------------------
// Tauri entry point
// ---------------------------------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Before any thread or child exists: every backend, and every process they start, inherits it.
    arbor_process_ext::prelude::widen_process_path();
    setup::init_tracing();
    setup::build_builder()
        .invoke_handler(crate::invoke_handlers!())
        .run(tauri::generate_context!())
        .expect("error while running arbor");
}
