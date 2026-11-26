//! The Java classes a WSDL's schema stands for: one JAXB-annotated class per complex type, one enum per
//! enumerated simple type — written the way the project writes such classes.
//!
//! "The way the project writes them" is what the generation context knows: **Lombok** in the build means
//! `@Getter @Setter` and no hand-written accessors; no Lombok means the accessors are written out. The
//! `jakarta` / `javax` namespace follows the build too. Records are not an option here: JAXB cannot
//! bind them, and a model that does not unmarshal is worse than a verbose one.

use std::collections::BTreeSet;

use crate::code::{JavaFile, Lines};
use crate::names::{camel, is_identifier, java_string, pascal, upper_snake};
use crate::output::{GenFile, SourceRoot};
use crate::wsdl_schema::{xsd_java, ComplexType, FieldDecl, Schema, SimpleType};

const KEYWORDS: &[&str] = &[
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default", "do",
    "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if", "implements", "import",
    "instanceof", "int", "interface", "long", "native", "new", "package", "private", "protected", "public", "return",
    "short", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws", "transient", "try",
    "void", "volatile", "while", "true", "false", "null",
];

/// How the project writes a model class.
#[derive(Debug, Clone, Copy)]
pub struct ModelStyle {
    pub lombok: bool,
    /// `jakarta` | `javax`
    pub ee: &'static str,
}

/// What is written, and what it could not be.
#[derive(Debug, Default)]
pub struct Models {
    pub files: Vec<GenFile>,
    /// The class a root element is bound to, by element name.
    pub root_classes: Vec<(String, String)>,
    pub notes: Vec<String>,
}

fn field_name(name: &str) -> String {
    let n = camel(name);
    if n.is_empty() || !is_identifier(&n) || KEYWORDS.contains(&n.as_str()) {
        format!("{}Value", if n.is_empty() { "field".to_string() } else { n.trim_matches(|c: char| !c.is_alphanumeric()).to_string() })
    } else {
        n
    }
}

/// The Java type for a schema type name, and whether it is one of the schema's own classes.
fn java_type(schema: &Schema, ty: &str) -> String {
    if let Some(simple) = schema.simple.iter().find(|s| s.name == ty) {
        if simple.values.is_empty() {
            return xsd_java(&simple.base).map(str::to_string).unwrap_or_else(|| "String".to_string());
        }
        return pascal(ty);
    }
    if let Some(java) = xsd_java(ty) {
        return java.to_string();
    }
    if schema.complex.iter().any(|c| c.name == ty) {
        return pascal(ty);
    }
    "Object".to_string()
}

/// The type a field actually has, a `ref` followed to the element it points at.
fn resolved_type(schema: &Schema, field: &FieldDecl) -> String {
    match field.ty.strip_prefix("@ref:") {
        Some(element) => schema.elements.iter().find(|e| e.name == element).map(|e| e.ty.clone()).unwrap_or_else(|| "anyType".to_string()),
        None => field.ty.clone(),
    }
}

fn element_name(field: &FieldDecl) -> String {
    field.ty.strip_prefix("@ref:").map(str::to_string).unwrap_or_else(|| field.name.clone())
}

/// Every type reachable from `roots` (element names), in a stable order.
fn reachable(schema: &Schema, roots: &[String]) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut complex = BTreeSet::new();
    let mut simple = BTreeSet::new();
    let mut work: Vec<String> = roots.iter().map(|r| schema.elements.iter().find(|e| &e.name == r).map(|e| e.ty.clone()).unwrap_or_else(|| r.clone())).collect();
    while let Some(ty) = work.pop() {
        if schema.simple.iter().any(|s| s.name == ty) {
            simple.insert(ty);
            continue;
        }
        let Some(c) = schema.complex.iter().find(|c| c.name == ty) else { continue };
        if !complex.insert(ty.clone()) {
            continue;
        }
        if let Some(base) = &c.base {
            work.push(base.clone());
        }
        for f in &c.fields {
            work.push(resolved_type(schema, f));
        }
    }
    (complex, simple)
}

/// Classes for everything the `roots` (the request and response elements) bring in, in `package`.
pub fn models(schema: &Schema, roots: &[String], package: &str, style: ModelStyle) -> Models {
    let mut out = Models::default();
    let (complex, simple) = reachable(schema, roots);
    let mut bound_roots: Vec<(String, String)> = Vec::new();
    for r in roots {
        if let Some(e) = schema.elements.iter().find(|e| &e.name == r) {
            if complex.contains(&e.ty) {
                bound_roots.push((e.name.clone(), e.ty.clone()));
            }
        }
    }
    for name in &simple {
        if let Some(s) = schema.simple.iter().find(|s| &s.name == name).filter(|s| !s.values.is_empty()) {
            out.files.push(GenFile::java(SourceRoot::Main, package, &pascal(name), enum_text(s, package, style)));
        }
    }
    for name in &complex {
        if let Some(c) = schema.complex.iter().find(|c| &c.name == name) {
            let root = bound_roots.iter().find(|(_, t)| t == name).map(|(e, _)| e.as_str());
            out.files.push(GenFile::java(SourceRoot::Main, package, &pascal(name), class_text(schema, c, root, package, style)));
        }
    }
    out.root_classes = bound_roots.iter().map(|(e, t)| (e.clone(), pascal(t))).collect();
    if !schema.unresolved.is_empty() {
        out.notes.push(format!(
            "The schema refers to types it does not define here ({}): they are typed `Object`. A schema imported from another URL is not followed — paste it into the WSDL's `types` or generate those types with `wsimport`.",
            schema.unresolved.join(", ")
        ));
    }
    out
}

