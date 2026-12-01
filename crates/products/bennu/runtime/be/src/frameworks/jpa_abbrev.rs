//! Emmet for queries in Java: what an abbreviation at the caret expands to, and what to offer
//! inside it — from one call, so the preview and the popup can never disagree about the line.
//!
//! Everything is `bennu-jpa`'s ([`bennu_jpa::abbrev`]): where an abbreviation may stand (a query
//! string, a line of its own in a repository), the schema it is read against (the entities), and
//! the refusal when it does not expand. This only finds the project's model for the file.

use bennu_core::prelude::BennuState;
use bennu_jpa::abbrev::{at_caret, candidates_at, CandidateKind};
use serde::{Deserialize, Serialize};

use super::FrameworkService;

#[derive(Deserialize)]
pub struct AbbrevArgs {
    pub file: String,
    pub source: String,
    /// UTF-8 byte offset of the caret.
    pub offset: usize,
}

#[derive(Serialize)]
pub struct AbbrevOption {
    pub label: String,
    pub detail: String,
    /// `verb` / `entity` / `field` / `relation` / `operator`.
    pub kind: &'static str,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AbbrevView {
    /// Is there an abbreviation under the caret at all? Everything else is empty when not.
    pub is_abbreviation: bool,
    /// Byte range the expansion replaces.
    pub start: usize,
    pub end: usize,
    /// The query (escaped for the string it goes in) or the whole repository method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Why it does not expand, for the person typing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The part of the word under the caret a pick replaces.
    pub prefix: String,
    pub options: Vec<AbbrevOption>,
}

fn kind_name(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Verb => "verb",
        CandidateKind::Entity => "entity",
        CandidateKind::Field => "field",
        CandidateKind::Relation => "relation",
        CandidateKind::Operator => "operator",
    }
}

/// The abbreviation under the caret in a Java file: its expansion (or why not) and its completions.
/// Not an abbreviation — or no JPA in the project — is `isAbbreviation: false`, never an error: this
/// is asked as the caret settles in any Java buffer.
#[arbor_rpc::handler]
fn bennu_jpa_abbrev(_ctx: &BennuState, args: AbbrevArgs) -> Result<AbbrevView, String> {
    let Some(ext) = FrameworkService::global().slot_for_file(&args.file).and_then(|s| s.jpa.clone()) else {
        return Ok(AbbrevView::default());
    };
    let model = ext.model();
    let file = args.file.replace('\\', "/");
    let source = args.source.as_str();
    let offset = floor_char_boundary(source, args.offset);
    let mut view = match at_caret(&model, &file, source, offset) {
        Ok(None) => return Ok(AbbrevView::default()),
        Ok(Some(r)) => AbbrevView { is_abbreviation: true, start: r.start, end: r.end, text: Some(r.text), ..Default::default() },
        Err(error) => {
            let site = bennu_jpa::abbrev::site_at(&model, &file, source, offset);
            let (start, end) = site.map_or((offset, offset), |s| (s.start, s.end));
            AbbrevView { is_abbreviation: true, start, end, error: Some(error), ..Default::default() }
        }
    };
    if let Some((prefix, options)) = candidates_at(&model, &file, source, offset) {
        view.prefix = prefix;
        view.options = options
            .into_iter()
            .map(|c| AbbrevOption { label: c.label, detail: c.detail, kind: kind_name(c.kind) })
            .collect();
    }
    Ok(view)
}

/// `offset` walked back to a character boundary: an editor counting differently must not panic this.
fn floor_char_boundary(source: &str, offset: usize) -> usize {
    let mut at = offset.min(source.len());
    while !source.is_char_boundary(at) {
        at -= 1;
    }
    at
}
