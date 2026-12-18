use loco_ransack::params::parse_query;
use loco_ransack::{
    configure, Association, Cmp, Dir, Op, Predicate, Ransackable, Ransacker, Schema, ScopeDef,
    SearchOptions, ValueKind,
};
use sea_orm::entity::prelude::*;
use sea_orm::sea_query::Expr;
use sea_orm::{ConnectionTrait, Database, DbBackend, QueryFilter, Schema as OrmSchema};
use serde_json::{json, Value};

mod categories {
    use super::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "categories")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub name: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(has_many = "super::todos::Entity")]
        Todos,
    }
    impl ActiveModelBehavior for ActiveModel {}
}

mod todos {
    use super::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "todos")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub title: String,
        pub notes: Option<String>,
        pub done: bool,
        pub priority: i32,
        pub due_on: Option<Date>,
        pub secret: String,
        pub created_at: DateTimeWithTimeZone,
        pub category_id: Option<i32>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(
            belongs_to = "super::categories::Entity",
            from = "Column::CategoryId",
            to = "super::categories::Column::Id"
        )]
        Category,
    }
    impl ActiveModelBehavior for ActiveModel {}
}

impl Related<todos::Entity> for categories::Entity {
    fn to() -> RelationDef {
        categories::Relation::Todos.def()
    }
}
impl Related<categories::Entity> for todos::Entity {
    fn to() -> RelationDef {
        todos::Relation::Category.def()
    }
}

impl Ransackable for categories::Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>()
            .attributes(["name"])
            .associations([Association::new::<todos::Entity>(
                "todos",
                categories::Relation::Todos.def(),
            )])
    }
}

impl Ransackable for todos::Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>()
            .attributes(["title", "notes", "done", "priority", "due_on", "created_at"])
            .attributes_for("admin", ["title", "secret", "id", "title_upper"])
            .sortable(["title", "priority", "name", "due_on"])
            .associations([Association::new::<categories::Entity>(
                "category",
                todos::Relation::Category.def(),
            )])
            .alias("cat", "category_name")
            .ransacker(
                "title_upper",
                Ransacker::new(ValueKind::String, |t| {
                    sea_orm::sea_query::Func::upper(Expr::col((
                        t.clone(),
                        sea_orm::sea_query::Alias::new("title"),
                    )))
                    .into()
                }),
            )
    }

    fn ransack_scopes() -> Vec<ScopeDef<Self>> {
        vec![
            ScopeDef::flag("open", |q| q.filter(todos::Column::Done.eq(false))),
            ScopeDef::with_arg("min_priority", |q, v| {
                let n = v.as_str().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                q.filter(todos::Column::Priority.gte(n))
            }),
        ]
    }
}

fn sql(q: Value) -> String {
    todos::Entity::ransack(&q).to_sql(DbBackend::Sqlite)
}

fn where_of(q: Value) -> String {
    let s = sql(q);
    s.split_once(" WHERE ")
        .map(|(_, w)| w.to_string())
        .unwrap_or_default()
}

#[test]
fn nothing_allowed_by_default() {
    let s = sql(json!({"secret_eq": "x", "id_eq": 1}));
    assert!(!s.contains("WHERE"), "{s}");
}

