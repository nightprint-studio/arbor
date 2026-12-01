//! Struts 1 wiring, read from `struts-config*.xml`, `validation*.xml`, the JSPs and the form classes: which JSPs
//! submit a form, which form properties no rule validates, which actions lead nowhere.

use std::collections::HashSet;

use bennu_commands::prelude::{FoundItem, Lookup, Outcome};

use super::forms::{attr, form_beans, struts_configs, FormBean};
use super::model::java_files;
use super::{files_with, found, simple};

pub(super) fn answer(root: &str, lookup: &Lookup) -> Outcome {
    let configs: Vec<(String, String)> = struts_configs(root)
        .into_iter()
        .filter_map(|p| Some((p.to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&p).ok()?)))
        .collect();
    match lookup {
        Lookup::StrutsJsps { form } => found(format!("JSP che inviano {form}"), jsps(root, &configs, form), "JSP"),
        Lookup::StrutsUnvalidated { form } => {
            let title = form.as_deref().map(|f| format!("Campi di {f} senza validazione")).unwrap_or_else(|| "Campi dei form senza validazione".into());
            found(title, unvalidated(root, &configs, form.as_deref()), "campo")
        }
        Lookup::StrutsBareActions => found("Action senza forward".into(), bare_actions(&configs), "action"),
        _ => unreachable!(),
    }
}

/// One element of an XML text: its opening tag (attributes), its body (empty when self-closing), where it starts.
pub(super) struct Element<'a> {
    pub tag: &'a str,
    pub body: &'a str,
    pub at: usize,
}

/// Every `<name …>` of `text` (not `<names>`), with its body up to `</name>`.
pub(super) fn elements<'a>(text: &'a str, name: &str) -> Vec<Element<'a>> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find(&open).map(|i| i + at) {
        at = start + 1;
        if !text[start + open.len()..].starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>') {
            continue;
        }
        let tag_end = text[start..].find('>').map_or(text.len(), |i| start + i);
        let tag = &text[start..tag_end];
        let body = if tag.ends_with('/') { "" } else { text[tag_end..].find(&close).map_or("", |i| &text[tag_end + 1..tag_end + i]) };
        out.push(Element { tag, body, at: start });
    }
    out
}

fn line_at(text: &str, offset: usize) -> u32 {
    text[..offset.min(text.len())].lines().count().max(1) as u32
}

/// An action path as a form's `action=` writes it and as the config declares it: `/salvaOrdine`, `salvaOrdine.do`.
fn action_key(path: &str) -> String {
    path.trim().trim_start_matches('/').trim_end_matches(".do").to_lowercase()
}

/// The form beans a question names: by bean name, or by the simple name of its type.
fn beans_named<'a>(beans: &'a [(String, FormBean)], form: &str) -> Vec<&'a (String, FormBean)> {
    beans.iter().filter(|(_, b)| b.name.eq_ignore_ascii_case(form) || simple(&b.type_name).eq_ignore_ascii_case(form)).collect()
}

fn all_beans(configs: &[(String, String)]) -> Vec<(String, FormBean)> {
    configs.iter().flat_map(|(path, text)| form_beans(text).into_iter().map(move |b| (path.clone(), b))).collect()
}

/// The JSPs whose `<html:form action>` posts to an action that takes the form.
fn jsps(root: &str, configs: &[(String, String)], form: &str) -> Vec<FoundItem> {
    let beans = all_beans(configs);
    let names: HashSet<String> = beans_named(&beans, form).iter().map(|(_, b)| b.name.to_lowercase()).collect();
    let actions: HashSet<String> = configs
        .iter()
        .flat_map(|(_, text)| elements(text, "action"))
        .filter(|a| attr(a.tag, "name").is_some_and(|n| names.contains(&n.to_lowercase())))
        .filter_map(|a| attr(a.tag, "path").map(|p| action_key(&p)))
        .collect();
    let mut out = Vec::new();
    for jsp in files_with(root, &["jsp", "jspf"]) {
        let file = jsp.to_string_lossy().replace('\\', "/");
        let Ok(text) = std::fs::read_to_string(&jsp) else { continue };
        for f in bennu_web::prelude::parse_jsp_forms(&text) {
            let Some(action) = f.action.as_deref() else { continue };
            if actions.contains(&action_key(action)) {
                let name = file.rsplit('/').next().unwrap_or(&file).to_string();
                out.push(FoundItem { label: name, detail: format!("→ {action} · {} campi", f.fields.len()), file: file.clone(), line: Some(line_at(&text, f.start)) });
            }
        }
    }
    out
}

