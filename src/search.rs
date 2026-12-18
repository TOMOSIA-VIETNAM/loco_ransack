//! The search object: parses params into a tree of groupings / conditions /
//! sorts, validates it against the model [`Schema`], and renders a SeaORM
//! [`Select`].

use crate::config::{config, Config};
use crate::error::{invalid, Result};
use crate::params::{as_list, scalar_string, to_query_string};
use crate::predicate::{BoolOp, Cmp, Compound, Op, Pattern, Predicate};
use crate::schema::{Association, AttrDef, Schema, ScopeDef};
use crate::value::{cast, parse_bool, ValueKind};
use sea_orm::sea_query::{
    Alias, Condition, DynIden, Expr, ExprTrait, Func, IntoIden, JoinType, LikeExpr, Order, Query,
    SimpleExpr,
};
use sea_orm::{
    DbBackend, EntityTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationDef, Select,
    Value,
};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Arc;

/// The most `_`-separated segments a key may have (Ransack GHSA-j3f8-w227-4hh8):
/// attribute resolution is superlinear in it and keys come from the query string.
const MAX_KEY_DEPTH: usize = 200;
const LIKE_ESCAPE: char = '\\';

/// Implemented by SeaORM entities to opt in to searching.
///
/// ```ignore
/// impl Ransackable for todos::Entity {
///     fn ransack_schema() -> Schema {
///         Schema::of::<Self>().attributes(["title", "done"])
///     }
/// }
/// let todos = todos::Entity::ransack(&params).result().all(&db).await?;
/// ```
pub trait Ransackable: EntityTrait + Sized {
    /// Allowlists, associations, ransackers, aliases.
    fn ransack_schema() -> Schema;

    /// Scopes callable from params (`q[overdue]=1`). Empty = none authorized.
    fn ransack_scopes() -> Vec<ScopeDef<Self>> {
        Vec::new()
    }

    /// Lenient search: unknown / unauthorized terms are dropped, never an error.
    fn ransack(params: &Json) -> Search<Self> {
        Search::new(
            params,
            SearchOptions::default().ignore_unknown_conditions(true),
        )
        .unwrap_or_else(|_| Search::empty())
    }

