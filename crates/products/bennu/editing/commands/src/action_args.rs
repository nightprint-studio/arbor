//! An IDE action with what it acts on, said in the command: `rinomina in customerName`, `vai alla riga 120`, `trova usi di
//! findByStatus`, `chi chiama list`, `apri MessageService`, `esegui i test di MessageService`, `aggiungi parametro String
//! note`, `sostituisci findAll con list`. The name is taken as written (its case kept); the editor runs the action with it.
//! A replacement never runs here: it opens the structural replace with its preview.

use crate::outcome::{reason, ActionHit, Outcome};
use crate::said::{identifier, Said, FILLERS};

/// Git in words — each asked for confirmation by the window before it runs, the argument a JSON object:
/// `crea il branch feature/ordini da develop` · `passa al branch main` · `checkout develop` · `fai stash` / `metti da
/// parte le modifiche` · `cherry-pick dell'ultimo commit su release`.
fn git_verb(s: &Said) -> Option<Outcome> {
    let branch_word = s.has(&["branch", "ramo"]);
    let name_after = |lead: &[&str]| s.after(lead).map(|n| n.trim_matches(|c: char| matches!(c, '`' | '\'' | '"')).to_string());
    if s.starts(&["crea", "create", "nuovo", "new", "apri"]) && branch_word {
        let name = name_after(&["branch", "ramo"])?;
        let from = name_after(&["da", "from", "dal", "partendo"]);
        let title = match &from {
            Some(f) => format!("Crea il branch {name} da {f}"),
            None => format!("Crea il branch {name}"),
        };
        return hit("git-create-branch", title, serde_json::json!({ "name": name, "from": from }).to_string());
    }
    if s.has(&["cherry-pick", "cherrypick"]) || s.low.windows(2).any(|w| w[0] == "cherry" && w[1] == "pick") {
        let onto = name_after(&["su", "on", "onto", "in", "sul"])?;
        return hit("git-cherry-pick", format!("Cherry-pick dell’ultimo commit su {onto}"), serde_json::json!({ "onto": onto }).to_string());
    }
    if s.starts(&["checkout", "switch"]) || (s.starts(&["passa", "vai", "torna", "spostati", "switch", "go"]) && branch_word) {
        let name = if branch_word { name_after(&["branch", "ramo"]) } else { s.raw.get(1).map(|w| w.to_string()) }?;
        return hit("git-checkout", format!("Passa al branch {name}"), serde_json::json!({ "name": name }).to_string());
    }
    let parks = s.has(&["stash"]) || s.low.windows(3).any(|w| w[0] == "metti" && w[1] == "da" && w[2] == "parte");
    if parks && !s.has(&["pop", "applica", "apply", "riprendi"]) {
        let message = s.after(&["messaggio", "message", "come", "as"]).map(str::to_string);
        return hit("git-stash", "Metti da parte le modifiche (stash)".into(), serde_json::json!({ "message": message }).to_string());
    }
    None
}

fn hit(id: &str, title: String, arg: String) -> Option<Outcome> {
    Some(Outcome::Actions { hits: vec![ActionHit { id: id.into(), title, score: 1.0, arg: Some(arg) }], why: vec![reason("un’azione dell’IDE, con quello su cui agisce", 0.95)], confidence: 0.95 })
}

