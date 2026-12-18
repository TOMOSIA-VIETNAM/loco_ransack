//! [`Search`]: the public entry point tying parsing and SQL rendering together.

use super::options::*;
use super::parse::*;
use super::sql::*;
use super::tree::*;
use super::Ransackable;
use crate::config::config;
use crate::error::{invalid, Result};
use crate::params::{as_list, scalar_string, to_query_string};
use crate::schema::{Schema, ScopeDef};
use sea_orm::sea_query::{
    Alias, Condition, DynIden, Expr, ExprTrait, IntoIden, JoinType, Order, SimpleExpr,
};
use sea_orm::{DbBackend, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select};
use serde_json::Value as Json;

/// A parsed and validated search for entity `E`.
///
/// Create it with [`Search::new`], then turn it into a SeaORM query with
/// [`result`](Self::result), or inspect it with [`to_sql`](Self::to_sql).
pub struct Search<E: Ransackable> {
    base: Grouping,
    sorts: Vec<Sort>,
    scopes: Vec<(ScopeDef<E>, Json)>,
    params: Json,
    search_key: String,
    root: DynIden,
    distinct: bool,
}

impl<E: Ransackable> Search<E> {
    pub(super) fn empty() -> Self {
        Self {
            base: Grouping {
                combinator: Combinator::And,
                conditions: Vec::new(),
                groupings: Vec::new(),
            },
            sorts: Vec::new(),
            scopes: Vec::new(),
            params: Json::Null,
            search_key: config().search_key.clone(),
            root: Alias::new(E::default().table_name()).into_iden(),
            distinct: false,
        }
    }

    /// Parses `params` (the JSON form of `q[...]`) against `E`'s schema.
    ///
    /// Unknown or unauthorized terms are dropped unless `options` or the global
    /// [`Config`](crate::Config) make the search strict, in which case the first one is an error.
    pub fn new(params: &Json, options: SearchOptions) -> Result<Self> {
        let cfg = config();
        let env = Env {
            strict: !options
                .ignore_unknown_conditions
                .unwrap_or(cfg.ignore_unknown_conditions),
            strip: options.strip_whitespace.unwrap_or(cfg.strip_whitespace),
            ignore_blank: options
                .ignore_blank_values
                .unwrap_or(cfg.ignore_blank_values),
            auth: options.auth_object.clone(),
            cfg,
        };
        let schema = E::ransack_schema();
        let mut search = Self::empty();
        search.root = schema.table.clone();
        search.search_key = env.cfg.search_key.clone();
        search.distinct = options.distinct;
        search.base.combinator = options.grouping;

        let Some(obj) = params.as_object() else {
            return Ok(search);
        };
        search.params = params.clone();
        let scopes = E::ransack_scopes();

        for (key, value) in obj {
            if matches!(key.as_str(), "s" | "sorts") {
                search.parse_sorts(&env, &schema, value)?;
            } else if let Some(scope) = scopes.iter().find(|s| s.name == *key) {
                if blank(value) {
                    continue;
                }
                if scope.flag && !scope_flag_enabled(value) {
                    continue;
                }
                search.scopes.push((scope.clone(), value.clone()));
            } else if !parse_grouping_key(&env, &schema, &mut search.base, key, value)?
                && env.strict
            {
                return invalid(format!("Invalid search term {key}"));
            }
        }
        Ok(search)
    }

    fn parse_sorts(&mut self, env: &Env, schema: &Schema, value: &Json) -> Result<()> {
        for item in as_list(value) {
            let (name, dir) = match item {
                Json::String(s) => {
                    let mut it = s.split_whitespace();
                    let Some(name) = it.next() else { continue };
                    (name.to_string(), Dir::parse(it.next().unwrap_or("asc")))
                }
                Json::Object(m) => {
                    let name = m.get("name").and_then(scalar_string).unwrap_or_default();
                    let dir = m.get("dir").and_then(scalar_string).unwrap_or_default();
                    if name.is_empty() {
                        continue;
                    }
                    (name, Dir::parse(&dir))
                }
                _ => continue,
            };
            match resolve_attr(env, schema, &name, &[], true) {
                Some(attr) => self.sorts.push(Sort { attr, dir }),
                None if env.strict => return invalid(format!("Invalid sort term {name}")),
                None => {}
            }
        }
        Ok(())
    }

