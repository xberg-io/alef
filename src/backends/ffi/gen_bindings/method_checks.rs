//! Methods and functions the C ABI cannot carry as declared: generation fails for them rather than
//! leave the other backends calling a symbol that is missing or means something else.

use crate::codegen::c_consumer;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

/// A field accessor and a method share the symbol `{prefix}_{type}_{name}`, and only the accessor is
/// emitted. That is sound when the method is a plain getter of the field, or is static and so left
/// out by every backend: C ABI backends otherwise call the symbol with the method's signature. ~keep
pub(super) fn ensure_accessor_stands_in(
    typ: &TypeDef,
    field: &FieldDef,
    method: &MethodDef,
    prefix: &str,
) -> anyhow::Result<()> {
    if method.binding_excluded || is_getter_of(method, typ, field) {
        return Ok(());
    }
    // Nothing calls a static method with a handle, so leaving it out is safe (#1652). ~keep
    if method.shadowed_by_field_accessor(&typ.fields) {
        tracing::warn!(type_name = %typ.name, method = %method.name, "static method left out of the C ABI: \
             its symbol is the field accessor");
        return Ok(());
    }
    let item = format!("{}.{}", typ.name, method.name);
    let symbol = c_consumer::method_symbol(prefix, &typ.name, &method.name);
    anyhow::bail!(
        "`{item}` needs the symbol `{symbol}`, which the accessor of the field `{}` uses. Rename the method, or add \
         \"{item}\" to `[crates.exclude] methods`.",
        field.name
    )
}

/// Whether the accessor has the method's C signature and answers the same question. A bare collection
/// read from an optional field counts: the accessor answers null where the method answers empty.
/// Bytes never do, because a method returns them through out-parameters and the accessor does not.
fn is_getter_of(method: &MethodDef, typ: &TypeDef, field: &FieldDef) -> bool {
    let (field_ty, optional) = match &field.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, field.optional),
    };
    let returns_field = match &method.return_type {
        TypeRef::Optional(inner) => optional && inner.as_ref() == field_ty,
        ty => ty == field_ty && (!optional || matches!(field_ty, TypeRef::Vec(_) | TypeRef::Map(_, _))),
    };
    // Taking a `Copy` value leaves the handle's value in place, so it reads like `&self`. ~keep
    let reads_receiver = match method.receiver {
        Some(ReceiverKind::Ref) => true,
        Some(ReceiverKind::Owned) => typ.is_copy,
        _ => false,
    };
    !method.is_static
        && reads_receiver
        && method.params.is_empty()
        && !method.is_async
        && method.error_type.is_none()
        && !matches!(field_ty, TypeRef::Bytes)
        && returns_field
}

/// A handle parameter taken by value is cloned out of the registry, which a type without `Clone`
/// cannot do: fail here instead of emitting a wrapper that does not compile.
pub(super) fn reject_moved_params(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    discriminant_enums: &ahash::AHashSet<String>,
    item: &str,
    params: &[crate::core::ir::ParamDef],
) -> anyhow::Result<()> {
    for param in params.iter().filter(|param| !param.is_ref && !param.is_mut) {
        let name = match &param.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        let TypeRef::Named(name) = name else { continue };
        if discriminant_enums.contains(name) {
            continue;
        }
        let moved_enum = api.enums.iter().any(|e| &e.name == name && !e.is_clone && !e.is_copy);
        // Whether a configured opaque type or a bridge alias is `Clone` is not in the IR. ~keep
        let moved_struct = !config.opaque_types.contains_key(name)
            && !config
                .trait_bridges_for(Language::Ffi)
                .any(|bridge| bridge.type_alias.as_ref() == Some(name))
            && api
                .types
                .iter()
                .any(|t| &t.name == name && !t.is_clone && !t.is_copy && !t.is_trait && !t.binding_excluded);
        anyhow::ensure!(
            !(moved_enum || moved_struct),
            "the C ABI cannot pass `{name}` by value to `{item}`: derive `Clone` for `{name}`, \
             take `&{name}`, or add `{item}` to `[crates.ffi] exclude_functions`"
        );
    }
    Ok(())
}
