//! Value typing and casting: turns the raw strings of a query string into
//! typed SeaORM values according to the column type (Ransack's `Value#cast`).

use sea_orm::prelude::{Decimal, Uuid};
use sea_orm::sea_query::ColumnType;
use sea_orm::Value;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// Type a raw query-string value is cast to, derived from the column type.
pub enum ValueKind {
    /// Text (`varchar`, `text`, `char`).
    String,
    /// Any integer column, signed or unsigned.
    Integer,
    /// `float` or `double`.
    Float,
    /// `decimal` or `money`.
    Decimal,
    /// Boolean; accepts `1/t/true/yes` and `0/f/false/no`.
    Boolean,
    /// Calendar date.
    Date,
    /// Timestamp without zone (`NaiveDateTime`).
    DateTime,
    /// Timestamp with zone (`DateTime<FixedOffset>`).
    DateTimeTz,
    /// Time of day.
    Time,
    /// UUID.
    Uuid,
    /// JSON or JSONB, matched as text.
    Json,
    /// Any other column type, matched as text.
    Other,
}

impl ValueKind {
    /// Maps a SeaORM column type to the kind used for casting.
    pub fn from_column_type(ty: &ColumnType) -> Self {
        use ColumnType as C;
        match ty {
            C::Char(_) | C::String(_) | C::Text => Self::String,
            C::TinyInteger
            | C::SmallInteger
            | C::Integer
            | C::BigInteger
            | C::TinyUnsigned
            | C::SmallUnsigned
            | C::Unsigned
            | C::BigUnsigned => Self::Integer,
            C::Float | C::Double => Self::Float,
            C::Decimal(_) | C::Money(_) => Self::Decimal,
            C::Boolean => Self::Boolean,
            C::Date => Self::Date,
            C::DateTime | C::Timestamp => Self::DateTime,
            C::TimestampWithTimeZone => Self::DateTimeTz,
            C::Time => Self::Time,
            C::Uuid => Self::Uuid,
            C::Json | C::JsonBinary => Self::Json,
            _ => Self::Other,
        }
    }

    /// Whether values of this kind are matched as text (`LIKE`, case folding).
    pub fn is_string_like(self) -> bool {
        matches!(self, Self::String | Self::Other | Self::Json)
    }
}

const TRUE_VALUES: [&str; 7] = ["1", "t", "T", "true", "TRUE", "True", "yes"];
const FALSE_VALUES: [&str; 7] = ["0", "f", "F", "false", "FALSE", "False", "no"];

/// Parses a boolean flag; `None` when `s` is neither a true nor a false literal.
pub fn parse_bool(s: &str) -> Option<bool> {
    if TRUE_VALUES.contains(&s) {
        Some(true)
    } else if FALSE_VALUES.contains(&s) {
        Some(false)
    } else {
        None
    }
}

/// Whether `s` is a recognised boolean literal.
pub fn is_boolean_value(s: &str) -> bool {
    parse_bool(s).is_some()
}

/// Cast a raw string to a typed value. `None` = not castable (the value is
/// dropped from the condition).
pub fn cast(kind: ValueKind, raw: &str) -> Option<Value> {
    match kind {
        ValueKind::String | ValueKind::Other | ValueKind::Json => Some(raw.into()),
        ValueKind::Integer => raw.trim().parse::<i64>().ok().map(Value::from),
        ValueKind::Float => raw.trim().parse::<f64>().ok().map(Value::from),
        ValueKind::Decimal => Decimal::from_str(raw.trim()).ok().map(Value::from),
        ValueKind::Boolean => parse_bool(raw).map(Value::from),
        ValueKind::Date => parse_date(raw).map(Value::from),
        ValueKind::DateTime => parse_datetime(raw).map(|d| Value::from(d.naive_utc())),
        ValueKind::DateTimeTz => parse_datetime(raw).map(Value::from),
        ValueKind::Time => parse_time(raw).map(Value::from),
        ValueKind::Uuid => Uuid::parse_str(raw.trim()).ok().map(Value::from),
    }
}

fn parse_date(raw: &str) -> Option<chrono::NaiveDate> {
    let raw = raw.trim();
    chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .or_else(|| parse_datetime(raw).map(|d| d.date_naive()))
}

/// Accepts RFC 3339, `YYYY-MM-DD[ T]HH:MM[:SS[.f]]` (taken as UTC) and bare dates
/// (midnight UTC).
fn parse_datetime(raw: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, Utc};
    let raw = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Some(dt);
    }
    let utc = FixedOffset::east_opt(0)?;
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(n) = NaiveDateTime::parse_from_str(raw, fmt) {
            return Some(DateTime::<Utc>::from_naive_utc_and_offset(n, Utc).with_timezone(&utc));
        }
    }
    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()?;
    let n = date.and_hms_opt(0, 0, 0)?;
    Some(DateTime::<Utc>::from_naive_utc_and_offset(n, Utc).with_timezone(&utc))
}

fn parse_time(raw: &str) -> Option<chrono::NaiveTime> {
    let raw = raw.trim();
    chrono::NaiveTime::parse_from_str(raw, "%H:%M:%S%.f")
        .ok()
        .or_else(|| chrono::NaiveTime::parse_from_str(raw, "%H:%M").ok())
}
