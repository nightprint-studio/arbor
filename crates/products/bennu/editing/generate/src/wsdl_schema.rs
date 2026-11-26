//! A WSDL read as a *model*: its operations, and the XML Schema types they send and receive.
//!
//! [`crate::soap`] reads just enough of a WSDL for a client's plumbing (address, port, `SOAPAction`).
//! This reads the rest — the `<types>` — so the generator can write the request envelope for an
//! operation, and the Java classes that stand for it, instead of asking for them to be pasted.
//!
//! Scope, said once: **document/literal** services (the overwhelming majority, and what `wsimport`
//! and Spring-WS assume), with the schema inline in the WSDL. A schema pulled in by `xsd:import` /
//! `xsd:include` from another URL is not followed; what refers to it is typed `Object` and the output
//! says so. `rpc` style operations (no schema element behind a message part) are listed and not modelled.

use bennu_xml::prelude::Doc;

use crate::names::pascal;

/// One operation of the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub name: String,
    /// The schema element the request message carries (`GetWeather`), when the message is `element`-typed.
    pub input: Option<String>,
    pub output: Option<String>,
    pub action: String,
}

/// One field of a complex type: an element or an attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDecl {
    pub name: String,
    /// The type's local name (`string`, `Address`), or a name made up for an anonymous one.
    pub ty: String,
    /// `minOccurs` is 0.
    pub optional: bool,
    /// `maxOccurs` above 1, or `unbounded`.
    pub many: bool,
    pub nillable: bool,
    pub attribute: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComplexType {
    pub name: String,
    pub fields: Vec<FieldDecl>,
    /// `extension base="…"`, a type of this schema.
    pub base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SimpleType {
    pub name: String,
    pub base: String,
    /// The `enumeration` values; empty for a plain restriction.
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementDecl {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, Default)]
pub struct Schema {
    pub namespace: String,
    /// `elementFormDefault="qualified"`: local elements are in the namespace too.
    pub qualified: bool,
    pub elements: Vec<ElementDecl>,
    pub complex: Vec<ComplexType>,
    pub simple: Vec<SimpleType>,
    /// Types named but not defined here (an import that was not followed).
    pub unresolved: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct WsdlModel {
    pub operations: Vec<Operation>,
    pub schema: Schema,
}

fn attr<'a>(doc: &'a Doc, tag: usize, name: &str) -> Option<&'a str> {
    doc.scan().tags.get(tag)?.attrs.iter().find(|a| a.name == name).map(|a| a.value.as_str())
}

/// `tns:Foo` → `Foo`.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn occurs(doc: &Doc, tag: usize) -> (bool, bool) {
    let optional = attr(doc, tag, "minOccurs") == Some("0");
    let many = attr(doc, tag, "maxOccurs").is_some_and(|m| m == "unbounded" || m.parse::<u32>().is_ok_and(|n| n > 1));
    (optional, many)
}

