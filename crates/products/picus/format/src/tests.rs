//! The formatter's contract, as tests: the layouts it promises, the invariants it must
//! never break (nothing but whitespace and keyword case changes; formatting twice gives
//! the same text) and the statements it must leave alone.

use crate::prelude::*;

fn fmt(sql: &str) -> String {
    format_to_string(sql, &SqlStyle::default())
}

fn fmt_with(sql: &str, tweak: impl FnOnce(&mut SqlStyle)) -> String {
    let mut style = SqlStyle::default();
    tweak(&mut style);
    format_to_string(sql, &style)
}

/// Statements covering every construct the formatter lays out.
const CORPUS: &[&str] = &[
    "select a,b,c from t where a=1 and b=2 or c=3 group by a,b having count(*)>1 order by a desc, b limit 10 offset 5;",
    "select o.id, c.name from orders o inner join customers c on c.id=o.customer_id and c.active left join regions r on r.id=c.region_id where o.total>10 and (c.vip or c.age>65);",
    "with recent as (select id, total from orders where created > now() - interval '7 days'), big as (select id from recent where total > 100) select * from big;",
    "select id, (select max(total) from orders o where o.customer_id = c.id) as top from customers c where c.id in (select customer_id from orders where total > 5) and exists (select 1 from vip v where v.id = c.id);",
    "select case when a > 1 then 'x' when a > 0 then 'y' else 'z' end as k, case b when 1 then 'u' end from t;",
    "insert into t (a, b, c) values (1, 'x', now()), (2, 'y', now());",
    "insert into t (a, b) select a, b from s where s.a > 1 on conflict (a) do update set b = excluded.b, c = c + 1 where t.b <> excluded.b returning a, b;",
    "insert into t (a) values (1) on conflict do nothing;",
    "update t set a = 1, b = b + 1 from u where t.id = u.id and u.x is not null returning t.id;",
    "delete from t using u where t.id = u.id and u.gone;",
    "merge into target t using (select id, v from src) s on t.id = s.id when matched and s.v is null then delete when matched then update set v = s.v, n = t.n + 1 when not matched then insert (id, v) values (s.id, s.v);",
    "select a from t union all select a from u union select a from v order by 1;",
    "select a::int, b::varchar(30), cast(c as numeric(10,2)), d->>'k', e[1], -f, - -g, not h from t;",
    "select count(*) over (partition by a order by b rows between unbounded preceding and current row) as n, sum(x) filter (where x > 0) from t;",
    "select a, -- why a\n  b /* inline */, c\nfrom t -- the table\nwhere /* before */ a = 1 -- trailing\n  and b = 2;",
    "select 'it''s', \"Mixed Case\", $$dollar -- not a comment$$, E'a\\nb', :bind, $1 from \"Odd Table\";",
    "select * from a join b using (id) join c on c.id = b.id where a.x between 1 and 2 and a.y like 'z%' and a.w not in (1, 2, 3);",
    "select distinct on (a) a, b from t order by a, b desc nulls last;",
    "  select   a ,b\n    from   t\n   where a=1;",
];

