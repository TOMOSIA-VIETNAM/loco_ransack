//! # loco_ransack
//!
//! [Ransack](https://github.com/activerecord-hackery/ransack) for Loco /
//! SeaORM: build searches and sorts from request params.
//!
//! ```ignore
//! // 1. allowlist what can be searched (nothing is, by default)
//! impl Ransackable for todos::Entity {
//!     fn ransack_schema() -> Schema {
//!         Schema::of::<Self>()
//!             .attributes(["title", "done", "priority", "due_on", "category_name"])
//!             .associations([Association::new::<categories::Entity>("category", todos::Relation::Category.def())])
//!     }
//! }
//!
//! // 2. GET /todos?q[title_cont]=milk&q[priority_gteq]=2&q[category_name_eq]=Home&q[s]=due_on+asc
//! let todos = todos::Entity::ransack(&q).result().all(&db).await?;
//! ```
//!
//! Supported: all predicates (`eq`, `not_eq`, `lt`, `lteq`, `gt`, `gteq`, `in`,
//! `not_in`, `matches`, `does_not_match`, `cont`, `start`, `end` + `not_` and
//! `i_` variants, `true`, `false`, `present`, `blank`, `null`, `not_null`,
//! `length_*`) with `_any` / `_all` compounds, `a_or_b_cont` / `a_and_b_cont`
//! multi-attribute keys, association paths (`user_name_cont`), advanced mode
//! (`g` groupings, `c` conditions, `m` combinators), sorts (`s`), authorization
//! allowlists with `auth_object`, aliases, ransackers, scopes, custom
//! predicates, strict mode (`ransack!`), and `sort_link` data.

#![deny(missing_docs)]

#[cfg(feature = "axum")]
mod axum_ext;
mod config;
mod error;
pub mod params;
pub mod predicate;
mod schema;
mod search;
pub mod value;

#[cfg(feature = "axum")]
pub use axum_ext::RansackQuery;
pub use config::{config, configure, Config};
pub use error::RansackError;
pub use predicate::{BoolOp, Cmp, Compound, Op, Pattern, Predicate, PredicateRegistry};
pub use schema::{Allow, Association, AttrDef, Ransacker, Rule, Schema, ScopeDef};
pub use search::{Combinator, Dir, Ransackable, Search, SearchOptions, SortLink};
pub use value::ValueKind;
