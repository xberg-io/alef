//! Parameter names a generated Java body already declares.
//!
//! Java rejects a local or catch parameter that repeats a parameter name, so a host method with a
//! parameter called `e` or `arena` did not compile (#1272). Java has no named arguments, so the
//! parameter is renamed once, on the surface every emitter reads.

use crate::core::ir::{ApiSurface, ParamDef};
use heck::ToLowerCamelCase;

/// Locals and catch parameters of generated method bodies, as `javac` reports them.
const DECLARED_BY_BODIES: &[&str] = &[
    "arena",
    "cleanupFailure",
    "e",
    "ex",
    "failure",
    "handle",
    "nativeResources",
    "operationFailure",
    "primitiveResult",
    "result",
    "resultPtr",
];

pub(super) fn rename_reserved_parameters(api: &ApiSurface) -> ApiSurface {
    let mut api = api.clone();
    let functions = api.functions.iter_mut().flat_map(|function| &mut function.params);
    let methods = api
        .types
        .iter_mut()
        .flat_map(|typ| &mut typ.methods)
        .chain(api.enums.iter_mut().flat_map(|en| &mut en.methods))
        .chain(api.errors.iter_mut().flat_map(|error| &mut error.methods))
        .flat_map(|method| &mut method.params);
    functions.chain(methods).for_each(rename);
    for service in &mut api.services {
        service
            .entrypoints
            .iter_mut()
            .flat_map(|entry| &mut entry.params)
            .for_each(rename);
        service
            .registrations
            .iter_mut()
            .flat_map(|registration| &mut registration.metadata_params)
            .for_each(rename);
    }
    api
}

fn rename(param: &mut ParamDef) {
    if DECLARED_BY_BODIES.contains(&param.name.to_lower_camel_case().as_str()) {
        param.name.push_str("_value");
    }
}
