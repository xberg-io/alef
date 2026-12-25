use heck::ToSnakeCase;

use crate::backends::ffi::gen_bindings::{LegacyParamEnv, legacy_param_marshalling};
use crate::backends::ffi::template_env::render;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{FunctionDef, ParamDef, TypeRef};

/// Generate `{prefix}_convert` — the real no-visitor implementation of the core `convert`
/// function.
///
/// When `visitor_callbacks = true`, the core `convert` function has a visitor parameter
/// that causes the IR to sanitize the function (marking it as unimplementable via the normal
/// codegen path). Instead of emitting a stub, the FFI generator calls this function to produce
/// a proper implementation that passes `None` for the visitor.
///
/// The generated function takes every parameter but the visitor and returns a C string or a
/// handle, marshalled like any other export.
pub fn gen_convert_no_visitor(
    prefix: &str,
    core_import: &str,
    bridge_cfg: Option<&TraitBridgeConfig>,
    function: Option<&FunctionDef>,
    env: &LegacyParamEnv<'_>,
) -> String {
    let Some(function) = function else {
        tracing::warn!(
            "gen_convert_no_visitor(ffi): visitor callbacks require a matching public function, skipping no-visitor wrapper"
        );
        return String::new();
    };
    let visitor_function = legacy_function_spec(prefix, function, core_import, bridge_cfg, env, "None");
    render(
        "ffi_visitor_no_callback_function.jinja",
        crate::alef_context! {
            prefix,
            fn_name => visitor_function.fn_name,
            params => visitor_function.ffi_params,
            return_type => visitor_function.return_type,
            fail_value => visitor_function.fail_value,
            ok_value => visitor_function.ok_value,
            param_conversions => visitor_function.param_conversions,
            call => visitor_function.call,
        },
    )
}

pub(super) struct LegacyVisitorFunctionSpec {
    pub(super) fn_name: String,
    pub(super) ffi_params: Vec<String>,
    pub(super) param_conversions: String,
    pub(super) return_type: &'static str,
    pub(super) fail_value: &'static str,
    pub(super) ok_value: &'static str,
    pub(super) call: String,
}

const STRING_OK_VALUE: &str = "match std::ffi::CString::new(result) {
            Ok(value) => value.into_raw(),
            Err(_) => {
                set_last_error(ALEF_FFI_INVALID_ARGUMENT_ERROR, \"Result contains a NUL byte\");
                std::ptr::null_mut()
            }
        }";

const HANDLE_OK_VALUE: &str = "match insert_handle(result) {
            Ok(handle) => handle,
            Err(error) => {
                set_handle_error(&error);
                0
            }
        }";

/// The export named after `func`, passing `bridge_arg` for the bridge parameter. The return type
/// is a `String` or a named type, which `lib_rs` checks before asking.
fn legacy_function_spec(
    prefix: &str,
    func: &FunctionDef,
    core_import: &str,
    bridge_cfg: Option<&TraitBridgeConfig>,
    env: &LegacyParamEnv<'_>,
    bridge_arg: &str,
) -> LegacyVisitorFunctionSpec {
    let (return_type, fail_value, ok_value) = match func.return_type {
        TypeRef::String => ("*mut std::ffi::c_char", "std::ptr::null_mut()", STRING_OK_VALUE),
        _ => ("AlefHandle", "0", HANDLE_OK_VALUE),
    };
    let params = func
        .params
        .iter()
        .filter(|param| !is_bridge_param(param, bridge_cfg))
        .cloned()
        .collect::<Vec<_>>();
    let marshalled = legacy_param_marshalling(&params, &func.return_type, return_type, core_import, env);
    let mut own_args = marshalled.call_args.into_iter();
    let call_args = func
        .params
        .iter()
        .map(|param| {
            if is_bridge_param(param, bridge_cfg) {
                bridge_arg.to_string()
            } else {
                own_args.next().expect("one argument per marshalled parameter")
            }
        })
        .collect::<Vec<_>>();

    LegacyVisitorFunctionSpec {
        fn_name: format!("{}_{}", prefix, func.name.to_snake_case()),
        ffi_params: marshalled.ffi_params,
        param_conversions: marshalled.conversions,
        return_type,
        fail_value,
        ok_value,
        call: format!(
            "    match {core_import}::{function_name}({call_args}) {{",
            function_name = func.name,
            call_args = call_args.join(", "),
        ),
    }
}

pub(super) fn visitor_function_spec(
    prefix: &str,
    func: &FunctionDef,
    core_import: &str,
    bridge_cfg: Option<&TraitBridgeConfig>,
    env: &LegacyParamEnv<'_>,
) -> LegacyVisitorFunctionSpec {
    let mut spec = legacy_function_spec(prefix, func, core_import, bridge_cfg, env, "visitor_handle");
    spec.fn_name.push_str("_with_visitor");
    spec
}

pub(super) fn named_type_ref(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => named_type_ref(inner),
        _ => None,
    }
}

fn is_bridge_param(param: &ParamDef, bridge_cfg: Option<&TraitBridgeConfig>) -> bool {
    let Some(bridge_cfg) = bridge_cfg else {
        return false;
    };
    bridge_cfg.param_name.as_deref() == Some(param.name.as_str())
        || bridge_cfg.type_alias.as_deref() == named_type_ref(&param.ty)
}

pub(super) fn visitor_options_param<'a>(
    func: &'a FunctionDef,
    bridge_cfg: Option<&TraitBridgeConfig>,
) -> Option<&'a ParamDef> {
    if let Some(options_type) = bridge_cfg.and_then(|cfg| cfg.options_type.as_deref()) {
        return func
            .params
            .iter()
            .find(|param| named_type_ref(&param.ty) == Some(options_type));
    }
    func.params
        .iter()
        .find(|param| !is_bridge_param(param, bridge_cfg) && named_type_ref(&param.ty).is_some())
}
