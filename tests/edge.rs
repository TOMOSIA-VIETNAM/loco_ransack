mod common;

use common::*;
use loco_ransack::{Combinator, Ransackable, SearchOptions};
use sea_orm::{DbBackend, QueryTrait};
use serde_json::json;

fn strict() -> SearchOptions {
    SearchOptions::default().ignore_unknown_conditions(false)
}

#[test]
fn non_object_params_give_unfiltered_query() {
    for p in [json!(null), json!("x"), json!([1, 2]), json!(5)] {
        let s = sql(p);
        assert!(!s.contains("WHERE") && !s.contains("ORDER BY"), "{s}");
    }
}

#[test]
fn key_too_deep_is_rejected() {
    let key = format!("{}_eq", vec!["title"; 300].join("_"));
    assert_eq!(where_of(json!({ key.clone(): "x" })), "");
    assert!(todos_strict(json!({ key: "x" })).is_err());
}

fn todos_strict(
    q: serde_json::Value,
) -> Result<loco_ransack::Search<todos::Entity>, loco_ransack::RansackError> {
    todos::Entity::ransack_with(&q, strict())
}

#[test]
fn unknown_predicate_or_attribute_dropped() {
    assert_eq!(where_of(json!({"title_bogus": "x"})), "");
    assert_eq!(where_of(json!({"nope_eq": "x"})), "");
    assert_eq!(where_of(json!({"eq": "x"})), "");
    assert_eq!(where_of(json!({"_eq": "x"})), "");
}

#[test]
fn mixed_combinators_not_supported() {
    assert_eq!(where_of(json!({"title_or_notes_and_priority_eq": "1"})), "");
}

#[test]
fn three_attribute_or() {
    assert_eq!(
        where_of(json!({"title_or_notes_or_priority_eq": "1"})),
        r#""todos"."title" = '1' OR "todos"."notes" = '1' OR "todos"."priority" = 1"#
    );
}

#[test]
fn multi_attribute_skips_uncastable_attribute() {
    // `abc` casts for the string columns but not for `priority`
    assert_eq!(
        where_of(json!({"title_or_priority_eq": "abc"})),
        r#""todos"."title" = 'abc'"#
    );
}

#[test]
fn compound_negative_predicates() {
    assert_eq!(
        where_of(json!({"title_not_eq_all": ["a", "b"]})),
        r#""todos"."title" <> 'a' AND "todos"."title" <> 'b'"#
    );
    assert_eq!(
        where_of(json!({"title_not_cont_any": ["a", "b"]})),
        r#""todos"."title" NOT LIKE '%a%' ESCAPE '\' OR "todos"."title" NOT LIKE '%b%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"priority_gt_any": ["1", "5"]})),
        r#""todos"."priority" > 1 OR "todos"."priority" > 5"#
    );
}

#[test]
fn matches_uses_raw_pattern() {
    assert_eq!(
        where_of(json!({"title_matches": "a%b"})),
        r#""todos"."title" LIKE 'a%b' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_does_not_match": "a%"})),
        r#""todos"."title" NOT LIKE 'a%' ESCAPE '\'"#
    );
}

#[test]
fn like_escapes_backslash_and_unicode_lowercase() {
    assert_eq!(
        where_of(json!({"title_cont": r"a\b"})),
        r#""todos"."title" LIKE '%a\\b%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_i_start": "ÄBC"})),
        r#"LOWER("todos"."title") LIKE 'äbc%' ESCAPE '\'"#
    );
}

#[test]
fn not_true_not_false_and_inverted_flags() {
    assert_eq!(
        where_of(json!({"done_not_true": "1"})),
        r#""todos"."done" <> TRUE"#
    );
    assert_eq!(
        where_of(json!({"done_not_false": "1"})),
        r#""todos"."done" <> FALSE"#
    );
    assert_eq!(
        where_of(json!({"done_true": "0"})),
        r#""todos"."done" <> TRUE"#
    );
    assert_eq!(
        where_of(json!({"notes_present": "0"})),
        r#""todos"."notes" IS NULL OR "todos"."notes" = ''"#
    );
    assert_eq!(
        where_of(json!({"notes_blank": "0"})),
        r#""todos"."notes" IS NOT NULL AND "todos"."notes" <> ''"#
    );
}

#[test]
fn json_scalars_accepted() {
    assert_eq!(
        where_of(json!({"done_true": true})),
        r#""todos"."done" = TRUE"#
    );
    assert_eq!(
        where_of(json!({"priority_eq": 3})),
        r#""todos"."priority" = 3"#
    );
    assert_eq!(
        where_of(json!({"priority_in": [1, 2]})),
        r#""todos"."priority" IN (1, 2)"#
    );
    // nested object as a value is rejected
    assert_eq!(where_of(json!({"title_eq": {"a": 1}})), "");
    assert!(todos_strict(json!({"title_eq": {"a": 1}})).is_err());
}

