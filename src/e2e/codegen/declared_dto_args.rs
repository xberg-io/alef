//! Typing the untyped `json_object` arguments of a snippet from the core signature.

/// `args` with the DTO the core signature declares filled in as the `element_type` of each
/// `json_object` argument the configuration names no type for. A binding declares that
/// argument with the DTO class, so passing the fixture object as a map is a `TypeError`.
pub(crate) fn with_declared_dto_types(
    args: &[crate::e2e::config::ArgMapping],
    options_type: Option<&str>,
    target: crate::e2e::codegen::call_ir::TargetParams<'_>,
    type_defs: &[crate::core::ir::TypeDef],
) -> Vec<crate::e2e::config::ArgMapping> {
    let mut typed = args.to_vec();
    for (index, arg) in typed.iter_mut().enumerate() {
        if arg.arg_type != "json_object" || arg.element_type.is_some() || options_type.is_some() {
            continue;
        }
        arg.element_type = target
            .declared_type_name(&arg.name, index)
            .filter(|name| {
                type_defs
                    .iter()
                    .any(|def| def.name == *name && def.has_serde && !def.is_opaque && !def.is_trait)
            })
            .map(str::to_string);
    }
    typed
}
