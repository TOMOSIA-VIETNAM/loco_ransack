//! Per-search options, sort direction and group combinator.

/// How the conditions of a group are joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Combinator {
    #[default]
    /// `AND` (the default).
    And,
    /// `OR`.
    Or,
}

/// Sort direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// Ascending, `ASC`.
    Asc,
    /// Descending, `DESC`.
    Desc,
}

impl Dir {
    /// Lowercase SQL keyword, as written in `q[s]=name+desc`.
    pub fn as_str(self) -> &'static str {
        match self {
            Dir::Asc => "asc",
            Dir::Desc => "desc",
        }
    }
    pub(super) fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("desc") {
            Dir::Desc
        } else {
            Dir::Asc
        }
    }
}

/// Per-search options; unset fields fall back to the global [`Config`](crate::Config).
#[derive(Clone, Debug, Default)]
pub struct SearchOptions {
    /// Enables the allowlists registered for this `auth_object` (e.g. `"admin"`).
    pub auth_object: Option<String>,
    /// Overrides [`Config::ignore_unknown_conditions`](crate::Config::ignore_unknown_conditions).
    pub ignore_unknown_conditions: Option<bool>,
    /// Overrides [`Config::strip_whitespace`](crate::Config::strip_whitespace).
    pub strip_whitespace: Option<bool>,
    /// Overrides [`Config::ignore_blank_values`](crate::Config::ignore_blank_values).
    pub ignore_blank_values: Option<bool>,
    /// Combinator of the top-level grouping (default `and`).
    pub grouping: Combinator,
    /// `SELECT DISTINCT` (useful after joining has_many associations).
    pub distinct: bool,
}

impl SearchOptions {
    /// Sets the `auth_object` used to pick the allowlists.
    pub fn auth_object(mut self, auth: impl Into<String>) -> Self {
        self.auth_object = Some(auth.into());
        self
    }
    /// Drops unknown or unauthorized terms (`true`) or fails with an error (`false`).
    pub fn ignore_unknown_conditions(mut self, v: bool) -> Self {
        self.ignore_unknown_conditions = Some(v);
        self
    }
    /// Trims string values before use.
    pub fn strip_whitespace(mut self, v: bool) -> Self {
        self.strip_whitespace = Some(v);
        self
    }
    /// Skips conditions whose value is blank.
    pub fn ignore_blank_values(mut self, v: bool) -> Self {
        self.ignore_blank_values = Some(v);
        self
    }
    /// Sets how the top-level conditions are joined (default `AND`).
    pub fn grouping(mut self, c: Combinator) -> Self {
        self.grouping = c;
        self
    }
    /// Adds `SELECT DISTINCT`, useful after joining has_many associations.
    pub fn distinct(mut self, v: bool) -> Self {
        self.distinct = v;
        self
    }
}
