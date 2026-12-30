//! Warns about the borrowed parameter shapes a Rust binding cannot produce from its own value. It is
//! not an error: a backend may still leave such an item out, so the crate it writes can build.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, TypeDef, TypeRef};
use crate::core::validation::{ValidationCode, ValidationDiagnostic, ValidationSeverity};
use ahash::AHashSet;

pub(super) fn borrow_shape_diagnostics(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> Vec<ValidationDiagnostic> {
    let code = ValidationCode::UnsupportedBorrowShape.to_string();
    if config.suppress_validation_codes.contains(&code) {
        return Vec::new();
    }
    let dtos: AHashSet<&str> = api
        .types
        .iter()
        .filter(|typ| !typ.is_opaque && !typ.is_trait)
        .map(|typ| typ.name.as_str())
        .chain(api.enums.iter().map(|item| item.name.as_str()))
        .collect();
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

fn has_adapter(config: &ResolvedCrateConfig, owner: Option<&str>, name: &str) -> bool {
    config
        .adapters
        .iter()
        .any(|adapter| adapter.name == name && adapter.owner_type.as_deref() == owner)
}

fn param_diagnostics(
    config: &ResolvedCrateConfig,
    language: Language,
    item: &str,
    params: &[ParamDef],
    dtos: &AHashSet<&str>,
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
                     generated crate may not compile or the item may be a stub",
                    param.name
                ),
                suggested_fix: format!(
                    "take `&T`, `&[T]`, `Option` of either, or `&Vec<T>`, or exclude the item with {exclusion}"
                ),
                note: None,
            }
        })
        .collect()
}

/// Whether `param` borrows through a pointer or `Option`, borrows references to structs or enums, is
/// an `Option<&Vec<_>>` of them, or demands `'static`. Strings, chars, structs and enums are judged.
fn is_unlendable(param: &ParamDef, dtos: &AHashSet<&str>) -> bool {
    if !param.is_ref || param.is_mut || param.sanitized || param.newtype_wrapper.is_some() {
        return false;
    }
    let (element, is_vec) = match &param.ty {
        TypeRef::Vec(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let is_dto = match element {
        TypeRef::Named(name) if dtos.contains(name.as_str()) => true,
        TypeRef::String | TypeRef::Char if is_vec => false,
        _ => return false,
    };
    let Some(source) = param.original_type.as_deref() else {
        return is_dto && is_vec && param.vec_inner_is_ref;
    };
    let Ok(parsed) = syn::parse_str::<syn::Type>(source) else {
        return false;
    };
    let syn::Type::Reference(reference) = generic_argument(&parsed, "Option").unwrap_or(&parsed) else {
        return false;
    };
    if is_static(reference) {
        return true;
    }
    let item = match reference.elem.as_ref() {
        syn::Type::Slice(slice) if is_vec => slice.elem.as_ref(),
        target => match generic_argument(target, "Vec") {
            Some(_) if is_dto && is_vec && param.optional => return true,
            Some(item) if is_vec => item,
            _ => target,
        },
    };
    match item {
        syn::Type::Reference(inner) => is_dto || is_static(inner),
        _ => ["Box", "Arc", "Rc", "Option"]
            .iter()
            .any(|wrapper| generic_argument(item, wrapper).is_some()),
    }
}

fn is_static(reference: &syn::TypeReference) -> bool {
    reference
        .lifetime
        .as_ref()
        .is_some_and(|lifetime| lifetime.ident == "static")
}

/// The type argument of `ty` when it is spelled `wrapper<T>`.
fn generic_argument<'a>(ty: &'a syn::Type, wrapper: &str) -> Option<&'a syn::Type> {
    let syn::Type::Path(path) = ty else { return None };
    let segment = path.path.segments.last().filter(|segment| segment.ident == wrapper)?;
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    arguments.args.iter().find_map(|argument| match argument {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    })
}

#[cfg(test)]
mod tests;
