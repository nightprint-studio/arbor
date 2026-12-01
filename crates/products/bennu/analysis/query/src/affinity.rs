//! How much a candidate's NAME echoes the name of the thing being filled.
//!
//! In `Customer customer = |` the candidates `customer`, `getCustomer()` and `findCustomer(..)` all
//! say the same word as the hole, and nothing about their types needs to. It is the second-strongest
//! thing a person uses to pick from a list — after "can it be written here" — and it is the one
//! signal the ranking had no word for: an argument `findByCustomerId(|)` wants `customerId` over
//! `orderId` for no reason a type could ever give.
//!
//! ## What it reads, and what it ignores
//!
//! Names are cut into words (`customerId` → `customer`, `id`; `MAX_VALUE` → `max`, `value`), a
//! leading *verb* is dropped (`getCustomerId` is the thing `customerId`, read), the words that are
//! grammar rather than meaning (`by`, `of`, `for`) are dropped, and a plural is read as its singular
//! (`orders` and `order` are one word). What is compared is the words that remain — never the
//! spelling — so `customer_id` and `customerId` agree.
//!
//! The answer is a small number of points, graded by how much of the name is shared. It is a
//! tie-breaker with a voice, not a verdict: the caller scales it by the user's strength setting.

/// Points for a candidate that says exactly the words of the hole.
pub const EXACT: i32 = 30;
/// Points when one name is the tail of the other — `customerId` for a hole called `id`.
pub const TAIL: i32 = 18;
/// Points when one name begins with the other — `orderList` for a hole called `order`.
pub const HEAD: i32 = 14;
/// Points for sharing any word at all.
pub const SHARED: i32 = 8;

/// Verbs a name starts with that say HOW a value is reached, not WHAT it is.
const LEADING_VERBS: &[&str] = &[
    "get", "is", "has", "can", "find", "fetch", "load", "read", "to", "as", "new", "create", "build",
    "make", "with", "set", "of", "from",
];

/// Words that connect rather than mean.
const FILLER: &[&str] = &["by", "of", "for", "the", "and", "in", "with"];

/// How much `candidate` echoes `hole`, `0` when they share nothing. See the module docs.
pub fn name_affinity(candidate: &str, hole: &str) -> i32 {
    let c = significant(candidate);
    let h = significant(hole);
    if c.is_empty() || h.is_empty() {
        return 0;
    }
    if c == h {
        EXACT
    } else if c.ends_with(&h) || h.ends_with(&c) {
        TAIL
    } else if c.starts_with(&h) || h.starts_with(&c) {
        HEAD
    } else if c.iter().any(|w| h.contains(w)) {
        SHARED
    } else {
        0
    }
}

/// The meaningful, singular words of a name.
fn significant(name: &str) -> Vec<String> {
    let mut words = split_words(name);
    // Only LEADING verbs, and never the last word: `get` alone is a name, not a verb with nothing
    // after it.
    while words.len() > 1 && LEADING_VERBS.contains(&words[0].as_str()) {
        words.remove(0);
    }
    words
        .into_iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .map(|w| singular(&w))
        .collect()
}

/// `customerId` → `[customer, id]`, `MAX_VALUE` → `[max, value]`, `HTTPServer` → `[http, server]`.
fn split_words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            push_word(&mut words, &mut current);
            continue;
        }
        let previous = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let starts_word = c.is_uppercase()
            && previous.is_some_and(|p| {
                p.is_lowercase()
                    || p.is_ascii_digit()
                    // `HTTPServer`: the `S` ends an acronym when a lowercase letter follows it.
                    || (p.is_uppercase() && next.is_some_and(|n| n.is_lowercase()))
            });
        if starts_word {
            push_word(&mut words, &mut current);
        }
        current.extend(c.to_lowercase());
    }
    push_word(&mut words, &mut current);
    words
}

fn push_word(words: &mut Vec<String>, current: &mut String) {
    if !current.is_empty() {
        words.push(std::mem::take(current));
    }
}

