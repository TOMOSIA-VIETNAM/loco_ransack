//! Rendering the search tree to SeaORM / sea-query expressions.

use super::options::*;
use super::parse::*;
use super::tree::*;
use super::LIKE_ESCAPE;
use crate::predicate::{BoolOp, Cmp, Compound, Op, Pattern};
use crate::value::{cast, parse_bool};
use sea_orm::sea_query::{
    Alias, Condition, DynIden, Expr, ExprTrait, Func, IntoIden, LikeExpr, Query, SimpleExpr,
};
use sea_orm::{RelationDef, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub(super) struct JoinSpec {
    pub(super) alias: DynIden,
    pub(super) parent: DynIden,
    pub(super) rel: RelationDef,
}

pub(super) struct BuildCtx {
    pub(super) root: DynIden,
    pub(super) joins: Vec<JoinSpec>,
    pub(super) index: HashMap<String, DynIden>,
    pub(super) sub_counter: usize,
}

impl BuildCtx {
    pub(super) fn new(root: DynIden) -> Self {
        Self {
            root,
            joins: Vec::new(),
            index: HashMap::new(),
            sub_counter: 0,
        }
    }

    /// Alias of the table reached through `hops`, registering the LEFT JOINs.
    pub(super) fn alias_for(&mut self, hops: &[Hop]) -> DynIden {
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
    pub(super) fn build(&self, ctx: &mut BuildCtx) -> Option<Condition> {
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

impl Cond {
    pub(super) fn build(&self, ctx: &mut BuildCtx) -> Option<Condition> {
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

    pub(super) fn build_attr(&self, ctx: &mut BuildCtx, attr: &Attr) -> Option<Condition> {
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

    pub(super) fn build_negated_subquery(
        &self,
        ctx: &mut BuildCtx,
        attr: &Attr,
    ) -> Option<Condition> {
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
                let tmp = Cond {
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
    pub(super) fn predicate_condition(&self, col: SimpleExpr, attr: &Attr) -> Option<Condition> {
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

pub(super) fn single(id: &sea_orm::Identity) -> Option<DynIden> {
    if id.arity() == 1 {
        id.iter().next().cloned()
    } else {
        None
    }
}

pub(super) fn cmp_expr(cmp: Cmp, col: SimpleExpr, v: Value) -> SimpleExpr {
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
pub(super) fn bool_cmp(col: SimpleExpr, equal: bool, b: bool) -> SimpleExpr {
    if equal {
        col.eq(b)
    } else {
        col.ne(b)
    }
}

/// present: IS NOT NULL AND <> ''   /  blank: IS NULL OR = ''
pub(super) fn present(col: SimpleExpr, want_present: bool) -> SimpleExpr {
    if want_present {
        col.clone().is_not_null().and(col.ne(""))
    } else {
        col.clone().is_null().or(col.eq(""))
    }
}

pub(super) fn escape_wildcards(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push(LIKE_ESCAPE);
        }
        out.push(ch);
    }
    out
}

pub(super) fn like_pattern(pattern: Pattern, raw: &str) -> String {
    match pattern {
        Pattern::Raw => raw.to_string(),
        Pattern::Contains => format!("%{}%", escape_wildcards(raw)),
        Pattern::Start => format!("{}%", escape_wildcards(raw)),
        Pattern::End => format!("%{}", escape_wildcards(raw)),
    }
}
