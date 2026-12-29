//! Errors for JSON that decodes into a type holding a secret.
//!
//! serde quotes the value it refuses (`invalid type: string "..."`, `unknown variant ...`), so for
//! a type that holds an `alef(sensitive)` field, at any depth, the generated error carries only the
//! position of the failure.

use crate::core::ir::{ApiSurface, FieldDef};
use ahash::AHashSet;
use std::cell::RefCell;

thread_local! {
    static SECRET_BEARING: RefCell<AHashSet<String>> = RefCell::new(AHashSet::new());
}

pub(crate) struct SecretBearingTypes(AHashSet<String>);

impl Drop for SecretBearingTypes {
    fn drop(&mut self) {
        SECRET_BEARING.set(std::mem::take(&mut self.0));
    }
}

/// Record the types that hold a secret for as long as the returned value lives.
pub(crate) fn record_secret_bearing_types(api: &ApiSurface) -> SecretBearingTypes {
    SecretBearingTypes(SECRET_BEARING.replace(secret_bearing_types(api)))
}

/// True when the struct or enum `name` holds a secret, directly or through another type.
pub(crate) fn is_secret_bearing(name: &str) -> bool {
    SECRET_BEARING.with_borrow(|names| names.contains(name))
}

/// The `map_err` closure for JSON decoded into `name`.
pub(crate) fn json_error_closure(name: &str) -> String {
    if !is_secret_bearing(name) {
        return "|e| PhpException::from_message(e.to_string())".to_string();
    }
    format!(
        "|e| PhpException::from_message(format!(\"invalid JSON for {name} at line {{}} column {{}} \
         (details omitted: they can quote a secret)\", e.line(), e.column()))"
    )
}

/// Every struct and enum that has a sensitive field or variant, or a field that reaches one.
fn secret_bearing_types(api: &ApiSurface) -> AHashSet<String> {
    let structs = api.types.iter().map(|item| {
        let fields: Vec<&FieldDef> = item.fields.iter().collect();
        (item.name.as_str(), false, fields)
    });
    let enums = api.enums.iter().map(|item| {
        let sensitive_variant = item.variants.iter().any(|variant| variant.sensitive);
        let fields: Vec<&FieldDef> = item.variants.iter().flat_map(|variant| &variant.fields).collect();
        (item.name.as_str(), sensitive_variant, fields)
    });
    let items: Vec<(&str, bool, Vec<&FieldDef>)> = structs.chain(enums).collect();

    let mut found: AHashSet<String> = items
        .iter()
        .filter(|(_, sensitive_variant, fields)| *sensitive_variant || fields.iter().any(|field| field.sensitive))
        .map(|(name, ..)| (*name).to_string())
        .collect();
    // Grow to a fixed point, which also ends for types that refer to each other. ~keep
    loop {
        let reaching: Vec<String> = items
            .iter()
            .filter(|(name, ..)| !found.contains(*name))
            .filter(|(_, _, fields)| {
                fields
                    .iter()
                    .any(|field| found.iter().any(|secret| field.ty.references_named(secret)))
            })
            .map(|(name, ..)| (*name).to_string())
            .collect();
        if reaching.is_empty() {
            return found;
        }
        found.extend(reaching);
    }
}
