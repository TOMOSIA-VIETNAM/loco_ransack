# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (while below 1.0, minor versions may
contain breaking changes).

## [Unreleased]

### Added
- `ai_guideline.md`: instructions for AI assistants that use the crate in an app.
- `examples/sqlite_search.rs`: runnable end-to-end example (`cargo run --example sqlite_search`).
- This changelog.
- MSRV, latest release and last commit badges in the READMEs.

### Changed
- `Cargo.toml`: `documentation` now defaults to docs.rs; added `homepage` and docs.rs metadata.
- Dependencies: `tokio` 1.55.0, `actions/cache` 6.

## [0.1.3] - 2026-12-18

### Changed
- Split the 1150-line `search.rs` into the `search/` module (`options`, `tree`,
  `query`, `parse`, `sql`). No behaviour or public API change.

### Added
- `AGENTS.md` and `CLAUDE.md` guidance for coding agents (not part of the published crate).

## [0.1.2] - 2026-12-18

### Added
- rustdoc for the whole public API, enforced with `#![deny(missing_docs)]`.
- README (en/vi/ja): crates.io, docs.rs and downloads badges, and an installation
  guide for Loco apps.

## [0.1.1] - 2026-12-18

### Changed
- CI, release and security workflows use only GitHub-owned actions, because the
  repository blocks third-party actions.
- Dependency updates: `chrono` 0.4.46, `tokio` 1.54.2, `actions/checkout` 7.

## [0.1.0] - 2026-12-18

First release: Ransack for Loco / SeaORM.

### Added
- Predicates `eq`, `not_eq`, `lt`, `lteq`, `gt`, `gteq`, `in`, `not_in`, `matches`,
  `does_not_match`, `cont`, `start`, `end` (with `not_` and `i_` variants), the
  boolean/null family and `length_*`, plus `_any` / `_all` compounds.
- Multi-attribute keys (`title_or_notes_cont`), association paths with LEFT JOINs,
  `NOT IN (subquery)` for negative predicates through has_many.
- Advanced mode (`g`, `c`, `m`), sorts (`s`), allowlists with `auth_object`, aliases,
  ransackers, scopes, custom predicates, global `configure`, lenient and strict modes,
  `sort_link` data, `result_distinct` and `to_sql`.
- Rails bracket query string parsing and the `RansackQuery` axum extractor.
- Key depth limit (200 `_` segments) against denial of service.

[Unreleased]: https://github.com/TOMOSIA-VIETNAM/loco_ransack/compare/v0.1.3...HEAD
[0.1.3]: https://github.com/TOMOSIA-VIETNAM/loco_ransack/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/TOMOSIA-VIETNAM/loco_ransack/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/TOMOSIA-VIETNAM/loco_ransack/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/TOMOSIA-VIETNAM/loco_ransack/releases/tag/v0.1.0
