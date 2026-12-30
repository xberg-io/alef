//! Warns about the functions and methods a Rust binding leaves out because it cannot borrow one of
//! their parameters from its own value. See `codegen::borrow_shapes`.

use crate::codegen::borrow_shapes::{has_adapter, is_unlendable, mirrored_types};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, TypeDef};
use crate::core::validation::{ValidationCode, ValidationDiagnostic, ValidationSeverity};
use ahash::AHashMap;

pub(super) fn borrow_shape_diagnostics(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> Vec<ValidationDiagnostic> {
    let code = ValidationCode::UnsupportedBorrowShape.to_string();
    if config.suppress_validation_codes.contains(&code) {
        return Vec::new();
    }
    let dtos = mirrored_types(api);
    let mut diagnostics = Vec::new();
    for &language in languages {
        let Some((excluded_functions, excluded_types)) = exclusions(config, language) else {
            continue;
        };
        for function in api.functions.iter().filter(|f| !f.binding_excluded && !f.sanitized) {
            if excluded_functions.contains(&function.name) || has_adapter(config, None, &function.name) {
                continue;
            }
            let item = format!("function {}", function.name);
            diagnostics.extend(param_diagnostics(config, language, &item, &function.params, &dtos));
        }
        for typ in api.types.iter().filter(|t| !t.binding_excluded && !t.is_trait) {
            if excluded_types.contains(&typ.name) {
                continue;
            }
            for method in typ.methods.iter().filter(|m| !m.binding_excluded && !m.sanitized) {
                if !binds_method(language, typ, method) || has_adapter(config, Some(&typ.name), &method.name) {
                    continue;
                }
                let item = format!("method {}.{}", typ.name, method.name);
                diagnostics.extend(param_diagnostics(config, language, &item, &method.params, &dtos));
            }
        }
    }
    diagnostics
}

/// The excluded functions and types of a language whose binding calls the core crate from Rust, or
/// `None` for a language this check does not cover.
fn exclusions(config: &ResolvedCrateConfig, language: Language) -> Option<(&[String], &[String])> {
    macro_rules! lists {
        ($section:ident) => {
            config.$section.as_ref().map_or((&[][..], &[][..]), |c| {
                (c.exclude_functions.as_slice(), c.exclude_types.as_slice())
            })
        };
    }
    Some(match language {
        Language::Python => lists!(python),
        Language::Node => lists!(node),
        Language::Ruby => lists!(ruby),
        Language::Php => lists!(php),
        Language::Elixir => lists!(elixir),
        Language::Wasm => lists!(wasm),
        Language::R => lists!(r),
        _ => return None,
    })
}

/// Whether the backend calls the core method. A method it leaves out of the binding cannot break it.
fn binds_method(language: Language, typ: &TypeDef, method: &MethodDef) -> bool {
    match language {
        Language::Python | Language::Wasm | Language::Elixir => true,
        Language::Node => typ.is_opaque,
        Language::Ruby => !method.is_static,
        Language::Php => typ.is_opaque && !method.is_static,
        _ => false,
    }
}

fn param_diagnostics(
    config: &ResolvedCrateConfig,
    language: Language,
    item: &str,
    params: &[ParamDef],
    dtos: &AHashMap<&str, bool>,
) -> Vec<ValidationDiagnostic> {
    params
        .iter()
        .filter(|param| is_unlendable(param, dtos))
        .map(|param| {
            let spelled = param.original_type.as_deref().unwrap_or("a slice of references");
            let exclusion = if item.starts_with("function ") {
                format!("`[crates.{language}].exclude_functions`")
            } else {
                "`[crates.exclude].methods`".to_string()
            };
            ValidationDiagnostic {
                severity: ValidationSeverity::Warning,
                code: ValidationCode::UnsupportedBorrowShape,
                crate_name: config.name.clone(),
                language: Some(language),
                item_path: Some(item.to_string()),
                reason: format!(
                    "parameter `{}` is `{spelled}`, which the {language} binding cannot borrow from its own value, so the \
                     binding leaves the item out",
                    param.name
                ),
                suggested_fix: format!(
                    "take `&T`, `&[T]` or `Option` of either, make the type `Clone`, or exclude the item with {exclusion}"
                ),
                note: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