/// The fields of a `sequence` / `all` / `choice` and of what a `complexContent` extends.
fn read_fields(doc: &Doc, owner: &str, node: usize, type_name: &mut Vec<ComplexType>, out: &mut ComplexType) {
    for child in doc.children(node) {
        match doc.name(child) {
            "sequence" | "all" | "choice" | "group" => read_fields(doc, owner, child, type_name, out),
            "complexContent" | "simpleContent" => read_fields(doc, owner, child, type_name, out),
            "extension" | "restriction" => {
                if let Some(base) = attr(doc, child, "base") {
                    if doc.name(node) == "complexContent" && !base.ends_with("anyType") {
                        out.base = Some(local(base).to_string());
                    }
                }
                read_fields(doc, owner, child, type_name, out);
            }
            "element" => {
                let (optional, many) = occurs(doc, child);
                let nillable = attr(doc, child, "nillable") == Some("true");
                let name = attr(doc, child, "name").or_else(|| attr(doc, child, "ref").map(local)).unwrap_or_default().to_string();
                if name.is_empty() {
                    continue;
                }
                let ty = match attr(doc, child, "type") {
                    Some(t) => local(t).to_string(),
                    None => match doc.child(child, "complexType") {
                        // An anonymous type becomes a class of its own, named after what holds it.
                        Some(inline) => {
                            let nested = format!("{}{}", pascal(owner), pascal(&name));
                            let mut c = ComplexType { name: nested.clone(), ..ComplexType::default() };
                            read_fields(doc, &nested, inline, type_name, &mut c);
                            type_name.push(c);
                            nested
                        }
                        None => match attr(doc, child, "ref") {
                            // A reference is resolved later, by the name of the element it points at.
                            Some(r) => format!("@ref:{}", local(r)),
                            None => "anyType".to_string(),
                        },
                    },
                };
                out.fields.push(FieldDecl { name, ty, optional, many, nillable, attribute: false });
            }
            "attribute" => {
                let name = attr(doc, child, "name").unwrap_or_default().to_string();
                if name.is_empty() {
                    continue;
                }
                let ty = attr(doc, child, "type").map(|t| local(t).to_string()).unwrap_or_else(|| "string".to_string());
                out.fields.push(FieldDecl {
                    name,
                    ty,
                    optional: attr(doc, child, "use") != Some("required"),
                    many: false,
                    nillable: false,
                    attribute: true,
                });
            }
            _ => {}
        }
    }
}

fn read_schema(doc: &Doc, node: usize, schema: &mut Schema) {
    if schema.namespace.is_empty() {
        schema.namespace = attr(doc, node, "targetNamespace").unwrap_or_default().to_string();
        schema.qualified = attr(doc, node, "elementFormDefault") == Some("qualified");
    }
    for child in doc.children(node) {
        let Some(name) = attr(doc, child, "name").map(str::to_string) else { continue };
        match doc.name(child) {
            "element" => {
                let ty = match attr(doc, child, "type") {
                    Some(t) => local(t).to_string(),
                    None => match doc.child(child, "complexType") {
                        // `<element name="X"><complexType>…` — the element is its own type.
                        Some(inline) => {
                            let mut c = ComplexType { name: name.clone(), ..ComplexType::default() };
                            let mut nested = Vec::new();
                            read_fields(doc, &name, inline, &mut nested, &mut c);
                            schema.complex.extend(nested);
                            schema.complex.push(c);
                            name.clone()
                        }
                        None => "anyType".to_string(),
                    },
                };
                schema.elements.push(ElementDecl { name, ty });
            }
            "complexType" => {
                let mut c = ComplexType { name: name.clone(), ..ComplexType::default() };
                let mut nested = Vec::new();
                read_fields(doc, &name, child, &mut nested, &mut c);
                schema.complex.extend(nested);
                schema.complex.push(c);
            }
            "simpleType" => {
                let restriction = doc.child(child, "restriction");
                let base = restriction.and_then(|r| attr(doc, r, "base")).map(local).unwrap_or("string").to_string();
                let values = restriction
                    .map(|r| doc.children(r).into_iter().filter(|&e| doc.name(e) == "enumeration").filter_map(|e| attr(doc, e, "value").map(str::to_string)).collect())
                    .unwrap_or_default();
                schema.simple.push(SimpleType { name, base, values });
            }
            _ => {}
        }
    }
}

