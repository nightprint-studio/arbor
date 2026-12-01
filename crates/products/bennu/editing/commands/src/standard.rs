//! What every Java programmer writes the same way, asked by name: an algorithm written as a method (`crea metodo
//! fibonacci`, `scrivi un metodo che calcola il fattoriale`, `crea metodo merge sort`) or an idiom written at the caret
//! (`nome classe corrente`, `data di oggi`, `uuid casuale`, `numero casuale tra 1 e 10`).
//!
//! The code is the catalog's (`std.algo.*`, `std.expr.*`, and `sort.helper.*` for a sort with no list named): a new one is
//! a new entry, in Bennu's catalog or the user's. An entry answers only when every word of the command is accounted
//! for — by the entry, or as a word of asking (`crea`, `metodo`, `un`) — so a command that says more (`metodo di merge
//! sort che ordina la lista di messaggi per id`, `nome dei clienti attivi`) is left to the readers that understand it.

use crate::catalog::{Catalog, Entry};
use crate::outcome::{reason, Code, Outcome, Placement};
use crate::scope::Scope;

/// Words that only ask: a verb of making, the kind of thing, articles, prepositions, `che calcola`.
const ASKING: &[&str] = &[
    "crea", "creare", "creami", "genera", "generare", "generami", "scrivi", "scrivere", "scrivimi", "fammi", "fai", "fare", "implementa", "implementare", "aggiungi",
    "dammi", "metti", "inserisci", "voglio", "serve", "mi", "un", "una", "uno", "il", "lo", "la", "l", "i", "gli", "le", "di", "del", "della", "dello", "dei",
    "per", "che", "a", "al", "alla", "con", "metodo", "metodi", "funzione", "funzioni", "statico", "static", "algoritmo", "algorithm", "calcola", "calcolare",
    "calcolo", "restituisce", "ritorna", "restituisca", "ritorni", "create", "generate", "write", "make", "add", "implement", "give", "me", "a", "an", "the",
    "method", "function", "for", "that", "computes", "compute", "returns", "of", "to", "il", "valore", "value", "java",
];

/// Words around a sorting algorithm with no list named: `crea metodo merge sort generico`.
const SORT_AROUND: &[&str] = &["sort", "ordinamento", "ordina", "ordinare", "sorting", "generico", "generic", "lista", "list", "liste", "lists", "elementi"];

/// The answer, when the command asks for one of these by name.
pub fn read(tokens: &[String], scope: &Scope) -> Option<Outcome> {
    let cat = Catalog::bennu();
    let numbers: Vec<&String> = tokens.iter().filter(|t| t.parse::<i64>().is_ok()).collect();
    // every word but the numbers: a word of asking is accounted for by any entry, and may still be the one that names it
    // (`nome del metodo corrente`)
    let content: Vec<&String> = tokens.iter().filter(|t| t.parse::<i64>().is_err()).collect();
    if content.iter().all(|t| ASKING.contains(&t.as_str())) {
        return None;
    }
    // the entry that accounts for every word, and says the most of them
    let best = cat
        .family("std.algo")
        .chain(cat.family("std.expr"))
        .filter_map(|e| fits(e, &content).map(|n| (n, e)))
        .max_by_key(|(n, _)| *n)
        .map(|(_, e)| e);
    if let Some(e) = best {
        let algo = e.id.starts_with("std.algo.");
        let mut text = e.text.clone();
        for (i, slot) in ["n1", "n2"].iter().enumerate() {
            let value = numbers.get(i).map(|n| n.to_string()).or_else(|| e.keys.get(*slot).cloned()).unwrap_or_default();
            text = text.replace(&format!("⦃{slot}⦄"), &value);
        }
        let imports = e.keys.get("imports").map(|i| i.split(',').map(str::to_string).collect()).unwrap_or_default();
        return Some(code(text, if algo && scope.in_body { Placement::Member } else { Placement::Here }, imports, scope, e));
    }
    // a sorting algorithm with no list named, and none in scope (`mergesort` beside a list sorts it): the generic helper
    if scope.vars.iter().any(|(t, _)| crate::constructs::element_of(t).is_some()) {
        return None;
    }
    let helper = cat.said("sort.helper", tokens)?;
    let explained = content.iter().all(|w| helper.words.contains(w) || SORT_AROUND.contains(&w.as_str()) || ASKING.contains(&w.as_str()));
    explained.then(|| {
        let imports = vec!["java.util.ArrayList".into(), "java.util.Comparator".into(), "java.util.List".into()];
        code(helper.text.clone(), if scope.in_body { Placement::Member } else { Placement::Here }, imports, scope, helper)
    })
}