    /// Search with explicit options. Errors only when strict
    /// (`ignore_unknown_conditions(false)`), like Ransack's `ransack!`.
    fn ransack_with(params: &Json, options: SearchOptions) -> Result<Search<Self>> {
        Search::new(params, options)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
/// How the conditions of a group are joined.
pub enum Combinator {
    #[default]
    /// `AND` (the default).
    And,
    /// `OR`.
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Sort direction.
pub enum Dir {
    /// Ascending, `ASC`.
    Asc,
    /// Descending, `DESC`.
    Desc,
}

impl Dir {
    /// Lowercase SQL keyword, as written in `q[s]=name+desc`.
    pub fn as_str(self) -> &'static str {
        match self {
            Dir::Asc => "asc",
            Dir::Desc => "desc",
        }
    }
    fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("desc") {
            Dir::Desc
        } else {
            Dir::Asc
        }
    }
}

/// Per-search options; unset fields fall back to the global [`Config`].
#[derive(Clone, Debug, Default)]
pub struct SearchOptions {
    /// Enables the allowlists registered for this `auth_object` (e.g. `"admin"`).
    pub auth_object: Option<String>,
    /// Overrides [`Config::ignore_unknown_conditions`].
    pub ignore_unknown_conditions: Option<bool>,
    /// Overrides [`Config::strip_whitespace`].
    pub strip_whitespace: Option<bool>,
    /// Overrides [`Config::ignore_blank_values`].
    pub ignore_blank_values: Option<bool>,
    /// Combinator of the top-level grouping (default `and`).
    pub grouping: Combinator,
    /// `SELECT DISTINCT` (useful after joining has_many associations).
    pub distinct: bool,
}

impl SearchOptions {
    /// Sets the `auth_object` used to pick the allowlists.
    pub fn auth_object(mut self, auth: impl Into<String>) -> Self {
        self.auth_object = Some(auth.into());
        self
    }
    /// Drops unknown or unauthorized terms (`true`) or fails with an error (`false`).
    pub fn ignore_unknown_conditions(mut self, v: bool) -> Self {
        self.ignore_unknown_conditions = Some(v);
        self
    }
    /// Trims string values before use.
    pub fn strip_whitespace(mut self, v: bool) -> Self {
        self.strip_whitespace = Some(v);
        self
    }
    /// Skips conditions whose value is blank.
    pub fn ignore_blank_values(mut self, v: bool) -> Self {
        self.ignore_blank_values = Some(v);
        self
    }
    /// Sets how the top-level conditions are joined (default `AND`).
    pub fn grouping(mut self, c: Combinator) -> Self {
        self.grouping = c;
        self
    }
    /// Adds `SELECT DISTINCT`, useful after joining has_many associations.
    pub fn distinct(mut self, v: bool) -> Self {
        self.distinct = v;
        self
    }
}

// ---------------------------------------------------------------------------
// Parsed tree
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Hop {
    name: String,
    rel: RelationDef,
    collection: bool,
}

#[derive(Clone)]
struct Attr {
    hops: Vec<Hop>,
    def: AttrDef,
}

impl Attr {
    fn full_name(&self) -> String {
        let mut parts: Vec<&str> = self.hops.iter().map(|h| h.name.as_str()).collect();
        parts.push(&self.def.name);
        parts.join("_")
    }
}

struct Condition_ {
    attrs: Vec<Attr>,
    combinator: Combinator,
    predicate: Arc<Predicate>,
    /// Raw values that passed validation.
    values: Vec<String>,
}

struct Grouping {
    combinator: Combinator,
    conditions: Vec<Condition_>,
    groupings: Vec<Grouping>,
}

struct Sort {
    attr: Attr,
    dir: Dir,
}

struct Env {
    cfg: Arc<Config>,
    auth: Option<String>,
    strict: bool,
    strip: bool,
    ignore_blank: bool,
}

impl Env {
    fn auth(&self) -> Option<&str> {
        self.auth.as_deref()
    }
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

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
    fn empty() -> Self {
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
    /// [`Config`] make the search strict, in which case the first one is an error.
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

#[derive(Debug, Clone, PartialEq, Eq)]
/// Data for a sort header link (Ransack's `sort_link`).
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

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

fn blank(v: &Json) -> bool {
    match v {
        Json::Null => true,
        Json::String(s) => s.trim().is_empty(),
        Json::Array(a) => a.iter().all(blank),
        Json::Object(m) => m.values().all(blank),
        _ => false,
    }
}

fn scope_flag_enabled(v: &Json) -> bool {
    match v {
        Json::Bool(b) => *b,
        other => scalar_string(other)
            .and_then(|s| parse_bool(&s))
            .unwrap_or(false),
    }
}

/// Handle one key of a grouping (top-level search or `g` entry).
/// Returns `Ok(false)` if the key is not recognised.
fn parse_grouping_key(
    env: &Env,
    schema: &Schema,
    g: &mut Grouping,
    key: &str,
    value: &Json,
) -> Result<bool> {
    match key {
        "m" | "combinator" => {
            if let Some(s) = scalar_string(value) {
                g.combinator = if s.eq_ignore_ascii_case("or") {
                    Combinator::Or
                } else {
                    Combinator::And
                };
            }
            Ok(true)
        }
        "g" | "groupings" => {
            for item in as_list(value) {
                let Some(obj) = item.as_object() else {
                    if env.strict {
                        return invalid("Invalid argument supplied to groupings=");
                    }
                    continue;
                };
                let mut sub = Grouping {
                    combinator: Combinator::And,
                    conditions: Vec::new(),
                    groupings: Vec::new(),
                };
                for (k, v) in obj {
                    if !parse_grouping_key(env, schema, &mut sub, k, v)? && env.strict {
                        return invalid(format!("Invalid search term {k}"));
                    }
                }
                if !sub.conditions.is_empty() || !sub.groupings.is_empty() {
                    g.groupings.push(sub);
                }
            }
            Ok(true)
        }
        "c" | "conditions" => {
            for item in as_list(value) {
                if let Some(c) = parse_advanced_condition(env, schema, item)? {
                    g.conditions.push(c);
                }
            }
            Ok(true)
        }
        _ => match parse_condition_key(env, schema, key) {
            Some((attrs, combinator, predicate)) => {
                if let Some(c) = build_condition(env, attrs, combinator, predicate, value, key)? {
                    g.conditions.push(c);
                }
                Ok(true)
            }
            None => Ok(false),
        },
    }
}

/// Advanced-mode condition: `{a: ["title"], p: "cont", v: ["x"], m: "or"}`.
fn parse_advanced_condition(env: &Env, schema: &Schema, item: &Json) -> Result<Option<Condition_>> {
    let Some(obj) = item.as_object() else {
        return if env.strict {
            invalid("Invalid argument supplied to conditions=")
        } else {
            Ok(None)
        };
    };
    let get = |long: &str, short: &str| obj.get(short).or_else(|| obj.get(long));
    let mut attrs = Vec::new();
    let mut combinator =
        get("combinator", "m")
            .and_then(scalar_string)
            .map_or(Combinator::And, |s| {
                if s.eq_ignore_ascii_case("or") {
                    Combinator::Or
                } else {
                    Combinator::And
                }
            });
    for a in get("attributes", "a").map(as_list).unwrap_or_default() {
        let name = match a {
            Json::Object(m) => m.get("name").and_then(scalar_string),
            other => scalar_string(other),
        };
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            continue;
        };
        let name = schema.resolve_alias(&name).into_owned();
        match resolve_attr(env, schema, &name, &[], false) {
            Some(attr) => attrs.push(attr),
            None => {
                // an alias may expand to a compound (`a_or_b`)
                if let Some((list, comb)) = split_attrs(env, schema, &name) {
                    combinator = comb;
                    attrs.extend(list);
                }
            }
        }
    }
    let pred_name = get("predicate", "p")
        .and_then(scalar_string)
        .unwrap_or_default();
    let predicate = env.cfg.predicates.get(&pred_name).or_else(|| {
        env.cfg
            .default_predicate
            .as_deref()
            .filter(|_| pred_name.is_empty())
            .and_then(|n| env.cfg.predicates.get(n))
    });
    let Some(predicate) = predicate else {
        return if env.strict {
            invalid(format!("No valid predicate for {pred_name}"))
        } else {
            Ok(None)
        };
    };
    if attrs.is_empty() {
        return if env.strict {
            invalid("Condition has no valid attribute")
        } else {
            Ok(None)
        };
    }
    let values = match get("values", "v") {
        Some(v) => Json::Array(
            as_list(v)
                .into_iter()
                .map(|e| match e {
                    Json::Object(m) if m.contains_key("value") => m["value"].clone(),
                    other => other.clone(),
                })
                .collect(),
        ),
        None => Json::Null,
    };
    build_condition(env, attrs, combinator, predicate, &values, "condition")
}

fn parse_condition_key(
    env: &Env,
    schema: &Schema,
    key: &str,
) -> Option<(Vec<Attr>, Combinator, Arc<Predicate>)> {
    if key.matches('_').count() > MAX_KEY_DEPTH {
        return None;
    }
    let (predicate, attr_part) = match env.cfg.predicates.detect(key) {
        Some(found) => found,
        None => {
            let dp = env.cfg.default_predicate.as_deref()?;
            (env.cfg.predicates.get(dp)?, key.to_string())
        }
    };
    let (attrs, comb) = split_attrs(env, schema, &attr_part)?;
    Some((attrs, comb, predicate))
}

fn split_attrs(env: &Env, schema: &Schema, s: &str) -> Option<(Vec<Attr>, Combinator)> {
    let s = schema.resolve_alias(s);
    if let Some(a) = resolve_attr(env, schema, &s, &[], false) {
        return Some((vec![a], Combinator::And));
    }
    for (sep, comb) in [("_or_", Combinator::Or), ("_and_", Combinator::And)] {
        if let Some(list) = split_with(env, schema, &s, sep) {
            return Some((list, comb));
        }
    }
    None
}

fn split_with(env: &Env, schema: &Schema, s: &str, sep: &str) -> Option<Vec<Attr>> {
    for (i, _) in s.match_indices(sep) {
        let Some(left) = resolve_attr(env, schema, &schema.resolve_alias(&s[..i]), &[], false)
        else {
            continue;
        };
        let rest = &s[i + sep.len()..];
        if let Some(r) = resolve_attr(env, schema, &schema.resolve_alias(rest), &[], false) {
            return Some(vec![left, r]);
        }
        if let Some(mut more) = split_with(env, schema, rest, sep) {
            more.insert(0, left);
            return Some(more);
        }
    }
    None
}

/// Resolve `user_company_name` against the schema: a (sortable) attribute,
/// or an authorized association followed by an attribute of its target.
fn resolve_attr(env: &Env, schema: &Schema, s: &str, hops: &[Hop], sort: bool) -> Option<Attr> {
    if s.is_empty() {
        return None;
    }
    let auth = env.auth();
    if let Some(def) = schema.attr(s) {
        let ok = if sort {
            schema.sortable_allowed(auth, s)
        } else {
            schema.attr_allowed(auth, s)
        };
        if ok {
            return Some(Attr {
                hops: hops.to_vec(),
                def: def.clone(),
            });
        }
    }
    for (i, _) in s.match_indices('_') {
        let (prefix, rest) = (&s[..i], &s[i + 1..]);
        if let Some(assoc) = schema.association(auth, prefix) {
            let target = (assoc.target)();
            let mut next = hops.to_vec();
            next.push(hop(assoc));
            if let Some(found) = resolve_attr(env, &target, rest, &next, sort) {
                return Some(found);
            }
        }
    }
    None
}

fn hop(a: &Association) -> Hop {
    Hop {
        name: a.name.clone(),
        rel: a.rel.clone(),
        collection: a.is_collection(),
    }
}

/// Collect + validate the values of a condition; `None` drops the condition.
fn build_condition(
    env: &Env,
    attrs: Vec<Attr>,
    combinator: Combinator,
    predicate: Arc<Predicate>,
    value: &Json,
    key: &str,
) -> Result<Option<Condition_>> {
    // `{"0": ..}` index hashes are the only legal object shape; `title_eq[a]=1`
    // is malformed.
    if let Json::Object(m) = value {
        if !m.keys().all(|k| k.parse::<u64>().is_ok()) {
            return if env.strict {
                invalid(format!("Invalid value for {key}"))
            } else {
                Ok(None)
            };
        }
    }
    let mut raw = Vec::new();
    for v in as_list(value) {
        match v {
            Json::Array(_) => {
                for inner in as_list(v) {
                    match scalar_string(inner) {
                        Some(s) => raw.push(s),
                        None if env.strict => return invalid(format!("Invalid value for {key}")),
                        None => {}
                    }
                }
            }
            other => match scalar_string(other) {
                Some(s) => raw.push(s),
                None if env.strict => return invalid(format!("Invalid value for {key}")),
                None => return Ok(None),
            },
        }
    }
    if env.strip {
        for s in &mut raw {
            *s = s.trim().to_string();
        }
    }

    // arity: predicates that take one value reject several
    if raw.len() > 1 && !predicate.wants_array() {
        return if env.strict {
            invalid(format!(
                "Predicate {} takes a single value, {} given for {key}",
                predicate.name,
                raw.len()
            ))
        } else {
            Ok(None)
        };
    }

    if env.ignore_blank {
        raw.retain(|s| !s.is_empty());
    }
    if let Some(validator) = &predicate.validator {
        raw.retain(|s| validator(s));
    }
    let kind = value_kind(&predicate, &attrs[0].def);
    raw.retain(|s| cast(kind, s).is_some() || predicate.is_like());

    let explicit_empty = raw.is_empty()
        && matches!(predicate.op, Op::In { .. })
        && !env.ignore_blank
        && value.is_array();
    if raw.is_empty() && !explicit_empty {
        return Ok(None);
    }
    Ok(Some(Condition_ {
        attrs,
        combinator,
        predicate,
        values: raw,
    }))
}

fn value_kind(p: &Predicate, attr: &AttrDef) -> ValueKind {
    if let Some(k) = p.value_type {
        k
    } else if p.is_like() && attr.formatter.is_none() {
        ValueKind::String
    } else {
        attr.kind
    }
}

// ---------------------------------------------------------------------------
// SQL generation
// ---------------------------------------------------------------------------

struct JoinSpec {
    alias: DynIden,
    parent: DynIden,
    rel: RelationDef,
}

struct BuildCtx {
    root: DynIden,
    joins: Vec<JoinSpec>,
    index: HashMap<String, DynIden>,
    sub_counter: usize,
}

impl BuildCtx {
    fn new(root: DynIden) -> Self {
        Self {
            root,
            joins: Vec::new(),
            index: HashMap::new(),
            sub_counter: 0,
        }
    }

