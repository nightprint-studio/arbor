//! A bench of questions about the manual, asked as people ask them — Italian and English, paraphrased, with a typo
//! now and then, about a shortcut or a whole feature — against the real index (`help.json`), through the short
//! command's own reading: is it taken for a question, and is the right page first, or among the first three?
//!
//! It prints every miss with what came instead, so a failing run says what to fix: the question's words, the
//! page's words, or the ranking. The thresholds are the floor the manual must keep; raise them as it gets better.

use bennu_commands::prelude::{is_question, search_docs, use_docs};
use bennu_commands::words::{all_means_list, tokens};

/// `(question, pages that answer it)` — a page id of the docs panel, or a page name for Arbor's own pages.
const BENCH: &[(&str, &[&str])] = &[
    // refactoring & navigation
    ("come rinomino un metodo?", &["refactoring"]),
    ("come rinomno un metodo", &["refactoring"]),
    ("come estraggo un metodo", &["refactoring"]),
    ("come faccio a invertire un if", &["refactoring"]),
    ("come aggiungo un parametro a un metodo", &["refactoring"]),
    ("come sposto una classe in un altro package", &["refactoring", "project-tree"]),
    ("come cerco una classe", &["goto", "navigation"]),
    ("come vado alla dichiarazione", &["navigation"]),
    ("come trovo gli usi di un metodo", &["navigation"]),
    ("come vedo la gerarchia delle chiamate", &["navigation", "lsp"]),
    ("come torno alla posizione precedente", &["navigation"]),
    ("come vado all'implementazione", &["navigation"]),
    ("how do I rename a class", &["refactoring"]),
    ("how do I find usages", &["navigation"]),
    // testing & debugging
    ("come lancio i test", &["testing"]),
    ("come lancio i tset", &["testing"]),
    ("come faccio il debug di un test", &["testing", "debugging"]),
    ("come metto un breakpoint condizionale", &["debugging"]),
    ("cos'è un logpoint", &["debugging"]),
    ("come aggiungo una watch durante il debug", &["debug-values"]),
    ("how to run the tests", &["testing"]),
    ("how do I set a conditional breakpoint", &["debugging"]),
    // build & run
    ("come eseguo la clean install", &["maven"]),
    ("come salto i test in maven", &["maven"]),
    ("come attivo un profilo maven", &["maven"]),
    ("how to skip tests in maven", &["maven"]),
    ("come creo una configurazione di esecuzione", &["running"]),
    ("dove vedo l'output del programma", &["running"]),
    ("come imposto le variabili d'ambiente", &["running"]),
    ("how to create a run configuration", &["running"]),
    ("come avvio l'applicazione su tomcat", &["tomcat"]),
    ("come cambio la versione del jdk", &["jdk"]),
    ("come lancio un task gradle", &["gradle"]),
    // dependencies
    ("dove vedo le dipendenze", &["dependencies"]),
    ("where are the dependencies", &["dependencies"]),
    ("come trovo le vulnerabilità delle dipendenze", &["dependency-security", "dependencies"]),
    ("perché una dipendenza ha una versione diversa", &["dependency-versions"]),
    ("come vedo il grafo dei moduli", &["module-graph"]),
    // editing & formatting
    ("come formatto il codice", &["formatter"]),
    ("como formatto il codice", &["formatter"]),
    ("how to format the code", &["formatter"]),
    ("come imposto lo stile di formattazione per un progetto", &["formatter"]),
    ("come apro due editor affiancati", &["editing"]),
    ("come piego il codice", &["editing"]),
    ("come cambio l'encoding di un file", &["encodings"]),
    ("come correggo i caratteri rotti", &["encodings"]),
    ("come testo una regex", &["regex"]),
    ("come vedo la struttura del file", &["structure"]),
    // history & files
    ("come funziona la storia locale", &["local-history"]),
    ("come recupero un file cancellato", &["local-history", "project-tree"]),
    ("how do I recover a deleted file", &["local-history", "project-tree"]),
    ("come rinomino un file", &["project-tree"]),
    // search & templates
    ("come uso la ricerca strutturale", &["structural", "structural-run"]),
    ("come sostituisco un'espressione in tutto il progetto", &["structural-run", "structural", "editing"]),
    ("come creo un template", &["templates", "template-language"]),
    ("come funzionano le abbreviazioni", &["completion-templates", "templates"]),
    ("cosa sono i postfix template", &["completion-templates"]),
    // completion & short commands
    ("come funziona il completamento", &["completion", "completion-order", "completion-writing"]),
    ("come funziona il ghost text", &["completion-smart"]),
    ("come funziona il comando breve", &["commands"]),
    ("come scrivo un comando breve", &["commands"]),
    ("come salvo una macro nel comando breve", &["commands-actions"]),
    ("come creo un'osservazione che mi avvisa quando finisce la build", &["commands-watches"]),
    ("what are short commands", &["commands"]),
    ("come genero getter e setter", &["generators", "completion-missing", "refactoring"]),
    ("how do I generate a builder", &["generators"]),
    // frameworks
    ("come verifico le query jpa", &["jpa"]),
    ("come genero un'entità da una tabella", &["jpa", "generators", "templates", "template-reference"]),
    ("come funzionano i mapper mybatis", &["mybatis"]),
    ("come controllo gli statement mybatis sul database", &["mybatis-statements", "mybatis-checks"]),
    ("come vedo gli endpoint", &["spring-web", "jaxrs"]),
    ("come vedo i bean spring", &["spring"]),
    ("dove si configurano le property spring", &["spring-config"]),
    ("perché la mia @Transactional non funziona", &["spring-proxies"]),
    ("come funzionano le etichette i18n", &["i18n", "message-bundles"]),
    ("come vedo le chiavi dei message bundle", &["message-bundles"]),
    ("come navigo da una jsp alla sua action struts", &["struts"]),
    ("come funzionano i file di validazione struts", &["struts", "validation"]),
    ("come vedo i form di una jsp", &["forms", "struts"]),
    // validation
    ("come vedo i problemi del progetto", &["validation"]),
    ("come disattivo un controllo", &["validation"]),
    ("come convalido tutto il progetto", &["validation"]),
    ("what does the problems panel show", &["validation"]),
    // tools
    ("come registro il profiler", &["profiler"]),
    ("come leggo una registrazione del profiler", &["profiler", "imber-bevy"]),
    ("how to profile a running jvm", &["profiler", "imber-bevy"]),
    ("come configuro un language server", &["lsp-setup", "lsp"]),
    ("come installo un language server per svelte", &["lsp-setup"]),
    ("how do I install a language server", &["lsp-setup"]),
    ("come creo un nuovo progetto", &["new-project"]),
    ("come apro un progetto", &["getting-started", "projects"]),
    ("come cambio il tema", &["appearance"]),
    ("how do I change the theme", &["appearance"]),
    ("cos'è la modalità senza distrazioni", &["appearance"]),
    ("come uso la voce", &["voice"]),
    // shortcuts
    ("quali sono le scorciatoie da tastiera", &["shortcuts"]),
    ("con quale tasto rinomino?", &["refactoring", "shortcuts"]),
    ("con quale tasto formatto il codice", &["shortcuts", "formatter"]),
    ("qual è la scorciatoia per cercare una classe", &["shortcuts", "goto", "navigation"]),
    // Imber
    ("come imposto la chiave api di imber", &["imber-start", "imber-settings", "imber-faq"]),
    ("quanto costa imber", &["imber-cost"]),
    ("come creo una schedulazione di imber", &["imber-schedules"]),
    ("come do i permessi a imber", &["imber-permissions"]),
    ("cosa invia imber ai server", &["imber-privacy"]),
    ("come annullo le modifiche di imber", &["imber-review"]),
    // —— tricky and specific: a detail of a feature, a "why", an indirect wording ——
    ("perché il debugger non si ferma sul breakpoint", &["debugging"]),
    ("come faccio a fermarmi solo alla decima iterazione di un ciclo", &["debugging"]),
    ("come vedo il valore di una variabile durante il debug", &["debug-values"]),
    ("posso fare il debug di un programma rust", &["debugging", "cargo"]),
    ("come metto un breakpoint che scrive nel log senza fermarsi", &["debugging"]),
    ("why doesn't my breakpoint stop", &["debugging"]),
    ("dove finisce l'output della build maven", &["maven"]),
    ("where does the maven output go", &["maven"]),
    ("quale jdk usa la build", &["jdk", "running"]),
    ("which jdk does the build use", &["jdk", "running"]),
    ("come escludo una dipendenza transitiva", &["dependency-versions"]),
    ("how do I exclude a transitive dependency", &["dependency-versions"]),
    ("come vedo i conflitti tra versioni delle dipendenze", &["dependency-versions"]),
    ("cosa succede se un jar non c'è", &["dependencies"]),
    ("come aggiungo una dipendenza in cargo", &["cargo"]),
    ("perché la mia query derivata è segnata come errore", &["jpa"]),
    ("come creo una proiezione jpa", &["jpa"]),
    ("come vedo i bean condizionali", &["spring-config"]),
    ("how can I see which beans are conditional", &["spring-config"]),
    ("come scrivo un file .env", &["spring-config"]),
    ("quale application.yml viene usato", &["spring-config"]),
    ("perché @Async non funziona su un metodo privato", &["spring-proxies"]),
    ("perché mockito dice che lo stubbing non è usato", &["mockito"]),
    ("come passo da junit ad assertj", &["assertj"]),
    ("come scrivo un cron per @Scheduled", &["scheduled"]),
    ("come aggiungo un vincolo di bean validation", &["bean-validation"]),
    ("come navigo da un campo del form alla sua action", &["struts", "forms"]),
    ("come leggo un file con l'encoding sbagliato senza modificarlo", &["encodings"]),
    ("come converto un file in utf-8", &["encodings"]),
    ("how do I convert a file to utf-8", &["encodings"]),
    ("come cerco tutti i System.out.println nel progetto", &["structural-run", "structural", "commands-actions", "editing"]),
    ("come copio una classe", &["project-tree"]),
    ("come creo un nuovo modulo", &["project-tree", "new-project"]),
    ("perché non trova una classe che esiste", &["index", "goto", "navigation"]),
    ("come vedo le classi dentro un jar", &["goto"]),
    ("come apro un file per nome", &["goto"]),
    ("come controllo il gitblame", &["editing"]),
    ("come vedo il git blame di un file", &["editing"]),
    ("come vado a una riga precisa", &["navigation"]),
    ("how to go to a specific line", &["navigation"]),
    ("come vedo chi usa un campo", &["navigation"]),
    ("come vedo le sottoclassi", &["navigation", "lsp"]),
    ("come genero equals e hashcode", &["generators", "completion-missing"]),
    ("come genero un mapper mapstruct", &["mapstruct", "generators"]),
    ("come genero un client http dagli endpoint spring", &["generators"]),
    ("come genero un servizio soap", &["generators"]),
    ("come scrivo un ciclo in un template", &["template-language"]),
    ("come uso un filtro in un template", &["template-language"]),
    ("cosa legge un template dal progetto", &["template-reference", "templates"]),
    ("come faccio partire due programmi insieme", &["running", "debugging", "live"]),
    ("come vedo i processi in esecuzione", &["live"]),
    ("come vedo le chiamate http verso localhost", &["live"]),
    ("come trovo il metodo più lento", &["profiler"]),
    ("come confronto due registrazioni del profiler", &["profiler"]),
    ("come installo il language server di typescript", &["lsp-setup"]),
    ("perché il language server non parte", &["lsp-setup"]),
    ("come rinomino una variabile in tutto il progetto", &["refactoring"]),
    ("come trasformo una catena di if in uno switch", &["refactoring"]),
    ("come estraggo un'interfaccia da una classe", &["refactoring"]),
    ("come cancello una classe in sicurezza", &["refactoring"]),
    ("come scrivo un comando che aspetta la fine dei test", &["commands-actions", "commands-watches"]),
    ("come chiedo al comando breve i colli di bottiglia", &["commands-questions"]),
    ("come cambio la dimensione del testo", &["appearance"]),
    ("come nascondo le barre laterali", &["appearance"]),
    ("come detto un comando a voce", &["voice"]),
    ("come riduco il costo di imber", &["imber-cost"]),
    ("come compatto una conversazione di imber", &["imber-cost"]),
    ("imber può modificare i miei file?", &["imber-permissions", "imber-review"]),
    ("cosa sono le skill di imber", &["imber-skills"]),
    ("come faccio lavorare imber su più cose in parallelo", &["imber-subagents", "imber-conversations"]),
];

