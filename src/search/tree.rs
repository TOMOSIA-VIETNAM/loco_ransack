//! The parsed search tree: groupings, conditions, sorts and the parse
//! environment. Built by `parse`, rendered to SQL by `sql`.

use super::options::*;
use crate::config::Config;
use crate::predicate::Predicate;
use crate::schema::AttrDef;
use sea_orm::RelationDef;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Hop {
    pub(super) name: String,
    pub(super) rel: RelationDef,
    pub(super) collection: bool,
}

#[derive(Clone)]
pub(super) struct Attr {
    pub(super) hops: Vec<Hop>,
    pub(super) def: AttrDef,
}

impl Attr {
    pub(super) fn full_name(&self) -> String {
        let mut parts: Vec<&str> = self.hops.iter().map(|h| h.name.as_str()).collect();
        parts.push(&self.def.name);
        parts.join("_")
    }
}

pub(super) struct Cond {
    pub(super) attrs: Vec<Attr>,
    pub(super) combinator: Combinator,
    pub(super) predicate: Arc<Predicate>,
    /// Raw values that passed validation.
    pub(super) values: Vec<String>,
}

pub(super) struct Grouping {
    pub(super) combinator: Combinator,
    pub(super) conditions: Vec<Cond>,
    pub(super) groupings: Vec<Grouping>,
}

pub(super) struct Sort {
    pub(super) attr: Attr,
    pub(super) dir: Dir,
}

pub(super) struct Env {
    pub(super) cfg: Arc<Config>,
    pub(super) auth: Option<String>,
    pub(super) strict: bool,
    pub(super) strip: bool,
    pub(super) ignore_blank: bool,
}

impl Env {
    pub(super) fn auth(&self) -> Option<&str> {
        self.auth.as_deref()
    }
}