#[test]
fn in_drops_blank_and_invalid_elements() {
    assert_eq!(
        where_of(json!({"priority_in": ["1", "", "x", "3"]})),
        r#""todos"."priority" IN (1, 3)"#
    );
    assert_eq!(where_of(json!({"priority_in": []})), "");
}

#[test]
fn ignore_blank_values_off_keeps_empty_string() {
    let opts = SearchOptions::default().ignore_blank_values(false);
    let s = todos::Entity::ransack_with(&json!({"title_eq": ""}), opts.clone()).unwrap();
    assert!(s
        .to_sql(DbBackend::Sqlite)
        .contains(r#""todos"."title" = ''"#));
    // explicit empty `in` list matches nothing
    let s = todos::Entity::ransack_with(&json!({"priority_in": []}), opts.clone()).unwrap();
    assert!(
        s.to_sql(DbBackend::Sqlite).contains("0 = 1"),
        "{}",
        s.to_sql(DbBackend::Sqlite)
    );
    // explicit empty `not_in` matches everything
    let s = todos::Entity::ransack_with(&json!({"priority_not_in": []}), opts).unwrap();
    assert!(s.to_sql(DbBackend::Sqlite).contains("1 = 1"));
}

#[test]
fn strip_whitespace_option() {
    let off = SearchOptions::default().strip_whitespace(false);
    let s = todos::Entity::ransack_with(&json!({"title_eq": " a "}), off).unwrap();
    assert!(s
        .to_sql(DbBackend::Sqlite)
        .contains(r#""todos"."title" = ' a '"#));
    // whitespace-only value is blank once stripped
    assert_eq!(where_of(json!({"title_eq": "   "})), "");
}

#[test]
fn typed_casting_edge_cases() {
    assert!(
        where_of(json!({"created_at_gteq": "2024-05-06T10:20:30+09:00"}))
            .contains(r#""todos"."created_at" >= '2024-05-06 10:20:30.000000 +09:00'"#)
    );
    assert_eq!(where_of(json!({"priority_eq": "1.5"})), "");
    assert_eq!(where_of(json!({"due_on_eq": "2024-13-45"})), "");
    // datetime string on a date column keeps the date part
    assert_eq!(
        where_of(json!({"due_on_eq": "2024-05-06 10:00:00"})),
        r#""todos"."due_on" = '2024-05-06'"#
    );
    assert_eq!(
        where_of(json!({"done_eq": "yes"})),
        r#""todos"."done" = TRUE"#
    );
    assert_eq!(where_of(json!({"done_eq": "maybe"})), "");
}

#[test]
fn nested_groupings() {
    let q = json!({
        "g": [{
            "m": "or",
            "title_eq": "a",
            "g": [{"priority_gt": "1", "priority_lt": "5"}]
        }]
    });
    assert_eq!(
        where_of(q),
        r#""todos"."title" = 'a' OR ("todos"."priority" > 1 AND "todos"."priority" < 5)"#
    );
}

#[test]
fn empty_groupings_and_conditions_vanish() {
    assert_eq!(where_of(json!({"g": [{"title_eq": ""}], "c": []})), "");
    assert_eq!(where_of(json!({"g": {}, "c": {}})), "");
}

#[test]
fn advanced_condition_variants() {
    // string attribute, long keys, `a` as plain list, `m: or` across attributes
    let q = json!({"c": [{
        "attributes": ["title", "notes"],
        "predicate": "cont",
        "values": ["z"],
        "combinator": "or"
    }]});
    assert_eq!(
        where_of(q),
        r#""todos"."title" LIKE '%z%' ESCAPE '\' OR "todos"."notes" LIKE '%z%' ESCAPE '\'"#
    );
    // multi-value compound predicate
    let q = json!({"c": [{"a": ["title"], "p": "eq_any", "v": ["a", "b"]}]});
    assert_eq!(
        where_of(q),
        r#""todos"."title" = 'a' OR "todos"."title" = 'b'"#
    );
    // unknown predicate / attribute: dropped, strict errors
    let bad = json!({"c": [{"a": ["title"], "p": "wat", "v": ["a"]}]});
    assert_eq!(where_of(bad.clone()), "");
    assert!(todos_strict(bad).is_err());
    let bad = json!({"c": [{"a": ["secret"], "p": "eq", "v": ["a"]}]});
    assert_eq!(where_of(bad.clone()), "");
    assert!(todos_strict(bad).is_err());
}

#[test]
fn top_level_grouping_combinator_option() {
    let opts = SearchOptions::default().grouping(Combinator::Or);
    let s =
        todos::Entity::ransack_with(&json!({"title_eq": "a", "priority_eq": "1"}), opts).unwrap();
    assert!(s
        .to_sql(DbBackend::Sqlite)
        .contains(r#""todos"."title" = 'a' OR "todos"."priority" = 1"#));
}

#[test]
fn sort_edge_cases() {
    // unknown direction => asc, case-insensitive DESC
    assert!(sql(json!({"s": "title sideways"})).ends_with(r#"ORDER BY "todos"."title" ASC"#));
    assert!(sql(json!({"s": "title DESC"})).ends_with(r#"ORDER BY "todos"."title" DESC"#));
    // blank sort ignored
    assert!(!sql(json!({"s": ""})).contains("ORDER BY"));
    assert!(!sql(json!({"s": ["", "  "]})).contains("ORDER BY"));
    // `sorts` long form
    assert!(sql(json!({"sorts": "priority desc"})).ends_with(r#"ORDER BY "todos"."priority" DESC"#));
    // `secret` is searchable for admin but not in the sortable list
    let admin = SearchOptions::default().auth_object("admin");
    let s = todos::Entity::ransack_with(&json!({"s": "secret"}), admin).unwrap();
    assert!(!s.to_sql(DbBackend::Sqlite).contains("ORDER BY"));
    // object entries by numeric index keep order
    let q = json!({"s": {"1": {"name": "title"}, "0": {"name": "priority", "dir": "desc"}}});
    assert!(sql(q).ends_with(r#"ORDER BY "todos"."priority" DESC, "todos"."title" ASC"#));
}

#[test]
fn association_authorization_and_reuse() {
    // same association used by condition + sort => one join
    let s = sql(json!({"category_name_eq": "Home", "s": "category_name asc"}));
    assert_eq!(s.matches("LEFT JOIN").count(), 1, "{s}");
    // unknown association
    assert_eq!(where_of(json!({"nobody_name_eq": "x"})), "");
    // association hidden for a given auth object
    let q = json!({"category_name_eq": "Home"});
    let s = todos::Entity::ransack_with(&q, SearchOptions::default().auth_object("admin")).unwrap();
    assert!(s.to_sql(DbBackend::Sqlite).contains("LEFT JOIN"));
}

#[test]
fn scope_edge_cases() {
    assert_eq!(where_of(json!({"open": ""})), "");
    assert_eq!(where_of(json!({"open": "nonsense"})), "");
    assert_eq!(where_of(json!({"open": true})), r#""todos"."done" = FALSE"#);
    assert_eq!(where_of(json!({"open": false})), "");
    // scope + condition combine
    assert_eq!(
        where_of(json!({"open": "1", "title_eq": "a"})),
        r#""todos"."done" = FALSE AND "todos"."title" = 'a'"#
    );
}

#[test]
fn strict_mode_extra_cases() {
    assert!(todos_strict(json!({"title_eq": "a", "wat": "x"})).is_err());
    assert!(todos_strict(json!({"g": ["not an object"]})).is_err());
    assert!(todos_strict(json!({"c": ["not an object"]})).is_err());
    // grouping keys and scopes are fine
    assert!(todos_strict(json!({"m": "or", "open": "1", "s": "title"})).is_ok());
    // lenient never errors
    let _ = todos::Entity::ransack(&json!({"g": ["x"], "c": [1], "s": [null, 3]}));
}

#[test]
fn distinct_option_and_result_distinct() {
    let s =
        todos::Entity::ransack_with(&json!({}), SearchOptions::default().distinct(true)).unwrap();
    assert!(s.to_sql(DbBackend::Sqlite).starts_with("SELECT DISTINCT"));
    let s = todos::Entity::ransack(&json!({}));
    assert!(s
        .result_distinct()
        .build(DbBackend::Sqlite)
        .to_string()
        .starts_with("SELECT DISTINCT"));
    assert!(!s.to_sql(DbBackend::Sqlite).starts_with("SELECT DISTINCT"));
}

#[test]
fn backends_render_same_semantics() {
    let s = todos::Entity::ransack(&json!({"title_cont": "x", "priority_gt": 1}));
    for backend in [DbBackend::Sqlite, DbBackend::Postgres, DbBackend::MySql] {
        let sql = s.to_sql(backend);
        assert!(
            sql.contains("LIKE '%x%'") && sql.contains("ESCAPE"),
            "{sql}"
        );
    }
}

#[test]
fn sort_link_toggle_and_preserve_params() {
    let q = json!({"title_cont": "a b", "s": "title asc"});
    let search = todos::Entity::ransack(&q);
    let link = search.sort_link("title");
    assert_eq!(link.next.as_str(), "desc");
    assert!(link.query.contains("q%5Bs%5D=title+desc"), "{}", link.query);
    assert!(
        link.query.contains("q%5Btitle_cont%5D=a+b"),
        "{}",
        link.query
    );
    // sort links on an association attribute
    let link =
        todos::Entity::ransack(&json!({"s": "category_name desc"})).sort_link("category_name");
    assert_eq!(
        (link.current, link.next.as_str()),
        (Some(loco_ransack::Dir::Desc), "asc")
    );
}

#[test]
fn condition_keys_report_compound_names() {
    let s = todos::Entity::ransack(
        &json!({"title_or_notes_cont": "x", "done_true": "1", "bad_eq": "x"}),
    );
    assert_eq!(s.condition_keys(), vec!["title_or_notes_cont", "done_true"]);
}