struct Miss {
    question: &'static str,
    expected: &'static [&'static str],
    got: Vec<String>,
    detected: bool,
}

#[test]
fn the_manual_answers_questions_as_people_ask_them() {
    use_docs(super::help::doc_sections());
    let (mut detected, mut top1, mut top3) = (0usize, 0usize, 0usize);
    let mut misses: Vec<Miss> = Vec::new();
    for (question, expected) in BENCH {
        let words = all_means_list(tokens(question));
        let is_q = is_question(&words, question);
        let hits = search_docs(&words, 3);
        let pages: Vec<String> = hits.iter().map(|h| h.page_id.clone()).collect();
        let first = pages.first().is_some_and(|p| expected.contains(&p.as_str()));
        let any = pages.iter().any(|p| expected.contains(&p.as_str()));
        detected += usize::from(is_q);
        top1 += usize::from(first);
        top3 += usize::from(any);
        if !first || !is_q {
            misses.push(Miss { question, expected, got: hits.iter().map(|h| format!("{} › {}", h.page_id, h.title)).collect(), detected: is_q });
        }
    }
    let n = BENCH.len() as f64;
    let (d, t1, t3) = (detected as f64 / n, top1 as f64 / n, top3 as f64 / n);
    println!("docs bench: {} questions · taken as questions {:.0}% · right page first {:.0}% · in the first three {:.0}%", BENCH.len(), d * 100.0, t1 * 100.0, t3 * 100.0);
    for m in &misses {
        println!("  {}{:<60} want {:?}\n      got {:?}", if m.detected { "" } else { "[not a question] " }, m.question, m.expected, m.got);
    }
    assert!(d >= 0.98, "too few taken as questions: {:.0}%", d * 100.0);
    assert!(t3 >= 0.92, "too few answered in the first three: {:.0}%", t3 * 100.0);
    assert!(t1 >= 0.82, "too few answered first: {:.0}%", t1 * 100.0);
}
