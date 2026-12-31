//! Warns about the functions and methods a Rust binding leaves out because it cannot borrow one of
//! their parameters from its own value. See `codegen::borrow_shapes`.

use crate::codegen::borrow_shapes::omissions;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, ParamDef};
use crate::core::validation::{ValidationCode, ValidationDiagnostic, ValidationSeverity};

pub(super) fn borrow_shape_diagnostics(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> Vec<ValidationDiagnostic> {
    let code = ValidationCode::UnsupportedBorrowShape.to_string();
    if config.suppress_validation_codes.contains(&code) {
        return Vec::new();
    }
    let omitted = omissions(api, config);
    let mut diagnostics = Vec::new();
    for &language in languages {
        let Some((excluded_functions, excluded_types)) = exclusions(config, language) else {
            continue;
        };
        for omission in &omitted {
            let item = match omission.owner {
                Some(owner) if excluded_types.iter().any(|t| t == owner) => continue,
                Some(owner) => format!("method {owner}.{}", omission.name),
                None if excluded_functions.iter().any(|f| f == omission.name) => continue,
                None => format!("function {}", omission.name),
            };
            for param in &omission.params {
                diagnostics.push(diagnostic(config, language, &item, param));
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

fn diagnostic(config: &ResolvedCrateConfig, language: Language, item: &str, param: &ParamDef) -> ValidationDiagnostic {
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
            "take `&T`, `&[T]` or `Option` of either, make the type `Clone`, give a type with lifetimes a static constructor with a parameter named after each field, or \
             exclude the item with {exclusion}"
        ),
        note: None,
    }
}

#[cfg(test)]
mod tests;