fn enum_text(s: &SimpleType, package: &str, style: ModelStyle) -> String {
    let mut f = JavaFile::new(package);
    let ee = style.ee;
    f.imports.extend([format!("{ee}.xml.bind.annotation.XmlEnum"), format!("{ee}.xml.bind.annotation.XmlEnumValue"), format!("{ee}.xml.bind.annotation.XmlType")]);
    f.body.line(format!("@XmlType(name = {})", java_string(&s.name)));
    f.body.line("@XmlEnum");
    f.body.block(format!("public enum {}", pascal(&s.name)), |l| {
        let mut taken: Vec<String> = Vec::new();
        for (i, value) in s.values.iter().enumerate() {
            let mut constant = upper_snake(value);
            if constant.is_empty() || !is_identifier(&constant) || KEYWORDS.contains(&constant.to_lowercase().as_str()) {
                constant = format!("VALUE_{}", i + 1);
            }
            while taken.contains(&constant) {
                constant.push('_');
            }
            taken.push(constant.clone());
            l.line(format!("@XmlEnumValue({}) {constant}{}", java_string(value), if i + 1 == s.values.len() { ";" } else { "," }));
        }
    });
    f.render()
}

fn class_text(schema: &Schema, c: &ComplexType, root: Option<&str>, package: &str, style: ModelStyle) -> String {
    let mut f = JavaFile::new(package);
    let ee = style.ee;
    let ns = schema.namespace.as_str();
    let ann = |n: &str| format!("{ee}.xml.bind.annotation.{n}");
    f.imports.extend([ann("XmlAccessType"), ann("XmlAccessorType"), ann("XmlType")]);

    if let Some(element) = root {
        f.imports.add(ann("XmlRootElement"));
        f.body.line(format!("@XmlRootElement(name = {}, namespace = {})", java_string(element), java_string(ns)));
    }
    f.body.line("@XmlAccessorType(XmlAccessType.FIELD)");
    f.body.line(format!("@XmlType(name = {}, namespace = {})", java_string(&c.name), java_string(ns)));
    if style.lombok {
        f.imports.extend(["lombok.Getter".to_string(), "lombok.Setter".to_string()]);
        f.body.line("@Getter");
        f.body.line("@Setter");
    }
    let extends = c.base.as_deref().filter(|b| schema.complex.iter().any(|x| x.name == *b)).map(|b| format!(" extends {}", pascal(b))).unwrap_or_default();

    let mut body = Lines::new();
    let mut accessors = Lines::new();
    for field in &c.fields {
        let ty = resolved_type(schema, field);
        let base = java_type(schema, &ty);
        let java = if field.many && !field.attribute { format!("List<{base}>") } else { base.clone() };
        let name = field_name(&element_name(field));
        let xml = java_string(&element_name(field));
        if field.attribute {
            f.imports.add(ann("XmlAttribute"));
            body.line(format!("@XmlAttribute(name = {xml}{})", if field.optional { "" } else { ", required = true" }));
        } else {
            f.imports.add(ann("XmlElement"));
            let mut parts = vec![format!("name = {xml}")];
            if schema.qualified {
                parts.push(format!("namespace = {}", java_string(ns)));
            }
            if !field.optional && !field.many {
                parts.push("required = true".to_string());
            }
            if field.nillable {
                parts.push("nillable = true".to_string());
            }
            body.line(format!("@XmlElement({})", parts.join(", ")));
        }
        match base.as_str() {
            "BigDecimal" => drop(f.imports.add("java.math.BigDecimal")),
            "BigInteger" => drop(f.imports.add("java.math.BigInteger")),
            "XMLGregorianCalendar" => drop(f.imports.add("javax.xml.datatype.XMLGregorianCalendar")),
            "QName" => drop(f.imports.add("javax.xml.namespace.QName")),
            _ => {}
        }
        if java.starts_with("List<") {
            f.imports.extend(["java.util.ArrayList".to_string(), "java.util.List".to_string()]);
            body.line(format!("private {java} {name} = new ArrayList<>();"));
        } else {
            body.line(format!("private {java} {name};"));
        }
        body.blank();
        if !style.lombok {
            let cap = pascal(&name);
            accessors.block(format!("public {java} get{cap}()"), |l| {
                l.line(format!("return {name};"));
            });
            accessors.blank();
            accessors.block(format!("public void set{cap}({java} {name})"), |l| {
                l.line(format!("this.{name} = {name};"));
            });
            accessors.blank();
        }
    }
    f.body.block(format!("public class {}{extends}", pascal(&c.name)), |l| {
        l.append(&body);
        l.append(&accessors);
    });
    f.render()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wsdl_schema::{parse_model, tests::WSDL};

    fn built(lombok: bool) -> Models {
        let m = parse_model(WSDL).unwrap();
        models(&m.schema, &["GetWeather".to_string(), "GetWeatherResponse".to_string()], "com.acme.model", ModelStyle { lombok, ee: "jakarta" })
    }

    fn file<'a>(m: &'a Models, name: &str) -> &'a str {
        &m.files.iter().find(|f| f.name == format!("{name}.java")).unwrap_or_else(|| panic!("no {name}: {:?}", m.files.iter().map(|f| &f.name).collect::<Vec<_>>())).text
    }

    #[test]
    fn every_type_the_request_and_response_reach_gets_a_class() {
        let m = built(false);
        let names: Vec<&str> = m.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Sky.java", "Forecast.java", "GetWeather.java", "Hour.java"]);
        assert_eq!(m.root_classes, [("GetWeather".to_string(), "GetWeather".to_string()), ("GetWeatherResponse".to_string(), "Forecast".to_string())]);
    }

    #[test]
    fn a_class_is_jaxb_annotated_with_the_namespace_and_the_right_types() {
        let t = file(&built(false), "Forecast").to_string();
        for needle in [
            "package com.acme.model;",
            "import jakarta.xml.bind.annotation.XmlRootElement;",
            "@XmlRootElement(name = \"GetWeatherResponse\", namespace = \"http://example.com/weather\")",
            "@XmlType(name = \"Forecast\"",
            "@XmlElement(name = \"Temperature\", namespace = \"http://example.com/weather\", required = true)",
            "private BigDecimal temperature;",
            "private Sky sky;",
            "private List<Hour> hours = new ArrayList<>();",
            "@XmlAttribute(name = \"source\")",
            "private String source;",
            "public BigDecimal getTemperature()",
            "public void setSky(Sky sky)",
        ] {
            assert!(t.contains(needle), "{needle} in\n{t}");
        }
        assert!(!t.contains("@Getter"), "{t}");
    }

    #[test]
    fn with_lombok_the_accessors_are_not_written() {
        let t = file(&built(true), "Forecast").to_string();
        assert!(t.contains("@Getter") && t.contains("@Setter") && t.contains("import lombok.Getter;"), "{t}");
        assert!(!t.contains("public BigDecimal getTemperature"), "{t}");
    }

    #[test]
    fn an_enumeration_becomes_an_enum_with_its_wire_values() {
        let t = file(&built(false), "Sky").to_string();
        assert!(t.contains("@XmlEnum") && t.contains("public enum Sky"), "{t}");
        assert!(t.contains("@XmlEnumValue(\"CLEAR\") CLEAR,") && t.contains("@XmlEnumValue(\"RAIN\") RAIN;"), "{t}");
    }

    #[test]
    fn dates_decimals_and_optional_elements_are_typed_and_marked() {
        let hour = file(&built(false), "Hour").to_string();
        assert!(hour.contains("import javax.xml.datatype.XMLGregorianCalendar;") && hour.contains("private XMLGregorianCalendar at;"), "{hour}");
        let request = file(&built(false), "GetWeather").to_string();
        assert!(request.contains("@XmlElement(name = \"Days\", namespace = \"http://example.com/weather\")"), "optional has no required: {request}");
        assert!(request.contains("private Integer days;"), "{request}");
    }

    #[test]
    fn the_javax_namespace_is_used_for_an_older_build() {
        let m = parse_model(WSDL).unwrap();
        let out = models(&m.schema, &["GetWeather".to_string()], "p", ModelStyle { lombok: false, ee: "javax" });
        assert!(out.files[0].text.contains("import javax.xml.bind.annotation.XmlType;"), "{}", out.files[0].text);
    }

    #[test]
    fn an_unresolved_type_is_an_object_and_the_output_says_so() {
        // The type is named from another schema and not defined here.
        let wsdl = WSDL
            .replace("type=\"tns:Hour\"", "type=\"ext:Hour\"")
            .replace("<xs:complexType name=\"Hour\"><xs:sequence><xs:element name=\"At\" type=\"xs:dateTime\"/></xs:sequence></xs:complexType>", "");
        let m = parse_model(&wsdl).unwrap();
        let out = models(&m.schema, &["GetWeatherResponse".to_string()], "p", ModelStyle { lombok: false, ee: "jakarta" });
        assert!(file(&out, "Forecast").contains("List<Object> hours"));
        assert!(out.notes.iter().any(|n| n.contains("Hour")), "{:?}", out.notes);
    }

    #[test]
    fn a_name_that_is_a_keyword_gets_a_usable_field() {
        assert_eq!(field_name("class"), "classValue");
        assert_eq!(field_name("Temperature"), "temperature");
    }
}
