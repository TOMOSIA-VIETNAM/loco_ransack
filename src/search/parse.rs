//! Parsing request params into the search tree, with allowlist checks.

use super::options::*;
use super::tree::*;
use super::MAX_KEY_DEPTH;
use crate::error::{invalid, Result};
use crate::params::{as_list, scalar_string};
use crate::predicate::{Op, Predicate};
use crate::schema::{Association, AttrDef, Schema};
use crate::value::{cast, parse_bool, ValueKind};
use serde_json::Value as Json;
use std::sync::Arc;

pub(super) fn blank(v: &Json) -> bool {
    match v {
        Json::Null => true,
        Json::String(s) => s.trim().is_empty(),
        Json::Array(a) => a.iter().all(blank),
        Json::Object(m) => m.values().all(blank),
        _ => false,
    }
}

pub(super) fn scope_flag_enabled(v: &Json) -> bool {
    match v {
        Json::Bool(b) => *b,
        other => scalar_string(other)
            .and_then(|s| parse_bool(&s))
            .unwrap_or(false),
    }
}

/// Handle one key of a grouping (top-level search or `g` entry).
/// Returns `Ok(false)` if the key is not recognised.
pub(super) fn parse_grouping_key(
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
pub(super) fn parse_advanced_condition(
    env: &Env,
    schema: &Schema,
    item: &Json,
) -> Result<Option<Cond>> {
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

pub(super) fn parse_condition_key(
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

pub(super) fn split_attrs(env: &Env, schema: &Schema, s: &str) -> Option<(Vec<Attr>, Combinator)> {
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

pub(super) fn split_with(env: &Env, schema: &Schema, s: &str, sep: &str) -> Option<Vec<Attr>> {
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
pub(super) fn resolve_attr(
    env: &Env,
    schema: &Schema,
    s: &str,
    hops: &[Hop],
    sort: bool,
) -> Option<Attr> {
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

pub(super) fn hop(a: &Association) -> Hop {
    Hop {
        name: a.name.clone(),
        rel: a.rel.clone(),
        collection: a.is_collection(),
    }
}

/// Collect + validate the values of a condition; `None` drops the condition.
pub(super) fn build_condition(
    env: &Env,
    attrs: Vec<Attr>,
    combinator: Combinator,
    predicate: Arc<Predicate>,
    value: &Json,
    key: &str,
) -> Result<Option<Cond>> {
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
    Ok(Some(Cond {
        attrs,
        combinator,
        predicate,
        values: raw,
    }))
}

pub(super) fn value_kind(p: &Predicate, attr: &AttrDef) -> ValueKind {
    if let Some(k) = p.value_type {
        k
    } else if p.is_like() && attr.formatter.is_none() {
        ValueKind::String
    } else {
        attr.kind
    }
}