/// How many of the words the entry says, when it accounts for all of them and is named by one.
fn fits(e: &Entry, content: &[&String]) -> Option<usize> {
    // a word meets the entry's as written or by its stem (`correnti` for `corrente`, `primi` for `primo`)
    let meets = |w: &str, x: &str| w == x || (w.chars().count() > 3 && x.chars().count() > 3 && crate::words::same(w, x));
    let named = content.iter().filter(|w| e.words.iter().any(|x| meets(w, x))).count();
    if named == 0 {
        return None;
    }
    let groups: Vec<Vec<&str>> = e.keys.get("with").map(|w| w.split(',').map(|g| g.split('|').collect()).collect()).unwrap_or_default();
    if !groups.iter().all(|g| content.iter().any(|w| g.iter().any(|x| meets(w, x)))) {
        return None;
    }
    let also: Vec<&str> = e.keys.get("also").map(|a| a.split(',').collect()).unwrap_or_default();
    let known = |w: &str| e.words.iter().any(|x| meets(w, x)) || also.iter().any(|x| meets(w, x)) || groups.iter().any(|g| g.iter().any(|x| meets(w, x)));
    content.iter().all(|w| known(w) || ASKING.contains(&w.as_str())).then_some(named * 10 + content.iter().filter(|w| known(w)).count())
}

