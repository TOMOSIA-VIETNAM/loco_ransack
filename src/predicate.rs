//! Predicates (`eq`, `cont`, `gteq`, `in`, `null`, ...), their `_any` / `_all`
//! compounds, and the registry that resolves a key suffix to a predicate.

use crate::value::ValueKind;
use sea_orm::sea_query::SimpleExpr;
use sea_orm::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    NotEq,
    Lt,
    Lteq,
    Gt,
    Gteq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    /// Value used as the LIKE pattern as-is (`matches`).
    Raw,
    Contains,
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolOp {
    True,
    NotTrue,
    False,
    NotFalse,
    Present,
    Blank,
    Null,
    NotNull,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compound {
    Any,
    All,
}

/// Custom SQL node: `(column expression, typed values) -> expression`.
pub type NodeFn = Arc<dyn Fn(SimpleExpr, Vec<Value>) -> SimpleExpr + Send + Sync>;
pub type FormatterFn = Arc<dyn Fn(Value) -> Value + Send + Sync>;
pub type ValidatorFn = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Clone)]
pub enum Op {
    Cmp(Cmp),
    /// `LENGTH(col) <cmp> n`
    Length(Cmp),
    Like {
        negate: bool,
        pattern: Pattern,
    },
    In {
        negate: bool,
    },
    Bool(BoolOp),
    Node(NodeFn),
}

#[derive(Clone)]
pub struct Predicate {
    pub name: String,
    pub op: Op,
    pub compound: Option<Compound>,
    /// `LOWER(col) LIKE lower(pattern)` (the `i_*` family).
    pub case_insensitive: bool,
    /// Forces the value type (e.g. `Integer` for `length_*`).
    pub value_type: Option<ValueKind>,
    /// Applied to each typed value before it reaches SQL (not for LIKE: use `Pattern`).
    pub formatter: Option<FormatterFn>,
    /// Extra validity check on the raw string; a condition is dropped when no
    /// value passes.
    pub validator: Option<ValidatorFn>,
}

impl Predicate {
    pub fn new(name: impl Into<String>, op: Op) -> Self {
        Self {
            name: name.into(),
            op,
            compound: None,
            case_insensitive: false,
            value_type: None,
            formatter: None,
            validator: None,
        }
    }

    pub fn value_type(mut self, kind: ValueKind) -> Self {
        self.value_type = Some(kind);
        self
    }

    pub fn formatter(mut self, f: impl Fn(Value) -> Value + Send + Sync + 'static) -> Self {
        self.formatter = Some(Arc::new(f));
        self
    }

    pub fn validator(mut self, f: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        self.validator = Some(Arc::new(f));
        self
    }

    /// Predicates taking several values: `in`, `not_in` and the compounds.
    pub fn wants_array(&self) -> bool {
        self.compound.is_some() || matches!(self.op, Op::In { .. })
    }

    /// Ransack: `name.include?("not_")`. Drives the `NOT IN (subquery)` rewrite
    /// used for has_many associations.
    pub fn negative(&self) -> bool {
        self.name.contains("not_")
    }

    pub fn is_like(&self) -> bool {
        matches!(self.op, Op::Like { .. })
    }
}

impl std::fmt::Debug for Predicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Predicate")
            .field("name", &self.name)
            .field("compound", &self.compound)
            .finish()
    }
}

#[derive(Clone)]
pub struct PredicateRegistry {
    map: HashMap<String, Arc<Predicate>>,
    max_name_length: usize,
}

