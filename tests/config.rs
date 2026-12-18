//! Mutates the global config, so it lives in its own test binary.
mod common;

use common::*;
use loco_ransack::{config, configure, Cmp, Op, Predicate, Ransackable, ValueKind};
use serde_json::json;

#[test]
fn global_config_options() {
    assert_eq!(config().search_key, "q");
    assert_eq!(where_of(json!({"title": "a"})), "");

    configure(|c| c.default_predicate = Some("eq".into()));
    assert_eq!(where_of(json!({"title": "a"})), r#""todos"."title" = 'a'"#);
    configure(|c| c.default_predicate = None);

    // lenient by default; flip globally to strict
    configure(|c| c.ignore_unknown_conditions = false);
    assert!(todos::Entity::ransack_with(&json!({"nope_eq": "x"}), Default::default()).is_err());
    configure(|c| c.ignore_unknown_conditions = true);
    assert!(todos::Entity::ransack_with(&json!({"nope_eq": "x"}), Default::default()).is_ok());

    configure(|c| c.search_key = "filter".into());
    assert_eq!(
        todos::Entity::ransack(&json!({"s": "title"}))
            .sort_link("title")
            .query,
        "filter%5Bs%5D=title+desc"
    );
    configure(|c| c.search_key = "q".into());
}

#[test]
fn custom_predicates_with_formatter_validator_and_node() {
    configure(|c| {
        c.add_predicate(
            Predicate::new("shouty", Op::Cmp(Cmp::Eq)).formatter(|v| match v {
                sea_orm::Value::String(Some(s)) => s.to_uppercase().into(),
                other => other,
            }),
            false,
        );
        c.add_predicate(
            Predicate::new("odd_len", Op::Length(Cmp::Eq))
                .value_type(ValueKind::Integer)
                .validator(|s| s.parse::<i64>().map(|n| n % 2 == 1).unwrap_or(false)),
            true,
        );
        c.add_predicate(
            Predicate::new(
                "between_ints",
                Op::Node(std::sync::Arc::new(|col, vals| {
                    use sea_orm::sea_query::ExprTrait;
                    col.between(vals[0].clone(), vals[1].clone())
                })),
            )
            .value_type(ValueKind::Integer),
            true,
        );
    });
    assert_eq!(
        where_of(json!({"title_shouty": "abc"})),
        r#""todos"."title" = 'ABC'"#
    );
    // no compounds were requested for `shouty`
    assert_eq!(where_of(json!({"title_shouty_any": ["a"]})), "");
    assert_eq!(
        where_of(json!({"title_odd_len": "3"})),
        r#"LENGTH("todos"."title") = 3"#
    );
    assert_eq!(where_of(json!({"title_odd_len": "2"})), "");
    assert_eq!(
        where_of(json!({"title_odd_len_any": ["2", "5"]})),
        r#"LENGTH("todos"."title") = 5"#
    );
    // Node predicates never get compounds, even when asked
    assert_eq!(where_of(json!({"priority_between_ints": ["1", "9"]})), "");
}
