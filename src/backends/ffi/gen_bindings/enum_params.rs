//! Enums some C ABI caller passes in as a handle, which therefore need `_from_json` and `_free`.

use ahash::AHashSet;

use crate::core::ir::{ApiSurface, ParamDef, ServiceDef, TypeRef, WrapperConstructorArg};

/// Every enum in a parameter position: free functions, type methods and the service API.
///
/// Fieldless `Copy` enums stay out: they cross as a scalar `int32_t` and get `from_i32`/`from_str`
/// instead, never a handle-returning `from_json`. A `Copy` enum carrying data is built from JSON
/// like any data enum. ~keep
pub(super) fn enum_pointer_params(
    api: &ApiSurface,
    ffi_param_enums: &AHashSet<String>,
    ffi_exclude_set: &AHashSet<&str>,
) -> AHashSet<String> {
    let scalar_named_enums: AHashSet<String> = crate::backends::ffi::type_map::scalar_c_abi_named_types(api)
        .intersection(ffi_param_enums)
        .cloned()
        .collect();
    let functions = api
        .functions
        .iter()
        .filter(|func| !ffi_exclude_set.contains(func.name.as_str()))
        .flat_map(|func| &func.params);
    let methods = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .flat_map(|typ| &typ.methods)
        .flat_map(|method| &method.params);
    functions
        .chain(methods)
        .chain(api.services.iter().flat_map(service_params))
        .filter_map(|param| match &param.ty {
            TypeRef::Named(name) => Some(name),
            TypeRef::Optional(inner) => match inner.as_ref() {
                TypeRef::Named(name) => Some(name),
                _ => None,
            },
            _ => None,
        })
        .filter(|name| api.enums.iter().any(|e| &e.name == *name) && !scalar_named_enums.contains(*name))
        .cloned()
        .collect()
}

fn service_params(service: &ServiceDef) -> impl Iterator<Item = &ParamDef> {
    let configurators = service.configurators.iter().flat_map(|method| &method.params);
    let metadata = service.registrations.iter().flat_map(|reg| &reg.metadata_params);
    let variants = service
        .registrations
        .iter()
        .flat_map(|reg| &reg.variants)
        .filter_map(|variant| variant.wrapper_call.as_ref())
        .flat_map(|call| &call.args)
        .filter_map(|arg| match arg {
            WrapperConstructorArg::Free { param } => Some(param),
            _ => None,
        });
    let entrypoints = service.entrypoints.iter().flat_map(|entrypoint| &entrypoint.params);
    configurators.chain(metadata).chain(variants).chain(entrypoints)
}
