//! The search object: parses params into a tree of groupings / conditions /
//! sorts, validates it against the model [`Schema`], and renders a SeaORM
//! [`Select`].

use crate::error::Result;
use crate::schema::{Schema, ScopeDef};
use sea_orm::EntityTrait;
use serde_json::Value as Json;

/// The most `_`-separated segments a key may have (Ransack GHSA-j3f8-w227-4hh8):
/// attribute resolution is superlinear in it and keys come from the query string.
const MAX_KEY_DEPTH: usize = 200;
const LIKE_ESCAPE: char = '\\';

/// Implemented by SeaORM entities to opt in to searching.
///
/// ```ignore
/// impl Ransackable for todos::Entity {
///     fn ransack_schema() -> Schema {
///         Schema::of::<Self>().attributes(["title", "done"])
///     }
/// }
/// let todos = todos::Entity::ransack(&params).result().all(&db).await?;
/// ```
pub trait Ransackable: EntityTrait + Sized {
    /// Allowlists, associations, ransackers, aliases.
    fn ransack_schema() -> Schema;

    /// Scopes callable from params (`q[overdue]=1`). Empty = none authorized.
    fn ransack_scopes() -> Vec<ScopeDef<Self>> {
        Vec::new()
    }

    /// Lenient search: unknown / unauthorized terms are dropped, never an error.
    fn ransack(params: &Json) -> Search<Self> {
        Search::new(
            params,
            SearchOptions::default().ignore_unknown_conditions(true),
        )
        .unwrap_or_else(|_| Search::empty())
    }

    /// Search with explicit options. Errors only when strict
    /// (`ignore_unknown_conditions(false)`), like Ransack's `ransack!`.
    fn ransack_with(params: &Json, options: SearchOptions) -> Result<Search<Self>> {
        Search::new(params, options)
    }
}

mod options;
mod parse;
mod query;
mod sql;
mod tree;

pub use options::{Combinator, Dir, SearchOptions};
pub use query::{Search, SortLink};
