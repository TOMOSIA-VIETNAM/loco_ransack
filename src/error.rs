use std::fmt;

/// Error raised by strict searches (`ignore_unknown_conditions = false`) and
/// by malformed query strings. Lenient searches never fail: bad terms are
/// silently dropped, exactly like Ransack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RansackError {
    /// Unknown / unauthorized condition, sort, predicate or bad argument shape.
    InvalidSearch(String),
}

impl fmt::Display for RansackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSearch(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for RansackError {}

pub type Result<T> = std::result::Result<T, RansackError>;

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(RansackError::InvalidSearch(msg.into()))
}
