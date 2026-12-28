# AI guideline: using `loco_ransack`

Instructions for AI assistants that add search, filtering or sorting to a Loco / SeaORM app
with `loco_ransack` (0.1.3, SeaORM 2.0, Rust 1.94+). To change the crate itself, read
`AGENTS.md` instead.

`loco_ransack` turns `?q[title_cont]=milk&q[s]=due_on+asc` into a SeaORM `Select<Entity>`.
It follows Ruby's Ransack, but do not assume a Ransack feature exists unless it is listed here.

## 1. Rules

1. Allowlist explicitly with `.attributes([..])`. Do not use `all_attributes()` or
   `attributes_except(..)` on models holding secrets (password, token, API key, PII).
2. Apply tenant / owner / soft-delete restrictions with `.filter(..)` **after** `result()`.
   Never rely on `q` params for them.
3. Lenient mode (default) drops bad terms, so a mistake returns **more** rows, not an error.
   Test that each filter really narrows the result.
4. Do not build SQL from raw param strings in ransackers or scopes.
5. Put `impl Ransackable` in `src/models/<name>.rs`, never in `_entities/` (regenerated).
6. Do not hand-write `if let Some(..)` filter chains for things a predicate already does.

## 2. Setup

```toml
[dependencies]
loco_ransack = "0.1.3"   # default feature `axum` provides `RansackQuery`
```

### Model

```rust
// src/models/todos.rs
use loco_ransack::{Association, Ransackable, Schema};
pub use super::_entities::todos::{Column, Entity, Model, Relation};

impl Ransackable for Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>()
            .attributes(["title", "done", "priority", "due_on"])
            .associations([Association::new::<super::categories::Entity>(
                "category",                 // key prefix: category_name_eq
                Relation::Categories.def(), // use the variant that exists in _entities
            )])
    }
}
```

The association target must also implement `Ransackable`. Its own allowlist decides which of
its columns are searchable.

```rust
// src/models/categories.rs
impl Ransackable for Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>().attributes(["name"])
    }
}
```

### Controller

```rust
use loco_ransack::RansackQuery;
use loco_rs::{model::query, prelude::*};
use sea_orm::{QueryFilter, QueryOrder};

#[debug_handler]
async fn list(
    auth: auth::JWT,
    State(ctx): State<AppContext>,
    Query(pagination): Query<query::PaginationQuery>,
    q: RansackQuery,
) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    let select = q
        .search::<Entity>()
        .result()
        .filter(Column::UserId.eq(user.id)) // server-side restriction
        .order_by_asc(Column::Id);          // tie-breaker after q[s]
    let page = query::paginate(&ctx.db, select, None, &pagination).await?;
    format::json(page.page)
}
```

(`Column::UserId` stands for whatever ownership column the model has.)

## 3. Choosing the entry point

| Need | Call |
|---|---|
| Lenient, no role | `q.search::<Entity>()` or `Entity::ransack(&q.0)` |
| Strict (return 400 on bad input) | `q.search_strict::<Entity>(SearchOptions::default())` |
| Role-based allowlist | `Entity::ransack_with(&q.0, SearchOptions::default().auth_object("admin"))` |

```rust
let search = q
    .search_strict::<Entity>(SearchOptions::default())
    .map_err(|e| Error::BadRequest(e.to_string()))?;
```

- `Entity::ransack` is **always** lenient, even if the global config is strict.
- `auth_object` must come from the authenticated user on the server, never from the request.

`SearchOptions` builders: `auth_object`, `ignore_unknown_conditions`, `strip_whitespace`,
`ignore_blank_values`, `grouping(Combinator::Or)`, `distinct(true)`.

## 4. Query syntax

`params` passed to `ransack` is the content of `q`, e.g. `{"title_cont": "milk"}`, not
`{"q": {..}}`. `RansackQuery` already extracts it.

| Form | Example |
|---|---|
| attribute + predicate | `q[title_cont]=milk` |
| several attributes | `q[title_or_notes_cont]=a`, `q[a_and_b_eq]=1` |
| association path | `q[category_name_eq]=Home` |
| list value | `q[priority_in][]=1&q[priority_in][]=2` |
| sort | `q[s]=due_on+asc`, `q[s][]=priority+desc&q[s][]=title` |
| OR at top level | `q[m]=or&q[title_cont]=a&q[done_eq]=1` |
| group | `q[g][0][m]=or&q[g][0][title_eq]=a&q[g][0][priority_gt]=3` |
| advanced condition | `q[c][0][a][]=title&q[c][0][p]=cont&q[c][0][v][]=a` |
| scope (top level only) | `q[open]=1` |

- Mixing `_or_` and `_and_` in one key is not supported.
- `in` needs a list. `q[id_in]=1,2` is **not** split on commas.
- Keys without a predicate are ignored unless `default_predicate` is configured.

## 5. Predicates

| Group | Names |
|---|---|
| compare | `eq not_eq lt lteq gt gteq` |
| set | `in not_in` |
| LIKE, raw pattern | `matches does_not_match` |
| LIKE, escaped | `cont start end`, plus `not_`, `i_`, `not_i_` variants |
| boolean / null | `true not_true false not_false present blank null not_null` |
| length | `length_eq length_lt length_lteq length_gt length_gteq` |

- All except `in`, `not_in` and the boolean / null group also have `_any` and `_all`
  (`title_cont_any[]=a&title_cont_any[]=b`).
