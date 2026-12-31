//! Ruby signatures make every parameter after an optional one optional too, so a wrapper refuses a
//! `nil` for one the core requires.

use crate::core::ir::ParamDef;

/// `let` statements unwrapping each such parameter of `params` not listed in `decoded`, or raising
/// `ArgumentError`. `decoded` names the parameters the wrapper already decodes to a value.
pub(super) fn require_promoted(params: &[ParamDef], decoded: impl Fn(&ParamDef) -> bool) -> String {
    params
        .iter()
        .enumerate()
        .filter(|(index, param)| crate::codegen::shared::is_promoted_optional(params, *index) && !decoded(param))
        .map(|(_, param)| {
            format!(
                "let {name} = {name}.ok_or_else(|| magnus::Error::new(unsafe {{ magnus::Ruby::get_unchecked() }}\
                 .exception_arg_error(), \"missing required parameter '{name}'\"))?;\n        ",
                name = param.name
            )
        })
        .collect()
}