    /// Alias of the table reached through `hops`, registering the LEFT JOINs.
    fn alias_for(&mut self, hops: &[Hop]) -> DynIden {
        let mut parent = self.root.clone();
        let mut key = String::new();
        for h in hops {
            if !key.is_empty() {
                key.push_str("__");
            }
            key.push_str(&h.name);
            parent = match self.index.get(&key) {
                Some(a) => a.clone(),
                None => {
                    let alias = Alias::new(format!("rs_{key}")).into_iden();
                    self.joins.push(JoinSpec {
                        alias: alias.clone(),
                        parent: parent.clone(),
                        rel: h.rel.clone(),
                    });
                    self.index.insert(key.clone(), alias.clone());
                    alias
                }
            };
        }
        parent
    }
}

impl Grouping {
    fn build(&self, ctx: &mut BuildCtx) -> Option<Condition> {
        let mut cond = match self.combinator {
            Combinator::And => Condition::all(),
            Combinator::Or => Condition::any(),
        };
        let mut empty = true;
        for c in &self.conditions {
            if let Some(expr) = c.build(ctx) {
                cond = cond.add(expr);
                empty = false;
            }
        }
        for g in &self.groupings {
            if let Some(sub) = g.build(ctx) {
                cond = cond.add(sub);
                empty = false;
            }
        }
        (!empty).then_some(cond)
    }
}

impl Condition_ {
    fn build(&self, ctx: &mut BuildCtx) -> Option<Condition> {
        let mut out = match self.combinator {
            Combinator::And => Condition::all(),
            Combinator::Or => Condition::any(),
        };
        let mut empty = true;
        for attr in &self.attrs {
            if let Some(expr) = self.build_attr(ctx, attr) {
                out = out.add(expr);
                empty = false;
            }
        }
        (!empty).then_some(out)
    }

