//! End-to-end example: allowlist two entities, then run searches built from
//! Rails-style query strings against an in-memory SQLite database.
//!
//! ```sh
//! cargo run --example sqlite_search
//! ```

use loco_ransack::params::parse_query;
use loco_ransack::{Association, Ransackable, Schema};
use sea_orm::entity::prelude::*;
use sea_orm::{ConnectionTrait, Database, DbBackend, Schema as OrmSchema};

mod categories {
    use sea_orm::entity::prelude::*;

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
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "todos")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub title: String,
        pub done: bool,
        pub priority: i32,
        pub category_id: i32,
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

// Nothing is searchable until it is allowed here.
impl Ransackable for categories::Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>().attributes(["name"])
    }
}

impl Ransackable for todos::Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>()
            .attributes(["title", "done", "priority"])
            .associations([Association::new::<categories::Entity>(
                "category",
                todos::Relation::Category.def(),
            )])
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), DbErr> {
    let db = Database::connect("sqlite::memory:").await?;
    let schema = OrmSchema::new(DbBackend::Sqlite);
    db.execute(&schema.create_table_from_entity(categories::Entity))
        .await?;
    db.execute(&schema.create_table_from_entity(todos::Entity))
        .await?;
    db.execute_unprepared(
        "INSERT INTO categories (id, name) VALUES (1, 'Home'), (2, 'Work');
         INSERT INTO todos (id, title, done, priority, category_id) VALUES
           (1, 'Buy milk', 0, 2, 1),
           (2, 'Write report', 0, 5, 2),
           (3, 'Call mom', 1, 1, 1);",
    )
    .await?;

    let queries = [
        "q[title_cont]=milk",
        "q[done_eq]=false&q[s]=priority+desc",
        "q[category_name_eq]=Home&q[s]=title+asc",
        // `secret` is not allowlisted, so this term is silently dropped.
        "q[secret_eq]=x&q[priority_gteq]=5",
    ];

    for query in queries {
        // `parse_query` returns the whole query string as JSON; the search
        // params live under the `q` key (the `RansackQuery` extractor does this).
        let params = parse_query(query);
        let search = todos::Entity::ransack(&params["q"]);
        let rows = search.result().all(&db).await?;
        let titles: Vec<_> = rows.iter().map(|t| t.title.as_str()).collect();
        println!("?{query}\n  sql:    {}", search.to_sql(DbBackend::Sqlite));
        println!("  result: {titles:?}\n");
    }
    Ok(())
}
