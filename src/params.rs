//! Rails-style nested query strings <-> `serde_json::Value`.
//!
//! `q[name_cont]=a&q[s][]=name+asc&q[g][0][m]=or` becomes
//! `{"q": {"name_cont": "a", "s": ["name asc"], "g": {"0": {"m": "or"}}}}`.

use serde_json::{Map, Value};

const MAX_DEPTH: usize = 16;

enum Seg {
    Key(String),
    Push,
}

fn parse_key(key: &str) -> Option<Vec<Seg>> {
    let (base, mut rest) = match key.find('[') {
        Some(i) => (&key[..i], &key[i..]),
        None => (key, ""),
    };
    if base.is_empty() {
        return None;
    }
    let mut segs = vec![Seg::Key(base.to_string())];
    while !rest.is_empty() {
        let inner = rest.strip_prefix('[')?;
        let end = inner.find(']')?;
        let name = &inner[..end];
        segs.push(if name.is_empty() {
            Seg::Push
        } else {
            Seg::Key(name.to_string())
        });
        rest = &inner[end + 1..];
        if segs.len() > MAX_DEPTH {
            return None;
        }
    }
    Some(segs)
}

fn insert(node: &mut Value, segs: &[Seg], val: String) {
    let Some((head, tail)) = segs.split_first() else {
        return;
    };
    match head {
        Seg::Push => {
            if !node.is_array() {
                *node = Value::Array(Vec::new());
            }
            let arr = node.as_array_mut().expect("array");
            if tail.is_empty() {
                arr.push(Value::String(val));
            } else {
                arr.push(Value::Null);
                let last = arr.last_mut().expect("just pushed");
                insert(last, tail, val);
            }
        }
        Seg::Key(k) => {
            if !node.is_object() {
                *node = Value::Object(Map::new());
            }
            let obj = node.as_object_mut().expect("object");
            let slot = obj.entry(k.clone()).or_insert(Value::Null);
            if tail.is_empty() {
                *slot = Value::String(val);
            } else {
                insert(slot, tail, val);
            }
        }
    }
}

/// Parse a raw query string (no leading `?`) into a nested JSON object.
pub fn parse_query(query: &str) -> Value {
    let mut root = Value::Object(Map::new());
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        if let Some(segs) = parse_key(&k) {
            insert(&mut root, &segs, v.into_owned());
        }
    }
    root
}

/// Serialise back to bracket syntax: `prefix[key]=value`.
pub fn to_query_string(prefix: &str, value: &Value) -> String {
    let mut pairs = Vec::new();
    flatten(prefix, value, &mut pairs);
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(&k, &v);
    }
    ser.finish()
}

fn flatten(key: &str, value: &Value, out: &mut Vec<(String, String)>) {
    match value {
        Value::Object(m) => {
            for (k, v) in m {
                let key = if key.is_empty() {
                    k.clone()
                } else {
                    format!("{key}[{k}]")
                };
                flatten(&key, v, out);
            }
        }
        Value::Array(a) => {
            for v in a {
                flatten(&format!("{key}[]"), v, out);
            }
        }
        Value::Null => {}
        Value::String(s) => out.push((key.to_string(), s.clone())),
        other => out.push((key.to_string(), other.to_string())),
    }
}

/// Elements of a list-like param: an array, or a Rails index hash
/// (`{"0": .., "1": ..}`, ordered by numeric index); a scalar is a 1-list.
pub(crate) fn as_list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(m) => {
            let mut items: Vec<(&String, &Value)> = m.iter().collect();
            if items.iter().all(|(k, _)| k.parse::<u64>().is_ok()) {
                items.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
            }
            items.into_iter().map(|(_, v)| v).collect()
        }
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

/// Scalar -> string (`null` => empty). Objects/arrays => `None`.
pub(crate) fn scalar_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Null => Some(String::new()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
