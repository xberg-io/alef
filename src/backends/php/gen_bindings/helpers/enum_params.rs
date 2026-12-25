//! Enum parameters whose core enum has no `Default` to fall back on.
//!
//! PHP passes an enum as a string. For these the text is read as a variant name, then as a JSON
//! document, and text that is neither throws.

use crate::core::ir::EnumDef;
use ahash::AHashSet;
use std::cell::RefCell;

thread_local! {
    static ENUMS: RefCell<Enums> = RefCell::new(Enums::default());
}

#[derive(Default)]
struct Enums {
    without_default: AHashSet<String>,
    without_serde: AHashSet<String>,
    /// The first conversion emitted for an enum with neither: code that cannot compile.
    undecodable: Option<String>,
}

pub(crate) struct EnumsWithoutDefault(Enums);

impl Drop for EnumsWithoutDefault {
    fn drop(&mut self) {
        ENUMS.set(std::mem::take(&mut self.0));
    }
}

/// Record the enums without `Default` for as long as the returned value lives.
pub(crate) fn record_enums_without_default(enums: &[EnumDef]) -> EnumsWithoutDefault {
    let without = |has: fn(&EnumDef) -> bool| {
        let names = enums
            .iter()
            .filter(move |item| !has(item))
            .map(|item| item.name.clone());
        names.collect::<AHashSet<_>>()
    };
    EnumsWithoutDefault(ENUMS.replace(Enums {
        without_default: without(|item| item.has_default),
        without_serde: without(|item| item.has_serde),
        undecodable: None,
    }))
}

pub(crate) fn lacks_default(name: &str) -> bool {
    ENUMS.with_borrow(|enums| enums.without_default.contains(name))
}

/// Fail if a conversion was emitted for an enum that has neither `serde` nor `Default`.
pub(crate) fn ensure_enum_params_decodable() -> anyhow::Result<()> {
    match ENUMS.with_borrow(|enums| enums.undecodable.clone()) {
        Some(message) => anyhow::bail!(message),
        None => Ok(()),
    }
}

/// The expression decoding a required enum parameter whose core enum has no `Default`.
pub(crate) fn required_enum_expr(name: &str, php_name: &str) -> String {
    require_serde(name, php_name);
    format!(
        "serde_json::from_str(&serde_json::to_string(&{php_name}).unwrap_or_default())\
         .or_else(|_| serde_json::from_str(&{php_name}))\
         .unwrap_or_else(|e| panic!(\"invalid `{php_name}`: {{e}}\"))"
    )
}

/// The expression decoding an optional enum parameter: only an omitted argument is `None`.
pub(crate) fn optional_enum_expr(name: &str, php_name: &str) -> String {
    require_serde(name, php_name);
    format!(
        "{php_name}.as_deref().map(|s| serde_json::from_str(&serde_json::to_string(s).unwrap_or_default())\
         .or_else(|_| serde_json::from_str(s))\
         .unwrap_or_else(|e| panic!(\"invalid `{php_name}`: {{e}}\")))"
    )
}

fn require_serde(name: &str, php_name: &str) {
    ENUMS.with_borrow_mut(|enums| {
        if enums.without_serde.contains(name) {
            enums.undecodable.get_or_insert_with(|| {
                format!(
                    "PHP cannot pass `{name}` as parameter `{php_name}`: derive `serde::Serialize` and \
                     `serde::Deserialize` for `{name}`, or add the function to `[crates.php] exclude_functions`"
                )
            });
        }
    });
}
