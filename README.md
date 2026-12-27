# loco_ransack

[![CI](https://github.com/TOMOSIA-VIETNAM/loco_ransack/actions/workflows/ci.yml/badge.svg)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/loco_ransack.svg)](https://crates.io/crates/loco_ransack)
[![docs.rs](https://img.shields.io/docsrs/loco_ransack)](https://docs.rs/loco_ransack)
[![Downloads](https://img.shields.io/crates/d/loco_ransack.svg)](https://crates.io/crates/loco_ransack)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![MSRV](https://img.shields.io/crates/msrv/loco_ransack)](https://crates.io/crates/loco_ransack)
[![Release](https://img.shields.io/github/v/release/TOMOSIA-VIETNAM/loco_ransack)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/releases)
[![Last commit](https://img.shields.io/github/last-commit/TOMOSIA-VIETNAM/loco_ransack)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/commits/master)

**English** | [Tiếng Việt](README.vi.md) | [日本語](README.ja.md)

[Ransack](https://github.com/activerecord-hackery/ransack) for Loco / SeaORM:
turn request params like `?q[title_cont]=milk&q[s]=due_on+asc` into a SeaORM
`Select`, with the same predicate names, authorization model and advanced mode.

```rust
use loco_ransack::{Association, Ransackable, RansackQuery, Schema};

// 1. Allowlist (nothing is searchable by default, like Ransack 4).
impl Ransackable for todos::Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>()
            .attributes(["title", "done", "priority", "due_on"])
            .associations([Association::new::<categories::Entity>("category", Relation::Categories.def())])
    }
}

// 2. Controller
async fn list(State(ctx): State<AppContext>, q: RansackQuery) -> Result<Response> {
    let todos = q.search::<todos::Entity>().result().all(&ctx.db).await?;
    format::json(todos)
}
```

`result()` returns a normal `Select<Entity>`: paginate it with
`loco_rs::model::query::paginate`, add `.filter(..)`, `.limit(..)`, etc.

## Installation

Requires Rust 1.94+ and SeaORM 2.0 (the version Loco 1.4 uses).

1. Add the crate to your Loco app:

   ```bash
   cargo add loco_ransack
   ```

   or in `Cargo.toml`:

   ```toml
   [dependencies]
   loco_ransack = "0.1.3"
   ```

   The `axum` feature (on by default) provides the `RansackQuery` extractor.
   Use `default-features = false` if you only need the query builder.

2. Allowlist what each model exposes. Nothing is searchable by default:

   ```rust
   // src/models/todos.rs  (not in `_entities/`: that folder is regenerated)
   use loco_ransack::{Association, Ransackable, Schema};

   impl Ransackable for Entity {
       fn ransack_schema() -> Schema {
           Schema::of::<Self>()
               .attributes(["title", "done", "priority", "due_on"])
               .associations([Association::new::<super::categories::Entity>(
                   "category",
                   Relation::Categories.def(),
               )])
       }
   }
   ```

3. Use `RansackQuery` in a controller. `result()` is a plain `Select<Entity>`,
   so it works with `loco_rs::model::query::paginate`:

   ```rust
   // src/controllers/todos.rs
   use loco_ransack::RansackQuery;
   use loco_rs::{model::query, prelude::*};

   #[debug_handler]
   async fn list(
       State(ctx): State<AppContext>,
       Query(pagination): Query<query::PaginationQuery>,
       q: RansackQuery,
   ) -> Result<Json<Vec<Model>>> {
       let select = q.search::<Entity>().result().order_by_asc(Column::Id);
       let page = query::paginate(&ctx.db, select, None, &pagination).await?;
       Ok(Json(page.page))
   }
   ```

Then call `GET /api/todos?q[title_cont]=milk&q[s]=due_on+asc`.

A runnable end-to-end example (SQLite, no Loco app needed): `cargo run --example sqlite_search`.

## Ransack feature map

| Ransack | loco_ransack |
|---|---|
| `Model.ransack(params).result` | `Entity::ransack(&json).result()` |
| `ransack!` (raises) | `Entity::ransack_with(&json, SearchOptions::default().ignore_unknown_conditions(false))` -> `Err(RansackError)` |
| `ransackable_attributes(auth)` | `Schema::attributes([..])`, `attributes_for("admin", [..])`, `attributes_except([..])`, `all_attributes()` |
| `ransortable_attributes` | `Schema::sortable([..])` (defaults to the searchable attributes) |
| `ransackable_associations` | `Schema::associations([Association::new::<Target>("name", Relation::X.def())])` |
| `ransackable_scopes` | `Ransackable::ransack_scopes()` -> `ScopeDef::flag` / `ScopeDef::with_arg` |
| `auth_object:` | `SearchOptions::auth_object("admin")` |
| `ransacker` | `Schema::ransacker(name, Ransacker::new(kind, \|table\| expr))` (then allowlist the name) |
| `alias_attribute` | `Schema::alias("cat", "category_name")` |
| `Ransack.configure` | `loco_ransack::configure(\|c\| ..)` (`ignore_unknown_conditions`, `strip_whitespace`, `ignore_blank_values`, `default_predicate`, `search_key`, `add_predicate`) |
| `add_predicate` | `Config::add_predicate(Predicate::new("date_equals", Op::Cmp(Cmp::Eq)).value_type(ValueKind::Date), true)` |
| `sort_link` | `search.sort_link("title")` -> `SortLink { current, next, query }` |
| `result(distinct: true)` | `search.result_distinct()` / `SearchOptions::distinct(true)` |
| `to_sql` | `search.to_sql(DbBackend::Postgres)` |

## Predicates

`eq not_eq lt lteq gt gteq in not_in matches does_not_match`,
`cont start end` with `not_` and `i_` (case-insensitive) variants
(`not_i_cont`, ...), `true not_true false not_false present blank null not_null`,
`length_eq length_lt length_lteq length_gt length_gteq`.
Every predicate except `in`/`not_in` and the boolean ones also has `_any` and
`_all` (`title_cont_any[]=a&title_cont_any[]=b`).

LIKE wildcards in values are escaped and an explicit `ESCAPE '\'` is emitted, so
behaviour is identical on SQLite, PostgreSQL and MySQL.

## Keys

* `title_cont`, `due_on_lteq`: attribute + predicate.
* `title_or_notes_cont`, `a_and_b_eq`: several attributes, `or` / `and`.
* `category_name_eq`, `user_company_name_cont`: association paths (LEFT JOIN,
  each association is consulted for *its own* allowlist).
* `todos_title_not_cont` through a has_many: `parent.id NOT IN (SELECT fk ... )`,
  "no related row matches" (Ransack does the same), not a join.
* `s`: `"title desc"`, `["priority desc", "title"]` or `[{name:, dir:}]`.
* Advanced mode: `m` combinator, `g` groupings (nested), `c` conditions
  (`{a: [..], p: "cont", v: [..], m: "or"}`), with array or `{"0": ..}` index forms.
* Scopes: any key matching a declared `ScopeDef`.

Query strings use Rails bracket syntax (`q[s][]=a&q[s][]=b`, `q[g][0][m]=or`);
`loco_ransack::params::parse_query` / `to_query_string` do the conversion.

## Behaviour notes

* Lenient by default: unknown or unauthorized terms, blank values (`""`),
  uncastable values (`priority_eq=abc`) and single-value predicates given several
  values are dropped, not errors. Strict mode reports them (`Invalid search term x`).
* Values are cast by column type: integers, floats, decimals, booleans
  (`1 t true` / `0 f false`), dates, timestamps (RFC 3339 or `YYYY-MM-DD[ T]HH:MM[:SS]`,
  assumed UTC), time, uuid.
* Keys are limited to 200 `_` segments (Ransack's DoS guard).

## Project

[Changelog](CHANGELOG.md) | [Contributing](CONTRIBUTING.md) | [Security policy](SECURITY.md) | [MIT License](LICENSE)
