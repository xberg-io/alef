//! `thiserror` enums the pipeline asks an extraction to read as plain value enums.

use std::cell::RefCell;

use ahash::AHashSet;

thread_local! {
    static VALUE_ENUMS: RefCell<AHashSet<String>> = RefCell::new(AHashSet::new());
}

/// Restores the enclosing set, also when the extraction fails or panics.
struct Restore(AHashSet<String>);

impl Drop for Restore {
    fn drop(&mut self) {
        VALUE_ENUMS.with(|current| *current.borrow_mut() = std::mem::take(&mut self.0));
    }
}

/// Run `extraction` reading every `thiserror` enum in `names` as if it did not derive it.
pub(crate) fn with<T>(names: AHashSet<String>, extraction: impl FnOnce() -> T) -> T {
    let _restore = Restore(VALUE_ENUMS.with(|current| current.replace(names)));
    extraction()
}

pub(super) fn contains(name: &str) -> bool {
    VALUE_ENUMS.with(|current| current.borrow().contains(name))
}
