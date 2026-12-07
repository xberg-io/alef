//! Which trait-bridge methods hand a host-mutated DTO back to the caller.
//!
//! A post-processor shaped like `fn process(&self, document: &mut Document, config: &Config) -> Result<()>`
//! is the in-place-mutation pattern: the host receives its own copy of the document, mutates it,
//! and has no way to return it. Every bridge that marshals the parameter as JSON across the
//! boundary must therefore carry a reply slot and write the host's value back into the `&mut`
//! parameter. This mirrors `crate::codegen::mut_writeback` for ordinary functions, but keyed on
//! the trait-bridge shape: one `&mut` DTO parameter and a `Unit` return.

use ahash::AHashSet;

use crate::core::ir::{MethodDef, ParamDef};

/// The single `&mut T` DTO parameter a trait-bridge method must write back, if any.
///
/// `opaque_types` excludes types the host already owns through a live handle: mutating those
/// through the handle is already correct, and a JSON round-trip would be wrong. The rule itself
/// is [`crate::codegen::mut_writeback::writeback_param`], so trait bridges and ordinary
/// functions agree on which signatures are expressible.
pub fn writeback_param<'a>(
    method: &'a MethodDef,
    opaque_types: &std::collections::HashSet<String>,
) -> Option<&'a ParamDef> {
    let opaque: AHashSet<String> = opaque_types.iter().cloned().collect();
    crate::codegen::mut_writeback::writeback_param(&method.params, &method.return_type, &opaque)
}
