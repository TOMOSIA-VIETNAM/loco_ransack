#![allow(dead_code)]
use loco_ransack::{Association, Ransackable, Ransacker, Schema, ScopeDef, ValueKind};
use sea_orm::entity::prelude::*;
use sea_orm::sea_query::Expr;
use sea_orm::{DbBackend, QueryFilter};
use serde_json::Value;

pub mod categories {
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

pub mod todos {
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

pub fn sql(q: Value) -> String {
    todos::Entity::ransack(&q).to_sql(DbBackend::Sqlite)
}

pub fn where_of(q: Value) -> String {
    let s = sql(q);
    s.split_once(" WHERE ")
        .map(|(_, w)| w.to_string())
        .unwrap_or_default()
}