#[test]
fn basic_predicates() {
    assert_eq!(
        where_of(json!({"title_eq": "a"})),
        r#""todos"."title" = 'a'"#
    );
    assert_eq!(
        where_of(json!({"title_not_eq": "a"})),
        r#""todos"."title" <> 'a'"#
    );
    assert_eq!(
        where_of(json!({"priority_gteq": "3"})),
        r#""todos"."priority" >= 3"#
    );
    assert_eq!(
        where_of(json!({"priority_lt": 3})),
        r#""todos"."priority" < 3"#
    );
    assert_eq!(
        where_of(json!({"title_cont": "50%_x"})),
        r#""todos"."title" LIKE '%50\%\_x%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_start": "a"})),
        r#""todos"."title" LIKE 'a%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_not_end": "a"})),
        r#""todos"."title" NOT LIKE '%a' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_i_cont": "AbC"})),
        r#"LOWER("todos"."title") LIKE '%abc%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"priority_in": ["1", "2"]})),
        r#""todos"."priority" IN (1, 2)"#
    );
    assert_eq!(
        where_of(json!({"priority_not_in": ["1", "2"]})),
        r#""todos"."priority" NOT IN (1, 2)"#
    );
    assert_eq!(
        where_of(json!({"notes_null": "1"})),
        r#""todos"."notes" IS NULL"#
    );
    assert_eq!(
        where_of(json!({"notes_null": "0"})),
        r#""todos"."notes" IS NOT NULL"#
    );
    assert_eq!(
        where_of(json!({"notes_not_null": "1"})),
        r#""todos"."notes" IS NOT NULL"#
    );
    assert_eq!(
        where_of(json!({"done_true": "1"})),
        r#""todos"."done" = TRUE"#
    );
    assert_eq!(
        where_of(json!({"done_false": "1"})),
        r#""todos"."done" = FALSE"#
    );
    assert_eq!(
        where_of(json!({"notes_present": "1"})),
        r#""todos"."notes" IS NOT NULL AND "todos"."notes" <> ''"#
    );
    assert_eq!(
        where_of(json!({"notes_blank": "1"})),
        r#""todos"."notes" IS NULL OR "todos"."notes" = ''"#
    );
    assert_eq!(
        where_of(json!({"title_length_gt": "3"})),
        r#"LENGTH("todos"."title") > 3"#
    );
}

#[test]
fn compounds_and_multi_attribute() {
    assert_eq!(
        where_of(json!({"title_eq_any": ["a", "b"]})),
        r#""todos"."title" = 'a' OR "todos"."title" = 'b'"#
    );
    assert_eq!(
        where_of(json!({"title_cont_all": ["a", "b"]})),
        r#""todos"."title" LIKE '%a%' ESCAPE '\' AND "todos"."title" LIKE '%b%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_or_notes_cont": "x"})),
        r#""todos"."title" LIKE '%x%' ESCAPE '\' OR "todos"."notes" LIKE '%x%' ESCAPE '\'"#
    );
    assert_eq!(
        where_of(json!({"title_and_notes_eq": "x"})),
        r#""todos"."title" = 'x' AND "todos"."notes" = 'x'"#
    );
}

#[test]
fn blank_and_invalid_values_dropped() {
    assert_eq!(where_of(json!({"title_eq": "", "priority_eq": "abc"})), "");
    assert_eq!(
        where_of(json!({"title_eq": "  a  "})),
        r#""todos"."title" = 'a'"#
    );
    assert_eq!(where_of(json!({"done_true": "maybe"})), "");
    // single-value predicate given several values => dropped (lenient)
    assert_eq!(where_of(json!({"title_eq": ["a", "b"]})), "");
}

