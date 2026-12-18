# Security Policy

## Supported versions

Security fixes are released for the latest `major.minor` line of `loco_ransack`.

## Reporting a vulnerability

Do **not** open a public issue. Report privately through GitHub
[private vulnerability reporting](https://github.com/TOMOSIA-VIETNAM/loco_ransack/security/advisories/new).

Please include: affected version, a minimal entity + query string that
reproduces the problem, and the impact you expect (data exposure, SQL
injection, denial of service, ...). We aim to acknowledge a report within 5
working days and to agree a disclosure date with you before publishing a fix.

## Security model

Search params come straight from the query string, so `loco_ransack` treats
them as hostile:

* **Allowlist first.** No attribute, association, sort or scope is reachable
  until the model declares it (`Schema::attributes`, `associations`, `sortable`,
  `ransack_scopes`). Never use `all_attributes()` on models holding secrets
  (`password`, tokens, ...). Each association is checked against *its own* model.
* **No SQL from input.** Values are bound/typed through SeaORM; attribute and
  association names are resolved against the schema, never interpolated. LIKE
  wildcards (`%`, `_`, `\`) in values are escaped with an explicit `ESCAPE`.
* **Bounded work.** Keys with more than 200 `_` segments are rejected and
  bracket nesting in query strings is capped, to avoid CPU-exhaustion DoS
  (same class as Ransack GHSA-j3f8-w227-4hh8).
* **Ransackers and custom predicates are code you write.** Build their SQL with
  `sea_query` expressions and bind values; do not format user input into
  `Expr::cust`.
* **Authorization is yours.** `auth_object` selects allowlists, but deciding who
  is `"admin"` must come from your authenticated session, never from a request
  parameter.
* **Cost.** Searches through has_many associations join tables; apply
  pagination and consider limiting sortable columns and page size.