/// The model of a WSDL document.
pub fn parse_model(source: &str) -> Result<WsdlModel, String> {
    let doc = Doc::new(source);
    let root = doc.root().ok_or("There is no XML element in the WSDL")?;
    if !matches!(doc.name(root), "definitions" | "description") {
        return Err(format!("The root element is `{}`, not a WSDL `definitions`", doc.name(root)));
    }
    let mut model = WsdlModel::default();

    if let Some(types) = doc.child(root, "types") {
        for schema in doc.children(types).into_iter().filter(|&s| doc.name(s) == "schema") {
            read_schema(&doc, schema, &mut model.schema);
        }
    }

    // Message name → the schema element of its one part.
    let mut messages: Vec<(String, String)> = Vec::new();
    for m in doc.children(root).into_iter().filter(|&m| doc.name(m) == "message") {
        let name = attr(&doc, m, "name").unwrap_or_default().to_string();
        if let Some(element) = doc.children(m).into_iter().find_map(|p| attr(&doc, p, "element")) {
            messages.push((name, local(element).to_string()));
        }
    }
    let element_of = |message: Option<&str>| message.and_then(|m| messages.iter().find(|(n, _)| n == local(m))).map(|(_, e)| e.clone());

    let wsdl = crate::soap::parse_wsdl(source)?;
    if let Some(port_type) = doc.children(root).into_iter().find(|&p| doc.name(p) == "portType") {
        for op in doc.children(port_type).into_iter().filter(|&o| doc.name(o) == "operation") {
            let name = attr(&doc, op, "name").unwrap_or_default().to_string();
            let io = |which: &str| doc.child(op, which).and_then(|n| attr(&doc, n, "message")).map(str::to_string);
            model.operations.push(Operation {
                input: element_of(io("input").as_deref()),
                output: element_of(io("output").as_deref()),
                action: wsdl.action_of(&name).unwrap_or_default().to_string(),
                name,
            });
        }
    }

    // Anything named and never defined is an import that was not followed.
    let defined = |name: &str| {
        model.schema.complex.iter().any(|c| c.name == name)
            || model.schema.simple.iter().any(|s| s.name == name)
            || xsd_java(name).is_some()
    };
    let mut missing: Vec<String> = Vec::new();
    for c in &model.schema.complex {
        for f in &c.fields {
            let ty = f.ty.strip_prefix("@ref:").unwrap_or(&f.ty);
            let known = defined(ty) || model.schema.elements.iter().any(|e| e.name == ty);
            if !known && !missing.contains(&ty.to_string()) {
                missing.push(ty.to_string());
            }
        }
    }
    model.schema.unresolved = missing;
    Ok(model)
}

/// The Java type an XSD built-in maps to (the JAXB defaults), or `None` for anything else.
pub fn xsd_java(xsd: &str) -> Option<&'static str> {
    Some(match xsd {
        "string" | "normalizedString" | "token" | "anyURI" | "ID" | "IDREF" | "language" | "NMTOKEN" | "Name" | "NCName" => "String",
        "QName" => "QName",
        "int" | "unsignedShort" => "Integer",
        "integer" | "nonNegativeInteger" | "positiveInteger" | "negativeInteger" | "nonPositiveInteger" => "BigInteger",
        "long" | "unsignedInt" => "Long",
        "short" | "unsignedByte" => "Short",
        "byte" => "Byte",
        "decimal" => "BigDecimal",
        "double" => "Double",
        "float" => "Float",
        "boolean" => "Boolean",
        "dateTime" | "date" | "time" | "gYear" | "gYearMonth" | "gMonth" | "gDay" | "gMonthDay" | "duration" => "XMLGregorianCalendar",
        "base64Binary" | "hexBinary" => "byte[]",
        "anyType" | "anySimpleType" => "Object",
        _ => return None,
    })
}

/// A value to put in a sample request for a type of the schema.
fn sample_value(schema: &Schema, ty: &str) -> String {
    if let Some(s) = schema.simple.iter().find(|s| s.name == ty) {
        return s.values.first().cloned().unwrap_or_else(|| sample_value(schema, &s.base));
    }
    match ty {
        "int" | "integer" | "long" | "short" | "byte" | "unsignedInt" | "unsignedShort" | "unsignedByte" | "nonNegativeInteger" | "positiveInteger" => "0".into(),
        "decimal" | "double" | "float" => "0.0".into(),
        "boolean" => "false".into(),
        "dateTime" => "2024-01-01T00:00:00".into(),
        "date" => "2024-01-01".into(),
        "time" => "00:00:00".into(),
        "base64Binary" => "AA==".into(),
        _ => "?".into(),
    }
}

