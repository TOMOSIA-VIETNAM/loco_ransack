# Contributing to loco_ransack

Thanks for helping. Bug reports, tests and pull requests are welcome.

## Reporting bugs

Open an issue with: the entity/schema declaration, the query string or JSON
params, the SQL you expected and the one you got (`search.to_sql(DbBackend::..)`).
A failing test is the best bug report. For vulnerabilities see
[SECURITY.md](SECURITY.md); do not file them publicly.

## Development

```sh
git clone https://github.com/TOMOSIA-VIETNAM/loco_ransack
cd loco_ransack
cargo test            # unit + SQL-string + in-memory SQLite tests
cargo fmt --all
cargo clippy --all-targets -- -D warnings
```

Before a PR, all three must pass (CI runs them on stable and on the MSRV in
`Cargo.toml`).

## Guidelines

* Behaviour follows [Ransack](https://github.com/activerecord-hackery/ransack):
  when unsure, match its predicate names, lenient-by-default handling and
  allowlist semantics, and say so in the PR.
* Add tests with the change: SQL assertions in `tests/edge.rs` / `tests/search.rs`
  (shared entities in `tests/common/`), a SQLite run for anything that changes
  results. Tests touching the global `configure` go in `tests/config.rs`.
* Security-sensitive changes (parsing, authorization, escaping) need a test
  showing the hostile input is rejected or neutralised.
* Keep the public surface small; no new dependency without a reason in the PR.
* Update the three READMEs (`README.md`, `README.vi.md`, `README.ja.md`) when
  behaviour or the feature map changes.
* Commit messages: short imperative subject (`fix: ...`, `feat: ...`).

## Releasing (maintainers)

1. Bump `version` in `Cargo.toml` and move the `[Unreleased]` entries in `CHANGELOG.md`
   under the new version heading (with the date) in the PR.
2. Merge, then tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.
3. The `Release` workflow checks the tag matches `Cargo.toml`, runs the tests
   and creates the GitHub release. Publish with `cargo publish` if desired.

## License

By contributing you agree your work is licensed under the [MIT License](LICENSE).
