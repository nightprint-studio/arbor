//! Questions answered on a small project written for them: a shop with services, a model, a controller, a module, tests,
//! JSPs, documentation — every kind of row the backend gives.

use bennu_java::prelude::extract_symbols;

use crate::outcome::Outcome;
use crate::project_query::{bean_row, endpoint_row, file_row, folder_row, java_rows, read, run, BeanFacts, Context, EndpointFacts, Row};

const ROOT: &str = "C:/work/shop";

const JAVA: &[(&str, &str)] = &[
    ("src/main/java/it/shop/service/BaseService.java", "package it.shop.service;\npublic abstract class BaseService {\n    protected void log(String m) {\n        System.out.println(m);\n    }\n}\n"),
    ("src/main/java/it/shop/service/Auditable.java", "package it.shop.service;\npublic interface Auditable {\n    void audit();\n}\n"),
    ("src/main/java/it/shop/service/Notifier.java", "package it.shop.service;\npublic interface Notifier {\n    void send(String to, String text);\n}\n"),
    (
        "src/main/java/it/shop/service/OrderService.java",
        "package it.shop.service;\n\n/** Orders. */\n@Service\npublic class OrderService extends BaseService implements Auditable {\n    public static final int MAX_ROWS = 50;\n    @Autowired\n    private OrderRepository repository;\n    private String name;\n\n    public OrderService(OrderRepository repository) {\n        this.repository = repository;\n    }\n\n    /** Saves an order. */\n    @Transactional\n    public void save(Order order, String who) {\n        repository.save(order);\n    }\n\n    public java.util.List<Order> findAll() {\n        return repository.findAll();\n    }\n\n    public void audit() {\n    }\n\n    private int count(String a, String b, String c, String d, String e, String f) {\n        return 6;\n    }\n}\n",
    ),
    ("src/main/java/it/shop/service/InvoiceService.java", "package it.shop.service;\npublic class InvoiceService {\n    public void issue() {\n    }\n}\n"),
    ("src/main/java/it/shop/model/Order.java", "package it.shop.model;\n@Entity\npublic class Order {\n    private Long id;\n    private java.util.Date createdAt;\n    private OrderState state;\n}\n"),
    ("src/main/java/it/shop/model/OrderState.java", "package it.shop.model;\npublic enum OrderState { OPEN, PAID, SHIPPED }\n"),
    ("src/main/java/it/shop/model/Nothing.java", "package it.shop.model;\npublic enum Nothing { ; }\n"),
    ("src/main/java/it/shop/model/OrderDto.java", "package it.shop.model;\npublic record OrderDto(Long id, String who) {}\n"),
    (
        "src/main/java/it/shop/web/OrderController.java",
        "package it.shop.web;\n@RestController\npublic class OrderController {\n    @PreAuthorize(\"hasRole('ADMIN')\")\n    @PostMapping(\"/orders\")\n    public Order create(@Valid @RequestBody Order order) {\n        return order;\n    }\n\n    @GetMapping(\"/orders/{id}\")\n    public Order read(@PathVariable Long id) {\n        return null;\n    }\n}\n",
    ),
    ("src/main/java/it/shop/repo/OrderRepository.java", "package it.shop.repo;\npublic interface OrderRepository extends JpaRepository<Order, Long> {\n    java.util.List<Order> findByState(OrderState state);\n}\n"),
    ("core/src/main/java/it/core/CoreService.java", "package it.core;\npublic class CoreService extends BaseService {\n}\n"),
    ("core/src/main/java/it/core/Audit.java", "package it.core;\npublic @interface Audit {\n}\n"),
    ("src/test/java/it/shop/service/OrderServiceTest.java", "package it.shop.service;\nclass OrderServiceTest {\n    @Test\n    void saves() {\n    }\n}\n"),
];

const OTHER_FILES: &[(&str, u64)] = &[
    ("src/main/webapp/index.jsp", 1200),
    ("src/main/webapp/admin/users.jsp", 800),
    ("src/main/webapp/WEB-INF/web.xml", 500),
    ("pom.xml", 3000),
    ("docs/readme.md", 200_000),
];

fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    let mut files: Vec<(String, u64)> = OTHER_FILES.iter().map(|(p, s)| (p.to_string(), *s)).collect();
    for (rel, src) in JAVA {
        let path = format!("{ROOT}/{rel}");
        out.extend(java_rows(&path, src, &extract_symbols(src)));
        files.push((rel.to_string(), src.len() as u64));
    }
    for (i, (rel, size)) in files.iter().enumerate() {
        out.push(file_row(&format!("{ROOT}/{rel}"), *size, 1_000 + i as u64, None));
    }
    // every folder, with the files directly in it and its subfolders
    let mut folders: std::collections::BTreeMap<String, (u64, std::collections::BTreeSet<String>, u64)> = std::collections::BTreeMap::new();
    for (rel, size) in &files {
        let mut dir = rel.as_str();
        let mut direct = true;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            let e = folders.entry(parent.to_string()).or_default();
            if direct {
                e.0 += 1;
                e.2 += size;
            } else {
                e.1.insert(dir.to_string());
            }
            direct = false;
            dir = parent;
        }
    }
    folders.entry("docs".into()).or_default().1.insert("docs/empty".into());
    folders.insert("docs/empty".into(), Default::default());
    for (dir, (n, subfolders, size)) in folders {
        out.push(folder_row(&format!("{ROOT}/{dir}"), n, subfolders.len() as u64, size, 0));
    }
    let controller = JAVA.iter().find(|(p, _)| p.ends_with("OrderController.java")).map(|(_, s)| *s).unwrap();
    let symbols = extract_symbols(controller);
    let file = format!("{ROOT}/src/main/java/it/shop/web/OrderController.java");
    for (methods, path, handler, params, line) in [
        (vec!["POST".to_string()], "/orders", "create", vec![("Order".to_string(), "order".to_string())], 6),
        (vec!["GET".to_string()], "/orders/{id}", "read", vec![("Long".to_string(), "id".to_string())], 11),
    ] {
        let facts = EndpointFacts { methods, path: path.into(), class: "it.shop.web.OrderController".into(), handler: handler.into(), params, returns: "Order".into(), file: file.clone(), line: Some(line) };
        out.push(endpoint_row(facts, Some((controller, &symbols))));
    }
    out.push(bean_row(BeanFacts { name: "orderService".into(), type_name: "it.shop.service.OrderService".into(), how: "@Service".into(), scope: String::new(), supertypes: vec!["BaseService".into()], file: format!("{ROOT}/src/main/java/it/shop/service/OrderService.java"), line: Some(4), library: None }));
    out.push(bean_row(BeanFacts { name: "dataSource".into(), type_name: "javax.sql.DataSource".into(), how: "@Bean".into(), scope: String::new(), supertypes: Vec::new(), file: String::new(), line: None, library: Some("spring-boot-autoconfigure".into()) }));
    out
}

fn ask_here(text: &str, here: Option<&str>) -> Outcome {
    let q = read(text).unwrap_or_else(|| panic!("«{text}» was not read"));
    let here = here.map(|h| format!("{ROOT}/{h}"));
    let rows = rows();
    run(&q, &rows.iter().collect::<Vec<_>>(), Context { root: ROOT, here: here.as_deref() })
}

fn ask(text: &str) -> Outcome {
    ask_here(text, None)
}

/// The title and the labels of what a question found.
fn found(text: &str) -> (String, Vec<String>) {
    match ask(text) {
        Outcome::Found { title, items, .. } => (title, items.into_iter().map(|i| i.label).collect()),
        other => panic!("«{text}» → {other:?}"),
    }
}

/// The title and the lines of an answer in words.
fn said(text: &str) -> (String, Vec<String>) {
    match ask(text) {
        Outcome::Answer { title, lines, .. } => (title, lines),
        other => panic!("«{text}» → {other:?}"),
    }
}