#[test]
fn typed_casting() {
    assert!(where_of(json!({"due_on_lteq": "2024-05-06"}))
        .contains(r#""todos"."due_on" <= '2024-05-06'"#));
    assert!(where_of(json!({"created_at_gt": "2024-05-06"}))
        .contains(r#""todos"."created_at" > '2024-05-06"#));
    assert_eq!(where_of(json!({"due_on_eq": "nope"})), "");
}

#[test]
fn associations_join() {
    let s = sql(json!({"category_name_eq": "Home"}));
    assert!(s.contains(r#"LEFT JOIN "categories" AS "rs_category" ON "todos"."category_id" = "rs_category"."id""#), "{s}");
    assert!(s.contains(r#""rs_category"."name" = 'Home'"#), "{s}");
    // alias
    let s = sql(json!({"cat_eq": "Home"}));
    assert!(s.contains(r#""rs_category"."name" = 'Home'"#), "{s}");
    // attribute not authorized on the target
    assert_eq!(where_of(json!({"category_id_eq": "1"})), "");
}

#[test]
fn has_many_negative_uses_not_in_subquery() {
    let q = json!({"todos_title_not_cont": "x"});
    let s = categories::Entity::ransack(&q).to_sql(DbBackend::Sqlite);
    assert!(s.contains(r#""categories"."id" NOT IN (SELECT "rs_sub1"."category_id" FROM "todos" AS "rs_sub1" WHERE "rs_sub1"."title" LIKE '%x%'"#), "{s}");
    assert!(!s.contains("LEFT JOIN"), "{s}");
    let s =
        categories::Entity::ransack(&json!({"todos_title_cont": "x"})).to_sql(DbBackend::Sqlite);
    assert!(s.contains("LEFT JOIN"), "{s}");
}

#[test]
fn sorting() {
    let s = sql(json!({"s": "title desc"}));
    assert!(s.ends_with(r#"ORDER BY "todos"."title" DESC"#), "{s}");
    let s = sql(json!({"s": ["priority desc", "title"]}));
    assert!(
        s.ends_with(r#"ORDER BY "todos"."priority" DESC, "todos"."title" ASC"#),
        "{s}"
    );
    let s = sql(json!({"s": {"0": {"name": "title", "dir": "desc"}}}));
    assert!(s.ends_with(r#"ORDER BY "todos"."title" DESC"#), "{s}");
    // `notes` is searchable but not sortable
    assert!(!sql(json!({"s": "notes asc"})).contains("ORDER BY"));
    // sort through association
    let s = sql(json!({"s": "category_name asc"}));
    assert!(s.contains(r#"ORDER BY "rs_category"."name" ASC"#), "{s}");
}

#[test]
fn authorization_with_auth_object() {
    let q = json!({"secret_eq": "x", "title_eq": "t"});
    let admin =
        todos::Entity::ransack_with(&q, SearchOptions::default().auth_object("admin")).unwrap();
    let s = admin.to_sql(DbBackend::Sqlite);
    assert!(
        s.contains(r#""todos"."secret" = 'x'"#) && s.contains(r#""todos"."title" = 't'"#),
        "{s}"
    );
    assert!(!where_of(q).contains("secret"));
}

#[test]
fn strict_mode() {
    let strict = SearchOptions::default().ignore_unknown_conditions(false);
    let err = todos::Entity::ransack_with(&json!({"secret_eq": "x"}), strict.clone())
        .err()
        .unwrap();
    assert_eq!(err.to_string(), "Invalid search term secret_eq");
    let err = todos::Entity::ransack_with(&json!({"s": "secret asc"}), strict.clone())
        .err()
        .unwrap();
    assert_eq!(err.to_string(), "Invalid sort term secret");
    let err = todos::Entity::ransack_with(&json!({"title_eq": ["a", "b"]}), strict.clone())
        .err()
        .unwrap();
    assert!(err.to_string().contains("takes a single value"));
    assert!(todos::Entity::ransack_with(&json!({"title_eq": "a"}), strict).is_ok());
}

#[test]
fn advanced_mode_groupings() {
    let q = json!({
        "m": "or",
        "g": {"0": {"m": "and", "title_cont": "a", "priority_gt": "1"}, "1": {"title_cont": "b"}},
        "c": {"0": {"a": {"0": {"name": "notes"}}, "p": "eq", "v": {"0": {"value": "z"}}}}
    });
    assert_eq!(
        where_of(q),
        r#""todos"."notes" = 'z' OR ("todos"."title" LIKE '%a%' ESCAPE '\' AND "todos"."priority" > 1) OR "todos"."title" LIKE '%b%' ESCAPE '\'"#
    );
}

#[test]
fn scopes() {
    assert_eq!(where_of(json!({"open": "1"})), r#""todos"."done" = FALSE"#);
    assert_eq!(where_of(json!({"open": "0"})), "");
    assert_eq!(
        where_of(json!({"min_priority": "4"})),
        r#""todos"."priority" >= 4"#
    );
}

#[test]
fn ransacker_attribute() {
    let q = json!({"title_upper_eq": "A"});
    assert_eq!(where_of(q.clone()), ""); // not allowlisted for everyone
    let s = todos::Entity::ransack_with(&q, SearchOptions::default().auth_object("admin")).unwrap();
    assert!(s
        .to_sql(DbBackend::Sqlite)
        .contains(r#"UPPER("todos"."title") = 'A'"#));
}

#[test]
fn query_string_parsing_and_sort_link() {
    let v = parse_query(
        "q[title_cont]=milk&q[s]=priority+desc&q[priority_in][]=1&q[priority_in][]=2&x=1",
    );
    let q = &v["q"];
    assert_eq!(q["title_cont"], "milk");
    assert_eq!(q["priority_in"], json!(["1", "2"]));
    let search = todos::Entity::ransack(q);
    assert_eq!(search.sort_dir("priority"), Some(Dir::Desc));
    let link = search.sort_link("priority");
    assert_eq!(link.next, Dir::Asc);
    assert!(
        link.query.contains("q%5Bs%5D=priority+asc"),
        "{}",
        link.query
    );
    assert!(
        link.query.contains("q%5Btitle_cont%5D=milk"),
        "{}",
        link.query
    );
    let link = search.sort_link("title");
    assert_eq!((link.current, link.next), (None, Dir::Asc));
    assert_eq!(search.condition_keys(), vec!["title_cont", "priority_in"]);
}

#[test]
fn custom_predicate() {
    configure(|c| {
        c.add_predicate(
            Predicate::new("date_equals", Op::Cmp(Cmp::Eq)).value_type(ValueKind::Date),
            true,
        )
    });
    assert!(where_of(json!({"due_on_date_equals": "2024-01-02"}))
        .contains(r#""todos"."due_on" = '2024-01-02'"#));
}

#[tokio::test]
async fn runs_against_sqlite() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    let schema = OrmSchema::new(DbBackend::Sqlite);
    db.execute(&schema.create_table_from_entity(categories::Entity))
        .await
        .unwrap();
    db.execute(&schema.create_table_from_entity(todos::Entity))
        .await
        .unwrap();
    db.execute_unprepared(
        "INSERT INTO categories (id, name) VALUES (1, 'Home'), (2, 'Work'), (3, 'Empty');
         INSERT INTO todos (id, title, notes, done, priority, due_on, secret, created_at, category_id) VALUES
          (1, 'Buy milk', NULL, 0, 2, '2024-03-01', 's', '2024-01-01T00:00:00+00:00', 1),
          (2, 'Write report', 'urgent', 0, 5, '2024-02-01', 's', '2024-02-01T00:00:00+00:00', 2),
          (3, 'Call mom', '', 1, 1, NULL, 's', '2024-03-01T00:00:00+00:00', 1),
          (4, 'Loose end', 'x', 0, 3, NULL, 's', '2024-04-01T00:00:00+00:00', NULL);",
    )
    .await
    .unwrap();

    let titles = |q: Value| {
        let db = &db;
        async move {
            todos::Entity::ransack(&q)
                .result()
                .all(db)
                .await
                .unwrap()
                .into_iter()
                .map(|t| t.title)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        titles(json!({"title_cont": "m", "s": "id asc"})).await,
        vec!["Buy milk", "Call mom"]
    );
    assert_eq!(
        titles(json!({"priority_gteq": 3, "s": "priority desc"})).await,
        vec!["Write report", "Loose end"]
    );
    assert_eq!(
        titles(json!({"category_name_eq": "Home", "s": "title asc"})).await,
        vec!["Buy milk", "Call mom"]
    );
    assert_eq!(
        titles(json!({"title_or_notes_cont": "urgent"})).await,
        vec!["Write report"]
    );
    assert_eq!(
        titles(json!({"notes_blank": "1", "s": "title"})).await,
        vec!["Buy milk", "Call mom"]
    );
    assert_eq!(
        titles(json!({"due_on_lteq": "2024-02-15"})).await,
        vec!["Write report"]
    );
    assert_eq!(
        titles(json!({"created_at_gt": "2024-02-15", "s": "title"})).await,
        vec!["Call mom", "Loose end"]
    );
    assert_eq!(titles(json!({"done_true": "1"})).await, vec!["Call mom"]);
    assert_eq!(
        titles(json!({"open": "1", "priority_in": ["2", "5"], "s": "title"})).await,
        vec!["Buy milk", "Write report"]
    );
    assert_eq!(
        titles(json!({"s": "category_name desc, title"}))
            .await
            .len(),
        4
    );

    // has_many: categories with no todo containing "milk"
    let cats = categories::Entity::ransack(&json!({"todos_title_not_cont": "milk", "s": "name"}))
        .result()
        .all(&db)
        .await
        .unwrap();
    assert_eq!(
        cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        vec!["Empty", "Work"]
    );
    let cats = categories::Entity::ransack(&json!({"todos_title_cont": "m"}))
        .result_distinct()
        .all(&db)
        .await
        .unwrap();
    assert_eq!(
        cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        vec!["Home"]
    );
}