/// The singular of a word, so `orders` meets `order` and `messaggi` meets `messaggio` — `arbor-phrase`'s, the one answer
/// every crate shares.
fn singular(word: &str) -> String {
    arbor_phrase::prelude::singular(word).unwrap_or_else(|| word.to_string())
}

// ── the wider context: the method being written, and what was just written ────────────────────────

/// Points for a candidate that shares a word with the name of the method the caret is in.
pub const SCOPE: i32 = 6;
/// Points, at most, for a name declared on the line right above the caret; fewer further up.
pub const RECENT: i32 = 10;
/// How many lines above the caret count as "just written".
pub const RECENT_WINDOW: u32 = 25;

/// How much `candidate` echoes the method the caret is in: inside `cancelOrder(…)`, `order` and
/// `setCancelled` say what the method is about. `0` when they share nothing.
pub fn scope_affinity(candidate: &str, scope_words: &[String]) -> i32 {
    if scope_words.is_empty() {
        return 0;
    }
    let shared = significant(candidate).iter().filter(|w| scope_words.contains(w)).count();
    match shared {
        0 => 0,
        1 => SCOPE,
        _ => SCOPE + SCOPE / 2,
    }
}

/// Points for a name declared `lines` above the caret: what was just written is very probably what
/// comes next, and it fades over [`RECENT_WINDOW`] lines.
pub fn recency_points(lines: u32) -> i32 {
    if lines >= RECENT_WINDOW {
        return 0;
    }
    (RECENT as u32 * (RECENT_WINDOW - lines) / RECENT_WINDOW) as i32
}