impl PredicateRegistry {
    /// Registry with every built-in Ransack predicate.
    pub fn builtin() -> Self {
        let mut reg = Self {
            map: HashMap::new(),
            max_name_length: 0,
        };
        for (name, cmp) in [
            ("eq", Cmp::Eq),
            ("not_eq", Cmp::NotEq),
            ("lt", Cmp::Lt),
            ("lteq", Cmp::Lteq),
            ("gt", Cmp::Gt),
            ("gteq", Cmp::Gteq),
        ] {
            reg.add(Predicate::new(name, Op::Cmp(cmp)), true);
        }
        reg.add(
            Predicate::new(
                "matches",
                Op::Like {
                    negate: false,
                    pattern: Pattern::Raw,
                },
            ),
            true,
        );
        reg.add(
            Predicate::new(
                "does_not_match",
                Op::Like {
                    negate: true,
                    pattern: Pattern::Raw,
                },
            ),
            true,
        );
        reg.add(Predicate::new("in", Op::In { negate: false }), false);
        reg.add(Predicate::new("not_in", Op::In { negate: true }), false);

        for (stem, pattern) in [
            ("cont", Pattern::Contains),
            ("start", Pattern::Start),
            ("end", Pattern::End),
        ] {
            for ci in [false, true] {
                for negate in [false, true] {
                    let name = format!(
                        "{}{}{}",
                        if negate { "not_" } else { "" },
                        if ci { "i_" } else { "" },
                        stem
                    );
                    let mut p = Predicate::new(name, Op::Like { negate, pattern });
                    p.case_insensitive = ci;
                    reg.add(p, true);
                }
            }
        }

        let bool_ops = [
            ("true", BoolOp::True),
            ("not_true", BoolOp::NotTrue),
            ("false", BoolOp::False),
            ("not_false", BoolOp::NotFalse),
            ("present", BoolOp::Present),
            ("blank", BoolOp::Blank),
            ("null", BoolOp::Null),
            ("not_null", BoolOp::NotNull),
        ];
        for (name, op) in bool_ops {
            let p = Predicate::new(name, Op::Bool(op))
                .value_type(ValueKind::Boolean)
                .validator(crate::value::is_boolean_value);
            reg.add(p, false);
        }

        for (name, cmp) in [
            ("length_eq", Cmp::Eq),
            ("length_lt", Cmp::Lt),
            ("length_lteq", Cmp::Lteq),
            ("length_gt", Cmp::Gt),
            ("length_gteq", Cmp::Gteq),
        ] {
            reg.add(
                Predicate::new(name, Op::Length(cmp)).value_type(ValueKind::Integer),
                true,
            );
        }
        reg
    }

    /// Register a predicate; with `compounds` also `<name>_any` / `<name>_all`.
    pub fn add(&mut self, predicate: Predicate, compounds: bool) {
        let compounds =
            compounds && !predicate.wants_array() && !matches!(predicate.op, Op::Node(_));
        if compounds {
            for (suffix, c) in [("_any", Compound::Any), ("_all", Compound::All)] {
                let mut p = predicate.clone();
                p.name = format!("{}{}", predicate.name, suffix);
                p.compound = Some(c);
                self.insert(p);
            }
        }
        self.insert(predicate);
    }

    fn insert(&mut self, p: Predicate) {
        self.max_name_length = self.max_name_length.max(p.name.len());
        self.map.insert(p.name.clone(), Arc::new(p));
    }

    pub fn get(&self, name: &str) -> Option<Arc<Predicate>> {
        self.map.get(name).cloned()
    }

    pub fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.map.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    /// Longest registered predicate that `key` ends with as `_<name>`.
    /// Returns the predicate and the key with the suffix removed. Cost is
    /// bounded by the longest predicate name, not by the key length.
    pub fn detect(&self, key: &str) -> Option<(Arc<Predicate>, String)> {
        let from = key.len().saturating_sub(self.max_name_length + 1);
        let mut start = from;
        while let Some(rel) = key.get(start..)?.find('_') {
            let underscore = start + rel;
            if underscore > 0 {
                if let Some(p) = self.map.get(&key[underscore + 1..]) {
                    return Some((p.clone(), key[..underscore].to_string()));
                }
            }
            start = underscore + 1;
        }
        None
    }
}
