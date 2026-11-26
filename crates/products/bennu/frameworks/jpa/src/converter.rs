//! `AttributeConverter`s of the project, and whether a `@Convert` puts one on a field it fits.
//!
//! A converter is `class X implements AttributeConverter<A, D>`: `A` is the attribute's type in Java,
//! `D` the column's. `@Convert(converter = X.class)` on a field whose type is not `A` is not a compile
//! error — the converter's methods take `A` — and Hibernate does not stop at start-up either: it fails
//! the first time a row is read or written, with a `ClassCastException` that names neither the field
//! nor the converter.
//!
//! The same discipline as the rest of the crate: only what is certain. The two types are compared when
//! both are well-known value types (`String`, the numbers, `Boolean`, the `java.time` classes, `Date`,
//! `UUID`, …) and plainly different; a class of the project, a type the model has not scanned or a
//! subtype relation it cannot see stays silent.

use crate::index::JavaUnit;
use crate::model::{simple_name, strip_generics, Converter};

/// The converters declared in `units`.
pub fn converters(units: &[JavaUnit]) -> Vec<Converter> {
    let mut out = Vec::new();
    for unit in units {
        for t in unit.facts.types.iter().filter(|t| t.kind == "class") {
            let Some(written) = t.implements.iter().find(|i| simple_name(&strip_generics(i)) == "AttributeConverter") else {
                continue;
            };
            let Some(args) = type_arguments(written).filter(|a| a.len() == 2) else { continue };
            let auto_apply = t
                .annotations
                .iter()
                .find(|a| a.name == "Converter")
                .is_some_and(|a| a.args.iter().any(|(k, v)| k == "autoApply" && v.trim() == "true"));
            out.push(Converter {
                fqcn: t.fqcn.clone(),
                simple: t.name.clone(),
                attribute_type: args[0].clone(),
                column_type: args[1].clone(),
                auto_apply,
                file: unit.facts.file.clone(),
                offset: t.name_offset,
            });
        }
    }
    out
}

/// The top-level type arguments of `Name<A, B>`, as written — `None` when there are none.
pub fn type_arguments(written: &str) -> Option<Vec<String>> {
    let open = written.find('<')?;
    let close = written.rfind('>')?;
    if close <= open {
        return None;
    }
    let inner = &written[open + 1..close];
    let (mut parts, mut depth, mut from) = (Vec::new(), 0i32, 0usize);
    for (i, c) in inner.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(inner[from..i].trim().to_string());
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push(inner[from..].trim().to_string());
    Some(parts)
}

/// The class named by the `converter` of a `@Convert(...)`, as written and without `.class`: `X`,
/// `pkg.X` — by name or as the lone positional argument.
pub fn converter_written(args: &[(String, String)], positional: &[String]) -> Option<String> {
    let value = args
        .iter()
        .find(|(k, _)| k == "converter")
        .map(|(_, v)| v.as_str())
        .or_else(|| positional.first().map(String::as_str))?;
    let name = value.trim().strip_suffix(".class")?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// [`converter_written`], reduced to the simple name.
pub fn converter_named(args: &[(String, String)], positional: &[String]) -> Option<String> {
    converter_written(args, positional).map(|n| n.rsplit('.').next().unwrap_or(&n).to_string())
}

/// The code of the finding a mismatched converter raises — shared with the backend, which raises it for
/// converters that live in a library.
pub const MISMATCH_CODE: &str = "jpa.convert-type-mismatch";

/// The sentence of that finding.
pub fn mismatch_message(converter: &str, attribute_type: &str, field: &str, field_type: &str) -> String {
    format!(
        "`{converter}` converts `{attribute_type}`, and `{field}` is a `{field_type}` — Hibernate fails the first time a row is read or \
         written (\"ClassCastException\"). Use a converter for `{field_type}`, or change the field's type."
    )
}

/// Value types whose identity is a plain name: two of them that differ are two different types.
const VALUE_TYPES: &[&str] = &[
    "String", "Integer", "Long", "Short", "Byte", "Boolean", "Double", "Float", "Character", "BigDecimal", "BigInteger",
    "LocalDate", "LocalDateTime", "LocalTime", "Instant", "OffsetDateTime", "ZonedDateTime", "Duration", "Date",
    "Timestamp", "Calendar", "UUID",
];

fn boxed(simple: &str) -> &str {
    match simple {
        "int" => "Integer",
        "long" => "Long",
        "short" => "Short",
        "byte" => "Byte",
        "boolean" => "Boolean",
        "double" => "Double",
        "float" => "Float",
        "char" => "Character",
        other => other,
    }
}

/// Whether `field_type` is certainly not the converter's `attribute_type`.
pub fn attribute_mismatch(field_type: &str, attribute_type: &str) -> bool {
    let (f, a) = (strip_generics(field_type), strip_generics(attribute_type));
    let (f, a) = (boxed(simple_name(&f)), boxed(simple_name(&a)));
    f != a && VALUE_TYPES.contains(&f) && VALUE_TYPES.contains(&a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::scan_java;

    fn unit(text: &str) -> JavaUnit {
        JavaUnit { facts: scan_java("/p/C.java", text).expect("parses"), text: text.to_string() }
    }

    #[test]
    fn a_converter_says_which_types_it_joins() {
        let u = unit("package p; @Converter(autoApply = true) class Flag implements AttributeConverter<Boolean, String> {}");
        let found = converters(&[u]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].attribute_type.as_str(), found[0].column_type.as_str(), found[0].auto_apply), ("Boolean", "String", true));
        assert!(converters(&[unit("package p; class Plain implements Runnable {}")]).is_empty());
    }

    #[test]
    fn nested_type_arguments_are_one_argument() {
        assert_eq!(
            type_arguments("AttributeConverter<List<String>, String>"),
            Some(vec!["List<String>".to_string(), "String".to_string()])
        );
        assert_eq!(type_arguments("AttributeConverter<Map<String, Integer>, String>").map(|v| v.len()), Some(2));
    }

    #[test]
    fn the_converter_class_is_read_by_name_or_as_the_only_argument() {
        let named = vec![("converter".to_string(), "FlagConverter.class".to_string())];
        assert_eq!(converter_named(&named, &[]).as_deref(), Some("FlagConverter"));
        assert_eq!(converter_named(&[], &["a.b.FlagConverter.class".to_string()]).as_deref(), Some("FlagConverter"));
        assert_eq!(converter_named(&[("attributeName".to_string(), "\"x\"".to_string())], &[]), None);
    }

    #[test]
    fn only_two_plainly_different_value_types_mismatch() {
        assert!(attribute_mismatch("String", "Boolean"));
        assert!(attribute_mismatch("LocalDate", "Date"));
        assert!(!attribute_mismatch("boolean", "Boolean"));
        assert!(!attribute_mismatch("Boolean", "Boolean"));
        // A class of the project, a collection, an enum: not judged.
        assert!(!attribute_mismatch("Status", "String"));
        assert!(!attribute_mismatch("List<String>", "Set<String>"));
        assert!(!attribute_mismatch("Integer", "Number"));
    }
}
