//! Model-side declaration: which attributes / associations / scopes a search
//! may touch (Ransack's `ransackable_*` class methods) plus ransackers and
//! aliases.
//!
//! Like Ransack 4, nothing is searchable until allowlisted.

use crate::predicate::FormatterFn;
use crate::value::ValueKind;
use sea_orm::sea_query::{Alias, DynIden, Expr, IntoIden, SimpleExpr};
use sea_orm::{ColumnTrait, EntityTrait, IdenStatic, Iterable, RelationDef, Select, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// What an allowlist lets through.
#[derive(Debug, Clone, Default)]
pub enum Rule {
    #[default]
    /// Nothing is allowed (the default).
    None,
    /// Everything is allowed.
    All,
    /// Only the listed names are allowed.
    Only(Vec<String>),
    /// Everything except the listed names is allowed.
    Except(Vec<String>),
}

impl Rule {
    fn allows(&self, name: &str) -> bool {
        match self {
            Rule::None => false,
            Rule::All => true,
            Rule::Only(v) => v.iter().any(|n| n == name),
            Rule::Except(v) => !v.iter().any(|n| n == name),
        }
    }
}

fn strings<I, S>(it: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    it.into_iter().map(Into::into).collect()
}

/// An allowlist with optional per-`auth_object` overrides
/// (`ransackable_attributes(auth_object)`).
#[derive(Debug, Clone, Default)]
pub struct Allow {
    default: Rule,
    by_auth: HashMap<String, Rule>,
}

impl Allow {
    /// Whether `name` is allowed for `auth` (the `auth_object`), falling back to the default rule.
    pub fn allows(&self, auth: Option<&str>, name: &str) -> bool {
        auth.and_then(|a| self.by_auth.get(a))
            .unwrap_or(&self.default)
            .allows(name)
    }
}

/// A database column (or ransacker expression) addressable from a search.
#[derive(Clone)]
pub struct AttrDef {
    /// Name used in search keys.
    pub name: String,
    /// Value type the raw strings are cast to.
    pub kind: ValueKind,
    expr: AttrExpr,
    pub(crate) formatter: Option<FormatterFn>,
}

#[derive(Clone)]
enum AttrExpr {
    Column(DynIden),
    Ransacker(Arc<dyn Fn(&DynIden) -> SimpleExpr + Send + Sync>),
}

impl AttrDef {
    /// SQL expression of the attribute, qualified by table alias.
    pub fn expr(&self, table_alias: &DynIden) -> SimpleExpr {
        match &self.expr {
            AttrExpr::Column(col) => Expr::col((table_alias.clone(), col.clone())),
            AttrExpr::Ransacker(f) => f(table_alias),
        }
    }
}

/// Custom searchable expression (Ransack's `ransacker`).
///
/// ```ignore
/// Ransacker::new(ValueKind::String, |t| Expr::cust_with_exprs("$1 || ' ' || $2", [col(t,"first"), col(t,"last")]))
/// ```
pub struct Ransacker {
    kind: ValueKind,
    build: Arc<dyn Fn(&DynIden) -> SimpleExpr + Send + Sync>,
    formatter: Option<FormatterFn>,
}

impl Ransacker {
    /// `build` receives the table alias the attribute is evaluated against.
    pub fn new(
        kind: ValueKind,
        build: impl Fn(&DynIden) -> SimpleExpr + Send + Sync + 'static,
    ) -> Self {
        Self {
            kind,
            build: Arc::new(build),
            formatter: None,
        }
    }

    /// Transform each typed value before it is compared.
    pub fn formatter(mut self, f: impl Fn(Value) -> Value + Send + Sync + 'static) -> Self {
        self.formatter = Some(Arc::new(f));
        self
    }
}

/// An association (relation) a search may traverse: `user_name_cont`,
/// `todos_title_eq`.
#[derive(Clone)]
pub struct Association {
    /// Name used as the key prefix (`todos_title_cont`).
    pub name: String,
    /// SeaORM relation to follow; has_many relations use `NOT IN (subquery)` for negative predicates.
    pub rel: RelationDef,
    pub(crate) target: fn() -> Schema,
}

impl Association {
    /// `rel` is the SeaORM relation, e.g. `todos::Relation::Category.def()`.
    pub fn new<T: crate::Ransackable>(name: impl Into<String>, rel: RelationDef) -> Self {
        Self {
            name: name.into(),
            rel,
            target: T::ransack_schema,
        }
    }

    /// Joined through a has_many relation.
    pub fn is_collection(&self) -> bool {
        matches!(self.rel.rel_type, sea_orm::RelationType::HasMany)
    }
}

#[derive(Clone)]
/// What a search may touch on one entity: attributes, sortable attributes,
/// associations, aliases, ransackers, scopes and custom predicates.
///
/// Built from [`Ransackable::ransack_schema`](crate::Ransackable::ransack_schema) with the
/// builder methods below; nothing is searchable until it is allowed.
pub struct Schema {
    pub(crate) table: DynIden,
    attrs: HashMap<String, AttrDef>,
    attributes: Allow,
    sortable: Option<Allow>,
    associations: HashMap<String, Association>,
    association_allow: Allow,
    aliases: Vec<(String, String)>,
}

impl Schema {
    /// Reflect every column of `E`. Nothing is allowed yet.
    pub fn of<E: EntityTrait>() -> Self {
        let mut attrs = HashMap::new();
        for col in <E::Column as Iterable>::iter() {
            let name = col.as_str().to_string();
            let kind = ValueKind::from_column_type(col.def().get_column_type());
            attrs.insert(
                name.clone(),
                AttrDef {
                    name,
                    kind,
                    expr: AttrExpr::Column(Alias::new(col.as_str()).into_iden()),
                    formatter: None,
                },
            );
        }
        Self {
            table: Alias::new(E::default().table_name()).into_iden(),
            attrs,
            attributes: Allow::default(),
            sortable: None,
            associations: HashMap::new(),
            association_allow: Allow::default(),
            aliases: Vec::new(),
        }
    }

    /// `ransackable_attributes`: columns / ransackers searchable by everyone.
    pub fn attributes<I: IntoIterator<Item = S>, S: Into<String>>(mut self, names: I) -> Self {
        self.attributes.default = Rule::Only(strings(names));
        self
    }

    /// Everything searchable. Think twice: this includes `password`, tokens...
    pub fn all_attributes(mut self) -> Self {
        self.attributes.default = Rule::All;
        self
    }

    /// Everything searchable except the given names.
    pub fn attributes_except<I: IntoIterator<Item = S>, S: Into<String>>(
        mut self,
        names: I,
    ) -> Self {
        self.attributes.default = Rule::Except(strings(names));
        self
    }

    /// Attributes for a given `auth_object` (e.g. `"admin"`).
    pub fn attributes_for<I: IntoIterator<Item = S>, S: Into<String>>(
        mut self,
        auth: &str,
        names: I,
    ) -> Self {
        self.attributes
            .by_auth
            .insert(auth.into(), Rule::Only(strings(names)));
        self
    }

    /// `ransortable_attributes` (defaults to the searchable attributes).
    pub fn sortable<I: IntoIterator<Item = S>, S: Into<String>>(mut self, names: I) -> Self {
        self.sortable.get_or_insert_with(Allow::default).default = Rule::Only(strings(names));
        self
    }

    /// Sortable attributes for a given `auth_object`.
    pub fn sortable_for<I: IntoIterator<Item = S>, S: Into<String>>(
        mut self,
        auth: &str,
        names: I,
    ) -> Self {
        self.sortable
            .get_or_insert_with(Allow::default)
            .by_auth
            .insert(auth.into(), Rule::Only(strings(names)));
        self
    }

    /// `ransackable_associations`: registers the associations *and* allows them.
    pub fn associations<I: IntoIterator<Item = Association>>(mut self, assocs: I) -> Self {
        let mut allowed = match std::mem::take(&mut self.association_allow.default) {
            Rule::Only(v) => v,
            _ => Vec::new(),
        };
        for a in assocs {
            allowed.push(a.name.clone());
            self.associations.insert(a.name.clone(), a);
        }
        self.association_allow.default = Rule::Only(allowed);
        self
    }

    /// Restrict associations per `auth_object`.
    pub fn associations_for<I: IntoIterator<Item = S>, S: Into<String>>(
        mut self,
        auth: &str,
        names: I,
    ) -> Self {
        self.association_allow
            .by_auth
            .insert(auth.into(), Rule::Only(strings(names)));
        self
    }

    /// Define a custom searchable expression. Add `name` to `attributes(..)` to allow it.
    pub fn ransacker(mut self, name: impl Into<String>, r: Ransacker) -> Self {
        let name = name.into();
        self.attrs.insert(
            name.clone(),
            AttrDef {
                name,
                kind: r.kind,
                expr: AttrExpr::Ransacker(r.build),
                formatter: r.formatter,
            },
        );
        self
    }

    /// `alias :author_name, :user_name`: use `from` in keys instead of `to`.
    pub fn alias(mut self, from: impl Into<String>, to: impl Into<String>) -> Self {
        self.aliases.push((from.into(), to.into()));
        self
    }

    // ---- lookups used by the search builder ----

    pub(crate) fn attr(&self, name: &str) -> Option<&AttrDef> {
        self.attrs.get(name)
    }

    pub(crate) fn attr_allowed(&self, auth: Option<&str>, name: &str) -> bool {
        self.attributes.allows(auth, name)
    }

    pub(crate) fn sortable_allowed(&self, auth: Option<&str>, name: &str) -> bool {
        self.sortable.as_ref().map_or_else(
            || self.attributes.allows(auth, name),
            |a| a.allows(auth, name),
        )
    }

    pub(crate) fn association(&self, auth: Option<&str>, name: &str) -> Option<&Association> {
        self.associations
            .get(name)
            .filter(|_| self.association_allow.allows(auth, name))
    }

    /// Replace a leading alias (`author_name` -> `user_name`) or a whole-key alias.
    pub(crate) fn resolve_alias<'a>(&self, s: &'a str) -> std::borrow::Cow<'a, str> {
        for (from, to) in &self.aliases {
            if s == from {
                return to.clone().into();
            }
            if let Some(rest) = s.strip_prefix(from.as_str()) {
                if rest.starts_with('_') {
                    return format!("{to}{rest}").into();
                }
            }
        }
        s.into()
    }
}

type ScopeFn<E> = Arc<dyn Fn(Select<E>, &serde_json::Value) -> Select<E> + Send + Sync>;

/// A class-level scope callable from params (`q[active]=1`), allowlisted by
/// being returned from `Ransackable::ransack_scopes`.
pub struct ScopeDef<E: EntityTrait> {
    pub(crate) name: String,
    pub(crate) flag: bool,
    pub(crate) apply: ScopeFn<E>,
}

impl<E: EntityTrait> Clone for ScopeDef<E> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            flag: self.flag,
            apply: self.apply.clone(),
        }
    }
}

impl<E: EntityTrait> ScopeDef<E> {
    /// Scope without argument: applied when the param is truthy (`1`, `true`),
    /// skipped when falsy.
    pub fn flag(
        name: impl Into<String>,
        f: impl Fn(Select<E>) -> Select<E> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            flag: true,
            apply: Arc::new(move |s, _| f(s)),
        }
    }

    /// Scope receiving the raw JSON param (string, array, ...).
    pub fn with_arg(
        name: impl Into<String>,
        f: impl Fn(Select<E>, &serde_json::Value) -> Select<E> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            flag: false,
            apply: Arc::new(f),
        }
    }
}
