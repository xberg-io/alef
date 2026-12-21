//! Locking of `Arc<std::sync::Mutex<_>>` handles that async calls hold across `.await`, shared by the
//! Node and wasm bindings.

use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, TypeRef};
use ahash::AHashSet;

/// A call argument borrowed from a mutex-held handle.
pub(crate) struct HeldHandle<'a> {
    pub name: &'a str,
    pub type_name: &'a str,
    /// Expression of type `Arc<std::sync::Mutex<_>>` where the call is made.
    pub arc: String,
}

/// The `alef_lock_distinct` and `alef_borrow_distinct` functions the emitted borrows call.
pub(crate) fn distinct_lock_helpers() -> String {
    super::template_env::render("generators/lock_distinct.rs.jinja", minijinja::Value::default())
}

/// The statements that take the locks and, per handle in order, the expression that borrows it.
///
/// Only handles of one type can be the same object, so a type named once locks inline.
pub(crate) fn borrow_handles(handles: &[HeldHandle<'_>]) -> (String, Vec<String>) {
    let mut statements = String::new();
    let borrows = handles
        .iter()
        .map(|handle| {
            let same_type: Vec<&HeldHandle<'_>> = handles
                .iter()
                .filter(|other| other.type_name == handle.type_name)
                .collect();
            if same_type.len() == 1 {
                return format!(
                    "&{}.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
                    handle.arc
                );
            }
            let first = same_type[0].name;
            let index = same_type
                .iter()
                .position(|other| other.name == handle.name)
                .unwrap_or_default();
            if index == 0 {
                let arcs: Vec<String> = same_type.iter().map(|other| format!("&{}", other.arc)).collect();
                statements.push_str(&format!(
                    "let {first}_handles = [{}]; let {first}_guards = alef_lock_distinct({first}_handles); ",
                    arcs.join(", ")
                ));
            }
            format!("alef_borrow_distinct({first}_handles, &{first}_guards, {index})")
        })
        .collect();
    (statements, borrows)
}

/// The mutex-held types some generated `async` export keeps locked while it is pending, so that a
/// synchronous export must not wait for them.
pub(crate) fn handles_held_across_await(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    mutex_types: &AHashSet<String>,
) -> AHashSet<String> {
    let by_method = api
        .types
        .iter()
        .filter(|typ| typ.methods.iter().any(|method| method.is_async))
        .map(|typ| typ.name.as_str());
    let by_argument = api
        .functions
        .iter()
        .filter(|function| function.is_async)
        .flat_map(|function| &function.params)
        .filter_map(|param| match &param.ty {
            TypeRef::Named(name) => Some(name.as_str()),
            _ => None,
        });
    let by_stream = config
        .adapters
        .iter()
        .filter(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming))
        .filter_map(|adapter| adapter.owner_type.as_deref());
    by_method
        .chain(by_argument)
        .chain(by_stream)
        .filter(|name| mutex_types.contains(*name))
        .map(str::to_owned)
        .collect()
}
