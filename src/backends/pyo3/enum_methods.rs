//! Which inherent methods of a data enum the PyO3 wrapper exposes.
//!
//! The bindings and the `.pyi` stubs both take their list from here.

use crate::codegen::generators::{collect_pyo3_variant_constructors, dict_getter_py_name, enum_has_data_variants};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EnumDef, MethodDef, ReceiverKind, TypeRef};
use ahash::AHashSet;

/// The methods of `enum_def` that compile against its wrapper, under Python names that no variant
/// accessor or constructor already takes. Fieldless enums get none: the public package publishes
/// them as a `StrEnum`, which the methods of the native class would not reach. ~keep
pub(super) fn exposed_enum_methods<'a>(
    enum_def: &'a EnumDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<&'a MethodDef> {
    if !enum_has_data_variants(enum_def) {
        return Vec::new();
    }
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

    enum_def
        .methods
        .iter()
        .filter(|method| {
            let receiver_fits = match method.receiver {
                None => method.is_static,
                Some(ReceiverKind::Ref) => true,
                Some(ReceiverKind::Owned) => enum_def.is_clone,
                Some(ReceiverKind::RefMut) => false,
            };
            receiver_fits
                && !method.binding_excluded
                && !method.is_async
                && (method.cfg.is_none() || is_host_enum)
                && !taken.contains(&crate::core::keywords::python_ident(&method.name))
                && !crate::backends::pyo3::gen_stubs::SHADOWABLE_BUILTIN_TYPES.contains(&method.name.as_str())
                && method.params.iter().all(|p| names_no_type(&p.ty))
                && crate::codegen::shared::can_auto_delegate(method, &AHashSet::new())
                && returns.allows(&method.return_type, method.returns_ref || method.returns_cow)
        })
        .collect()
}

fn names_no_type(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) => false,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => names_no_type(inner),
        TypeRef::Map(key, value) => names_no_type(key) && names_no_type(value),
        _ => true,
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
            other => names_no_type(other),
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
