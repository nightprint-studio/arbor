//! Canonical entry point for `bennu-proto`'s public API.
//!
//! Workspace convention: call sites (in `bennu-be`, and any future in-process
//! consumer) reach this crate's surface through `bennu_proto::prelude::...`. The
//! `contract` and `lsp` submodules stay `pub` for rustdoc navigation, but the prelude is
//! the canonical call-site path.

pub use crate::contract::{
    Breakpoint, BreakpointStatus, BuildDiagnostic, BuildResult, PatinaBuildDiagnostic, PatinaBuildReport, PatinaBuildSchema, CapabilityHit, CapabilitySet,
    HotswapChange, HotswapFailure, HotswapResult, HotswapStatus,
    ClassEntry, CompletionItem, DebugConfig, DebugDump, DebugPause, DebugStatus, DebugValue, ReturnedValue, StopDetail, StoppedThread,
    DeclarationTarget, Diagnostic, DocFormat, EncodingIssue, EnvVar, ExceptionBreakpoint, FileContents,
    FileDiagnostics, FileStamp, FileValidationStat, FindHit, FormAnalysis, StackFrame,
    ERR_EXTERNALLY_MODIFIED,
    FormFieldInfo, FormInfo, HoverInfo, IndexEntry, IndexStats,
    JdkStatus, JspActionBinding, JspActionOption, JspNav, MemberOrigin, PropertyLintHit,
    InheritedMember, InheritedSource, JdkInfo, MainClassEntry, ProjectInfo, ProjectKind,
    ProjectValidationResult,
    AddParameterPreview, RenameApplyResult, RenameEdit, RenameFileEdits, RenameFileMove, RenamePreview, RunConfig, RunConfigSet, RunHandle, SnippetStop, SpellHit,
    SpellStatus, TomcatResource, TomcatRunConfig,
    TodoItem, TreeNode, UsageHit, UsagesResult, ValidationContext, WriteResult,
};
// The severity strings a `Diagnostic` carries, as a module so a call site reads
// `severity::WEAK` rather than importing five look-alike constants.
pub use crate::contract::severity;
pub use crate::lsp::{
    LspAction, LspDiagnostic, LspFold, LspHighlight, LspLens, LspMacroExpansion, LspRelated,
    LspServerInfo, LspSignature, LspStatus, LspSymbol, LspToken, SourceEdit,
};
// The call / type hierarchy, which both engines produce — see `crate::hierarchy`.
pub use crate::hierarchy::{HierarchyCallSite, HierarchyNode};