fn strip(sql: &str) -> String {
    // Token-level comparison is done inside the formatter; this is the coarse outside
    // view of the same promise: only whitespace and letter case may differ.
    sql.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

#[test]
fn corpus_is_idempotent_and_only_moves_whitespace() {
    let styles: Vec<(&str, SqlStyle)> = vec![
        ("default", SqlStyle::default()),
        ("leading commas", SqlStyle { comma_position: CommaPosition::Leading, ..SqlStyle::default() }),
        ("next-line body", SqlStyle { clause_body: ClauseBody::NextLine, ..SqlStyle::default() }),
        (
            "leading + next-line + tabs",
            SqlStyle {
                comma_position: CommaPosition::Leading,
                clause_body: ClauseBody::NextLine,
                use_tabs: true,
                ..SqlStyle::default()
            },
        ),
        (
            "compact",
            SqlStyle {
                subquery_layout: BlockLayout::Compact,
                case_layout: BlockLayout::Compact,
                select_list: ListLayout::Fill,
                list_layout: ListLayout::Fill,
                values_layout: ListLayout::Fill,
                logical_operator: LogicalOperator::LineEnd,
                ..SqlStyle::default()
            },
        ),
        (
            "inline",
            SqlStyle {
                subquery_layout: BlockLayout::Inline,
                case_layout: BlockLayout::Inline,
                logical_operator: LogicalOperator::Inline,
                clause_per_line: false,
                ..SqlStyle::default()
            },
        ),
        (
            "wide",
            SqlStyle {
                window_layout: WindowLayout::Expanded,
                join_indent: true,
                join_on_new_line: true,
                case_then_on_new_line: true,
                space_inside_parens: true,
                space_before_call_paren: true,
                keyword_case: WordCase::Lower,
                function_case: WordCase::Upper,
                type_case: WordCase::Upper,
                indent_width: 2,
                ..SqlStyle::default()
            },
        ),
    ];
    for (name, style) in &styles {
        for sql in CORPUS {
            let report = format(sql, style, None);
            assert!(
                report.skipped.is_empty(),
                "[{name}] statement skipped {:?}: {sql}",
                report.skipped
            );
            let once = apply(sql, &report.edits);
            assert_eq!(strip(&once), strip(sql), "[{name}] tokens changed:\n{once}");
            let twice = format_to_string(&once, style);
            assert_eq!(once, twice, "[{name}] not idempotent for: {sql}\nfirst:\n{once}\nsecond:\n{twice}");
        }
    }
}

#[test]
fn select_with_clauses() {
    assert_eq!(
        fmt("select a,b from t where a=1 and b=2 group by a,b order by a desc;"),
        "SELECT a,\n       b\nFROM t\nWHERE a = 1\n  AND b = 2\nGROUP BY a,\n         b\nORDER BY a DESC;"
    );
}

#[test]
fn next_line_body_and_leading_commas() {
    let out = fmt_with("select a,b from t where x=1 and y=2", |s| {
        s.clause_body = ClauseBody::NextLine;
        s.comma_position = CommaPosition::Leading;
    });
    assert_eq!(out, "SELECT\n      a\n    , b\nFROM\n      t\nWHERE\n    x = 1\n    AND y = 2");
}

#[test]
fn joins() {
    let out = fmt("select * from a join b on a.id=b.id and a.k=b.k left join c on c.id=b.id");
    assert_eq!(
        out,
        "SELECT *\nFROM a\nJOIN b ON a.id = b.id AND a.k = b.k\nLEFT JOIN c ON c.id = b.id"
    );
    let out = fmt_with("select * from a join b on a.id=b.id and a.k=b.k", |s| {
        s.join_on_new_line = true;
        s.join_indent = true;
    });
    assert_eq!(out, "SELECT *\nFROM a\n    JOIN b\n        ON a.id = b.id\n        AND a.k = b.k");
}

#[test]
fn cte_and_subquery() {
    let out = fmt("with x as (select 1 as n) select * from (select n from x) d where n in (select n from x)");
    assert_eq!(
        out,
        "WITH x AS (\n    SELECT 1 AS n\n)\nSELECT *\nFROM (\n    SELECT n\n    FROM x\n) d\nWHERE n IN (\n    SELECT n\n    FROM x\n)"
    );
}

#[test]
fn compact_subquery_stays_inline_when_short() {
    let out = fmt_with("select * from t where n in (select n from x)", |s| {
        s.subquery_layout = BlockLayout::Compact;
    });
    assert_eq!(out, "SELECT *\nFROM t\nWHERE n IN (SELECT n FROM x)");
}

#[test]
fn case_expression() {
    assert_eq!(
        fmt("select case when a>1 then 'x' else 'y' end from t"),
        "SELECT CASE\n           WHEN a > 1 THEN 'x'\n           ELSE 'y'\n       END\nFROM t"
    );
}

#[test]
fn insert_values_and_upsert() {
    assert_eq!(
        fmt("insert into t(a,b) values (1,2),(3,4) on conflict (a) do update set b=excluded.b, c=1 where t.b<>1 returning a"),
        "INSERT INTO t (a, b)\nVALUES (1, 2),\n       (3, 4)\nON CONFLICT (a)\nDO UPDATE SET b = excluded.b,\n              c = 1\nWHERE t.b <> 1\nRETURNING a"
    );
}

#[test]
fn update_and_delete() {
    assert_eq!(
        fmt("update t set a=1,b=2 from u where t.id=u.id"),
        "UPDATE t\nSET a = 1,\n    b = 2\nFROM u\nWHERE t.id = u.id"
    );
    assert_eq!(fmt("delete from t where a=1"), "DELETE FROM t\nWHERE a = 1");
}

#[test]
fn set_operations() {
    assert_eq!(
        fmt("select a from t union all select a from u"),
        "SELECT a\nFROM t\nUNION ALL\nSELECT a\nFROM u"
    );
}

#[test]
fn comments_stay_where_they_were() {
    let out = fmt("select a, -- why a\n b from t\n-- own line\nwhere a = 1");
    assert_eq!(out, "SELECT a, -- why a\n       b\nFROM t\n-- own line\nWHERE a = 1");
}

#[test]
fn data_is_copied_verbatim() {
    let sql = "select 'it''s  a', \"Mixed  Case\", $$a  --  b$$, E'x\\n' from \"Odd  Table\"";
    let out = fmt(sql);
    for piece in ["'it''s  a'", "\"Mixed  Case\"", "$$a  --  b$$", "E'x\\n'", "\"Odd  Table\""] {
        assert!(out.contains(piece), "{piece} lost in {out}");
    }
}

#[test]
fn keyword_function_and_type_case() {
    let out = fmt_with("SELECT Coalesce(a, 1)::Integer, LOWER(b) FROM t", |s| {
        s.keyword_case = WordCase::Lower;
        s.function_case = WordCase::Upper;
        s.type_case = WordCase::Upper;
    });
    assert_eq!(out, "select COALESCE(a, 1)::INTEGER,\n       LOWER(b)\nfrom t");
}

#[test]
fn preserve_keeps_the_case_as_written() {
    let out = fmt_with("Select a From t", |s| s.keyword_case = WordCase::Preserve);
    assert_eq!(out, "Select a\nFrom t");
}

#[test]
fn leaves_alone_what_it_must() {
    // Syntax error, DDL, a Picus abbreviation: byte-identical.
    for sql in [
        "select a,, from t;",
        "create table t(a int,b int);",
        "s#ordini(id)[stato='EV']",
        "select 1 from",
    ] {
        let report = format(sql, &SqlStyle::default(), None);
        assert!(report.edits.is_empty(), "touched: {sql}");
        assert_eq!(apply(sql, &report.edits), sql);
    }
}

#[test]
fn only_the_selected_statement_is_formatted() {
    let sql = "select a from t;\nselect b from u;";
    let report = format(sql, &SqlStyle::default(), Some((20, 20)));
    assert_eq!(report.formatted, 1);
    assert_eq!(apply(sql, &report.edits), "select a from t;\nSELECT b\nFROM u;");
}

#[test]
fn indented_statements_keep_their_indent() {
    let out = fmt("    select a,b\n      from t");
    assert_eq!(out, "    SELECT a,\n           b\n    FROM t");
}

#[test]
fn crlf_documents_keep_crlf() {
    let out = fmt("select a,b from t\r\nwhere a=1;\r\n");
    assert_eq!(out, "SELECT a,\r\n       b\r\nFROM t\r\nWHERE a = 1;\r\n");
}

#[test]
fn layered_style_ignores_what_it_does_not_understand() {
    let base = SqlStyle::default();
    let patch = serde_json::json!({ "indent_width": 2, "keyword_case": "nonsense", "mystery": true });
    let layered = SqlStyle::layered(&base, Some(&patch));
    assert_eq!(layered.indent_width, 2);
    assert_eq!(layered.keyword_case, WordCase::Upper);
    assert_eq!(SqlStyle::layered(&base, None), base);
}
