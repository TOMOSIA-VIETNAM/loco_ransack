use loco_ransack::params::{parse_query, to_query_string};
use serde_json::json;

#[test]
fn nested_hashes_arrays_and_indexes() {
    let v =
        parse_query("q[a]=1&q[b][]=x&q[b][]=y&q[g][0][m]=or&q[g][0][c][1][v][0][value]=z&top=1");
    assert_eq!(
        v,
        json!({
            "q": {"a": "1", "b": ["x", "y"], "g": {"0": {"m": "or", "c": {"1": {"v": {"0": {"value": "z"}}}}}}},
            "top": "1"
        })
    );
}

#[test]
fn url_decoding_and_plus_space() {
    let v = parse_query("q%5Bs%5D=title+desc&q[title_cont]=a%26b%25&q[e]=");
    assert_eq!(v["q"]["s"], "title desc");
    assert_eq!(v["q"]["title_cont"], "a&b%");
    assert_eq!(v["q"]["e"], "");
}

#[test]
fn last_scalar_wins_and_empty_input() {
    assert_eq!(parse_query("q[a]=1&q[a]=2")["q"]["a"], "2");
    assert_eq!(parse_query(""), json!({}));
    assert_eq!(parse_query("&&"), json!({}));
}

#[test]
fn malformed_keys_are_skipped() {
    // no `[` at all: a plain (odd) key, kept literally
    assert_eq!(parse_query("q]a=3")["q]a"], "3");
    assert_eq!(parse_query("[a]=1&q[a=2&q[a]b=4"), json!({}));
}

#[test]
fn key_without_value_is_empty_string() {
    assert_eq!(parse_query("q[flag]")["q"]["flag"], "");
}

#[test]
fn bracket_depth_is_bounded() {
    let deep = format!("q{}=1", "[a]".repeat(40));
    assert_eq!(parse_query(&deep), json!({}));
}

#[test]
fn scalar_then_nested_replaces_instead_of_panicking() {
    let v = parse_query("q[a]=1&q[a][b]=2");
    assert_eq!(v["q"]["a"]["b"], "2");
}

#[test]
fn serialise_roundtrip() {
    let q = json!({"title_cont": "a b&c", "s": ["x desc", "y"], "g": {"0": {"m": "or"}}, "n": 3, "skip": null, "t": true});
    let qs = to_query_string("q", &q);
    let back = parse_query(&qs);
    assert_eq!(back["q"]["title_cont"], "a b&c");
    assert_eq!(back["q"]["s"], json!(["x desc", "y"]));
    assert_eq!(back["q"]["g"]["0"]["m"], "or");
    assert_eq!(back["q"]["n"], "3");
    assert_eq!(back["q"]["t"], "true");
    assert!(back["q"].get("skip").is_none());
}
