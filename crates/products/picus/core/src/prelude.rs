//! Canonical entry point for `picus-core`'s public API.
//!
//! Workspace convention: call sites (in `picus-be`) reach this crate's surface
//! through `picus_core::prelude::...`. The submodules stay `pub` for rustdoc
//! navigation, but the prelude is the canonical call-site path.

pub use crate::state::PicusState;

pub use crate::config::{
    InsertionRule, PicusConfig, PicusEditorConfig, PicusEncodingConfig, PicusGenerationConfig,
    PicusQueryConfig, PicusWritingConfig, DEFAULT_ROW_LIMIT, ROW_LIMIT_RANGE,
};

pub use crate::connections::{
    connections_path, load_connections, save_connections, ConnectionFile, SessionPool,
};

pub use crate::digest::digest;

pub use crate::schema::SchemaCache;
pub use crate::scratch::{load_scratch, save_scratch, scratch_path, Scratch, ScratchTab};
pub use crate::scripts::{cache_key, CachedSource, ScriptCache, ScriptSnapshot};

pub use crate::format_style::{
    load_global_format, load_project_format, resolve_format, save_global_format,
    save_project_format,
};