    fn build_attr(&self, ctx: &mut BuildCtx, attr: &Attr) -> Option<Condition> {
        let p = &self.predicate;
        // Negative predicate across a has_many: "no related row matches", i.e.
        // `outer.key NOT IN (SELECT fk FROM child WHERE <inverse>)`; a plain
        // LEFT JOIN + `<>` would match every parent that has *any* other row.
        if p.negative() && attr.hops.len() == 1 && attr.hops[0].collection {
            if let Some(c) = self.build_negated_subquery(ctx, attr) {
                return Some(c);
            }
        }
        let alias = ctx.alias_for(&attr.hops);
        self.predicate_condition(attr.def.expr(&alias), attr)
    }

    fn build_negated_subquery(&self, ctx: &mut BuildCtx, attr: &Attr) -> Option<Condition> {
        let hop = &attr.hops[0];
        let (Some(outer), Some(inner)) = (single(&hop.rel.from_col), single(&hop.rel.to_col))
        else {
            return None;
        };
        ctx.sub_counter += 1;
        let sub: DynIden = Alias::new(format!("rs_sub{}", ctx.sub_counter)).into_iden();
        let inner_expr = attr.def.expr(&sub);
        let cond = self.predicate_condition(inner_expr, attr)?;

        let p = &self.predicate;
        let (in_mode, filter): (bool, Condition) = match &p.op {
            // `not_null: true` -> parents having a non-null child
            Op::Bool(BoolOp::NotNull)
                if self.values.first().and_then(|v| parse_bool(v)) == Some(true) =>
            {
                (true, cond)
            }
            // not_cont & co: parents with no child matching the positive pattern
            Op::Like { negate: true, .. } if p.compound.is_none() => {
                let mut pos = (**p).clone();
                if let Op::Like { pattern, .. } = pos.op {
                    pos.op = Op::Like {
                        negate: false,
                        pattern,
                    };
                }
                let tmp = Condition_ {
                    attrs: Vec::new(),
                    combinator: self.combinator,
                    predicate: Arc::new(pos),
                    values: self.values.clone(),
                };
                (false, tmp.predicate_condition(attr.def.expr(&sub), attr)?)
            }
            _ => (false, Condition::all().add(cond.not())),
        };

        let mut select = Query::select();
        select
            .column((sub.clone(), inner))
            .from_as(hop.rel.to_tbl.clone(), sub.clone())
            .cond_where(filter);
        let outer_col = Expr::col((ctx.root.clone(), outer));
        let expr = if in_mode {
            outer_col.in_subquery(select)
        } else {
            outer_col.not_in_subquery(select)
        };
        Some(Condition::all().add(expr))
    }