/// The action and its argument, when the command is one of these.
pub fn read(text: &str) -> Option<Outcome> {
    let s = Said::new(text);
    if s.low.is_empty() {
        return None;
    }
    // cerca nel file x · cerca nei file x / nel progetto · ricerca strutturale x · find in file(s) x · structural search x
    if let Some(found) = search(&s) {
        return Some(found);
    }
    // rinomina [x] in y · rename [x] to y
    if s.starts(&["rinomina", "rename"]) {
        let to = s.after(&["in", "to", "come", "as"]).and_then(identifier)?;
        // `rinomina OrderService in OrdineService`: the thing named, wherever it is — else the one at the caret
        const KIND: &[&str] = &["il", "lo", "la", "l", "the", "metodo", "classe", "campo", "variabile", "costante", "interfaccia", "method", "class", "field", "variable", "constant", "interface"];
        let named = s.raw[1..]
            .iter()
            .zip(&s.low[1..])
            .find(|(_, l)| !KIND.contains(&l.as_str()))
            .filter(|(_, l)| !matches!(l.as_str(), "in" | "to" | "come" | "as"))
            .and_then(|(r, _)| identifier(r));
        return match named {
            Some(from) if from != to => hit("rename-symbol", format!("Rinomina {from} in {to}"), format!("{from}\u{1}{to}")),
            _ => hit("rename", format!("Rinomina in {to}"), to),
        };
    }
    // vai alla riga 120 · go to line 120
    if s.has(&["riga", "linea", "line"]) && s.starts(&["vai", "salta", "go", "goto", "jump"]) {
        let n = s.low.iter().find(|w| w.parse::<u32>().is_ok())?.clone();
        return hit("goto", format!("Vai alla riga {n}"), n);
    }
    // chi chiama x · who calls x · callers of x
    if (s.low.first().map(String::as_str) == Some("chi") && s.has(&["chiama", "chiamano", "usa", "usano"])) || s.starts(&["callers"]) || (s.starts(&["who"]) && s.has(&["calls", "uses"])) {
        let name = s.last().and_then(identifier)?;
        let id = if s.has(&["chiama", "chiamano", "calls", "callers"]) { "callhierarchy" } else { "usages" };
        return hit(id, format!("{} {name}", if id == "usages" { "Usi di" } else { "Chi chiama" }), name);
    }
    // implementazioni di x · chi implementa x · implementations of x · who implements x
    if s.has(&["implementazioni", "implementazione", "implementations", "implementors", "implementa", "implementano", "implements", "estende", "estendono", "extends", "sottoclassi", "subclasses"]) {
        let name = s.last().and_then(identifier).filter(|n| !["implementazioni", "implementations", "sottoclassi", "subclasses"].contains(&n.to_lowercase().as_str()))?;
        return hit("implementations", format!("Implementazioni di {name}"), name);
    }
    // trova usi di x · dove si usa x · find usages of x · usages of x
    if s.has(&["usi", "utilizzi", "usages", "references", "riferimenti"]) || (s.starts(&["dove", "where"]) && s.has(&["usa", "usato", "usata", "used"])) {
        let name = s.last().and_then(identifier).filter(|n| !["usi", "usages", "usato", "usata", "used", "riferimenti", "references"].contains(&n.to_lowercase().as_str()))?;
        return hit("usages", format!("Usi di {name}"), name);
    }
    // esegui i test di x · run tests of x
    if s.starts(&["esegui", "lancia", "run", "avvia"]) && s.has(&["test", "tests"]) && s.has(&["di", "of", "per", "for", "della", "del"]) {
        let name = s.last().and_then(identifier).filter(|n| !["test", "tests"].contains(&n.to_lowercase().as_str()))?;
        return hit("test-class", format!("Esegui i test di {name}"), name);
    }
    // aggiungi parametro [Tipo] nome · add parameter [Type] name
    if s.starts(&["aggiungi", "add"]) && s.has(&["parametro", "parameter", "param"]) {
        let at = s.low.iter().position(|w| ["parametro", "parameter", "param"].contains(&w.as_str()))?;
        let rest: Vec<&str> = s.raw[at + 1..].to_vec();
        // `… con default null`, `… valore 0`, `… with default 1`: what the callers pass, after a `\u{1}`
        let value_at = rest.iter().position(|w| matches!(w.to_lowercase().as_str(), "default" | "valore" | "value" | "predefinito"));
        let (param, value) = match value_at {
            Some(v) => {
                let head: Vec<&str> = rest[..v].iter().copied().filter(|w| !matches!(w.to_lowercase().as_str(), "con" | "with" | "e" | "and")).collect();
                (head.join(" "), rest[v + 1..].join(" "))
            }
            None => (rest.join(" "), String::new()),
        };
        if param.is_empty() {
            return None;
        }
        let shown = if value.is_empty() { param.clone() } else { format!("{param} (chiamanti: {value})") };
        let arg = if value.is_empty() { param } else { format!("{param}\u{1}{value}") };
        return hit("add-parameter", format!("Aggiungi il parametro {shown}"), arg);
    }
    // sostituisci x con y · replace x with y — opens the structural replace, with its preview
    if s.starts(&["sostituisci", "rimpiazza", "replace"]) {
        let at = s.low.iter().position(|w| ["con", "with", "by"].contains(&w.as_str()))?;
        let from = s.raw[1..at].iter().zip(&s.low[1..at]).filter(|(_, l)| !FILLERS.contains(&l.as_str())).map(|(r, _)| *r).collect::<Vec<_>>();
        // `… solo nei service`, `… in questo file`: the replacement is limited there
        let place = crate::place::read(&s, at + 1);
        let end = place.as_ref().map_or(s.raw.len(), |(i, _)| *i);
        let to: Vec<&str> = s.raw[at + 1..end].iter().copied().take_while(|w| !matches!(w.to_lowercase().as_str(), "everywhere" | "ovunque")).collect();
        let (from, to) = (from.join(" "), to.join(" "));
        if from.is_empty() || to.is_empty() {
            return None;
        }
        // two method names: the call, its receiver and arguments kept
        let (query, replacement) = match (identifier(&from), identifier(&to)) {
            (Some(a), Some(b)) if !a.contains('.') && !b.contains('.') => (format!("$r$.{a}($args...$)"), format!("$r$.{b}($args...$)")),
            // two qualified calls (`System.out.println` → `log.info`): the arguments kept
            (Some(a), Some(b)) => (format!("{a}($args...$)"), format!("{b}($args...$)")),
            _ => (from.clone(), to.clone()),
        };
        let (query, where_) = scoped(query, place.map(|(_, p)| p));
        return hit("ssr-replace", format!("Sostituisci {from} con {to}{where_} (anteprima prima di applicare)"), format!("{query}\u{1}{replacement}"));
    }
    if let Some(found) = compare_with_branch(&s) {
        return Some(found);
    }
    if let Some(found) = git_verb(&s) {
        return Some(found);
    }
    // `perché questa riga è così`, `chi ha scritto questa riga`, `why is this line like this`: the commits of the
    // caret's line, each with what it did to it
    let this_line = s.low.windows(2).any(|w| matches!((w[0].as_str(), w[1].as_str()), ("questa", "riga" | "linea" | "riga?") | ("this", "line") | ("queste", "righe") | ("these", "lines")));
    if this_line && s.has(&["perché", "perche", "why", "chi", "who", "storia", "history", "spiega", "explain", "scritto", "wrote", "cambiata", "changed"]) {
        return hit("git-line-history", "Git: storia di questa riga".into(), String::new());
    }
    // `cosa è cambiato in questo file da ieri`, `le mie modifiche locali`: the file's local history
    if s.has(&["cambiato", "cambiata", "modifiche", "changed", "changes"]) && s.has(&["questo", "this", "locale", "locali", "local"]) && s.has(&["file", "ieri", "oggi", "yesterday", "today", "locale", "locali", "local"]) && !s.has(&["commit", "commits", "branch"]) {
        return hit("local-history", "Storia locale di questo file".into(), String::new());
    }
    // `? clienti di Milano`, `? quanti ordini oggi`, `dammi un ordine di esempio`: the project's data, read by Picus
    if let Some(found) = crate::data_words::read(text) {
        return Some(found);
    }
    // rimuovi le chiamate a x · elimina i System.out.println · remove calls to x — the statements go, with a preview
    if s.starts(&["rimuovi", "elimina", "togli", "cancella", "remove", "delete", "drop"]) {
        let calls = s.has(&["chiamate", "chiamata", "calls", "call", "invocazioni"]);
        let place = crate::place::read(&s, 2);
        let end = place.as_ref().map_or(s.raw.len(), |(i, _)| *i);
        let name = s.raw[..end].last().and_then(|w| identifier(w))?;
        let qualified = name.contains('.');
        if !calls && !qualified {
            return None; // `rimuovi gli ordini scaduti` is code for a repository
        }
        let query = if qualified { format!("{name}($args...$);") } else { format!("$r$.{name}($args...$);") };
        let (query, where_) = scoped(query, place.map(|(_, p)| p));
        return hit("ssr-replace", format!("Rimuovi le chiamate a {name}{where_} (anteprima prima di applicare)"), format!("{query}\u{1}"));
    }
    // apri MessageService · vai a OrderFilter · open OrderService: a name as code writes it (a capital inside, or a dot)
    if s.starts(&["apri", "vai", "open", "go", "goto"]) {
        let name = s.last().and_then(identifier).filter(|n| n.chars().skip(1).any(|c| c.is_uppercase()) || n.contains('.') || n.chars().next().is_some_and(char::is_uppercase))?;
        let kind = if name.chars().next().is_some_and(char::is_uppercase) { "gotoclass" } else { "gotosymbol" };
        return hit(kind, format!("Vai a {name}"), name);
    }
    None
}

