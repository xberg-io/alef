//! Which inherent methods of a data enum the PyO3 wrapper exposes.
//!
//! The bindings and the `.pyi` stubs both take their list from here.

use crate::codegen::generators::{collect_pyo3_variant_constructors, dict_getter_py_name, enum_has_data_variants};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EnumDef, MethodDef, ReceiverKind, TypeRef};
use ahash::AHashSet;

/// The methods of `enum_def` that compile against its wrapper, under Python names that no variant
/// accessor or constructor already takes.
pub(super) fn exposed_enum_methods<'a>(
    enum_def: &'a EnumDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<&'a MethodDef> {
    enum_methods(enum_def, api, config)
        .into_iter()
        .filter_map(|(method, skipped)| skipped.is_none().then_some(method))
        .collect()
}

/// Warn about every public method of `enum_def` the Python package leaves out, other than those
/// the source or the configuration excluded on purpose.
pub(super) fn warn_skipped_enum_methods(enum_def: &EnumDef, api: &ApiSurface, config: &ResolvedCrateConfig) {
    for (method, skipped) in enum_methods(enum_def, api, config) {
        if let Some(reason) = skipped {
            tracing::warn!(
                "method `{}::{}` is not bound: {reason}",
                enum_def.rust_path,
                method.name
            );
        }
    }
}

/// Every method worth reporting, with the reason it is left out. Fieldless enums get none: the
/// public package publishes them as a `StrEnum`, which the methods of the native class would not
/// reach. ~keep
fn enum_methods<'a>(
    enum_def: &'a EnumDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<(&'a MethodDef, Option<String>)> {
    let core_import = config.core_import_name();
    let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(&core_import, &enum_def.rust_path);
    let absent = crate::backends::pyo3::gen_bindings::binding_exclusions::pyclass_absent_type_names(
        config,
        &api.types,
        &api.errors,
    );
    let mut taken: AHashSet<String> = ["new", "to_json"].map(str::to_string).into();
    taken.extend(enum_def.variants.iter().map(|v| dict_getter_py_name(enum_def, v)));
    taken.extend(
        collect_pyo3_variant_constructors(enum_def)
            .into_iter()
            .map(|c| c.snake_name),
    );
    taken.extend(enum_def.serde_tag.clone());
    let returns = Returnable {
        enum_def,
        api,
        absent: &absent,
    };

    let errors: AHashSet<&str> = api.errors.iter().map(|e| e.name.as_str()).collect();
    let reason = |method: &MethodDef| -> Option<&'static str> {
        let receiver_fits = match method.receiver {
            None => method.is_static,
            Some(ReceiverKind::Ref) => true,
            Some(ReceiverKind::Owned) => enum_def.is_clone,
            Some(ReceiverKind::RefMut) => false,
        };
        let displays = |error: &String| {
            let name = error.rsplit("::").next().unwrap_or(error);
            matches!(error.as_str(), "String" | "&str" | "anyhow::Error") || errors.contains(name)
        };
        let checks = [
            (
                enum_has_data_variants(enum_def),
                "fieldless enums have no methods in Python",
            ),
            (receiver_fits, "the wrapper cannot provide its receiver"),
            (!method.is_async, "async methods are not supported on enums"),
            (
                method.cfg.is_none() || is_host_enum,
                "it is gated in a crate the binding cannot gate on",
            ),
            (
                !taken.contains(&crate::core::keywords::python_ident(&method.name)),
                "its Python name is taken by the class",
            ),
            (
                !crate::backends::pyo3::gen_stubs::SHADOWABLE_BUILTIN_TYPES.contains(&method.name.as_str()),
                "its name shadows a Python builtin type",
            ),
            (
                method.params.iter().all(|p| is_plain(&p.ty)),
                "a parameter type is not supported",
            ),
            (
                crate::codegen::shared::can_auto_delegate(method, &AHashSet::new()),
                "its signature cannot be delegated",
            ),
            (
                returns.allows(&method.return_type, method.returns_ref || method.returns_cow),
                "its return type is not supported",
            ),
            (
                method.error_type.as_ref().is_none_or(displays),
                "its error type is not known to implement Display",
            ),
        ];
        checks.into_iter().find_map(|(holds, why)| (!holds).then_some(why))
    };

    enum_def
        .methods
        .iter()
        .filter_map(|method| match &method.binding_exclusion_reason {
            Some(why) if why.starts_with("unsupported signature") => Some((method, Some(why.clone()))),
            _ if method.binding_excluded => None,
            _ => Some((method, reason(method).map(str::to_string))),
        })
        .collect()
}

/// Whether `ty` is built only from the types a wrapper passes through as they are.
fn is_plain(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Bytes | TypeRef::Unit => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => is_plain(inner),
        _ => false,
    }
}

struct Returnable<'a> {
    enum_def: &'a EnumDef,
    api: &'a ApiSurface,
    absent: &'a AHashSet<String>,
}

impl Returnable<'_> {
    /// Whether the wrapper can return `ty`: every named type needs a class and a conversion from
    /// core, and a borrowed one must be cloneable.
    fn allows(&self, ty: &TypeRef, borrowed: bool) -> bool {
        match ty {
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => self.allows(inner, borrowed),
            TypeRef::Named(name) => self.allows_named(name, borrowed),
            other => is_plain(other),
        }
    }

    fn allows_named(&self, name: &str, borrowed: bool) -> bool {
        if name == self.enum_def.name {
            return !borrowed || self.enum_def.is_clone;
        }
        if self.absent.contains(name) {
            return false;
        }
        if let Some(e) = self.api.enums.iter().find(|e| e.name == name) {
            return !e.variants.is_empty() && (!borrowed || e.is_clone);
        }
        let core_to_binding = crate::codegen::conversions::core_to_binding_convertible_types(self.api, &[]);
        self.api.types.iter().any(|t| {
            t.name == name
                && !t.is_trait
                && (!borrowed || t.is_clone)
                && (t.is_opaque || crate::codegen::conversions::core_to_binding_from_impl_emitted(t, &core_to_binding))
        })
    }
}