fn write_sample(schema: &Schema, ty: &str, depth: usize, prefix: &str, out: &mut String, seen: &mut Vec<String>) {
    let Some(complex) = schema.complex.iter().find(|c| c.name == ty) else {
        out.push_str(&sample_value(schema, ty));
        return;
    };
    if seen.iter().any(|s| s == ty) || depth > 6 {
        return;
    }
    seen.push(ty.to_string());
    let pad = "   ".repeat(depth + 3);
    let mut fields: Vec<&FieldDecl> = Vec::new();
    // What it extends comes first, as the schema's sequence does.
    if let Some(base) = complex.base.as_deref().and_then(|b| schema.complex.iter().find(|c| c.name == b)) {
        fields.extend(base.fields.iter().filter(|f| !f.attribute));
    }
    fields.extend(complex.fields.iter().filter(|f| !f.attribute));
    for f in fields {
        let (element, ty) = match f.ty.strip_prefix("@ref:") {
            Some(r) => (r.to_string(), schema.elements.iter().find(|e| e.name == r).map(|e| e.ty.clone()).unwrap_or_default()),
            None => (f.name.clone(), f.ty.clone()),
        };
        out.push_str(&format!("\n{pad}<{prefix}{element}>"));
        let before = out.len();
        write_sample(schema, &ty, depth + 1, prefix, out, seen);
        if schema.complex.iter().any(|c| c.name == ty) && out.len() > before {
            out.push_str(&format!("\n{pad}"));
        }
        out.push_str(&format!("</{prefix}{element}>"));
    }
    seen.pop();
}

