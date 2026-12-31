//! Parameters named like a Python keyword.
//!
//! `from`, `class` or `lambda` are legal Rust parameter names that no Python source can spell, so a
//! `.pyi` or `api.py` using one does not parse (#1384). The parameter is renamed once, on the
//! surface every emitter reads, so the native signature, the stub and the facade agree.

use crate::core::ir::{ApiSurface, ParamDef};
use crate::core::keywords::python_safe_name;

pub(super) fn rename_keyword_parameters(api: &ApiSurface) -> ApiSurface {
    let mut api = api.clone();
    api.functions
        .iter_mut()
        .for_each(|function| rename(&mut function.params));
    api.types
        .iter_mut()
        .flat_map(|typ| &mut typ.methods)
        .chain(api.enums.iter_mut().flat_map(|en| &mut en.methods))
        .chain(api.errors.iter_mut().flat_map(|error| &mut error.methods))
        .for_each(|method| rename(&mut method.params));
    for service in &mut api.services {
        service
            .entrypoints
            .iter_mut()
            .for_each(|entry| rename(&mut entry.params));
        service
            .registrations
            .iter_mut()
            .for_each(|registration| rename(&mut registration.metadata_params));
    }
    api
}

fn rename(params: &mut [ParamDef]) {
    for index in 0..params.len() {
        let Some(mut safe) = python_safe_name(&params[index].name) else {
            continue;
        };
        while params.iter().any(|param| param.name == safe) {
            safe.push('_');
        }
        params[index].name = safe;
    }
}
