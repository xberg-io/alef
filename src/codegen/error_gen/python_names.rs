//! Class names a Python or PHP binding already gives to types, which an exception class cannot reuse.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{EnumDef, TypeDef};
use ahash::AHashSet;
use std::cell::RefCell;

thread_local! {
    static TAKEN: RefCell<AHashSet<String>> = RefCell::new(AHashSet::new());
}

/// Holds the reserved names until it is dropped, then restores the enclosing set.
pub(crate) struct ReservedClassNames(AHashSet<String>);

impl Drop for ReservedClassNames {
    fn drop(&mut self) {
        TAKEN.set(std::mem::take(&mut self.0));
    }
}

/// Reserve the class name of every type and enum the Python module declares, for as long as the
/// returned value lives. A `#[cfg]`-gated type reserves nothing: without the feature, the
/// exception keeps the name it has always had. ~keep
pub(crate) fn reserve_python_class_names(
    config: &ResolvedCrateConfig,
    types: &[TypeDef],
    enums: &[EnumDef],
) -> ReservedClassNames {
    let python = config.python.as_ref();
    reserve(types, enums, |name| {
        python.is_some_and(|python| {
            python.exclude_types.iter().any(|excluded| excluded == name) || python.capsule_types.contains_key(name)
        })
    })
}

/// The PHP counterpart: ext-php-rs refuses to load a module that registers one class twice, and
/// the exception classes share their names with Python's. ~keep
pub(crate) fn reserve_php_class_names(
    config: &ResolvedCrateConfig,
    types: &[TypeDef],
    enums: &[EnumDef],
) -> ReservedClassNames {
    let php = config.php.as_ref();
    reserve(types, enums, |name| {
        php.is_some_and(|php| php.exclude_types.iter().any(|excluded| excluded == name))
    })
}

fn reserve(types: &[TypeDef], enums: &[EnumDef], absent: impl Fn(&str) -> bool) -> ReservedClassNames {
    let taken = types
        .iter()
        .filter(|typ| !typ.is_trait && !typ.binding_excluded && typ.cfg.is_none())
        .map(|typ| &typ.name)
        .chain(
            enums
                .iter()
                .filter(|item| !item.binding_excluded && item.cfg.is_none())
                .map(|item| &item.name),
        )
        .filter(|name| !absent(name))
        .cloned()
        .collect();
    ReservedClassNames(TAKEN.replace(taken))
}

pub(super) fn is_taken(name: &str) -> bool {
    TAKEN.with_borrow(|taken| taken.contains(name))
}
