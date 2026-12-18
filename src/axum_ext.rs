//! axum / Loco extractor for Rails-style nested query strings.

use crate::params::parse_query;
use crate::{config, RansackError, Ransackable, Search, SearchOptions};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use serde_json::Value;
use std::convert::Infallible;

/// Extracts the `q` subtree (key configurable via `Config::search_key`) of the
/// query string: `GET /todos?q[title_cont]=milk&q[s]=priority+desc`.
///
/// ```ignore
/// async fn index(State(ctx): State<AppContext>, RansackQuery(q): RansackQuery) -> Result<Response> {
///     let items = todos::Entity::ransack(&q).result().all(&ctx.db).await?;
///     format::json(items)
/// }
/// ```
#[derive(Debug, Clone)]
pub struct RansackQuery(pub Value);

impl RansackQuery {
    /// Lenient search for entity `E`.
    pub fn search<E: Ransackable>(&self) -> Search<E> {
        E::ransack(&self.0)
    }

    /// Strict search: unknown/unauthorized terms are an error.
    pub fn search_strict<E: Ransackable>(
        &self,
        options: SearchOptions,
    ) -> Result<Search<E>, RansackError> {
        E::ransack_with(&self.0, options.ignore_unknown_conditions(false))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for RansackQuery {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let key = config().search_key.clone();
        let all = parse_query(parts.uri.query().unwrap_or(""));
        Ok(Self(all.get(&key).cloned().unwrap_or(Value::Null)))
    }
}