/// A structural query limited to a place (its `in` clause), and how the title says it.
fn scoped(query: String, place: Option<crate::place::Place>) -> (String, String) {
    match place {
        Some(p) if p != crate::place::Place::Project => (format!("{query}\nin {}", p.ssr_scopes()), format!(" {}", p.said())),
        _ => (query, String::new()),
    }
}

/// Branch names said without the word `branch`: what a comparison can name bare.
const USUAL_BRANCHES: &[&str] = &["main", "master", "develop", "development", "dev", "trunk", "release", "staging", "production", "prod", "head"];

/// `confronta questo file con develop` · `differenze con il branch main` · `cosa cambia rispetto a origin/main` · `diff
/// against main` · `compare with origin/develop`: the saved file against its version there.
fn compare_with_branch(s: &Said) -> Option<Outcome> {
    let asks = s.starts(&["confronta", "compara", "confronto", "diff", "differenze", "differenza", "compare"])
        || s.low.windows(2).any(|w| matches!((w[0].as_str(), w[1].as_str()), ("cosa", "cambia") | ("what", "differs")));
    if !asks || !s.has(&["con", "rispetto", "with", "against", "vs", "versus", "col"]) {
        return None;
    }
    let named_branch = s.has(&["branch", "ramo", "commit", "tag"]);
    let rev = if named_branch { s.after(&["branch", "ramo", "commit", "tag"]) } else { s.last() }?;
    let rev = rev.trim_matches(|c: char| matches!(c, '`' | '\'' | '"' | '.'));
    let low = rev.to_lowercase();
    let hex = rev.len() >= 7 && rev.chars().all(|c| c.is_ascii_hexdigit());
    // `differenze tra lista e insieme` is code; a bare name is a branch only when it reads like one
    if !(named_branch || hex || rev.contains('/') || USUAL_BRANCHES.contains(&low.as_str())) {
        return None;
    }
    hit("git-compare-branch", format!("Confronta questo file con {rev}"), rev.to_string())
}

