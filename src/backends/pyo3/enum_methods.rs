//! Which inherent methods of an enum the PyO3 wrapper exposes, and how each one crosses.
//!
//! The bindings, the `.pyi` stubs and the public-type wrappers all take their list from here.

use crate::backends::pyo3::value_traits::{exact_fieldless, fieldless_comparisons, rebuilds_exactly};
use crate::codegen::generators::{
    collect_pyo3_variant_constructors, dict_getter_py_name, enum_has_data_variants, type_needs_mutex,
    type_needs_tokio_mutex,
};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, CoreWrapper, EnumDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use ahash::AHashSet;

/// How the wrapper reaches the value a method is called on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Receiver {
    Static,
    Ref,
    Owned,
    /// `&mut self`: the method runs on a copy, which the wrapper returns.
    Mutate,
}

/// What a parameter's value is, below any `Option` and `Vec`.
#[derive(Debug, Clone, Copy)]
pub(super) enum Leaf<'a> {
    /// Passed as every other wrapper passes it.
    Plain,
    Char,
    Path,
    Json,
    /// A `dict` of scalars or strings, read in insertion order.
    Map(&'a TypeRef, &'a TypeRef),
    FieldlessEnum(&'a EnumDef),
    DataEnum(&'a EnumDef),
    /// A mirrored struct whose core value the binding value rebuilds without loss.
    Struct(&'a TypeDef),
    Opaque(&'a TypeDef),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Arg<'a> {
    pub(super) leaf: Leaf<'a>,
    pub(super) list: bool,
    pub(super) optional: bool,
}

/// How a method's result reaches Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Returned {
    /// The conversion every wrapper applies.
    Value,
    Char,
    Path,
    Json,
    /// A `dict` in the order the Rust map yields.
    Dict,
    /// A borrowed list of scalars or strings, copied into a `list`.
    Copied,
    /// The copy a `&mut self` method changed.
    Mutated,
}

pub(super) struct Binding<'a> {
    pub(super) method: &'a MethodDef,
    pub(super) receiver: Receiver,
    pub(super) args: Vec<Arg<'a>>,
    pub(super) returned: Returned,
}

/// The methods of `enum_def` that compile against its wrapper, under Python names that no variant
/// accessor or constructor already takes.
pub(super) fn bound_enum_methods<'a>(
    enum_def: &'a EnumDef,
    api: &'a ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<Binding<'a>> {
    enum_methods(enum_def, api, config)
        .into_iter()
        .filter_map(|(_, bound)| bound.ok())
        .collect()
}

/// The declarations of [`bound_enum_methods`], with the return type the wrapper gives each.
pub(super) fn exposed_enum_methods(
    enum_def: &EnumDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<MethodDef> {
    bound_enum_methods(enum_def, api, config)
        .into_iter()
        .map(|binding| {
            let mut method = binding.method.clone();
            if binding.returned == Returned::Mutated {
                method.return_type = TypeRef::Named(enum_def.name.clone());
            }
            method
        })
        .collect()
}

/// The types whose `From<binding>` conversion the enum methods call.
pub(super) fn conversion_inputs(api: &ApiSurface, config: &ResolvedCrateConfig) -> Vec<String> {
    let mut names = Vec::new();
    for enum_def in &api.enums {
        let bindings = bound_enum_methods(enum_def, api, config);
        let compared = matches!(fieldless_comparisons(enum_def, api, config), Ok(Some(_)));
        if compared || !enum_has_data_variants(enum_def) && bindings.iter().any(|b| b.receiver != Receiver::Static) {
            names.push(enum_def.name.clone());
        }
        for arg in bindings.iter().flat_map(|b| &b.args) {
            match arg.leaf {
                Leaf::FieldlessEnum(e) => names.push(e.name.clone()),
                Leaf::Struct(t) => names.push(t.name.clone()),
                _ => {}
            }
        }
    }
    names
}

/// Warn about every public method of `enum_def` the Python package leaves out, other than those
/// the source or the configuration excluded on purpose.
pub(super) fn warn_skipped_enum_methods(enum_def: &EnumDef, api: &ApiSurface, config: &ResolvedCrateConfig) {
    for (method, bound) in enum_methods(enum_def, api, config) {
        if let Err(reason) = bound {
            tracing::warn!(
                "method `{}::{}` is not bound: {reason}",
                enum_def.rust_path,
                method.name
            );
        }
    }
}

struct Scope<'a> {
    enum_def: &'a EnumDef,
    api: &'a ApiSurface,
    core_import: String,
    absent: AHashSet<String>,
    taken: AHashSet<String>,
}

/// Every method worth reporting, bound or with the reason it is left out.
fn enum_methods<'a>(
    enum_def: &'a EnumDef,
    api: &'a ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<(&'a MethodDef, Result<Binding<'a>, String>)> {
    let scope = Scope {
        enum_def,
        api,
        core_import: config.core_import_name(),
        absent: crate::backends::pyo3::gen_bindings::binding_exclusions::pyclass_absent_type_names(
            config,
            &api.types,
            &api.errors,
        ),
        taken: taken_names(enum_def),
    };
    enum_def
        .methods
        .iter()
        .filter_map(|method| match &method.binding_exclusion_reason {
            Some(why) if why.starts_with("unsupported signature") => Some((method, Err(why.clone()))),
            _ if method.binding_excluded => None,
            _ => Some((method, scope.bind(method))),
        })
        .collect()
}

/// The attribute names the wrapper class already has.
fn taken_names(enum_def: &EnumDef) -> AHashSet<String> {
    let mut taken: AHashSet<String> = ["new", "to_json"].map(str::to_string).into();
    if enum_has_data_variants(enum_def) {
        taken.extend(enum_def.variants.iter().map(|v| dict_getter_py_name(enum_def, v)));
        taken.extend(
            collect_pyo3_variant_constructors(enum_def)
                .into_iter()
                .map(|c| c.snake_name),
        );
        taken.extend(enum_def.serde_tag.clone());
    } else {
        taken.extend(
            enum_def
                .variants
                .iter()
                .map(|v| crate::codegen::naming::pascal_to_screaming_snake(&v.name)),
        );
    }
    taken
}

impl<'a> Scope<'a> {
    fn is_host(&self, rust_path: &str) -> bool {
        crate::codegen::cfg::is_host_owned_rust_path(&self.core_import, rust_path)
    }

    fn bind(&self, method: &'a MethodDef) -> Result<Binding<'a>, String> {
        let fieldless = !enum_has_data_variants(self.enum_def);
        if fieldless && !exact_fieldless(self.enum_def, self.is_host(&self.enum_def.rust_path)) {
            return Err("the Python enum does not mirror every variant, so values would change".into());
        }
        if method.cfg.is_some() && !self.is_host(&self.enum_def.rust_path) {
            return Err("it is gated in a crate the binding cannot gate on".into());
        }
        if self.taken.contains(&crate::core::keywords::python_ident(&method.name)) {
            return Err("its Python name is taken by the class".into());
        }
        if crate::backends::pyo3::gen_stubs::SHADOWABLE_BUILTIN_TYPES.contains(&method.name.as_str()) {
            return Err("its name shadows a Python builtin type".into());
        }
        if method.sanitized {
            return Err("its signature cannot be delegated".into());
        }
        let errors: AHashSet<&str> = self.api.errors.iter().map(|e| e.name.as_str()).collect();
        let displays = method.error_type.as_ref().is_none_or(|error| {
            let name = error.rsplit("::").next().unwrap_or(error);
            matches!(error.as_str(), "String" | "&str" | "anyhow::Error") || errors.contains(name)
        });
        if !displays {
            return Err("its error type is not known to implement Display".into());
        }
        let receiver = self.receiver(method)?;
        let args = method
            .params
            .iter()
            .map(|param| {
                self.arg(param)
                    .ok_or_else(|| format!("the type of parameter `{}` is not supported", param.name))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let returned = self.returned(method, receiver)?;
        Ok(Binding {
            method,
            receiver,
            args,
            returned,
        })
    }

    fn receiver(&self, method: &MethodDef) -> Result<Receiver, String> {
        let cloneable = self.enum_def.is_clone || !enum_has_data_variants(self.enum_def);
        match method.receiver {
            None if method.is_static => Ok(Receiver::Static),
            Some(ReceiverKind::Ref) => Ok(Receiver::Ref),
            Some(ReceiverKind::Owned) if cloneable => Ok(Receiver::Owned),
            Some(ReceiverKind::Owned) => Err("it consumes `self` and the enum is not `Clone`".into()),
            Some(ReceiverKind::RefMut) if !cloneable => Err("it mutates `self` and the enum is not `Clone`".into()),
            Some(ReceiverKind::RefMut) if method.return_type != TypeRef::Unit => Err(
                "it mutates `self` and returns a value: the wrapper returns the changed copy instead, \
                 so it cannot return both"
                    .into(),
            ),
            Some(ReceiverKind::RefMut) => Ok(Receiver::Mutate),
            None => Err("the wrapper cannot provide its receiver".into()),
        }
    }

    fn arg(&self, param: &'a ParamDef) -> Option<Arg<'a>> {
        // A Rust binding named `py` would collide with the interpreter token. ~keep
        if param.sanitized || param.name == "py" {
            return None;
        }
        let mut ty = &param.ty;
        let mut optional = param.optional;
        if let TypeRef::Optional(inner) = ty {
            if optional {
                return None;
            }
            optional = true;
            ty = inner;
        }
        if is_plain(ty) {
            let method = MethodDef {
                params: vec![param.clone()],
                ..MethodDef::default()
            };
            return crate::codegen::shared::can_auto_delegate(&method, &AHashSet::new()).then_some(Arg {
                leaf: Leaf::Plain,
                list: false,
                optional,
            });
        }
        if param.is_mut
            || param.vec_inner_is_ref
            || param.newtype_wrapper.is_some()
            || param.core_wrapper != CoreWrapper::None
            || !is_plain_spelling(param)
        {
            return None;
        }
        let (list, element) = match ty {
            TypeRef::Vec(inner) => (true, inner.as_ref()),
            other => (false, other),
        };
        // A slice holds core values, so each one is copied out of its wrapper. ~keep
        let by_reference = param.is_ref && !list;
        let leaf = match element {
            TypeRef::Char => Leaf::Char,
            TypeRef::Path if !list => Leaf::Path,
            TypeRef::Json if !list => Leaf::Json,
            TypeRef::Map(key, value) if !list && is_scalar(key) && is_scalar(value) => Leaf::Map(key, value),
            TypeRef::Named(name) => {
                let leaf = self.named_leaf(name, by_reference)?;
                let copied = match leaf {
                    Leaf::DataEnum(e) => e.is_clone,
                    Leaf::Opaque(t) => t.is_clone,
                    _ => true,
                };
                (copied || !(list && param.is_ref)).then_some(leaf)?
            }
            _ => return None,
        };
        Some(Arg { leaf, list, optional })
    }

    fn named_leaf(&self, name: &str, borrowed: bool) -> Option<Leaf<'a>> {
        if self.absent.contains(name) {
            return None;
        }
        if let Some(e) = self.api.enums.iter().find(|e| e.name == name) {
            if enum_has_data_variants(e) {
                return (borrowed || e.is_clone).then_some(Leaf::DataEnum(e));
            }
            let exact = exact_fieldless(e, self.is_host(&e.rust_path))
                && crate::codegen::conversions::can_generate_enum_conversion(e);
            return exact.then_some(Leaf::FieldlessEnum(e));
        }
        let typ = self.api.types.iter().find(|t| t.name == name && !t.is_trait)?;
        if typ.is_opaque {
            let held = !typ.has_lifetime_params && !type_needs_mutex(typ) && !type_needs_tokio_mutex(typ);
            return (held && (borrowed || typ.is_clone)).then_some(Leaf::Opaque(typ));
        }
        let convertible = crate::codegen::conversions::convertible_types(self.api);
        let exact = crate::codegen::conversions::can_generate_conversion(typ, &convertible)
            && rebuilds_exactly(typ, self.api, &self.core_import);
        exact.then_some(Leaf::Struct(typ))
    }

    fn returned(&self, method: &MethodDef, receiver: Receiver) -> Result<Returned, String> {
        if receiver == Receiver::Mutate {
            return Ok(Returned::Mutated);
        }
        let ty = &method.return_type;
        let inner = match ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            other => other,
        };
        let returned = match inner {
            TypeRef::Char if !method.returns_ref => Returned::Char,
            TypeRef::Path => Returned::Path,
            TypeRef::Json => Returned::Json,
            TypeRef::Map(key, value) if is_scalar(key) && is_scalar(value) && !method.is_async => Returned::Dict,
            TypeRef::Vec(element) if method.returns_ref && is_scalar(element) => Returned::Copied,
            _ if self.allows(ty, method.returns_ref || method.returns_cow) => Returned::Value,
            TypeRef::Duration => return Err("a `Duration` result would lose precision".into()),
            _ => return Err("its return type is not supported".into()),
        };
        if returned != Returned::Value && method.return_newtype_wrapper.is_some() {
            return Err("its return type is not supported".into());
        }
        Ok(returned)
    }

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
        if self.absent.contains(name) && name != self.enum_def.name {
            return false;
        }
        if let Some(e) = self.api.enums.iter().find(|e| e.name == name) {
            let faithful = enum_has_data_variants(e) || exact_fieldless(e, self.is_host(&e.rust_path));
            return !e.variants.is_empty() && faithful && (!borrowed || e.is_clone);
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

/// Whether `ty` is built only from the types a wrapper passes through as they are.
fn is_plain(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Bytes | TypeRef::Unit => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => is_plain(inner),
        _ => false,
    }
}

fn is_scalar(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Primitive(_) | TypeRef::String | TypeRef::Char)
}

/// Whether the source spells the parameter with nothing the lowering dropped beyond references,
/// which a converted local can be borrowed as. A converted map owns its keys and values, so one
/// declared with borrowed ones cannot be lent.
fn is_plain_spelling(param: &ParamDef) -> bool {
    param.original_type.as_deref().is_none_or(|source| {
        let source: String = source.chars().filter(|c| !c.is_whitespace()).collect();
        let borrows_entries = source
            .split_once("Map<")
            .is_some_and(|(_, entries)| entries.contains('&'));
        !borrows_entries
            && ![
                "Box<", "Arc<", "Rc<", "Cow<", "'static", "impl", "dyn", "&Option<", "&&",
            ]
            .iter()
            .any(|wrapper| source.contains(wrapper))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(source: &str) -> ParamDef {
        ParamDef {
            original_type: Some(source.to_string()),
            ..ParamDef::default()
        }
    }

    #[test]
    fn a_map_of_borrowed_keys_or_values_cannot_be_lent_a_converted_one() {
        for source in [
            "&HashMap<&str, i64>",
            "HashMap<String, &str>",
            "Option<&BTreeMap<&'a str, i64>>",
        ] {
            assert!(!is_plain_spelling(&spelled(source)), "{source}");
        }
        for source in ["&HashMap<String, i64>", "&'a BTreeMap<String, i64>", "Option<&str>"] {
            assert!(is_plain_spelling(&spelled(source)), "{source}");
        }
    }
}
