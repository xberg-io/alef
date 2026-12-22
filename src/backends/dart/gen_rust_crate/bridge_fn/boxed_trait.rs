//! Free-function parameters declared `Box<dyn Trait>` (or `Option<Box<dyn Trait>>`).
//!
//! The IR flattens such a parameter to `Named(Trait)`, so the generic mirror path would pass the
//! trait to `transmute`, which cannot hold an unsized object. The Dart caller instead supplies the
//! trait bridge's opaque `{Trait}DartImpl` handle, and the call boxes the handle's callbacks.

use crate::core::ir::ParamDef;

/// The call argument boxing the handle's callbacks as the declared trait object.
pub(super) fn argument(p: &ParamDef, trait_name: &str, trait_path: &str) -> String {
    let name = &p.name;
    let declared = p.original_type.as_deref().unwrap_or_default().trim();
    let object = declared
        .strip_prefix("Option<")
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(declared)
        .replacen(&format!("dyn {trait_name}"), &format!("dyn {trait_path}"), 1);
    if p.optional {
        format!("{name}.map(|__handle| -> {object} {{ Box::new(__handle.callbacks) }})")
    } else {
        format!("{{ let __boxed: {object} = Box::new({name}.callbacks); __boxed }}")
    }
}
