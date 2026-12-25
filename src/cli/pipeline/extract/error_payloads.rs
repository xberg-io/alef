//! `thiserror` enums stored in data.
//!
//! An error enum is bound as an exception type, which cannot be used as a value. One that is
//! never returned as an error is therefore bound as a plain enum instead. One that is returned
//! stays an exception, and error variants wrapping it keep only their message. ~keep

use ahash::AHashSet;

use crate::core::ir::{ApiSurface, ErrorDef, FieldDef, MethodDef, ParamDef, TypeRef};

/// Names of the error enums that bindings receive as data and never as a returned error.
///
/// An enum in an exception hierarchy stays an exception.
pub(super) fn payload_only_errors(api: &ApiSurface) -> AHashSet<String> {
    let thrown = thrown_names(api);
    let parents: AHashSet<&str> = api
        .errors
        .iter()
        .filter_map(|error| error.exception_base.as_deref())
        .map(short_name)
        .collect();
    api.errors
        .iter()
        .filter(|error| {
            !error.binding_excluded
                && error.exception_base.is_none()
                && !parents.contains(error.name.as_str())
                && !thrown.contains(error.name.as_str())
                && is_stored(api, &error.name)
        })
        .map(|error| error.name.clone())
        .collect()
}

/// Skip each error-variant field that holds another error enum, which is still an exception
/// after [`payload_only_errors`] were rebound. The wrapping variant keeps its message.
pub(super) fn exclude_wrapped_exceptions(api: &mut ApiSurface) {
    let errors: Vec<(String, String)> = api
        .errors
        .iter()
        .map(|error| (error.name.clone(), crate_root(&error.rust_path)))
        .collect();
    for field in api
        .errors
        .iter_mut()
        .flat_map(|error| &mut error.variants)
        .flat_map(|variant| &mut variant.fields)
    {
        let wraps_error = errors
            .iter()
            .any(|(name, root)| field.ty.references_named(name) && comes_from(field, root));
        if wraps_error && !field.binding_excluded {
            field.binding_excluded = true;
            field.binding_exclusion_reason = Some("wrapped error enum bound as an exception".to_string());
        }
    }
}

fn short_name(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

fn crate_root(path: &str) -> String {
    path.split("::").next().unwrap_or(path).replace('-', "_")
}

/// Whether the field's declared path can name a type of `root`, rather than a same-named foreign one.
fn comes_from(field: &FieldDef, root: &str) -> bool {
    field.type_rust_path.as_deref().is_none_or(|path| {
        let declared = crate_root(path);
        !path.contains("::") || declared == root || declared == "crate"
    })
}

fn methods(api: &ApiSurface) -> impl Iterator<Item = &MethodDef> {
    let of_types = api
        .types
        .iter()
        .filter(|typ| !typ.binding_excluded)
        .flat_map(|typ| &typ.methods);
    of_types
        .chain(api.errors.iter().flat_map(|error| &error.methods))
        .filter(|method| !method.binding_excluded)
}

fn thrown_names(api: &ApiSurface) -> AHashSet<&str> {
    api.functions
        .iter()
        .filter(|function| !function.binding_excluded)
        .filter_map(|function| function.error_type.as_deref())
        .chain(methods(api).filter_map(|method| method.error_type.as_deref()))
        .map(short_name)
        .collect()
}

fn is_stored(api: &ApiSurface, name: &str) -> bool {
    let live_field = |field: &FieldDef| !field.binding_excluded && field.ty.references_named(name);
    let signature = |params: &[ParamDef], return_type: &TypeRef| {
        params.iter().any(|param| param.ty.references_named(name)) || return_type.references_named(name)
    };
    let other_error = |error: &&ErrorDef| !error.binding_excluded && error.name != name;

    api.types
        .iter()
        .filter(|typ| !typ.binding_excluded)
        .any(|typ| typ.fields.iter().any(live_field))
        || api
            .enums
            .iter()
            .filter(|item| !item.binding_excluded)
            .flat_map(|item| &item.variants)
            .filter(|variant| !variant.binding_excluded)
            .any(|variant| variant.fields.iter().any(live_field))
        || api
            .errors
            .iter()
            .filter(other_error)
            .flat_map(|error| &error.variants)
            .any(|variant| variant.fields.iter().any(live_field))
        || api
            .functions
            .iter()
            .filter(|function| !function.binding_excluded)
            .any(|function| signature(&function.params, &function.return_type))
        || methods(api).any(|method| signature(&method.params, &method.return_type))
}
