use super::call_args::{is_bytes_param, napi_newtype_param_bindings};
use crate::core::ir::{CoreWrapper, ParamDef};

/// Generate let bindings for napi::Buffer parameters that need conversion to Vec<u8>.
///
/// NAPI gives us `napi::Buffer`, which dereferences to `[u8]`, so a borrowed parameter can cross
/// the call directly as `&buffer` / `buffer.as_deref()`. Only an async call needs the owned copy:
/// the JS value can be reclaimed while the future is suspended. A borrowed `bytes::Bytes` is copied
/// as well, since `Buffer` converts into neither `Vec<u8>` nor `Bytes`. ~keep
pub(super) fn gen_napi_buffer_conversion_bindings(params: &[ParamDef], copy_borrowed: bool) -> String {
    let mut bindings = String::new();
    for p in params {
        if is_bytes_param(&p.ty) && (copy_borrowed || !p.is_ref || p.core_wrapper == CoreWrapper::Bytes) {
            let template = if p.optional {
                "buffer_conversion_binding_optional.jinja"
            } else {
                "buffer_conversion_binding.jinja"
            };
            bindings.push_str(&crate::backends::napi::template_env::render(
                template,
                crate::alef_context! {
                    param_name => &p.name,
                },
            ));
        }
    }
    bindings
}

/// Every `let` a delegated method needs ahead of its core call: the same `Buffer` copy free
/// functions make (`Buffer` converts into neither `Vec<u8>` nor `Bytes`), then the newtype rewrap.
pub(in crate::backends::napi::gen_bindings) fn napi_method_param_bindings(
    params: &[ParamDef],
    is_async: bool,
) -> String {
    let mut bindings = gen_napi_buffer_conversion_bindings(params, is_async);
    bindings.push_str(&napi_newtype_param_bindings(params));
    bindings
}
