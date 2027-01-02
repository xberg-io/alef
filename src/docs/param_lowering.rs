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

pub(crate) fn elixir_shape(params: &[ParamDef], api: &ApiSurface) -> crate::backends::rustler::ElixirParamShape {
    crate::backends::rustler::elixir_param_shape(params, &api.types)
}

pub(crate) fn param_is_optional(params: &[ParamDef], index: usize, lang: Language, api: &ApiSurface) -> bool {
    let param = &params[index];
    match lang {
        Language::Dart => dart_param_is_optional(param, api),
        Language::Elixir => elixir_shape(params, api).optional[index],
        _ => param.optional,
    }
}