/// The meaningful words of the method that encloses `caret` — `cancelOrder` → `cancel`, `order` —
/// or none at top level. Read off the text: the innermost `{` that opens a method body.
pub fn method_words(source: &str, caret: usize) -> Vec<String> {
    let caret = caret.min(source.len());
    let bytes = source.as_bytes();
    let mut depth = 0i32;
    let mut i = caret;
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b'}' => depth += 1,
            b'{' if depth > 0 => depth -= 1,
            b'{' => {
                // the text that opened this block, back to the previous statement boundary
                let head_start = source[..i].rfind([';', '{', '}']).map_or(0, |p| p + 1);
                let head = &source[head_start..i];
                if let Some(name) = method_name(head) {
                    return significant(name);
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

/// `public void cancelOrder(Long id) throws X` → `cancelOrder`; a control statement, a lambda or a
/// class body opener → `None`.
fn method_name(head: &str) -> Option<&str> {
    let open = head.find('(')?;
    let before = head[..open].trim_end();
    let name_start = before.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).map_or(0, |p| p + 1);
    let name = &before[name_start..];
    let keyword = matches!(name, "if" | "for" | "while" | "switch" | "catch" | "synchronized" | "try" | "do" | "else" | "return" | "new");
    // a method declaration has something before its name: a type, `void`, a modifier
    let declared = !before[..name_start].trim().is_empty();
    (!name.is_empty() && !keyword && declared && !head.contains("->")).then_some(name)
}

/// Names declared in the lines just above `caret`, each with how many lines up: locals, fields and
/// methods written a moment ago. Read off the text with the cheapest rule that holds — a name right
/// after a type-looking word and right before `=`, `;`, `,`, `)` or `(`.
pub fn recent_names(source: &str, caret: usize) -> std::collections::HashMap<String, u32> {
    let caret = caret.min(source.len());
    let mut out = std::collections::HashMap::new();
    let above = &source[..caret];
    let lines: Vec<&str> = above.lines().collect();
    // the caret's own line is not "above"
    let upto = if above.ends_with('\n') { lines.len() } else { lines.len().saturating_sub(1) };
    for (distance, line) in lines[..upto].iter().rev().enumerate().take(RECENT_WINDOW as usize) {
        let distance = distance as u32 + 1;
        for name in declared_on(line) {
            out.entry(name).or_insert(distance);
        }
    }
    out
}

fn declared_on(line: &str) -> Vec<String> {
    let code = line.split("//").next().unwrap_or("");
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in code.char_indices() {
        let part = c.is_alphanumeric() || c == '_' || c == '$';
        match (part, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((s, &code[s..i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        words.push((s, &code[s..]));
    }
    let mut out = Vec::new();
    for pair in words.windows(2) {
        let ((_, ty), (at, name)) = (pair[0], pair[1]);
        let after = code[at + name.len()..].trim_start().chars().next();
        let typey = ty.chars().next().is_some_and(char::is_uppercase)
            || matches!(ty, "int" | "long" | "double" | "float" | "boolean" | "char" | "byte" | "short" | "var" | "void")
            || code[..at].trim_end().ends_with('>')
            || code[..at].trim_end().ends_with(']');
        let between = code[pair[0].0 + ty.len()..at].trim();
        let declaration_end = matches!(after, Some('=' | ';' | ',' | ')' | '(' | ':'));
        if typey && declaration_end && (between.is_empty() || between.chars().all(|c| matches!(c, '>' | ']' | '['))) && !matches!(ty, "return" | "new" | "throw") && name.chars().next().is_some_and(|c| c.is_lowercase() || c == '_') {
            out.push(name.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_enclosing_method_lends_its_words() {
        let src = "class A {\n  void cancelOrder(Long id) {\n    if (id != null) {\n      x\n    }\n  }\n}";
        let caret = src.find("x\n").unwrap();
        assert_eq!(method_words(src, caret), ["cancel", "order"]);
        assert!(scope_affinity("setOrderStatus", &method_words(src, caret)) > 0);
        assert_eq!(scope_affinity("customer", &method_words(src, caret)), 0);
        assert!(method_words("class A {\n  x\n}", 12).is_empty(), "a class body is no method");
    }

    #[test]
    fn control_statements_and_lambdas_are_not_methods() {
        let src = "class A {\n  void sendInvoice() {\n    for (int i = 0; i < 3; i++) {\n      while (ok) {\n        list.forEach(x -> {\n          y\n        });\n      }\n    }\n  }\n}";
        let caret = src.find("y\n").unwrap();
        assert_eq!(method_words(src, caret), ["send", "invoice"]);
    }

    #[test]
    fn a_method_of_an_anonymous_class_is_the_innermost() {
        let src = "class A {\n  void load() {\n    new Runnable() {\n      public void runImport() {\n        z\n      }\n    };\n  }\n}";
        let caret = src.find("z\n").unwrap();
        assert_eq!(method_words(src, caret), ["run", "import"]);
    }

    #[test]
    fn a_caret_after_a_closed_method_is_not_inside_it() {
        let src = "class A {\n  void cancelOrder() {\n  }\n  w\n}";
        assert!(method_words(src, src.find("w\n").unwrap()).is_empty());
    }

    #[test]
    fn two_shared_words_count_more_than_one() {
        let words = vec!["cancel".to_string(), "order".to_string()];
        assert!(scope_affinity("cancelOrder", &words) > scope_affinity("orderId", &words));
        assert_eq!(scope_affinity("orderId", &[]), 0);
    }

    #[test]
    fn declarations_are_told_from_other_statements() {
        assert_eq!(declared_on("    Order order = repo.find(id);"), ["order"]);
        assert_eq!(declared_on("    Map<String, List<Item>> byCode = new HashMap<>();"), ["byCode"]);
        assert_eq!(declared_on("    String[] parts = s.split(\",\");"), ["parts"]);
        assert_eq!(declared_on("    for (Order o : orders) {"), ["o"]);
        assert_eq!(declared_on("  public void save(Customer customer, int retries) {"), ["save", "customer", "retries"]);
        assert!(declared_on("    return total;").is_empty());
        assert!(declared_on("    total = total + 1;").is_empty());
        assert!(declared_on("    throw new IllegalStateException(msg);").is_empty());
        assert!(declared_on("    // Order order = old;").is_empty());
        assert!(declared_on("    log.info(\"x\");").is_empty());
    }

    #[test]
    fn the_caret_line_and_far_lines_are_not_recent() {
        let mut src = String::from("void m() {\n  Order early = null;\n");
        for _ in 0..RECENT_WINDOW + 2 {
            src.push_str("  call();\n");
        }
        src.push_str("  Item late = null;\n  Item now = ");
        let recent = recent_names(&src, src.len());
        assert_eq!(recent.get("late"), Some(&1));
        assert!(!recent.contains_key("now"), "the caret's own line");
        assert!(!recent.contains_key("early"), "past the window");
    }

    #[test]
    fn recency_fades_monotonically() {
        let points: Vec<i32> = (1..=RECENT_WINDOW).map(recency_points).collect();
        assert!(points.windows(2).all(|w| w[0] >= w[1]), "{points:?}");
        assert!(points[0] > 0);
    }

    #[test]
    fn what_was_just_declared_is_recent_and_fades() {
        let src = "void m() {\n  Order order = repo.find();\n  List<Item> items = new ArrayList<>();\n  int total = 0;\n  \n}";
        let caret = src.rfind("  \n").unwrap() + 2;
        let recent = recent_names(src, caret);
        assert_eq!(recent.get("total"), Some(&1));
        assert_eq!(recent.get("items"), Some(&2));
        assert_eq!(recent.get("order"), Some(&3));
        assert!(!recent.contains_key("repo"));
        assert!(recency_points(1) > recency_points(10));
        assert_eq!(recency_points(RECENT_WINDOW), 0);
    }

    #[test]
    fn words_are_split_on_case_underscores_and_acronyms() {
        assert_eq!(split_words("customerId"), ["customer", "id"]);
        assert_eq!(split_words("MAX_VALUE"), ["max", "value"]);
        assert_eq!(split_words("HTTPServer"), ["http", "server"]);
        assert_eq!(split_words("order2Items"), ["order2", "items"]);
    }

    #[test]
    fn the_same_words_are_an_exact_echo_whatever_the_spelling() {
        assert_eq!(name_affinity("customerId", "customer_id"), EXACT);
        assert_eq!(name_affinity("customer", "customer"), EXACT);
    }

    /// `Customer customer = getCustomer()` — the verb says how it is reached, not what it is.
    #[test]
    fn a_leading_verb_is_not_part_of_the_meaning() {
        assert_eq!(name_affinity("getCustomer", "customer"), EXACT);
        assert_eq!(name_affinity("findCustomerById", "customer"), HEAD);
        assert_eq!(name_affinity("isActive", "active"), EXACT);
    }

    #[test]
    fn a_plural_is_read_as_its_singular() {
        assert_eq!(name_affinity("orders", "order"), EXACT);
        assert_eq!(name_affinity("categories", "category"), EXACT);
        assert_eq!(name_affinity("class", "clas"), 0, "`ss` is not a plural");
    }

    #[test]
    fn a_shared_tail_or_head_scores_less_than_the_whole_name() {
        assert_eq!(name_affinity("customerId", "id"), TAIL);
        assert_eq!(name_affinity("orderList", "order"), HEAD);
        assert!(EXACT > TAIL && TAIL > HEAD && HEAD > SHARED && SHARED > 0);
    }

    #[test]
    fn any_shared_word_earns_the_smallest_credit() {
        assert_eq!(name_affinity("shippingAddress", "billingAddress"), SHARED);
        assert_eq!(name_affinity("addressLine", "mailingAddressBook"), SHARED);
    }

    #[test]
    fn unrelated_names_earn_nothing() {
        assert_eq!(name_affinity("total", "customer"), 0);
        assert_eq!(name_affinity("", "customer"), 0);
        assert_eq!(name_affinity("customer", ""), 0);
    }

    /// `get` on its own is a name, not a verb with nothing after it.
    #[test]
    fn a_bare_verb_is_kept_as_a_name() {
        assert_eq!(name_affinity("get", "get"), EXACT);
        assert_eq!(name_affinity("get", "customer"), 0);
    }

    /// Filler words connect rather than mean: `findByCustomerId` and `customerId` agree.
    #[test]
    fn filler_words_are_ignored() {
        assert_eq!(name_affinity("findByCustomerId", "customerId"), EXACT);
        assert_eq!(name_affinity("listOfOrders", "orders"), TAIL);
    }
}
