//! Global configuration (Ransack's `Ransack.configure`).
//!
//! ```ignore
//! loco_ransack::configure(|c| {
//!     c.ignore_unknown_conditions = false;
//!     c.add_predicate(Predicate::new("date_equals", Op::Cmp(Cmp::Eq)).value_type(ValueKind::Date), true);
//! });
//! ```

use crate::predicate::{Predicate, PredicateRegistry};
use std::sync::{Arc, LazyLock, RwLock};

#[derive(Clone)]
/// Global defaults for every search, set once with [`configure`] (the
/// equivalent of `Ransack.configure`).
///
/// Per-search overrides live in [`SearchOptions`](crate::SearchOptions).
pub struct Config {
    /// Query-string key the search params live under (`q[...]`).
    pub search_key: String,
    /// Drop unknown/unauthorized terms silently (default) instead of erroring.
    pub ignore_unknown_conditions: bool,
    /// Trim string values.
    pub strip_whitespace: bool,
    /// Skip conditions whose value is blank (`""`).
    pub ignore_blank_values: bool,
    /// Predicate used by keys without a predicate suffix (`name=foo`).
    pub default_predicate: Option<String>,
    /// Registry of the predicates a search key may end with (`cont`, `gteq`, ...).
    pub predicates: PredicateRegistry,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            search_key: "q".into(),
            ignore_unknown_conditions: true,
            strip_whitespace: true,
            ignore_blank_values: true,
            default_predicate: None,
            predicates: PredicateRegistry::builtin(),
        }
    }
}

impl Config {
    /// Registers a custom predicate (`Ransack.configure { |c| c.add_predicate ... }`).
    ///
    /// With `compounds` set, the `_any` / `_all` variants are registered too.
    pub fn add_predicate(&mut self, predicate: Predicate, compounds: bool) {
        self.predicates.add(predicate, compounds);
    }
}

static CONFIG: LazyLock<RwLock<Arc<Config>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Config::default())));

/// Snapshot of the current configuration.
pub fn config() -> Arc<Config> {
    CONFIG.read().expect("ransack config poisoned").clone()
}

/// Mutate the global configuration (call once at boot, e.g. in an initializer).
pub fn configure(f: impl FnOnce(&mut Config)) {
    let mut guard = CONFIG.write().expect("ransack config poisoned");
    let mut next = (**guard).clone();
    f(&mut next);
    *guard = Arc::new(next);
}