#[test]
fn the_examples_answered() {
    assert_eq!(found("contami la lista di interfacce"), ("3 interfacce".into(), vec!["Auditable".into(), "Notifier".into(), "OrderRepository".into()]));
    assert_eq!(found("quante interfacce nel package service").0, "2 interfacce nel package service");
    assert_eq!(found("elenca gli enum senza costanti"), ("Enum senza costanti: 1".into(), vec!["Nothing".into()]));
    assert_eq!(found("conta i file .jsp in webapp"), ("2 file .jsp in webapp".into(), vec!["src/main/webapp/admin/users.jsp".into(), "src/main/webapp/index.jsp".into()]));
    assert_eq!(found("classi che estendono BaseService nel modulo core").1, ["CoreService"]);
    let (title, labels) = found("metodi pubblici senza javadoc");
    assert!(title.starts_with("Metodi pubblici senza javadoc: "), "{title}");
    assert!(labels.contains(&"OrderService.findAll()".to_string()) && labels.contains(&"InvoiceService.issue()".to_string()), "{labels:?}");
    assert!(!labels.iter().any(|l| l.starts_with("OrderService.save") || l.starts_with("OrderService.count")), "documented or private: {labels:?}");
    assert_eq!(found("how many interfaces are there").0, "3 interfacce");
    assert_eq!(found("conta i file nella cartella docs"), ("1 file nella cartella docs".into(), vec!["docs/readme.md".into()]));
}

#[test]
fn counts_leave_the_tests_out_unless_asked() {
    assert_eq!(found("quante classi ci sono").0, "6 classi");
    assert_eq!(found("classi di test").1, ["OrderServiceTest"]);
    assert_eq!(found("quante classi inclusi i test").0, "7 classi (test inclusi)");
    assert_eq!(found("conta le annotazioni").1, ["Audit"]);
    assert_eq!(found("elenca i record").1, ["OrderDto"]);
}

#[test]
fn roles_tests_and_implementations() {
    let (_, untested) = found("service senza test");
    assert_eq!(untested, ["CoreService", "InvoiceService"], "OrderServiceTest tests OrderService; BaseService is abstract");
    let (_, lonely) = found("interfacce senza implementazioni");
    assert!(lonely.contains(&"Notifier".to_string()) && !lonely.contains(&"Auditable".to_string()), "{lonely:?}");
    assert_eq!(found("quante entità ci sono").1, ["Order"]);
    assert_eq!(found("elenca i controller").1, ["OrderController"]);
    assert_eq!(found("classi astratte").1, ["BaseService"]);
    assert_eq!(found("sottoclassi di BaseService").1, ["CoreService", "OrderService"]);
    assert_eq!(found("classi che implementano Auditable").1, ["OrderService"]);
}

#[test]
fn members_by_what_they_carry_and_measure() {
    assert_eq!(found("metodi con più di 5 parametri").1, ["OrderService.count(String a, String b, String c, String d, String e, String f)"]);
    assert_eq!(found("metodi con @Transactional").1, ["OrderService.save(Order order, String who)"]);
    assert_eq!(found("campi di tipo Date").1, ["Order.createdAt"]);
    assert_eq!(found("campi con @Autowired").1, ["OrderService.repository"]);
    assert_eq!(found("costanti di OrderState").1, ["OrderState.OPEN", "OrderState.PAID", "OrderState.SHIPPED"]);
    assert_eq!(found("quanti metodi ha OrderService").0, "4 metodi di OrderService");
    assert_eq!(found("costruttori di OrderService").1, ["OrderService(OrderRepository repository)"]);
    let (_, empty) = found("metodi vuoti");
    assert!(empty.contains(&"OrderService.audit()".to_string()) && empty.contains(&"InvoiceService.issue()".to_string()), "{empty:?}");
    assert!(!empty.iter().any(|l| l.contains("Auditable")), "an abstract method is no empty one: {empty:?}");
    assert_eq!(found("metodi che restituiscono List").1, ["OrderRepository.findByState(OrderState state)", "OrderService.findAll()"]);
}

#[test]
fn orders_and_cuts() {
    let (title, labels) = found("le 2 classi con più metodi");
    assert_eq!(title, "Le prime 2 classi per numero di metodi");
    assert_eq!(labels[0], "OrderService");
    assert_eq!(found("il metodo più lungo").1.len(), 1);
    assert_eq!(found("il file più grande").1, ["docs/readme.md"]);
    assert_eq!(found("file più grandi di 100 kb").1, ["docs/readme.md"]);
}

#[test]
fn groups_are_counted() {
    let (title, lines) = said("classi per package");
    assert!(title.starts_with("Classi per package — "), "{title}");
    assert!(lines[0].starts_with("it.shop.service — 3"), "{lines:?}");
    let (_, lines) = said("conta i file per estensione");
    assert!(lines[0].starts_with(".java — 14"), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with(".jsp — 2")), "{lines:?}");
    let (_, lines) = said("endpoint per controller");
    assert_eq!(lines, ["OrderController — 2 (read, create)"], "the members in the list's order: by route");
}