- Boolean / null predicates take a flag: `1 t true yes` or `0 f false no`. `0` inverts the test.
- `cont` is a plain `LIKE`: case-sensitive on PostgreSQL, usually not on SQLite / MySQL.
  Use `i_cont` for case-insensitive search.
- `matches` lets the client control `%` and `_`. Prefer `cont` for user input.

## 6. Values

| Column type | Accepted |
|---|---|
| integer, float, decimal | numbers (`1.5` is rejected for integers) |
| boolean | `1 t T true TRUE True yes`, `0 f F false FALSE False no` |
| date | `YYYY-MM-DD` (date-time strings are cut to the date) |
| timestamp | RFC 3339, or `YYYY-MM-DD[ T]HH:MM[:SS]`, or a date (no zone = UTC) |
| time | `HH:MM[:SS]` |
| uuid | UUID string |

A condition is **silently dropped** in lenient mode when its value is blank or uncastable, or
when a single-value predicate receives several values. This includes an empty `id_in` list:
the query is then unfiltered by it. If an empty selection must return nothing, handle it in
the controller (or use `ignore_blank_values(false)` and pass an empty array in JSON).

## 7. Schema options

```rust
Schema::of::<Self>()
    .attributes(["title", "full_title"])
    .attributes_for("admin", ["title", "full_title", "secret"]) // replaces, does not extend
    .sortable(["title"])                                        // default: same as attributes
    .sortable_for("admin", ["title", "secret"])
    .associations([/* Association::new::<T>(..) */])
    .associations_for("guest", Vec::<String>::new())            // no associations for guests
    .alias("name", "title")
    .ransacker("full_title", Ransacker::new(ValueKind::String, |t| {
        Expr::cust_with_exprs(
            "$1 || ' ' || $2", // SQL dialect specific: MySQL needs CONCAT
            [
                Expr::col((t.clone(), Alias::new("title"))),
                Expr::col((t.clone(), Alias::new("notes"))),
            ],
        )
    }))
```

- A ransacker must also be listed in `attributes`. Qualify its columns with the `t` alias.
- `attributes_for(role)` replaces the default list for that role. Repeat shared names.
- Once `sortable` / `sortable_for` is used, sorting no longer follows `attributes`.
  `sortable_for` **without** `sortable` leaves every other role unable to sort.

### Scopes

```rust
fn ransack_scopes() -> Vec<ScopeDef<Self>> {
    vec![
        ScopeDef::flag("open", |s| s.filter(Column::Done.eq(false))),
        ScopeDef::with_arg("min_priority", |s, v| {
            match v.as_str().and_then(|x| x.parse::<i32>().ok()) {
                Some(n) => s.filter(Column::Priority.gte(n)),
                None => s,
            }
        }),
    ]
}
```

- Scopes are **not** role-aware: every caller can use every listed scope.
- Scopes are always ANDed, even with `q[m]=or`, and do not work inside `g`.
- `with_arg` gets the raw JSON from the client. Validate it.

### Custom predicates and global config

Call `configure` once at boot (for example from a Loco initializer), never per request.

```rust
use loco_ransack::{configure, Cmp, Op, Predicate, ValueKind};

configure(|c| {
    c.add_predicate(
        Predicate::new("date_equals", Op::Cmp(Cmp::Eq)).value_type(ValueKind::Date),
        true, // also register _any / _all
    );
});
```

Config fields: `search_key`, `ignore_unknown_conditions`, `strip_whitespace`,
`ignore_blank_values`, `default_predicate`, `predicates`.

An `Op::Node` predicate receives **at most one value** and has no `_any` / `_all`. Do not
write a two-value "between" with it (indexing `values[1]` panics); use `gteq` + `lteq`.

## 8. Results, sorting links, debugging

- `search.result()` is a normal `Select<Entity>`.
- Joining a has_many can duplicate rows: use `search.result_distinct()` or `distinct(true)`.
- `search.sort_link("title")` returns `SortLink { current, next, query }`. `query` keeps the
  other `q` terms, but not non-`q` params such as `page`.
- `search.params()` returns the input as received. Escape it before rendering.
- `search.condition_keys()` lists the conditions that survived validation.
- `search.to_sql(DbBackend::Postgres)` shows the SQL. It inlines values, so avoid logging it
  with personal data.

## 9. Known limits

- Negative predicates (`not_*`, `does_not_match`) mean "no related row matches" only for a
  **direct** has_many. Through two or more hops they use a LEFT JOIN, with different meaning.
- That has_many subquery ignores the relation's `on_condition`.
- An association is a single `RelationDef`. A many-to-many must go through the junction entity
  as two associations.
- In multi-attribute keys, values are first checked against the **first** attribute's type:
  put the text column first (`title_or_priority_eq`).
- LIKE, `length_*`, `present` / `blank` on non-text columns are not type-checked. PostgreSQL
  is likely to return a database error, so allowlist with this in mind.
- SQLite `LOWER` handles ASCII only, so `i_*` can miss non-ASCII uppercase text.
- Keys are limited to 200 `_` segments and 16 bracket levels. The number of conditions and
  values is not limited by the crate.

## 10. Checklist before finishing

1. Every searchable column is intentionally allowlisted; no secrets.
2. Association targets implement `Ransackable`.
3. Ownership / tenant filter applied on the server.
4. Pagination and a stable tie-breaker order.
5. Tests for: each filter narrows results, a forbidden attribute has no effect, another
   user's rows never appear (also with `q[m]=or`).
6. `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
