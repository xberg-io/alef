//! Opaque handle parameters for bindings that convert a host value to a reference of a wrapper
//! class only, as extendr does.

use crate::core::ir::{ParamDef, TypeRef};
use ahash::AHashSet;

/// Declare every opaque handle among `params` as a reference in `signature`, the parameter
/// declarations in the same order, and return the statements the body starts with.
///
/// An optional handle is a `Nullable`, turned back into the `Option` the call arguments are written
/// for. An `owned` body moves the handles into a `'static` future, so it clones them first.
pub(crate) fn take_by_reference(
    signature: &mut [String],
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    owned: bool,
) -> String {
    let mut prelude = String::new();
    let mut seen_optional = false;
    for (declaration, p) in signature.iter_mut().zip(params) {
        seen_optional |= p.optional;
        let (ty, wrapped) = match &p.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, false),
        };
        let TypeRef::Named(type_name) = ty else { continue };
        if !opaque_types.contains(type_name) {
            continue;
        }
        let name = &p.name;
        if wrapped || seen_optional {
            *declaration = format!("{name}: extendr_api::Nullable<&{type_name}>");
            // `Nullable::into` asks for a conversion from an owned `Robj`, which a reference lacks. ~keep
            prelude.push_str(&format!(
                "let {name}: Option<&{type_name}> = match {name} {{ extendr_api::Nullable::NotNull(v) => Some(v), \
                 extendr_api::Nullable::Null => None }};\n    "
            ));
            if owned {
                prelude.push_str(&format!("let {name} = {name}.cloned();\n    "));
            }
        } else {
            *declaration = format!("{name}: &{type_name}");
            if owned {
                prelude.push_str(&format!("let {name} = {name}.clone();\n    "));
            }
        }
    }
    prelude
}
