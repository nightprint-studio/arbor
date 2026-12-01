use super::source::{body_of, has_statements};
use super::*;
use bennu_java::prelude::extract_symbols;

const SERVICE: &str = "package it.app.service;\n\n/** Orders. */\n@Service\npublic class OrderService extends BaseService implements Auditable {\n    public static final int MAX_ROWS = 50;\n    @Autowired\n    private OrderRepository repo;\n\n    public OrderService(OrderRepository repo) {\n        this.repo = repo;\n    }\n\n    /** Saves. */\n    @Transactional\n    public void save(Order o, String who) {\n        repo.save(o);\n    }\n\n    private void nothing() {\n        // later\n    }\n\n    static class Helper {}\n}\n";
const STATE: &str = "package it.app.model;\npublic enum State { OPEN, CLOSED;\n  public static final State DEFAULT = OPEN;\n}\n";

fn rows(path: &str, src: &str) -> Vec<Row> {
    java_rows(path, src, &extract_symbols(src))
}

fn one<'a>(rows: &'a [Row], entity: Entity, name: &str) -> &'a Row {
    rows.iter().find(|r| r.entity == entity && r.name == name).unwrap_or_else(|| panic!("no {entity:?} {name}"))
}

#[test]
fn a_type_with_its_members_roles_and_measures() {
    let r = rows("C:/p/src/main/java/it/app/service/OrderService.java", SERVICE);
    let t = one(&r, Entity::Types, "OrderService");
    assert_eq!(t.kind, Some(Kind::Class));
    assert_eq!(t.package, "it.app.service");
    assert_eq!(t.extends, ["BaseService"]);
    assert_eq!(t.implements, ["Auditable"]);
    assert!(t.roles.contains(&Role::Service));
    assert!(t.modifiers.contains(&Modifier::Public));
    assert!(t.has.contains(&Facet::Javadoc));
    assert_eq!((t.measures.methods, t.measures.fields, t.measures.constants), (2, 2, 1));
    assert_eq!(t.line, Some(4), "a declaration starts at its annotations, after its javadoc");
    let save = one(&r, Entity::Methods, "save");
    assert_eq!(save.label, "OrderService.save(Order o, String who)");
    assert_eq!(save.annotations, ["Transactional"]);
    assert!(save.has.contains(&Facet::Javadoc) && save.has.contains(&Facet::Content));
    assert_eq!(save.measures.params, 2);
    assert!(save.roles.contains(&Role::Service), "a member carries its class's roles");
    let nothing = one(&r, Entity::Methods, "nothing");
    assert!(nothing.has.contains(&Facet::Body) && !nothing.has.contains(&Facet::Content), "a comment is no statement");
    assert!(!nothing.has.contains(&Facet::Javadoc));
    assert_eq!(one(&r, Entity::Constructors, "OrderService").label, "OrderService(OrderRepository repo)");
    assert_eq!(one(&r, Entity::Fields, "repo").annotations, ["Autowired"]);
    assert_eq!(one(&r, Entity::Constants, "MAX_ROWS").owner, "OrderService");
    let helper = one(&r, Entity::Types, "Helper");
    assert_eq!(helper.owner, "OrderService");
    assert!(helper.modifiers.contains(&Modifier::Static));
}

#[test]
fn enum_constants_are_constants_not_fields() {
    let r = rows("C:/p/src/main/java/it/app/model/State.java", STATE);
    let t = one(&r, Entity::Types, "State");
    assert_eq!(t.measures.constants, 2);
    assert!(r.iter().any(|x| x.entity == Entity::Fields && x.name == "DEFAULT"));
    assert!(!r.iter().any(|x| x.entity == Entity::Fields && x.name == "OPEN"));
}

#[test]
fn roles_by_stereotype_name_or_supertype() {
    assert!(plays("OrderRepo", &[], &[], Role::Repository));
    assert!(plays("Orders", &[], &["JpaRepository<Order, Long>".into()], Role::Repository));
    assert!(plays("Ordine", &["Entity".into()], &[], Role::Entity));
    assert!(plays("NotFound", &[], &["RuntimeException".into()], Role::Exception));
    assert!(!plays("OrderService", &[], &[], Role::Controller));
    assert_eq!(role_named("Controllers"), Some(Role::Controller));
    assert_eq!(role_named("entità"), Some(Role::Entity));
}

#[test]
fn a_body_is_told_from_none() {
    assert_eq!(body_of("void a(int x) { return; }", "a"), Some(" return; "));
    assert_eq!(body_of("abstract void a(int x);", "a"), None);
    assert!(!has_statements("  // nothing\n /* at all */ "));
    assert!(has_statements(" x(); "));
}

#[test]
fn files_and_folders() {
    let f = file_row("C:/p/src/main/webapp/index.JSP", 120, 5, None);
    assert_eq!((f.name.as_str(), f.ext.as_str()), ("index.JSP", "jsp"));
    let d = folder_row("C:/p/src/test/java", 3, 0, 10, 1);
    assert!(d.test);
    assert_eq!(d.name, "java");
    assert!(d.has.contains(&Facet::Content));
    assert!(!folder_row("C:/p/empty", 0, 0, 0, 0).has.contains(&Facet::Content));
    assert!(folder_row("C:/p/only-folders", 0, 2, 0, 0).has.contains(&Facet::Content), "a folder of folders is not empty");
}