    /// Build the query: `E::find()` + joins + WHERE + ORDER BY (+ DISTINCT).
    pub fn result(&self) -> Select<E> {
        let mut ctx = BuildCtx::new(self.root.clone());
        let cond = self.base.build(&mut ctx);
        let orders: Vec<(SimpleExpr, Order)> = self
            .sorts
            .iter()
            .map(|s| {
                let alias = ctx.alias_for(&s.attr.hops);
                let dir = match s.dir {
                    Dir::Asc => Order::Asc,
                    Dir::Desc => Order::Desc,
                };
                (s.attr.def.expr(&alias), dir)
            })
            .collect();

        let mut select = E::find();
        for (scope, arg) in &self.scopes {
            select = (scope.apply)(select, arg);
        }
        for join in &ctx.joins {
            let mut on = Condition::all();
            for (f, t) in join.rel.from_col.iter().zip(join.rel.to_col.iter()) {
                on = on.add(
                    Expr::col((join.parent.clone(), f.clone()))
                        .equals((join.alias.clone(), t.clone())),
                );
            }
            if let Some(extra) = &join.rel.on_condition {
                on = on.add(extra(join.parent.clone(), join.alias.clone()));
            }
            QuerySelect::query(&mut select).join_as(
                JoinType::LeftJoin,
                join.rel.to_tbl.clone(),
                join.alias.clone(),
                on,
            );
        }
        if let Some(cond) = cond {
            select = select.filter(cond);
        }
        for (expr, order) in orders {
            select = select.order_by(expr, order);
        }
        if self.distinct {
            select = select.distinct();
        }
        select
    }

    /// Same as [`result`](Self::result) with `DISTINCT` forced.
    pub fn result_distinct(&self) -> Select<E> {
        self.result().distinct()
    }

    /// SQL rendered with bound values inlined; for logs, docs and tests.
    pub fn to_sql(&self, backend: DbBackend) -> String {
        self.result().build(backend).to_string()
    }

    /// Current sort of `attribute`, if the search is sorted by it.
    pub fn sort_dir(&self, attribute: &str) -> Option<Dir> {
        self.sorts
            .iter()
            .find(|s| s.attr.full_name() == attribute)
            .map(|s| s.dir)
    }

    /// Everything a "sort by column" link needs (Ransack's `sort_link`):
    /// toggles asc <-> desc, keeps the other conditions in the query string.
    pub fn sort_link(&self, attribute: &str) -> SortLink {
        let current = self.sort_dir(attribute);
        let next = match current {
            Some(Dir::Asc) => Dir::Desc,
            _ => Dir::Asc,
        };
        let mut params = match &self.params {
            Json::Object(m) => m.clone(),
            _ => serde_json::Map::new(),
        };
        params.remove("sorts");
        params.insert(
            "s".into(),
            Json::String(format!("{attribute} {}", next.as_str())),
        );
        SortLink {
            attribute: attribute.to_string(),
            current,
            next,
            query: to_query_string(&self.search_key, &Json::Object(params)),
        }
    }

    /// The (cleaned) input params; handy to re-fill a search form.
    pub fn params(&self) -> &Json {
        &self.params
    }

    /// Names of the conditions that survived validation, e.g. `["title_cont"]`.
    pub fn condition_keys(&self) -> Vec<String> {
        fn walk(g: &Grouping, out: &mut Vec<String>) {
            for c in &g.conditions {
                let sep = format!(
                    "_{}_",
                    if c.combinator == Combinator::Or {
                        "or"
                    } else {
                        "and"
                    }
                );
                let names: Vec<String> = c.attrs.iter().map(Attr::full_name).collect();
                out.push(format!("{}_{}", names.join(&sep), c.predicate.name));
            }
            for sub in &g.groupings {
                walk(sub, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.base, &mut out);
        out
    }
}

/// Data for a sort header link (Ransack's `sort_link`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortLink {
    /// Attribute the link sorts by.
    pub attribute: String,
    /// Direction the list is currently sorted in, if sorted by this attribute.
    pub current: Option<Dir>,
    /// Direction the link switches to.
    pub next: Dir,
    /// Query string without `?`: `q[name_cont]=a&q[s]=title+desc`.
    pub query: String,
}