/// The editor's searches, opened with what to look for: in this file, in the project's files, structural.
fn search(s: &Said) -> Option<Outcome> {
    let pos = |w: &[&str]| s.low.iter().position(|x| w.contains(&x.as_str()));
    let structural = pos(&["strutturale", "structural", "ssr", "struttura"]);
    let in_files = s.low.windows(2).position(|p| matches!((p[0].as_str(), p[1].as_str()), ("nei", "file") | ("nel", "progetto") | ("in", "files") | ("in", "project") | ("tutti", "file") | ("ovunque", _) | ("everywhere", _)));
    let in_file = s.low.windows(2).position(|p| matches!((p[0].as_str(), p[1].as_str()), ("nel", "file") | ("in", "file") | ("questo", "file") | ("this", "file")));
    let starts = s.starts(&["cerca", "trova", "ricerca", "find", "search", "apri", "open"]);
    let (id, title, after) = if let Some(at) = structural.filter(|_| starts || s.starts(&["ssr"])) {
        ("ssr", "Ricerca strutturale", at + 1)
    } else if let Some(at) = in_files.filter(|_| starts) {
        let skip = if matches!(s.low[at].as_str(), "ovunque" | "everywhere") { 1 } else { 2 };
        ("findproj", "Cerca nei file", at + skip)
    } else {
        ("find", "Cerca nel file", in_file.filter(|_| starts)? + 2)
    };
    // what to look for: the words after the place, else the ones between the verb and it (`cerca TODO nei file`)
    let tail: Vec<&str> = s.raw.get(after..).unwrap_or_default().iter().copied().filter(|w| !FILLERS.contains(&w.to_lowercase().as_str())).collect();
    let query = if tail.is_empty() { s.raw[1..after.saturating_sub(2).max(1)].join(" ") } else { tail.join(" ") };
    let query = query.trim().to_string();
    let title = if query.is_empty() { title.to_string() } else { format!("{title}: {query}") };
    Some(Outcome::Actions { hits: vec![ActionHit { id: id.into(), title, score: 1.0, arg: Some(query).filter(|q| !q.is_empty()) }], why: vec![reason("una ricerca dell’IDE, con quello da cercare", 0.95)], confidence: 0.95 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_hit(text: &str) -> Option<(String, String)> {
        match read(text)? {
            Outcome::Actions { hits, .. } => Some((hits[0].id.clone(), hits[0].arg.clone().unwrap_or_default())),
            _ => None,
        }
    }

    #[test]
    fn a_rename_keeps_the_new_names_case() {
        assert_eq!(read_hit("rinomina in customerName"), Some(("rename".into(), "customerName".into())));
        assert_eq!(read_hit("rename to state"), Some(("rename".into(), "state".into())));
        assert_eq!(read_hit("rename status to state"), Some(("rename-symbol".into(), "status\u{1}state".into())));
        assert_eq!(read_hit("rinomina OrderService in OrdineService"), Some(("rename-symbol".into(), "OrderService\u{1}OrdineService".into())));
        assert_eq!(read_hit("rinomina"), None, "without a new name it is the palette's rename");
    }

    #[test]
    fn a_line_a_class_a_symbol() {
        assert_eq!(read_hit("vai alla riga 120"), Some(("goto".into(), "120".into())));
        assert_eq!(read_hit("apri MessageService"), Some(("gotoclass".into(), "MessageService".into())));
        assert_eq!(read_hit("vai a findByStatus"), Some(("gotosymbol".into(), "findByStatus".into())));
        assert_eq!(read_hit("apri vulnerabilità"), None, "a palette entry, not a name");
    }

    #[test]
    fn usages_and_callers() {
        assert_eq!(read_hit("trova usi di findByStatus"), Some(("usages".into(), "findByStatus".into())));
        assert_eq!(read_hit("dove si usa STATO_BOZZA"), Some(("usages".into(), "STATO_BOZZA".into())));
        assert_eq!(read_hit("chi chiama list"), Some(("callhierarchy".into(), "list".into())));
        assert_eq!(read_hit("trova le implementazioni di OrderService"), Some(("implementations".into(), "OrderService".into())));
        assert_eq!(read_hit("chi implementa Repository"), Some(("implementations".into(), "Repository".into())));
        assert_eq!(read_hit("who calls deleteAll"), Some(("callhierarchy".into(), "deleteAll".into())));
    }

    #[test]
    fn tests_of_a_class_and_a_new_parameter() {
        assert_eq!(read_hit("esegui i test di MessageService"), Some(("test-class".into(), "MessageService".into())));
        assert_eq!(read_hit("aggiungi parametro String note"), Some(("add-parameter".into(), "String note".into())));
        assert_eq!(read_hit("aggiungi parametro boolean urgente con default false"), Some(("add-parameter".into(), "boolean urgente\u{1}false".into())));
    }

    #[test]
    fn searches_open_with_what_to_look_for() {
        assert_eq!(read_hit("cerca nel file orderService"), Some(("find".into(), "orderService".into())));
        assert_eq!(read_hit("cerca nei file TODO"), Some(("findproj".into(), "TODO".into())));
        assert_eq!(read_hit("cerca TODO nel progetto"), Some(("findproj".into(), "TODO".into())));
        assert_eq!(read_hit("ricerca strutturale $x$.findAll()"), Some(("ssr".into(), "$x$.findAll()".into())));
        assert_eq!(read_hit("find in files deprecated"), Some(("findproj".into(), "deprecated".into())));
    }

    #[test]
    fn a_replacement_goes_to_the_structural_replace() {
        assert_eq!(read_hit("sostituisci findAll con list"), Some(("ssr-replace".into(), "$r$.findAll($args...$)\u{1}$r$.list($args...$)".into())));
        assert_eq!(read_hit("sostituisci findAll con list in tutto il progetto"), Some(("ssr-replace".into(), "$r$.findAll($args...$)\u{1}$r$.list($args...$)".into())));
        assert_eq!(read_hit("replace System.out.println with log.info"), Some(("ssr-replace".into(), "System.out.println($args...$)\u{1}log.info($args...$)".into())));
    }

    #[test]
    fn git_in_words() {
        let json = |t: &str| read_hit(t).map(|(id, arg)| (id, serde_json::from_str::<serde_json::Value>(&arg).unwrap()));
        let (id, a) = json("crea il branch feature/ordini da develop").unwrap();
        assert_eq!((id.as_str(), a["name"].as_str(), a["from"].as_str()), ("git-create-branch", Some("feature/ordini"), Some("develop")));
        assert_eq!(json("passa al branch main").map(|(id, a)| (id, a["name"].as_str().map(String::from))), Some(("git-checkout".into(), Some("main".into()))));
        assert_eq!(json("checkout develop").map(|(_, a)| a["name"].as_str().map(String::from)), Some(Some("develop".into())));
        assert_eq!(json("metti da parte le modifiche").map(|(id, _)| id), Some("git-stash".into()));
        assert_eq!(json("cherry-pick dell'ultimo commit su release").map(|(id, a)| (id, a["onto"].as_str().map(String::from))), Some(("git-cherry-pick".into(), Some("release".into()))));
        assert_eq!(read_hit("vai a OrderService").map(|(id, _)| id), Some("gotoclass".into()), "a class is still a class");
        assert_eq!(read_hit("perché questa riga è così").map(|(id, _)| id), Some("git-line-history".into()));
        assert_eq!(read_hit("chi ha scritto questa riga").map(|(id, _)| id), Some("git-line-history".into()));
        assert_eq!(read_hit("cosa è cambiato in questo file da ieri").map(|(id, _)| id), Some("local-history".into()));
    }

    #[test]
    fn rows_from_the_database() {
        assert_eq!(read_hit("? clienti di Milano"), Some(("picus-ask".into(), "? clienti di Milano".into())));
    }

    #[test]
    fn calls_removed_in_bulk_with_a_preview() {
        assert_eq!(read_hit("rimuovi tutti i System.out.println"), Some(("ssr-replace".into(), "System.out.println($args...$);\u{1}".into())));
        assert_eq!(read_hit("elimina le chiamate a flush"), Some(("ssr-replace".into(), "$r$.flush($args...$);\u{1}".into())));
        assert_eq!(read_hit("rimuovi gli ordini scaduti"), None);
    }

    #[test]
    fn a_replacement_limited_to_a_place() {
        assert_eq!(read_hit("sostituisci findAll con list solo nei service"), Some(("ssr-replace".into(), "$r$.findAll($args...$)\nin *Service.java, *ServiceImpl.java\u{1}$r$.list($args...$)".into())));
        assert_eq!(read_hit("sostituisci new Date() con LocalDateTime.now() in questo file"), Some(("ssr-replace".into(), "new Date()\nin @file\u{1}LocalDateTime.now()".into())));
        assert_eq!(read_hit("rimuovi i System.out.println nei test"), Some(("ssr-replace".into(), "System.out.println($args...$);\nin src/test/**\u{1}".into())));
    }

    #[test]
    fn a_file_against_another_branch() {
        assert_eq!(read_hit("confronta questo file con develop"), Some(("git-compare-branch".into(), "develop".into())));
        assert_eq!(read_hit("differenze con il branch feature/ordini"), Some(("git-compare-branch".into(), "feature/ordini".into())));
        assert_eq!(read_hit("cosa cambia rispetto a origin/main"), Some(("git-compare-branch".into(), "origin/main".into())));
        assert_eq!(read_hit("diff against main"), Some(("git-compare-branch".into(), "main".into())));
        assert_eq!(read_hit("confronta con il commit 3fa9c21"), Some(("git-compare-branch".into(), "3fa9c21".into())));
        assert_eq!(read_hit("differenze con lista e insieme"), None, "code, not git");
    }

    #[test]
    fn code_is_not_an_action() {
        assert_eq!(read_hit("lista messaggi bozza"), None);
    }
}