fn code(text: String, placement: Placement, imports: Vec<String>, scope: &Scope, e: &Entry) -> Outcome {
    let said = e.keys.get("say").map(|s| s.replace('_', " ")).or_else(|| e.keys.get("name").cloned()).unwrap_or_else(|| e.id.clone());
    let why = vec![reason(format!("{said}: scritto come lo scrive Java"), 0.95)];
    Outcome::Code(Code {
        template: text,
        asks: Vec::new(),
        placement,
        member_at: scope.member_at,
        extra_edits: Vec::new(),
        extra_member: None,
        inject: None,
        inject_at: scope.field_at,
        imports,
        import_at: scope.import_at,
        danger: false,
        understood: said,
        confidence: 0.95,
        why,
        learn_key: e.id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::scope_at;

    const IN_METHOD: &str = "class C {\n    void m() {\n        CARET\n    }\n}\n";
    const BETWEEN: &str = "class C {\n    CARET\n}\n";

    fn answer(src: &str, cmd: &str) -> Option<Code> {
        let at = src.find("CARET").unwrap();
        let src = src.replace("CARET", "");
        match read(&crate::words::tokens(cmd), &scope_at(&src, at))? {
            Outcome::Code(c) => Some(c),
            _ => None,
        }
    }

    fn first_line(src: &str, cmd: &str) -> Option<String> {
        answer(src, cmd).map(|c| c.template.lines().next().unwrap_or("").to_string())
    }

    #[test]
    fn algorithms_by_name_in_many_wordings() {
        for (cmd, head) in [
            ("crea metodo fibonacci", "public static long fibonacci(int n) {"),
            ("Crea un metodo che calcola l'ennesimo numero di fibonacci", "public static long fibonacci(int n) {"),
            ("fibonacci", "public static long fibonacci(int n) {"),
            ("scrivi la funzione fattoriale", "public static long factorial(int n) {"),
            ("write a factorial method", "public static long factorial(int n) {"),
            ("metodo per il massimo comun divisore", "public static long gcd(long a, long b) {"),
            ("crea metodo mcd", "public static long gcd(long a, long b) {"),
            ("minimo comune multiplo di due numeri", "public static long lcm(long a, long b) {"),
            ("metodo che verifica se un numero è primo", "public static boolean isPrime(long n) {"),
            ("is prime", "public static boolean isPrime(long n) {"),
            ("ricerca binaria", "public static int binarySearch(int[] sorted, int wanted) {"),
            ("binary search in a sorted array", "public static int binarySearch(int[] sorted, int wanted) {"),
            ("inverti una stringa", "public static String reverse(String text) {"),
            ("verifica se una parola è palindroma", "public static boolean isPalindrome(String text) {"),
            ("potenza", "public static long power(long base, int exponent) {"),
            ("anno bisestile", "public static boolean isLeapYear(int year) {"),
            ("somma delle cifre di un numero", "public static int digitSum(long n) {"),
            ("massimo di un array", "public static int max(int[] values) {"),
            ("fizzbuzz", "public static String fizzBuzz(int n) {"),
        ] {
            assert_eq!(first_line(IN_METHOD, cmd).as_deref(), Some(head), "{cmd}");
        }
    }

    #[test]
    fn an_algorithm_is_a_member_after_the_method_or_at_the_caret_between_members() {
        assert_eq!(answer(IN_METHOD, "crea metodo fibonacci").unwrap().placement, Placement::Member);
        assert_eq!(answer(BETWEEN, "crea metodo fibonacci").unwrap().placement, Placement::Here);
    }

    #[test]
    fn a_sort_with_no_list_is_the_generic_helper() {
        for (cmd, name) in [("crea metodo merge sort", "mergeSort"), ("quicksort generico", "quickSort"), ("bubble sort", "bubbleSort"), ("algoritmo di ordinamento insertion sort", "insertionSort")] {
            let c = answer(IN_METHOD, cmd).unwrap_or_else(|| panic!("{cmd}"));
            assert!(c.template.contains(&format!("List<T> {name}(")), "{cmd}: {}", c.template);
            assert!(c.imports.contains(&"java.util.Comparator".to_string()));
        }
        assert!(answer(IN_METHOD, "metodo di merge sort che ordina la lista di messaggi per id").is_none(), "a list named: the sorting reader's");
    }

    #[test]
    fn idioms_at_the_caret() {
        for (cmd, text) in [
            ("nome classe corrente", "getClass().getSimpleName()"),
            ("nome della classe", "getClass().getSimpleName()"),
            ("current class name", "getClass().getSimpleName()"),
            ("nome completo della classe", "getClass().getName()"),
            ("nome del metodo corrente", "new Object() {}.getClass().getEnclosingMethod().getName()"),
            ("data di oggi", "LocalDate.now()"),
            ("oggi", "LocalDate.now()"),
            ("data e ora correnti", "LocalDateTime.now()"),
            ("adesso", "LocalDateTime.now()"),
            ("timestamp corrente", "System.currentTimeMillis()"),
            ("uuid casuale", "UUID.randomUUID().toString()"),
            ("genera un uuid", "UUID.randomUUID().toString()"),
            ("numero casuale tra 1 e 10", "ThreadLocalRandom.current().nextInt(1, 10 + 1)"),
            ("numero casuale", "ThreadLocalRandom.current().nextInt(0, 100 + 1)"),
            ("nome del thread corrente", "Thread.currentThread().getName()"),
            ("cartella di lavoro", "System.getProperty(\"user.dir\")"),
            ("separatore di riga", "System.lineSeparator()"),
            ("nome dell'utente", "System.getProperty(\"user.name\")"),
        ] {
            let c = answer(IN_METHOD, cmd).unwrap_or_else(|| panic!("{cmd}"));
            assert_eq!(c.template, text, "{cmd}");
            assert_eq!(c.placement, Placement::Here, "{cmd}");
        }
        assert_eq!(answer(IN_METHOD, "data di oggi").unwrap().imports, ["java.time.LocalDate"]);
    }

    #[test]
    fn a_command_that_says_more_is_not_an_idiom() {
        for cmd in ["nome dei clienti attivi", "lista messaggi bozza", "classe OrderService", "oggi i messaggi inviati", "crea metodo che conta i messaggi per stato", "data creazione", "primo messaggio bozza", "potenza del motore del cliente"] {
            assert!(answer(IN_METHOD, cmd).is_none(), "{cmd}");
        }
    }
}
