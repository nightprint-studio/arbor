//! Forms: Struts `<form-bean>`s, `ActionForm` classes and JSP forms, by property or type.

use std::path::PathBuf;

use bennu_commands::prelude::{Decls, FoundItem, Outcome};

use super::{absolute, contains, files_with, found, line_of, same_type, simple};

const FORM_SUPERTYPES: &[&str] = &["ActionForm", "ValidatorForm", "ValidatorActionForm", "DynaActionForm", "DynaValidatorForm", "ActionSupport"];

pub(super) fn answer(root: &str, decls: &Decls, property: Option<&str>, of_type: Option<&str>) -> Outcome {
    let mut items = Vec::new();
    let keep = |name: &str, ty: Option<&str>, form_type: &str| -> bool {
        let named = property.map_or(true, |p| contains(name, p));
        let typed = match (of_type, property) {
            (None, _) => true,
            // `di tipo X` with a property: the property's type; alone: the form's or one of its properties'
            (Some(t), Some(_)) => ty.is_some_and(|ty| same_type(ty, t)),
            (Some(t), None) => same_type(form_type, t) || ty.is_some_and(|ty| same_type(ty, t)),
        };
        named && typed
    };
    // Struts form beans
    for config in struts_configs(root) {
        let Ok(text) = std::fs::read_to_string(&config) else { continue };
        for bean in form_beans(&text) {
            let props: Vec<&(String, String, u32)> = bean.properties.iter().filter(|(n, t, _)| keep(n, Some(t), &bean.type_name)).collect();
            let whole = props.is_empty() && property.is_none() && of_type.is_some_and(|t| same_type(&bean.type_name, t));
            if props.is_empty() && !whole && (property.is_some() || of_type.is_some()) {
                continue;
            }
            let detail = if props.is_empty() { simple(&bean.type_name).to_string() } else { props.iter().map(|(n, t, _)| format!("{} {n}", simple(t))).collect::<Vec<_>>().join(", ") };
            items.push(FoundItem { label: format!("form-bean {}", bean.name), detail, file: config.to_string_lossy().replace('\\', "/"), line: Some(props.first().map_or(bean.line, |(_, _, l)| *l)) });
        }
    }
    // ActionForm classes
    for class in decls.classes.values().flatten().filter(|c| !c.library && c.supertypes.iter().any(|s| FORM_SUPERTYPES.contains(&simple(s)))) {
        let fields: Vec<&(String, String)> = class.fields.iter().filter(|(t, n)| keep(n, Some(t), &class.name)).collect();
        let whole = property.is_none() && of_type.is_some_and(|t| same_type(&class.name, t));
        if fields.is_empty() && !whole && (property.is_some() || of_type.is_some()) {
            continue;
        }
        let shown = if fields.is_empty() { class.fields.iter().take(6).collect::<Vec<_>>() } else { fields.clone() };
        let first = fields.first().map(|(_, n)| n.as_str());
        items.push(FoundItem {
            label: class.name.clone(),
            detail: shown.iter().map(|(t, n)| format!("{} {n}", simple(t))).collect::<Vec<_>>().join(", "),
            file: absolute(root, &class.file),
            line: first.and_then(|n| line_of(&absolute(root, &class.file), n)),
        });
    }
    // JSP forms (no types: only when none is asked)
    if of_type.is_none() {
        for jsp in files_with(root, &["jsp", "jspf"]) {
            for form in bennu_web::prelude::parse_jsp_forms_file(&jsp) {
                let fields: Vec<&str> = form.fields.iter().map(|f| f.name.as_str()).filter(|n| property.map_or(true, |p| contains(n, p))).collect();
                if fields.is_empty() && property.is_some() {
                    continue;
                }
                let file = jsp.to_string_lossy().replace('\\', "/");
                let line = std::fs::read_to_string(&jsp).ok().map(|t| t[..form.start.min(t.len())].lines().count() as u32);
                let name = jsp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                items.push(FoundItem { label: format!("{name} → {}", form.action.as_deref().unwrap_or("?")), detail: fields.join(", "), file, line });
            }
        }
    }
    let mut title = String::from("Form");
    if let Some(p) = property { title += &format!(" con «{p}»"); }
    if let Some(t) = of_type { title += &format!(" di tipo {t}"); }
    found(title, items, "form")
}

pub(super) struct FormBean {
    pub name: String,
    pub type_name: String,
    pub line: u32,
    /// `(name, type, line)` of its `<form-property>`s.
    pub properties: Vec<(String, String, u32)>,
}

pub(super) fn attr(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!("{name}="))? + name.len() + 1;
    let quote = tag[at..].chars().next()?;
    let rest = &tag[at + 1..];
    rest.find(quote).map(|end| rest[..end].to_string())
}

/// The `<form-bean>`s of a `struts-config.xml`, with their `<form-property>`s.
pub(super) fn form_beans(text: &str) -> Vec<FormBean> {
    let line_at = |offset: usize| text[..offset].lines().count().max(1) as u32;
    let mut beans: Vec<FormBean> = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find("<form-bean").map(|i| i + at) {
        // `<form-beans>`, the list, is not one of them
        if !text[start + "<form-bean".len()..].starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>') {
            at = start + 1;
            continue;
        }
        let tag_end = text[start..].find('>').map_or(text.len(), |i| start + i);
        let tag = &text[start..tag_end];
        let self_closing = tag.ends_with('/');
        let body_end = if self_closing { tag_end } else { text[tag_end..].find("</form-bean>").map_or(text.len(), |i| tag_end + i) };
        let mut properties = Vec::new();
        let mut p = tag_end;
        while let Some(ps) = text[p..body_end].find("<form-property").map(|i| i + p) {
            let pe = text[ps..].find('>').map_or(body_end, |i| ps + i);
            let ptag = &text[ps..pe];
            if let (Some(n), Some(t)) = (attr(ptag, "name"), attr(ptag, "type")) {
                properties.push((n, t, line_at(ps)));
            }
            p = pe;
        }
        if let (Some(name), Some(type_name)) = (attr(tag, "name"), attr(tag, "type")) {
            beans.push(FormBean { name, type_name, line: line_at(start), properties });
        }
        at = body_end.max(start + 1);
    }
    beans
}

pub(super) fn struts_configs(root: &str) -> Vec<PathBuf> {
    files_with(root, &["xml"]).into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("struts-config"))).collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_beans_and_their_properties() {
        let xml = "<struts-config>\n<form-beans>\n  <form-bean name=\"ordineForm\" type=\"it.app.OrdineForm\"/>\n  <form-bean name=\"ricerca\" type=\"org.apache.struts.action.DynaActionForm\">\n    <form-property name=\"codiceFiscale\" type=\"java.lang.String\"/>\n    <form-property name=\"dal\" type=\"java.util.Date\"/>\n  </form-bean>\n</form-beans>\n</struts-config>";
        let beans = form_beans(xml);
        assert_eq!(beans.len(), 2);
        assert_eq!((beans[0].name.as_str(), beans[0].line), ("ordineForm", 3));
        assert_eq!(beans[1].properties, vec![("codiceFiscale".into(), "java.lang.String".into(), 5), ("dal".into(), "java.util.Date".into(), 6)]);
    }

}
