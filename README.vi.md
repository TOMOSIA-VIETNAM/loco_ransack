# loco_ransack

[![CI](https://github.com/TOMOSIA-VIETNAM/loco_ransack/actions/workflows/ci.yml/badge.svg)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/loco_ransack.svg)](https://crates.io/crates/loco_ransack)
[![docs.rs](https://img.shields.io/docsrs/loco_ransack)](https://docs.rs/loco_ransack)
[![Downloads](https://img.shields.io/crates/d/loco_ransack.svg)](https://crates.io/crates/loco_ransack)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![MSRV](https://img.shields.io/crates/msrv/loco_ransack)](https://crates.io/crates/loco_ransack)
[![Release](https://img.shields.io/github/v/release/TOMOSIA-VIETNAM/loco_ransack)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/releases)
[![Last commit](https://img.shields.io/github/last-commit/TOMOSIA-VIETNAM/loco_ransack)](https://github.com/TOMOSIA-VIETNAM/loco_ransack/commits/master)

[English](README.md) | **Tiếng Việt** | [日本語](README.ja.md)

[Ransack](https://github.com/activerecord-hackery/ransack) cho Loco / SeaORM:
biến tham số request như `?q[title_cont]=milk&q[s]=due_on+asc` thành `Select`
của SeaORM, với cùng tên predicate, mô hình phân quyền và advanced mode.

```rust
use loco_ransack::{Association, Ransackable, RansackQuery, Schema};

// 1. Allowlist (mặc định không có gì được search, giống Ransack 4).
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

`result()` trả về `Select<Entity>` bình thường: có thể phân trang bằng
`loco_rs::model::query::paginate`, thêm `.filter(..)`, `.limit(..)`, v.v.

## Cài đặt

Yêu cầu Rust 1.94+ và SeaORM 2.0 (phiên bản Loco 1.4 đang dùng).

1. Thêm crate vào ứng dụng Loco:

   ```bash
   cargo add loco_ransack
   ```

   hoặc trong `Cargo.toml`:

   ```toml
   [dependencies]
   loco_ransack = "0.1.3"
   ```

   Feature `axum` (bật mặc định) cung cấp extractor `RansackQuery`. Dùng
   `default-features = false` nếu chỉ cần phần dựng query.

2. Khai báo allowlist cho từng model. Mặc định không có gì được phép tìm kiếm:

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

3. Dùng `RansackQuery` trong controller. `result()` trả về `Select<Entity>`
   thông thường, nên dùng được với `loco_rs::model::query::paginate`:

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

Sau đó gọi `GET /api/todos?q[title_cont]=milk&q[s]=due_on+asc`.

Ví dụ chạy được từ đầu đến cuối (SQLite, không cần ứng dụng Loco): `cargo run --example sqlite_search`.

## Đối chiếu tính năng với Ransack

| Ransack | loco_ransack |
|---|---|
| `Model.ransack(params).result` | `Entity::ransack(&json).result()` |
| `ransack!` (raise lỗi) | `Entity::ransack_with(&json, SearchOptions::default().ignore_unknown_conditions(false))` -> `Err(RansackError)` |
| `ransackable_attributes(auth)` | `Schema::attributes([..])`, `attributes_for("admin", [..])`, `attributes_except([..])`, `all_attributes()` |
| `ransortable_attributes` | `Schema::sortable([..])` (mặc định = các attribute được search) |
| `ransackable_associations` | `Schema::associations([Association::new::<Target>("name", Relation::X.def())])` |
| `ransackable_scopes` | `Ransackable::ransack_scopes()` -> `ScopeDef::flag` / `ScopeDef::with_arg` |
| `auth_object:` | `SearchOptions::auth_object("admin")` |
| `ransacker` | `Schema::ransacker(name, Ransacker::new(kind, \|table\| expr))` (rồi thêm tên vào allowlist) |
| `alias_attribute` | `Schema::alias("cat", "category_name")` |
| `Ransack.configure` | `loco_ransack::configure(\|c\| ..)` |
| `add_predicate` | `Config::add_predicate(Predicate::new("date_equals", Op::Cmp(Cmp::Eq)).value_type(ValueKind::Date), true)` |
| `sort_link` | `search.sort_link("title")` -> `SortLink { current, next, query }` |
| `result(distinct: true)` | `search.result_distinct()` / `SearchOptions::distinct(true)` |
| `to_sql` | `search.to_sql(DbBackend::Postgres)` |

## Predicates

`eq not_eq lt lteq gt gteq in not_in matches does_not_match`,
`cont start end` cùng biến thể `not_` và `i_` (không phân biệt hoa thường),
`true not_true false not_false present blank null not_null`,
`length_eq length_lt length_lteq length_gt length_gteq`.
Mọi predicate (trừ `in`/`not_in` và nhóm boolean) đều có thêm `_any` và `_all`
(`title_cont_any[]=a&title_cont_any[]=b`).

Ký tự đại diện LIKE trong giá trị được escape và luôn có `ESCAPE '\'`, nên
SQLite, PostgreSQL và MySQL cho kết quả giống nhau.

## Cú pháp key

* `title_cont`, `due_on_lteq`: attribute + predicate.
* `title_or_notes_cont`, `a_and_b_eq`: nhiều attribute nối bằng `or` / `and`.
* `category_name_eq`, `user_company_name_cont`: đi qua association (LEFT JOIN,
  mỗi association dùng allowlist của *chính model đó*).
* `todos_title_not_cont` qua has_many: `parent.id NOT IN (SELECT fk ...)`, nghĩa
  là "không có bản ghi liên quan nào khớp" (giống Ransack), không phải join.
* `s`: `"title desc"`, `["priority desc", "title"]` hoặc `[{name:, dir:}]`.
* Advanced mode: `m` (combinator), `g` (nhóm lồng nhau), `c` (điều kiện
  `{a: [..], p: "cont", v: [..], m: "or"}`), nhận cả dạng mảng lẫn `{"0": ..}`.
* Scope: key trùng với `ScopeDef` đã khai báo.

Query string dùng cú pháp ngoặc vuông kiểu Rails (`q[s][]=a&q[s][]=b`,
`q[g][0][m]=or`); `loco_ransack::params::parse_query` / `to_query_string`
thực hiện việc chuyển đổi.

## Lưu ý về hành vi

* Mặc định là lenient: term lạ hoặc không được phép, giá trị rỗng (`""`), giá trị
  không cast được (`priority_eq=abc`), predicate một giá trị nhận nhiều giá trị
  đều bị bỏ qua, không báo lỗi. Strict mode sẽ báo lỗi (`Invalid search term x`).
* Giá trị được cast theo kiểu cột: số nguyên, số thực, decimal, boolean
  (`1 t true` / `0 f false`), ngày, timestamp (RFC 3339 hoặc
  `YYYY-MM-DD[ T]HH:MM[:SS]`, mặc định UTC), time, uuid.
* Key tối đa 200 đoạn `_` (chống DoS giống Ransack).

## Dự án

[Lịch sử thay đổi](CHANGELOG.md) | [Đóng góp](CONTRIBUTING.md) | [Chính sách bảo mật](SECURITY.md) | [Giấy phép MIT](LICENSE)
