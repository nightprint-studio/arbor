//! The aggregation seam: [`intentions_at`] runs every transform at the caret and returns the ones
//! that apply as [`Offer`]s. The editor calls this once (one BE round-trip) and renders one Alt+Enter
//! item per offer — adding a new intention is a single registration line here.

use crate::interface_fields::fields_to_getters;
use crate::log_param::parameterize_log_call;
use crate::np_equals::np_safe_equals;
use crate::{simplify, Edit};

/// The id of the intention that turns an interface's fields into abstract getters — what a short command
/// (`converti i field dell'interfaccia in getter`) asks the editor to run.
pub const INTERFACE_GETTERS: &str = "interface-fields-to-getters";
/// The same with `default` getters returning the fields' values.
pub const INTERFACE_DEFAULT_GETTERS: &str = "interface-fields-to-default-getters";

/// One applicable intention at the caret: a stable `id`, a human `label`, and the edit to apply
/// (replace `source[start..end]` with `replacement`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub label: String,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

fn offer(id: &str, label: &str, e: Edit) -> Offer {
    Offer { id: id.to_string(), label: label.to_string(), start: e.start, end: e.end, replacement: e.replacement }
}

/// Every intention applicable at byte `offset` in `source`, in a stable order. `blank_line_between_members`
/// is the Code Style's, for an intention that writes members (the interface getters).
pub fn intentions_at(source: &str, offset: usize, blank_line_between_members: bool) -> Vec<Offer> {
    let mut out = Vec::new();

    if let Some(rw) = parameterize_log_call(source, offset) {
        out.push(Offer {
            id: "log-parameterize".into(),
            label: "Replace concatenation with parameterized logging".into(),
            start: rw.start,
            end: rw.end,
            replacement: rw.replacement,
        });
    }
    if let Some(rw) = np_safe_equals(source, offset) {
        out.push(Offer {
            id: "np-equals".into(),
            label: "Flip to null-safe equals".into(),
            start: rw.start,
            end: rw.end,
            replacement: rw.replacement,
        });
    }
    if let Some(e) = simplify::simplify_size_check(source, offset) {
        out.push(offer("simplify-isempty", "Replace size check with isEmpty()", e));
    }
    if let Some(e) = simplify::simplify_boolean_compare(source, offset) {
        out.push(offer("simplify-boolean", "Simplify boolean comparison", e));
    }
    if let Some(e) = simplify::simplify_negated_comparison(source, offset) {
        out.push(offer("simplify-negated-cmp", "Simplify negated comparison", e));
    }
    // an interface whose fields were meant as its accessors: the abstract getters, or default ones keeping the values
    if let Some(e) = fields_to_getters(source, offset, false, blank_line_between_members) {
        out.push(offer(INTERFACE_GETTERS, "Convert the interface's fields to getters", e));
    }
    if let Some(e) = fields_to_getters(source, offset, true, blank_line_between_members) {
        out.push(offer(INTERFACE_DEFAULT_GETTERS, "Convert the interface's fields to default getters", e));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_the_applicable_intention() {
        let src = "if (list.size() == 0) {";
        let offers = intentions_at(src, src.find("size").unwrap(), false);
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].id, "simplify-isempty");
        let o = &offers[0];
        let out = format!("{}{}{}", &src[..o.start], o.replacement, &src[o.end..]);
        assert_eq!(out, "if (list.isEmpty()) {");
    }

    #[test]
    fn nothing_applies_off_a_plain_statement() {
        assert!(intentions_at("int x = 1;", 4, false).is_empty());
    }

    #[test]
    fn an_interface_with_fields_offers_both_getter_forms() {
        let src = "interface Plico {\n    String nome;\n}";
        let ids: Vec<String> = intentions_at(src, src.find("nome").unwrap(), false).into_iter().map(|o| o.id).collect();
        assert_eq!(ids, [INTERFACE_GETTERS, INTERFACE_DEFAULT_GETTERS]);
    }

    #[test]
    fn np_equals_still_flows_through() {
        let src = r#"if (s.equals("x")) {"#;
        let offers = intentions_at(src, src.find("equals").unwrap(), false);
        assert!(offers.iter().any(|o| o.id == "np-equals"));
    }
}