/// A request envelope for `operation`, with a placeholder value for every leaf — the paste the generator
/// would otherwise be given. `soap12` picks the SOAP 1.2 envelope namespace.
pub fn sample_envelope(model: &WsdlModel, target_ns: &str, operation: &str, soap12: bool) -> Result<String, String> {
    let op = model.operations.iter().find(|o| o.name == operation).ok_or_else(|| format!("The WSDL has no operation `{operation}`"))?;
    let element = op.input.clone().ok_or_else(|| format!("`{operation}` has no schema element for its request (an rpc-style operation?)"))?;
    let ty = model.schema.elements.iter().find(|e| e.name == element).map(|e| e.ty.clone()).unwrap_or_else(|| element.clone());
    let env = if soap12 { crate::soap::SOAP12 } else { crate::soap::SOAP11 };
    let ns = if target_ns.is_empty() { model.schema.namespace.as_str() } else { target_ns };
    let child_prefix = if model.schema.qualified { "tns:" } else { "" };
    let mut body = String::new();
    write_sample(&model.schema, &ty, 0, child_prefix, &mut body, &mut Vec::new());
    let (open, close) = (format!("<tns:{element}>"), format!("</tns:{element}>"));
    let inner = if body.is_empty() { String::new() } else { format!("{body}\n      ") };
    Ok(format!(
        "<soapenv:Envelope xmlns:soapenv=\"{env}\" xmlns:tns=\"{ns}\">\n   <soapenv:Header/>\n   <soapenv:Body>\n      {open}{inner}{close}\n   </soapenv:Body>\n</soapenv:Envelope>"
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const WSDL: &str = r#"<wsdl:definitions xmlns:wsdl="http://schemas.xmlsoap.org/wsdl/" xmlns:soap="http://schemas.xmlsoap.org/wsdl/soap/"
  xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:tns="http://example.com/weather" targetNamespace="http://example.com/weather">
  <wsdl:types>
    <xs:schema targetNamespace="http://example.com/weather" elementFormDefault="qualified">
      <xs:element name="GetWeather">
        <xs:complexType><xs:sequence>
          <xs:element name="City" type="xs:string"/>
          <xs:element name="Days" type="xs:int" minOccurs="0"/>
        </xs:sequence></xs:complexType>
      </xs:element>
      <xs:element name="GetWeatherResponse" type="tns:Forecast"/>
      <xs:complexType name="Forecast"><xs:sequence>
        <xs:element name="Temperature" type="xs:decimal"/>
        <xs:element name="Sky" type="tns:Sky"/>
        <xs:element name="Hours" type="tns:Hour" maxOccurs="unbounded"/>
      </xs:sequence><xs:attribute name="source" type="xs:string"/></xs:complexType>
      <xs:complexType name="Hour"><xs:sequence><xs:element name="At" type="xs:dateTime"/></xs:sequence></xs:complexType>
      <xs:simpleType name="Sky"><xs:restriction base="xs:string"><xs:enumeration value="CLEAR"/><xs:enumeration value="RAIN"/></xs:restriction></xs:simpleType>
    </xs:schema>
  </wsdl:types>
  <wsdl:message name="GetWeatherIn"><wsdl:part name="p" element="tns:GetWeather"/></wsdl:message>
  <wsdl:message name="GetWeatherOut"><wsdl:part name="p" element="tns:GetWeatherResponse"/></wsdl:message>
  <wsdl:portType name="WeatherPortType"><wsdl:operation name="GetWeather"><wsdl:input message="tns:GetWeatherIn"/><wsdl:output message="tns:GetWeatherOut"/></wsdl:operation></wsdl:portType>
  <wsdl:binding name="WeatherBinding" type="tns:WeatherPortType">
    <wsdl:operation name="GetWeather"><soap:operation soapAction="http://example.com/GetWeather"/></wsdl:operation>
  </wsdl:binding>
  <wsdl:service name="WeatherService"><wsdl:port name="WeatherPort" binding="tns:WeatherBinding"><soap:address location="http://host/ws"/></wsdl:port></wsdl:service>
</wsdl:definitions>"#;

    #[test]
    fn the_operations_carry_their_request_and_response_elements_and_action() {
        let m = parse_model(WSDL).unwrap();
        assert_eq!(m.operations.len(), 1);
        let op = &m.operations[0];
        assert_eq!((op.name.as_str(), op.input.as_deref(), op.output.as_deref()), ("GetWeather", Some("GetWeather"), Some("GetWeatherResponse")));
        assert_eq!(op.action, "http://example.com/GetWeather");
    }

    #[test]
    fn complex_simple_and_inline_types_are_read() {
        let m = parse_model(WSDL).unwrap().schema;
        assert!(m.qualified);
        let forecast = m.complex.iter().find(|c| c.name == "Forecast").unwrap();
        assert_eq!(forecast.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Temperature", "Sky", "Hours", "source"]);
        assert!(forecast.fields[2].many);
        assert!(forecast.fields[3].attribute);
        let request = m.complex.iter().find(|c| c.name == "GetWeather").unwrap();
        assert!(request.fields[1].optional, "minOccurs=0");
        assert_eq!(m.simple[0].values, ["CLEAR", "RAIN"]);
        assert!(m.unresolved.is_empty(), "{:?}", m.unresolved);
    }

    #[test]
    fn a_type_from_an_import_that_was_not_followed_is_reported() {
        let wsdl = WSDL.replace("type=\"tns:Hour\"", "type=\"ext:Hour\"").replace("<xs:complexType name=\"Hour\"><xs:sequence><xs:element name=\"At\" type=\"xs:dateTime\"/></xs:sequence></xs:complexType>", "");
        assert_eq!(parse_model(&wsdl).unwrap().schema.unresolved, ["Hour"]);
    }

    #[test]
    fn a_sample_envelope_is_written_from_the_request_element() {
        let m = parse_model(WSDL).unwrap();
        let e = sample_envelope(&m, "http://example.com/weather", "GetWeather", false).unwrap();
        assert!(e.contains("<tns:GetWeather>"), "{e}");
        assert!(e.contains("<tns:City>?</tns:City>"), "{e}");
        assert!(e.contains("<tns:Days>0</tns:Days>"), "{e}");
        // And what it writes is an envelope the generator's own reader accepts.
        let soap = crate::soap::parse_soap(&e, false).unwrap();
        assert_eq!(soap.operation, "GetWeather");
        assert_eq!(soap.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["city", "days"]);
    }

    #[test]
    fn an_unknown_operation_or_an_rpc_one_is_refused() {
        let m = parse_model(WSDL).unwrap();
        assert!(sample_envelope(&m, "", "Nope", false).is_err());
        assert!(parse_model("<a/>").is_err());
    }

    #[test]
    fn builtins_map_to_the_jaxb_types() {
        assert_eq!(xsd_java("decimal"), Some("BigDecimal"));
        assert_eq!(xsd_java("dateTime"), Some("XMLGregorianCalendar"));
        assert_eq!(xsd_java("Forecast"), None);
    }
}
