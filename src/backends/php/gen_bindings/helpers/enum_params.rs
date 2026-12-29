//! Decoding of enum parameters.
//!
//! PHP passes an enum as a string. The text is read as a variant name, then as a JSON document, and
//! text that is neither throws.

use crate::core::ir::EnumDef;
use ahash::AHashSet;
use std::cell::RefCell;

thread_local! {
    static ENUMS: RefCell<Enums> = RefCell::new(Enums::default());
}

#[derive(Default)]
struct Enums {
    without_serde: AHashSet<String>,
    /// The first conversion emitted for an enum with neither: code that cannot compile.
    undecodable: Option<String>,
}

pub(crate) struct EnumsWithoutSerde(Enums);

impl Drop for EnumsWithoutSerde {
    fn drop(&mut self) {
        ENUMS.set(std::mem::take(&mut self.0));
    }
}

/// Record the enums without `serde` for as long as the returned value lives.
pub(crate) fn record_enums_without_serde(enums: &[EnumDef]) -> EnumsWithoutSerde {
    let without_serde = enums
        .iter()
        .filter(|item| !item.has_serde)
        .map(|item| item.name.clone())
        .collect();
    EnumsWithoutSerde(ENUMS.replace(Enums {
        without_serde,
        undecodable: None,
    }))
}

/// Fail if a conversion was emitted for an enum that has no `serde`.
pub(crate) fn ensure_enum_params_decodable() -> anyhow::Result<()> {
    match ENUMS.with_borrow(|enums| enums.undecodable.clone()) {
        Some(message) => anyhow::bail!(message),
        None => Ok(()),
    }
}

/// The expression decoding a required enum parameter.
pub(crate) fn required_enum_expr(name: &str, php_name: &str) -> String {
    require_serde(name, php_name);
    format!(
        "serde_json::from_str(&serde_json::to_string(&{php_name}).unwrap_or_default())\
         .or_else(|_| serde_json::from_str(&{php_name}))\
         .unwrap_or_else({})",
        invalid_enum_closure(name, php_name)
    )
}

/// The expression decoding an optional enum parameter: only an omitted argument is `None`.
pub(crate) fn optional_enum_expr(name: &str, php_name: &str) -> String {
    require_serde(name, php_name);
    format!(
        "{php_name}.as_deref().map(|s| serde_json::from_str(&serde_json::to_string(s).unwrap_or_default())\
         .or_else(|_| serde_json::from_str(s))\
         .unwrap_or_else({}))",
        invalid_enum_closure(name, php_name)
    )
}

/// The closure that refuses text which is not the enum `name`, quoting it only for an enum that
/// holds no secret.
fn invalid_enum_closure(name: &str, php_name: &str) -> String {
    if crate::codegen::secret_errors::is_secret_bearing(name) {
        return format!("|_| panic!(\"invalid `{php_name}`\")");
    }
    format!("|e| panic!(\"invalid `{php_name}`: {{e}}\")")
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
