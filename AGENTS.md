# AGENTS.md

Guidance for AI coding agents working in this repository.

`loco_ransack` is a Rust crate (published on crates.io) that ports the Ruby
[Ransack](https://github.com/activerecord-hackery/ransack) gem to Loco / SeaORM:
request params such as `?q[title_cont]=milk&q[s]=due_on+asc` become a SeaORM
`Select`. When behaviour is unclear, match Ransack (predicate names, lenient-by-default
handling, allowlist semantics).

## Commands

```sh
cargo test                                   # unit, SQL-string and in-memory SQLite tests
cargo test --test edge                       # one integration binary (edge, search, params, value_predicate, config)
cargo test --test edge typed_casting         # one test by name filter
cargo test --doc
cargo run --example sqlite_search       # runnable example (also compiled by `--all-targets`)
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo build --no-default-features            # without the `axum` feature
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy, tests on stable **and** the MSRV
(`rust-version = "1.94"`, required by sea-orm 2.0), the no-default-features build and
docs. All must pass before a PR.

## Architecture

Pipeline: query string -> JSON (`params.rs`) -> parsed tree (`search/parse.rs`, checked
against the model's `Schema`) -> sea-query expressions (`search/sql.rs`) -> `Select<E>`.

- `params.rs`: Rails bracket syntax (`q[g][0][m]=or`, `q[s][]=a`) <-> `serde_json::Value`.
- `schema.rs`: `Schema` builder = the allowlist. **Default-deny**: nothing is searchable
  until `attributes`, `sortable`, `associations` etc. allow it. Also holds aliases,
  ransackers (custom SQL expressions), scopes, and `auth_object`-specific rules (`Allow`/`Rule`).
- `predicate.rs`: `Predicate` (`Op` + options) and `PredicateRegistry`. `detect` resolves
  the longest registered suffix of a key (`title_cont`), bounded by the longest predicate name.
- `value.rs`: `ValueKind` from the SeaORM column type, and casting raw strings to typed values.
- `config.rs`: process-wide `Config` (`configure`, `config`), the equivalent of `Ransack.configure`.
  Per-search overrides come from `SearchOptions`.
- `search/`: `mod.rs` (`Ransackable` trait), `options.rs`, `tree.rs` (parsed tree: `Grouping`
  -> `Cond` -> `Attr`/`Hop`), `query.rs` (`Search<E>`, `SortLink`), `parse.rs`, `sql.rs`.
  Internal items are `pub(super)`; the public surface is re-exported from `lib.rs`.
- `axum_ext.rs` (feature `axum`, default): the `RansackQuery` extractor.

Behaviours that span several files:

- Association paths (`user_company_name_cont`) become LEFT JOINs aliased `rs_<path>`; each
  association is checked against **its own** allowlist.
- Negative predicates (`not_cont`, `not_eq`, ...) through a has_many do not join: they emit
  `parent.id NOT IN (SELECT fk ...)`, like Ransack.
- Lenient mode (default) drops unknown/unauthorized terms; strict mode
  (`ignore_unknown_conditions(false)`, Ransack's `ransack!`) returns `RansackError`.
  `Ransackable::ransack` swallows errors and returns an empty search.
- `LIKE` wildcards in values are escaped with an explicit `ESCAPE '\'` so SQLite, PostgreSQL
  and MySQL behave the same.
- Keys come from the query string: parsing is bounded (`MAX_KEY_DEPTH` = 200 `_` segments).
  Keep new parsing code linear-time; security-sensitive changes need a test with the hostile input.

## Conventions

- `#![deny(missing_docs)]` is on: every public item needs a rustdoc comment.
- Tests: SQL assertions in `tests/edge.rs` and `tests/search.rs` using the shared entities in
  `tests/common/mod.rs`; add a SQLite run for anything that changes results. Anything that
  calls the global `configure` goes in `tests/config.rs` (its own binary, because it mutates
  global state).
- Keep the public API small; no new dependency without a reason.
- User-visible changes get an entry under `## [Unreleased]` in `CHANGELOG.md`; move it under the
  new version heading when releasing.
- Behaviour or feature-map changes must be reflected in all three READMEs
  (`README.md`, `README.vi.md`, `README.ja.md`).
- Commit subjects: short imperative with a type prefix (`fix:`, `feat:`, `docs:`, `refactor:`, `chore:`).

## CI and release gotchas

- The GitHub repo only allows GitHub-owned and verified actions. Third-party actions
  (`dtolnay/rust-toolchain`, `Swatinem/rust-cache`, `rustsec/audit-check`) fail with
  `startup_failure`. Workflows use `actions/*` plus `rustup` and `cargo install` instead.
- Release: bump `version` in `Cargo.toml`, merge to `master`, push an annotated tag
  `vX.Y.Z`. The `Release` workflow checks the tag equals the `Cargo.toml` version, runs tests
  and creates the GitHub release. Publishing to crates.io (`cargo publish`) is a separate,
  irreversible manual step: published versions can only be yanked.
- The demo app (`todo_app`) is a separate repository, not part of this crate.
