//! Parameter marshalling for the function-parameter visitor wrappers, which take and release the
//! same values as every other export.

use ahash::{AHashMap, AHashSet};

use super::functions::{
    ParamConversionContext, gen_param_conversion_with_enums, handle_requests, param_has_explicit_newtype,
    presence_call_arg, released_params, render_handle_release,
};
use crate::core::ir::{ParamDef, TypeRef};

/// The type facts the marshalling reads.
pub(crate) struct LegacyParamEnv<'a> {
    pub(crate) path_map: &'a AHashMap<String, String>,
    /// The enums that cross the C ABI as a discriminant.
    pub(crate) enum_names: &'a AHashSet<String>,
    pub(crate) clone_types: &'a AHashSet<String>,
}

pub(crate) struct LegacyParams {
    /// The C declarations.
    pub(crate) ffi_params: Vec<String>,
    /// The statements binding each core argument.
    pub(crate) conversions: String,
    /// One core call argument per parameter.
    pub(crate) call_args: Vec<String>,
}

pub(crate) fn legacy_param_marshalling(
    params: &[ParamDef],
    return_type: &TypeRef,
    ffi_return_type: &str,
    core_import: &str,
    env: &LegacyParamEnv<'_>,
) -> LegacyParams {
    let mut ffi_params = Vec::new();
    for param in params {
        let c_type = crate::backends::ffi::type_map::c_param_type_with_paths_and_enums(
            &param.ty,
            core_import,
            env.path_map,
            env.enum_names,
            param.is_mut,
        );
        ffi_params.push(format!("{}: {c_type}", param.name));
        if matches!(param.ty, TypeRef::Bytes) {
            ffi_params.push(format!("{}_len: usize", param.name));
        }
    }

    let mut conversions = String::new();
    let requests = handle_requests(params, core_import, env.path_map, env.enum_names);
    if !requests.is_empty() {
        conversions.push_str(&crate::backends::ffi::template_env::render(
            "handle_acquisition.rs.jinja",
            crate::alef_context! {
                has_requests => true,
                requests => requests.join(",\n"),
                fail_ret => if matches!(return_type, TypeRef::String) {
                    "return std::ptr::null_mut();"
                } else {
                    "return 0;"
                },
                owned_handle => Option::<&str>::None,
                cancellable => false,
            },
        ));
    }
    let context = ParamConversionContext {
        has_error: true,
        is_bytes_result: false,
        return_type,
        ffi_return_type: Some(ffi_return_type),
        core_import,
        path_map: env.path_map,
        enum_names: env.enum_names,
        clone_types: env.clone_types,
    };
    for param in params {
        conversions.push_str(&gen_param_conversion_with_enums(param, &context));
        conversions.push('\n');
    }
    let released = released_params(params, env.enum_names, env.clone_types).collect::<Vec<_>>();
    render_handle_release(&mut conversions, &released);
    for param in params {
        if matches!(param.ty, TypeRef::Map(_, _))
            && !param.optional
            && param.is_ref
            && param.map_is_btree
            && !param_has_explicit_newtype(param)
        {
            conversions.push_str(&crate::backends::ffi::template_env::render(
                "ffi_btree_binding.jinja",
                crate::alef_context! {
                    btree => format!("{}_btree", param.name),
                    rs => format!("{}_rs", param.name),
                },
            ));
        }
    }

    LegacyParams {
        ffi_params,
        conversions,
        call_args: params.iter().map(presence_call_arg).collect(),
    }
}
