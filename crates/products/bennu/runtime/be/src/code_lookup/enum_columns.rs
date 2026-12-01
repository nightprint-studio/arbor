//! An enum of the code and the database columns that hold it — what `valori di STATO nel db che non esistono nell'enum
//! StatoOrdine` is checked against. The window reads the distinct values of each column through Picus and keeps the
//! ones the enum does not have.
//!
//! The columns come from the entities: every field typed with the enum, its `@Column(name)` (else the field's name in
//! snake case, Spring's default naming), its entity's `@Table(name)` (else the class's), and whether `@Enumerated` stores
//! names or — JPA's default — ordinals.

use serde::{Deserialize, Serialize};

use super::model::{carries, java_files, plays, JavaFile};
use bennu_java::prelude::{Annotation, TypeKind};

#[derive(Deserialize)]
pub struct EnumColumnsArgs {
    pub root: String,
    #[serde(rename = "enum")]
    pub enum_name: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct EnumColumn {
    pub table: String,
    pub column: String,
    /// Stored as its position (`@Enumerated` absent or `ORDINAL`): the values are numbers.
    pub ordinal: bool,
    /// `Entity.field`, for the answer's lines.
    pub field: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct EnumColumns {
    /// The enum's constants, in order (an ordinal is a position in this list).
    pub constants: Vec<String>,
    pub columns: Vec<EnumColumn>,
}

#[arbor_rpc::handler]
fn bennu_enum_columns(_ctx: &bennu_core::prelude::BennuState, args: EnumColumnsArgs) -> Result<EnumColumns, String> {
    let files = java_files(&args.root);
    let refs: Vec<&JavaFile> = files.iter().map(|f| f.as_ref()).filter(|f| !f.test).collect();
    columns_of(&refs, &args.enum_name).ok_or_else(|| format!("nessun enum {} nel progetto", args.enum_name))
}

fn columns_of(files: &[&JavaFile], name: &str) -> Option<EnumColumns> {
    let e = files.iter().flat_map(|f| f.types()).find(|t| t.kind == TypeKind::Enum && t.name == name)?;
    let constants = e.fields.iter().filter(|f| f.is_static && f.type_text == name).map(|f| f.name.clone()).collect();
    let mut columns = Vec::new();
    for t in files.iter().flat_map(|f| f.types()).filter(|t| plays(t, "entity")) {
        let table = t.annotations.iter().find(|a| a.name == "Table").and_then(|a| named(a, "name")).unwrap_or_else(|| snake(&t.name));
        for f in t.fields.iter().filter(|f| f.type_text == name) {
            let column = f.annotations.iter().find(|a| a.name == "Column").and_then(|a| named(a, "name")).unwrap_or_else(|| snake(&f.name));
            let stored_as_name = f.annotations.iter().any(|a| a.name == "Enumerated" && (a.first_positional().is_some_and(|p| p.ends_with("STRING")) || a.pair("value").is_some_and(|p| p.ends_with("STRING"))));
            let ordinal = !stored_as_name && !carries(&f.annotations, "Convert");
            columns.push(EnumColumn { table: table.clone(), column, ordinal, field: format!("{}.{}", t.name, f.name) });
        }
    }
    Some(EnumColumns { constants, columns })
}

fn named(a: &Annotation, element: &str) -> Option<String> {
    a.strings_for(element).next().map(|s| s.value.clone())
}

/// `dataConsegna` → `data_consegna`: Spring's default physical name.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_an_enum_is_stored_in() {
        let e = JavaFile::parse("C:/p/src/main/java/StatoOrdine.java".into(), "public enum StatoOrdine { BOZZA, INVIATO, CHIUSO }".into());
        let o = JavaFile::parse(
            "C:/p/src/main/java/Ordine.java".into(),
            "@Entity\n@Table(name = \"ORDINI\")\npublic class Ordine {\n    @Enumerated(EnumType.STRING)\n    @Column(name = \"STATO\")\n    private StatoOrdine stato;\n    private StatoOrdine statoPrecedente;\n}\n".into(),
        );
        let got = columns_of(&[&e, &o], "StatoOrdine").unwrap();
        assert_eq!(got.constants, ["BOZZA", "INVIATO", "CHIUSO"]);
        assert_eq!(got.columns[0], EnumColumn { table: "ORDINI".into(), column: "STATO".into(), ordinal: false, field: "Ordine.stato".into() });
        assert_eq!((got.columns[1].column.as_str(), got.columns[1].ordinal), ("stato_precedente", true), "JPA's default is the ordinal");
        assert!(columns_of(&[&o], "StatoOrdine").is_none());
    }
}
