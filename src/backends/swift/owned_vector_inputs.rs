//! swift-bridge moves an owned opaque argument into Rust, which leaves the caller's Swift object
//! dead. The facade therefore hands the bridge a clone of each `Clone` argument, single or inside
//! an array. A type that is not `Clone` stays move-once.

use crate::core::backend::GeneratedFile;
use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};
use heck::ToSnakeCase;
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Serialize)]
pub(crate) struct OwnedInputType {
    pub name: String,
    pub clone_function: String,
    pub swift_clone_function: String,
    pub is_clone: bool,
    pub is_copy: bool,
    pub cfg: Option<String>,
}

pub(crate) fn element(param: &ParamDef) -> Option<&str> {
    if param.vec_inner_is_ref {
        return None;
    }
    let ty = match &param.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    match ty {
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// The type of a single (`T` or `Option<T>`) argument the bridge may take ownership of. A `&mut`
/// argument is excluded: mutating a clone would silently drop the caller's update.
pub(crate) fn single(param: &ParamDef) -> Option<&str> {
    if param.is_mut || param.newtype_wrapper.is_some() {
        return None;
    }
    let ty = match &param.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    match ty {
        TypeRef::Named(name) => Some(name),
        _ => None,
    }
}

/// Every type a facade function, client method or streaming adapter takes as a single argument.
fn single_argument_types<'a>(
    api: &'a ApiSurface,
    config: &'a ResolvedCrateConfig,
    exclude_functions: &HashSet<String>,
) -> HashSet<&'a str> {
    let functions = api
        .functions
        .iter()
        .filter(|function| !function.binding_excluded && !exclude_functions.contains(&function.name))
        .flat_map(|function| function.params.iter())
        .filter_map(single);
    let methods = api
        .types
        .iter()
        .filter(|ty| {
            config
                .swift
                .as_ref()
                .is_some_and(|swift| swift.client_constructor_body.contains_key(&ty.name))
        })
        .flat_map(|ty| ty.methods.iter())
        .filter(|method| !method.sanitized && !method.is_static)
        .flat_map(|method| method.params.iter())
        .filter_map(single);
    let adapters = config
        .adapters
        .iter()
        .filter(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming))
        .filter(|adapter| !adapter.skip_languages.iter().any(|language| language == "swift"))
        .flat_map(|adapter| adapter.params.iter())
        .map(|param| param.ty.rsplit("::").next().unwrap_or(&param.ty));
    functions.chain(methods).chain(adapters).collect()
}

pub(crate) fn collect(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    exclude_types: &HashSet<String>,
    exclude_functions: &HashSet<String>,
    is_dto: impl Fn(&str) -> bool,
) -> Vec<OwnedInputType> {
    let used: HashSet<&str> = api
        .functions
        .iter()
        .filter(|function| !function.binding_excluded && !exclude_functions.contains(&function.name))
        .flat_map(|function| function.params.iter())
        .filter_map(element)
        .collect();
    let singles = single_argument_types(api, config, exclude_functions);
    let mut inputs: Vec<_> = api
        .types
        .iter()
        .filter(|ty| !ty.is_trait && !ty.binding_excluded && !exclude_types.contains(&ty.name))
        .filter(|ty| used.contains(ty.name.as_str()) || (ty.is_clone && singles.contains(ty.name.as_str())))
        .filter(|ty| !is_dto(&ty.name))
        // A capsule type is a native host type on the Swift side, not a bridge object. ~keep
        .filter(|ty| {
            !config
                .swift
                .as_ref()
                .is_some_and(|swift| swift.capsule_types.contains_key(&ty.name))
        })
        .map(|ty| OwnedInputType {
            name: ty.name.clone(),
            clone_function: format!("__alef_clone_{}", ty.name.to_snake_case()),
            swift_clone_function: format!("__alefClone{}", ty.name),
            is_clone: ty.is_clone,
            is_copy: ty.is_copy,
            cfg: ty.cfg.clone(),
        })
        .collect();
    inputs.sort_by(|left, right| left.name.cmp(&right.name));
    inputs
}

pub(crate) fn externs(inputs: &[OwnedInputType]) -> String {
    super::template_env::render(
        "owned_vector_input_extern.rs.jinja",
        crate::alef_context! { inputs => inputs },
    )
}

pub(crate) fn implementations(inputs: &[OwnedInputType]) -> String {
    super::template_env::render(
        "owned_vector_input_clone.rs.jinja",
        crate::alef_context! { inputs => inputs },
    )
}

pub(crate) fn swift_file(inputs: &[OwnedInputType], sources: &Path) -> Option<GeneratedFile> {
    if inputs.is_empty() {
        return None;
    }
    Some(GeneratedFile {
        path: sources.join("ZSwiftOwnedVectorInputs.swift"),
        content: super::template_env::render(
            "owned_vector_inputs.swift.jinja",
            crate::alef_context! {
                inputs => inputs, header => crate::core::hash::SELF_MARKING_HEADER_LINE,
            },
        ),
        generated_header: false,
    })
}

pub(crate) fn conversion(param: &ParamDef, local: &str, swift_name: &str) -> String {
    super::template_env::render(
        "owned_vector_input_conversion.swift.jinja",
        crate::alef_context! {
            name => element(param).expect("qualified owned opaque vector"), local => local, parameter => swift_name,
            optional => param.optional || matches!(param.ty, TypeRef::Optional(_)),
        },
    )
    .trim_end()
    .to_string()
}

/// The statement binding `local` to a clone of the single argument `swift_name`.
pub(crate) fn single_conversion(param: &ParamDef, local: &str, swift_name: &str) -> String {
    if param.optional || matches!(param.ty, TypeRef::Optional(_)) {
        format!("let {local} = {swift_name}.map {{ $0.__alefOwnedVectorInput() }}")
    } else {
        format!("let {local} = {swift_name}.__alefOwnedVectorInput()")
    }
}