/// The properties of each form (a dynamic form's `<form-property>`s, a form class's fields) that no `<field
/// property>` of a `validation*.xml` `<form name>` checks.
fn unvalidated(root: &str, configs: &[(String, String)], form: Option<&str>) -> Vec<FoundItem> {
    let beans = all_beans(configs);
    let chosen: Vec<&(String, FormBean)> = match form {
        Some(f) => beans_named(&beans, f),
        None => beans.iter().collect(),
    };
    let rules: Vec<String> = files_with(root, &["xml"])
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("validation")))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect();
    let validated = |bean: &str| -> HashSet<String> {
        rules
            .iter()
            .flat_map(|text| elements(text, "form"))
            .filter(|f| attr(f.tag, "name").is_some_and(|n| n.eq_ignore_ascii_case(bean)))
            .flat_map(|f| elements(f.body, "field").into_iter().filter_map(|x| attr(x.tag, "property")).collect::<Vec<_>>())
            .collect()
    };
    let classes = java_files(root);
    let mut out = Vec::new();
    for (config, bean) in chosen {
        let checked = validated(&bean.name);
        // a dynamic form's properties are in the config; a form class's are its fields
        let properties: Vec<(String, String, String, u32)> = if !bean.properties.is_empty() {
            bean.properties.iter().map(|(n, t, l)| (n.clone(), t.clone(), config.clone(), *l)).collect()
        } else {
            let class = simple(&bean.type_name).to_string();
            classes
                .iter()
                .flat_map(|f| f.types().filter(|t| t.name == class).flat_map(|t| t.fields.iter().filter(|x| !x.is_static).map(|x| (x.name.clone(), x.type_text.clone(), f.path.clone(), x.span.map(|s| f.line_at(s.start)).unwrap_or(1)))).collect::<Vec<_>>())
                .collect()
        };
        for (name, ty, file, line) in properties.into_iter().filter(|(n, ..)| !checked.contains(n)) {
            out.push(FoundItem { label: format!("{}.{name}", bean.name), detail: format!("{} · nessuna regola in validation.xml", simple(&ty)), file, line: Some(line) });
        }
    }
    out
}

/// Actions with no `<forward>` of their own, no `input` and no `forward` attribute: once they run, nowhere to go.
fn bare_actions(configs: &[(String, String)]) -> Vec<FoundItem> {
    let mut out = Vec::new();
    for (file, text) in configs {
        for a in elements(text, "action") {
            let leads = a.body.contains("<forward") || attr(a.tag, "forward").is_some() || attr(a.tag, "input").is_some() || attr(a.tag, "include").is_some();
            if !leads {
                let path = attr(a.tag, "path").unwrap_or_default();
                let class = attr(a.tag, "type").map(|t| simple(&t).to_string()).unwrap_or_default();
                out.push(FoundItem { label: path, detail: class, file: file.clone(), line: Some(line_at(text, a.at)) });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "<struts-config>\n<form-beans>\n  <form-bean name=\"ordineForm\" type=\"it.app.OrdineForm\"/>\n  <form-bean name=\"ricerca\" type=\"org.apache.struts.action.DynaActionForm\">\n    <form-property name=\"cf\" type=\"java.lang.String\"/>\n    <form-property name=\"dal\" type=\"java.util.Date\"/>\n  </form-bean>\n</form-beans>\n<action-mappings>\n  <action path=\"/salvaOrdine\" name=\"ordineForm\" type=\"it.app.SalvaAction\">\n    <forward name=\"ok\" path=\"/ok.jsp\"/>\n  </action>\n  <action path=\"/cerca\" name=\"ricerca\" type=\"it.app.CercaAction\"/>\n</action-mappings>\n</struts-config>";

    #[test]
    fn elements_and_their_bodies() {
        let actions = elements(CONFIG, "action");
        assert_eq!(actions.len(), 2, "`<action-mappings>` is not an action");
        assert!(actions[0].body.contains("<forward"));
        assert_eq!(actions[1].body, "");
        assert_eq!(elements(CONFIG, "form-bean").len(), 2, "`<form-beans>` is not one");
    }

    #[test]
    fn actions_that_lead_nowhere() {
        let bare = bare_actions(&[("C:/p/struts-config.xml".into(), CONFIG.into())]);
        assert_eq!(bare.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["/cerca"]);
        assert_eq!(bare[0].line, Some(13));
    }

    #[test]
    fn action_paths_compare_as_forms_write_them() {
        assert_eq!(action_key("/salvaOrdine"), action_key("salvaOrdine.do"));
    }
}