#[test]
fn endpoints_and_beans() {
    assert_eq!(found("endpoint senza @PreAuthorize").1, ["GET /orders/{id}"]);
    assert_eq!(found("endpoint senza @Valid").1, ["GET /orders/{id}"], "a parameter's annotation is the endpoint's");
    assert_eq!(found("endpoint POST").1, ["POST /orders"]);
    assert_eq!(found("endpoint con parametro di tipo Long").1, ["GET /orders/{id}"]);
    assert_eq!(found("quanti endpoint ci sono").0, "2 endpoint");
    assert_eq!(found("bean delle librerie").1, ["dataSource"]);
    assert_eq!(found("conta i bean del progetto").1, ["orderService"]);
    assert_eq!(found("bean di tipo DataSource").1, ["dataSource"]);
}

#[test]
fn folders_and_packages() {
    assert_eq!(found("cartelle vuote").1, ["docs/empty"]);
    let (_, packages) = found("package con più di 2 classi");
    assert_eq!(packages, ["it.shop.service", "it.shop.model"], "the most first");
    assert_eq!(found("quanti package ci sono").0, "5 package", "the tests' own left out");
}

#[test]
fn names_said_with_a_typo_are_the_projects() {
    match ask("metodi con @Transactonal") {
        Outcome::Found { items, why, .. } => {
            assert_eq!(items.len(), 1);
            assert!(why.iter().any(|w| w.text.contains("«Transactonal» letto come «Transactional»")), "{why:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(found("metodi di OrderServise").0, "Metodi di OrderService: 4");
    assert_eq!(found("quanti metodi ha OrderServise").0, "4 metodi di OrderService");
}

#[test]
fn where_the_caret_is() {
    match ask_here("quanti metodi ha questa classe", Some("src/main/java/it/shop/service/OrderService.java")) {
        Outcome::Found { title, .. } => assert_eq!(title, "4 metodi di questa classe"),
        other => panic!("{other:?}"),
    }
    match ask_here("file in questa cartella", Some("src/main/webapp/index.jsp")) {
        Outcome::Found { items, .. } => assert_eq!(items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["src/main/webapp/index.jsp"]),
        other => panic!("{other:?}"),
    }
    assert!(matches!(ask("quanti metodi ha questa classe"), Outcome::Silent(_)), "no file open: nothing to point at");
}

#[test]
fn nothing_found_is_an_answer_too() {
    let (title, _) = said("quanti record nel package web");
    assert_eq!(title, "0 record nel package web");
    let (title, _) = said("elenca le classi che iniziano con Zeta");
    assert_eq!(title, "Nessun risultato: classi che iniziano con «Zeta»");
}

#[test]
fn a_found_item_opens_where_it_is_declared() {
    match ask("metodi con @Transactional") {
        Outcome::Found { items, .. } => {
            assert_eq!(items[0].file, format!("{ROOT}/src/main/java/it/shop/service/OrderService.java"));
            assert_eq!(items[0].line, Some(16), "its annotation's line");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn answering_is_fast_on_a_large_project() {
    // a project of 4000 classes, each with five methods and three fields
    let mut rows = Vec::new();
    for i in 0..4000 {
        let src = format!(
            "package p{};\n@Service\npublic class C{i}Service {{\n  private int a; private int b; private String c;\n  public void m1() {{ }}\n  public void m2(int x) {{ x++; }}\n  private void m3() {{ }}\n  /** d */\n  public int m4() {{ return 1; }}\n  void m5(String s, String t) {{ }}\n}}\n",
            i % 40
        );
        rows.extend(java_rows(&format!("{ROOT}/src/main/java/p{}/C{i}Service.java", i % 40), &src, &extract_symbols(&src)));
    }
    let q = read("metodi pubblici senza javadoc nei service per package").expect("read");
    let rows: Vec<&Row> = rows.iter().collect();
    let started = std::time::Instant::now();
    for _ in 0..5 {
        let _ = run(&q, &rows, Context { root: ROOT, here: None });
    }
    let each = started.elapsed() / 5;
    assert!(each < std::time::Duration::from_millis(400), "{each:?} for {} rows (debug build)", rows.len());
}
