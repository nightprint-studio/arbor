//! JPA: relations fetched eagerly, and native queries (of a table when one is named).

use bennu_commands::prelude::{FoundItem, Lookup, Outcome};

use super::found;
use super::model::{java_files, JavaFile};

pub(super) fn answer(root: &str, lookup: &Lookup) -> Outcome {
    let files = java_files(root);
    let sources: Vec<&JavaFile> = files.iter().map(|f| f.as_ref()).filter(|f| !f.test).collect();
    match lookup {
        Lookup::EagerRelations => found("Relazioni caricate EAGER".into(), eager(&sources), "relazione"),
        Lookup::NativeQueries { table } => {
            let title = table.as_deref().map(|t| format!("Query native su {t}")).unwrap_or_else(|| "Query native".into());
            found(title, native(&sources, table.as_deref()), "query")
        }
        _ => unreachable!(),
    }
}

/// `@ManyToOne` and `@OneToOne` are eager unless they say otherwise; any relation that says `EAGER` is.
fn eager(files: &[&JavaFile]) -> Vec<FoundItem> {
    let mut out = Vec::new();
    for f in files {
        for t in f.types() {
            for field in &t.fields {
                for a in field.annotations.iter().filter(|a| matches!(a.name.as_str(), "ManyToOne" | "OneToOne" | "OneToMany" | "ManyToMany" | "ElementCollection")) {
                    let text = f.text(a.start, a.end);
                    let by_default = matches!(a.name.as_str(), "ManyToOne" | "OneToOne") && !text.contains("fetch");
                    if text.contains("EAGER") || by_default {
                        let why = if by_default { "eager di default" } else { "FetchType.EAGER" };
                        out.push(FoundItem { label: format!("{}.{}", t.name, field.name), detail: format!("@{} · {why}", a.name), file: f.path.clone(), line: field.span.map(|s| f.line_at(s.start)) });
                    }
                }
            }
        }
    }
    out
}

/// Whether `sql` names `table` as a word (`ORDINI`, not `ORDINI_STORICO`).
fn names_table(sql: &str, table: &str) -> bool {
    let (sql, table) = (sql.to_lowercase(), table.to_lowercase());
    sql.match_indices(&table).any(|(i, _)| {
        let before = sql[..i].chars().last();
        let after = sql[i + table.len()..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric() && c != '_') && after.is_none_or(|c| !c.is_alphanumeric() && c != '_')
    })
}

/// `@Query(…, nativeQuery = true)`, `@NamedNativeQuery`, and `createNativeQuery("…")` in a body.
fn native(files: &[&JavaFile], table: Option<&str>) -> Vec<FoundItem> {
    let mut out = Vec::new();
    let keep = |sql: &str| table.is_none_or(|t| names_table(sql, t));
    for f in files {
        for t in f.types() {
            for a in t.annotations.iter().filter(|a| a.name == "NamedNativeQuery" || a.name == "NamedNativeQueries") {
                let text = f.text(a.start, a.end);
                if keep(text) {
                    out.push(FoundItem { label: format!("{} @{}", t.name, a.name), detail: one_line(text), file: f.path.clone(), line: Some(f.line_at(a.start)) });
                }
            }
            for m in &t.methods {
                for a in m.annotations.iter().filter(|a| a.name == "Query") {
                    let text = f.text(a.start, a.end);
                    if text.replace(' ', "").contains("nativeQuery=true") && keep(text) {
                        out.push(FoundItem { label: format!("{}.{}", t.name, m.name), detail: one_line(text), file: f.path.clone(), line: Some(f.line_at(a.start)) });
                    }
                }
            }
        }
        for (i, line) in f.source.lines().enumerate().filter(|(_, l)| l.contains("createNativeQuery(")) {
            // the statement may go on: the next few lines carry the rest of a concatenated string
            let around: String = f.source.lines().skip(i).take(6).collect::<Vec<_>>().join(" ");
            if keep(&around) {
                out.push(FoundItem { label: format!("createNativeQuery in {}", f.path.rsplit('/').next().unwrap_or("")), detail: one_line(line), file: f.path.clone(), line: Some(i as u32 + 1) });
            }
        }
    }
    out
}

fn one_line(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 140 { format!("{}…", flat.chars().take(140).collect::<String>()) } else { flat }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTITY: &str = "@Entity\npublic class Ordine {\n    @ManyToOne\n    private Cliente cliente;\n    @ManyToOne(fetch = FetchType.LAZY)\n    private Agente agente;\n    @OneToMany(mappedBy = \"ordine\", fetch = FetchType.EAGER)\n    private List<Riga> righe;\n}\n";
    const REPO: &str = "public interface OrdineRepository {\n    @Query(value = \"select * from ORDINI where stato = ?1\", nativeQuery = true)\n    List<Ordine> perStato(String s);\n    @Query(value = \"select * from ORDINI_STORICO\", nativeQuery = true)\n    List<Ordine> storico();\n    @Query(\"select o from Ordine o\")\n    List<Ordine> tutti();\n}\n";

    #[test]
    fn eager_by_default_and_by_choice() {
        let f = JavaFile::parse("C:/p/Ordine.java".into(), ENTITY.into());
        let found = eager(&[&f]);
        assert_eq!(found.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["Ordine.cliente", "Ordine.righe"]);
    }

    #[test]
    fn native_queries_of_a_table() {
        let f = JavaFile::parse("C:/p/OrdineRepository.java".into(), REPO.into());
        assert_eq!(native(&[&f], None).len(), 2, "JPQL is not native");
        let ordini = native(&[&f], Some("ordini"));
        assert_eq!(ordini.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["OrdineRepository.perStato"]);
    }
}
