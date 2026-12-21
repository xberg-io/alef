use crate::core::config::Language;
use crate::core::ir::{ApiSurface, ParamDef};

pub(crate) fn dart_param_is_optional(param: &ParamDef, api: &ApiSurface) -> bool {
    if param.optional {
        return true;
    }
    match &param.ty {
        crate::core::ir::TypeRef::Named(name) => {
            crate::backends::dart::config_param_is_named_optional(&param.name, name, &api.types, &api.enums)
        }
        _ => false,
    }
}

/// `bridged` is [`crate::backends::rustler::elixir_has_bridged_param`] for `params`.
pub(crate) fn elixir_shape(
    params: &[ParamDef],
    api: &ApiSurface,
    bridged: bool,
) -> crate::backends::rustler::ElixirParamShape {
    crate::backends::rustler::elixir_param_shape(params, api, bridged)
}

pub(crate) fn param_is_optional(params: &[ParamDef], index: usize, lang: Language, api: &ApiSurface) -> bool {
    let param = &params[index];
    match lang {
        Language::Dart => dart_param_is_optional(param, api),
        // A bridge changes how arguments are passed, not which of them may be omitted.
        Language::Elixir => elixir_shape(params, api, false).optional[index],
        _ => param.optional,
    }
}