    /// The predicate applied to one column expression.
    fn predicate_condition(&self, col: SimpleExpr, attr: &Attr) -> Option<Condition> {
        let p = &self.predicate;
        let kind = value_kind(p, &attr.def);
        let typed = |raw: &[String]| -> Vec<Value> {
            raw.iter()
                .filter_map(|s| cast(kind, s))
                .map(|v| match &attr.def.formatter {
                    Some(f) => f(v),
                    None => v,
                })
                .map(|v| match &p.formatter {
                    Some(f) => f(v),
                    None => v,
                })
                .collect()
        };
        let combine = |exprs: Vec<SimpleExpr>| -> Option<Condition> {
            if exprs.is_empty() {
                return None;
            }
            let mut c = match p.compound {
                Some(Compound::Any) => Condition::any(),
                _ => Condition::all(),
            };
            for e in exprs {
                c = c.add(e);
            }
            Some(c)
        };
        let single_or_all = |vals: Vec<Value>| -> Vec<Value> {
            if p.compound.is_some() {
                vals
            } else {
                vals.into_iter().take(1).collect()
            }
        };

        match &p.op {
            Op::Cmp(cmp) => combine(
                single_or_all(typed(&self.values))
                    .into_iter()
                    .map(|v| cmp_expr(*cmp, col.clone(), v))
                    .collect(),
            ),
            Op::Length(cmp) => {
                let len: SimpleExpr = Func::char_length(col).into();
                combine(
                    single_or_all(typed(&self.values))
                        .into_iter()
                        .map(|v| cmp_expr(*cmp, len.clone(), v))
                        .collect(),
                )
            }
            Op::Like { negate, pattern } => {
                let target = if p.case_insensitive {
                    Func::lower(col).into()
                } else {
                    col
                };
                let values: Vec<&String> = if p.compound.is_some() {
                    self.values.iter().collect()
                } else {
                    self.values.iter().take(1).collect()
                };
                combine(
                    values
                        .into_iter()
                        .map(|raw| {
                            let raw = if p.case_insensitive {
                                raw.to_lowercase()
                            } else {
                                raw.clone()
                            };
                            let like =
                                LikeExpr::new(like_pattern(*pattern, &raw)).escape(LIKE_ESCAPE);
                            if *negate {
                                target.clone().not_like(like)
                            } else {
                                target.clone().like(like)
                            }
                        })
                        .collect(),
                )
            }
            Op::In { negate } => {
                let vals = typed(&self.values);
                if vals.is_empty() {
                    // explicit empty list: `IN ()` matches nothing, `NOT IN ()` everything
                    return Some(
                        Condition::all().add(Expr::val(if *negate { 1 } else { 0 }).eq(1)),
                    );
                }
                let e = if *negate {
                    col.is_not_in(vals)
                } else {
                    col.is_in(vals)
                };
                Some(Condition::all().add(e))
            }
            Op::Bool(b) => {
                let v = self.values.first().and_then(|v| parse_bool(v))?;
                let e = match b {
                    BoolOp::True => bool_cmp(col, v, true),
                    BoolOp::NotTrue => bool_cmp(col, !v, true),
                    BoolOp::False => bool_cmp(col, v, false),
                    BoolOp::NotFalse => bool_cmp(col, !v, false),
                    BoolOp::Present => present(col, v),
                    BoolOp::Blank => present(col, !v),
                    BoolOp::Null => {
                        if v {
                            col.is_null()
                        } else {
                            col.is_not_null()
                        }
                    }
                    BoolOp::NotNull => {
                        if v {
                            col.is_not_null()
                        } else {
                            col.is_null()
                        }
                    }
                };
                Some(Condition::all().add(e))
            }
            Op::Node(f) => Some(Condition::all().add(f(col, typed(&self.values)))),
        }
    }
}

fn single(id: &sea_orm::Identity) -> Option<DynIden> {
    if id.arity() == 1 {
        id.iter().next().cloned()
    } else {
        None
    }
}

fn cmp_expr(cmp: Cmp, col: SimpleExpr, v: Value) -> SimpleExpr {
    match cmp {
        Cmp::Eq => col.eq(v),
        Cmp::NotEq => col.ne(v),
        Cmp::Lt => col.lt(v),
        Cmp::Lteq => col.lte(v),
        Cmp::Gt => col.gt(v),
        Cmp::Gteq => col.gte(v),
    }
}

/// `true`: col = b / `not_true`: col <> b  (`want` picks equal vs not-equal).
fn bool_cmp(col: SimpleExpr, equal: bool, b: bool) -> SimpleExpr {
    if equal {
        col.eq(b)
    } else {
        col.ne(b)
    }
}

/// present: IS NOT NULL AND <> ''   /  blank: IS NULL OR = ''
fn present(col: SimpleExpr, want_present: bool) -> SimpleExpr {
    if want_present {
        col.clone().is_not_null().and(col.ne(""))
    } else {
        col.clone().is_null().or(col.eq(""))
    }
}

fn escape_wildcards(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push(LIKE_ESCAPE);
        }
        out.push(ch);
    }
    out
}

fn like_pattern(pattern: Pattern, raw: &str) -> String {
    match pattern {
        Pattern::Raw => raw.to_string(),
        Pattern::Contains => format!("%{}%", escape_wildcards(raw)),
        Pattern::Start => format!("{}%", escape_wildcards(raw)),
        Pattern::End => format!("%{}", escape_wildcards(raw)),
    }
}
