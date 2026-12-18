use loco_ransack::predicate::PredicateRegistry;
use loco_ransack::value::{cast, is_boolean_value, parse_bool, ValueKind};
use sea_orm::sea_query::ColumnType;
use sea_orm::Value;

#[test]
fn column_type_mapping() {
    use ValueKind as K;
    let cases = [
        (ColumnType::Text, K::String),
        (ColumnType::String(Default::default()), K::String),
        (ColumnType::BigInteger, K::Integer),
        (ColumnType::TinyUnsigned, K::Integer),
        (ColumnType::Double, K::Float),
        (ColumnType::Boolean, K::Boolean),
        (ColumnType::Date, K::Date),
        (ColumnType::DateTime, K::DateTime),
        (ColumnType::TimestampWithTimeZone, K::DateTimeTz),
        (ColumnType::Time, K::Time),
        (ColumnType::Uuid, K::Uuid),
        (ColumnType::JsonBinary, K::Json),
    ];
    for (ty, kind) in cases {
        assert_eq!(ValueKind::from_column_type(&ty), kind, "{ty:?}");
    }
}

#[test]
fn boolean_parsing() {
    for t in ["1", "t", "T", "true", "TRUE", "True", "yes"] {
        assert_eq!(parse_bool(t), Some(true), "{t}");
    }
    for f in ["0", "f", "F", "false", "FALSE", "False", "no"] {
        assert_eq!(parse_bool(f), Some(false), "{f}");
    }
    for bad in ["", "2", "maybe", " true"] {
        assert_eq!(parse_bool(bad), None, "{bad}");
        assert!(!is_boolean_value(bad));
    }
}

#[test]
fn casting() {
    assert_eq!(cast(ValueKind::Integer, " 42 "), Some(Value::from(42i64)));
    assert_eq!(cast(ValueKind::Integer, "-7"), Some(Value::from(-7i64)));
    assert_eq!(cast(ValueKind::Integer, "4x"), None);
    assert_eq!(cast(ValueKind::Float, "2.5"), Some(Value::from(2.5f64)));
    assert_eq!(cast(ValueKind::Float, "NaN?"), None);
    assert!(cast(ValueKind::Decimal, "10.25").is_some());
    assert!(cast(ValueKind::Decimal, "ten").is_none());
    assert_eq!(cast(ValueKind::Boolean, "t"), Some(Value::from(true)));
    assert_eq!(
        cast(ValueKind::String, "anything"),
        Some(Value::from("anything"))
    );
    assert!(cast(ValueKind::Uuid, "11111111-1111-1111-1111-111111111111").is_some());
    assert!(cast(ValueKind::Uuid, "nope").is_none());
    assert!(cast(ValueKind::Time, "10:30").is_some());
    assert!(cast(ValueKind::Time, "10:30:15.5").is_some());
    assert!(cast(ValueKind::Time, "25:00").is_none());
}

#[test]
fn date_and_datetime_casting() {
    assert!(cast(ValueKind::Date, "2024-02-29").is_some());
    assert!(cast(ValueKind::Date, "2023-02-29").is_none());
    for ok in [
        "2024-05-06",
        "2024-05-06 10:20",
        "2024-05-06T10:20:30",
        "2024-05-06 10:20:30.123",
        "2024-05-06T10:20:30Z",
        "2024-05-06T10:20:30-05:00",
    ] {
        assert!(cast(ValueKind::DateTimeTz, ok).is_some(), "{ok}");
        assert!(cast(ValueKind::DateTime, ok).is_some(), "{ok}");
    }
    assert!(cast(ValueKind::DateTime, "yesterday").is_none());
    // offset is normalised to UTC for naive columns
    let a = cast(ValueKind::DateTime, "2024-05-06T10:00:00+02:00");
    let b = cast(ValueKind::DateTime, "2024-05-06T08:00:00Z");
    assert_eq!(a, b);
}

#[test]
fn registry_contains_every_builtin_and_compounds() {
    let reg = PredicateRegistry::builtin();
    for name in [
        "eq",
        "not_eq",
        "lt",
        "lteq",
        "gt",
        "gteq",
        "in",
        "not_in",
        "matches",
        "does_not_match",
        "cont",
        "not_cont",
        "i_cont",
        "not_i_cont",
        "start",
        "not_start",
        "i_start",
        "not_i_start",
        "end",
        "not_end",
        "i_end",
        "not_i_end",
        "true",
        "not_true",
        "false",
        "not_false",
        "present",
        "blank",
        "null",
        "not_null",
        "length_eq",
        "length_lt",
        "length_lteq",
        "length_gt",
        "length_gteq",
        "eq_any",
        "eq_all",
        "not_eq_any",
        "cont_all",
        "i_cont_any",
        "matches_any",
        "length_gt_all",
        "gteq_any",
    ] {
        assert!(reg.get(name).is_some(), "missing {name}");
    }
    for name in [
        "in_any",
        "not_in_all",
        "true_any",
        "null_all",
        "present_any",
        "bogus",
        "cont_some",
    ] {
        assert!(reg.get(name).is_none(), "unexpected {name}");
    }
}

#[test]
fn predicate_flags() {
    let reg = PredicateRegistry::builtin();
    let p = |n: &str| reg.get(n).unwrap();
    assert!(p("in").wants_array() && p("not_in").wants_array());
    assert!(p("eq_any").wants_array() && !p("eq").wants_array());
    assert!(p("not_cont").negative() && p("not_in").negative() && !p("cont").negative());
    assert!(p("cont").is_like() && !p("eq").is_like());
    assert!(p("i_cont").case_insensitive && !p("cont").case_insensitive);
}

#[test]
fn detect_longest_suffix() {
    let reg = PredicateRegistry::builtin();
    let d = |k: &str| reg.detect(k).map(|(p, rest)| (p.name.clone(), rest));
    assert_eq!(d("title_cont"), Some(("cont".into(), "title".into())));
    assert_eq!(
        d("title_not_cont"),
        Some(("not_cont".into(), "title".into()))
    );
    assert_eq!(
        d("title_not_i_cont_any"),
        Some(("not_i_cont_any".into(), "title".into()))
    );
    assert_eq!(
        d("created_at_gteq"),
        Some(("gteq".into(), "created_at".into()))
    );
    assert_eq!(
        d("user_name_eq_all"),
        Some(("eq_all".into(), "user_name".into()))
    );
    assert_eq!(d("title"), None);
    assert_eq!(d("eq"), None);
    assert_eq!(d("_eq"), None);
    assert_eq!(d(""), None);
    // non-ASCII keys do not panic
    assert_eq!(d("名前_cont"), Some(("cont".into(), "名前".into())));
    assert_eq!(d("名前_x"), None);
}

#[test]
fn registry_names_sorted_and_add_custom() {
    let mut reg = PredicateRegistry::builtin();
    let before = reg.names().len();
    reg.add(
        loco_ransack::Predicate::new("same", loco_ransack::Op::Cmp(loco_ransack::Cmp::Eq)),
        true,
    );
    assert_eq!(reg.names().len(), before + 3);
    let names = reg.names();
    assert!(names.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(reg.detect("a_same_any").unwrap().0.name, "same_any");
}
