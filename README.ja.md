# loco_ransack

[![CI](https://github.com/TOMOSIA-VIETNAM/loco_ransack/actions/workflows/ci.yml/badge.svg)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/loco_ransack.svg)](https://crates.io/crates/loco_ransack)
[![docs.rs](https://img.shields.io/docsrs/loco_ransack)](https://docs.rs/loco_ransack)
[![Downloads](https://img.shields.io/crates/d/loco_ransack.svg)](https://crates.io/crates/loco_ransack)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![MSRV](https://img.shields.io/crates/msrv/loco_ransack)](https://crates.io/crates/loco_ransack)
[![Release](https://img.shields.io/github/v/release/TOMOSIA-VIETNAM/loco_ransack)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/releases)
[![Last commit](https://img.shields.io/github/last-commit/TOMOSIA-VIETNAM/loco_ransack)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/commits/master)

[English](README.md) | [Tiếng Việt](README.vi.md) | **日本語**

Loco / SeaORM 向けの [Ransack](https://github.com/activerecord-hackery/ransack)。
`?q[title_cont]=milk&q[s]=due_on+asc` のようなリクエストパラメータを SeaORM の
`Select` に変換します。述語名、認可モデル、アドバンストモードは Ransack と同じです。

```rust
use loco_ransack::{Association, Ransackable, RansackQuery, Schema};

// 1. 許可リスト（Ransack 4 と同様、デフォルトでは何も検索できません）
impl Ransackable for todos::Entity {
    fn ransack_schema() -> Schema {
        Schema::of::<Self>()
            .attributes(["title", "done", "priority", "due_on"])
            .associations([Association::new::<categories::Entity>("category", Relation::Categories.def())])
    }
}

// 2. コントローラー
async fn list(State(ctx): State<AppContext>, q: RansackQuery) -> Result<Response> {
    let todos = q.search::<todos::Entity>().result().all(&ctx.db).await?;
    format::json(todos)
}
```

`result()` は通常の `Select<Entity>` を返すので、`loco_rs::model::query::paginate`
でページネーションしたり、`.filter(..)`、`.limit(..)` などを続けて呼べます。

## インストール

Rust 1.94 以上、SeaORM 2.0（Loco 1.4 が使うバージョン）が必要です。

1. Loco アプリにクレートを追加します。

   ```bash
   cargo add loco_ransack
   ```

   または `Cargo.toml` に記述します。

   ```toml
   [dependencies]
   loco_ransack = "0.1.3"
   ```

   `axum` フィーチャ（デフォルトで有効）が `RansackQuery` エクストラクタを提供します。
   クエリビルダーだけが必要なら `default-features = false` を指定してください。

2. モデルごとに許可リストを定義します。デフォルトでは何も検索できません。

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

3. コントローラーで `RansackQuery` を使います。`result()` は通常の
   `Select<Entity>` なので、`loco_rs::model::query::paginate` と組み合わせられます。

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

`GET /api/todos?q[title_cont]=milk&q[s]=due_on+asc` で呼び出せます。

実行可能なサンプル（SQLite、Loco アプリ不要）: `cargo run --example sqlite_search`

## Ransack との機能対応表

| Ransack | loco_ransack |
|---|---|
| `Model.ransack(params).result` | `Entity::ransack(&json).result()` |
| `ransack!`（例外を送出） | `Entity::ransack_with(&json, SearchOptions::default().ignore_unknown_conditions(false))` -> `Err(RansackError)` |
| `ransackable_attributes(auth)` | `Schema::attributes([..])`、`attributes_for("admin", [..])`、`attributes_except([..])`、`all_attributes()` |
| `ransortable_attributes` | `Schema::sortable([..])`（デフォルトは検索可能な属性と同じ） |
| `ransackable_associations` | `Schema::associations([Association::new::<Target>("name", Relation::X.def())])` |
| `ransackable_scopes` | `Ransackable::ransack_scopes()` -> `ScopeDef::flag` / `ScopeDef::with_arg` |
| `auth_object:` | `SearchOptions::auth_object("admin")` |
| `ransacker` | `Schema::ransacker(name, Ransacker::new(kind, \|table\| expr))`（名前を許可リストにも追加） |
| `alias_attribute` | `Schema::alias("cat", "category_name")` |
| `Ransack.configure` | `loco_ransack::configure(\|c\| ..)` |
| `add_predicate` | `Config::add_predicate(Predicate::new("date_equals", Op::Cmp(Cmp::Eq)).value_type(ValueKind::Date), true)` |
| `sort_link` | `search.sort_link("title")` -> `SortLink { current, next, query }` |
| `result(distinct: true)` | `search.result_distinct()` / `SearchOptions::distinct(true)` |
| `to_sql` | `search.to_sql(DbBackend::Postgres)` |

## 述語（Predicates）

`eq not_eq lt lteq gt gteq in not_in matches does_not_match`、
`cont start end`（`not_` と `i_`＝大文字小文字を区別しない、のバリエーション付き）、
`true not_true false not_false present blank null not_null`、
`length_eq length_lt length_lteq length_gt length_gteq`。
`in`/`not_in` と真偽値系を除くすべての述語に `_any` と `_all` があります
（`title_cont_any[]=a&title_cont_any[]=b`）。

値に含まれる LIKE のワイルドカードはエスケープされ、常に明示的な `ESCAPE '\'` が
付くため、SQLite、PostgreSQL、MySQL で同じ動作になります。

## キーの書式

* `title_cont`、`due_on_lteq`: 属性 + 述語。
* `title_or_notes_cont`、`a_and_b_eq`: 複数属性を `or` / `and` で結合。
* `category_name_eq`、`user_company_name_cont`: アソシエーション経由（LEFT JOIN。
  各アソシエーションは *そのモデル自身* の許可リストで判定）。
* has_many 経由の `todos_title_not_cont`: JOIN ではなく
  `parent.id NOT IN (SELECT fk ...)`。「一致する関連レコードが存在しない」を意味します（Ransack と同じ）。
* `s`: `"title desc"`、`["priority desc", "title"]`、`[{name:, dir:}]`。
* アドバンストモード: `m`（結合子）、`g`（入れ子のグルーピング）、`c`（条件
  `{a: [..], p: "cont", v: [..], m: "or"}`）。配列形式と `{"0": ..}` 形式の両方に対応。
* スコープ: 宣言済みの `ScopeDef` と同名のキー。

クエリ文字列は Rails 形式の角括弧記法（`q[s][]=a&q[s][]=b`、`q[g][0][m]=or`）です。
変換には `loco_ransack::params::parse_query` / `to_query_string` を使います。

## 動作に関する注意

* デフォルトは lenient（寛容）モードです。未知または未許可の項目、空の値（`""`）、
  型変換できない値（`priority_eq=abc`）、単一値の述語に複数値が渡された場合は
  エラーにせず無視されます。strict モードではエラーになります（`Invalid search term x`）。
* 値はカラム型に応じて変換されます: 整数、浮動小数点、decimal、真偽値
  （`1 t true` / `0 f false`）、日付、タイムスタンプ（RFC 3339 または
  `YYYY-MM-DD[ T]HH:MM[:SS]`、タイムゾーンなしは UTC として扱う）、時刻、uuid。
* キーの `_` 区切りは最大 200 個まで（Ransack と同じ DoS 対策）。

## プロジェクト

[変更履歴](CHANGELOG.md) | [コントリビューション](CONTRIBUTING.md) | [セキュリティポリシー](SECURITY.md) | [MIT ライセンス](LICENSE)
