//! Parameter names that Zig reserves.

use crate::core::ir::{ApiSurface, ParamDef};

/// Escape every parameter named after a Zig keyword. Zig calls are positional, so the name is
/// local to the generated wrapper.
pub(super) fn escape_keyword_params(api: &mut ApiSurface) {
    for function in &mut api.functions {
        escape(&mut function.params);
    }
    let methods = api.types.iter_mut().flat_map(|typ| typ.methods.iter_mut());
    for method in methods.chain(api.errors.iter_mut().flat_map(|error| error.methods.iter_mut())) {
        escape(&mut method.params);
    }
}

fn escape(params: &mut [ParamDef]) {
    for index in 0..params.len() {
        let Some(mut name) = crate::core::keywords::zig_safe_name(&params[index].name) else {
            continue;
        };
        while params.iter().any(|param| param.name == name) {
            name.push('_');
        }
        params[index].name = name;
    }
}
