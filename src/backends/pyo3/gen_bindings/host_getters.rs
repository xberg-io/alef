//! Cache host objects for mirrored `#[pyclass]` fields instead of rebuilding them on every read.
//!
//! A plain `#[pyo3(get)]` on a mirrored struct field converts the Rust value into a new Python
//! object on *every* attribute read. For a `String` that copies the whole value; for a
//! `Vec<ExtractedDocument>` it deep-clones every document, page, table and image in the tree. A
//! loop like `for item in result.results: item.content` therefore re-clones the entire result once
//! per item, i.e. quadratic in the number of results.
//!
//! **Contract.** The cache is safe only for a mirror whose fields are get-only after construction:
//! a `#[pyclass(frozen)]` struct exposes no `&mut self` method and no setter, so the value behind
//! a getter can never change. [`host_getters`] therefore takes the emitted `frozen` answer and
//! returns nothing for an `unsendable` (non-frozen) mirror, which keeps the plain `#[pyo3(get)]`.
//!
//! For an eligible field the pyclass gains a `__dict__` (`dict` in `#[pyclass(...)]`) and a
//! `#[getter]` stores the converted object there under a private key:
//!
//! - `String`, `Json`, `Bytes` and mirrored `Named` values are immutable or shared read-only, so
//!   every read returns the cached object itself.
//! - `Vec` and `Map` fields return a **new shallow container on every read** (a new list/dict
//!   whose elements are the cached ones). This preserves the previous field-getter semantics:
//!   `obj.results.append(x)` does not mutate the document, while reading the elements is still
//!   cheap and the expensive deep conversion happens once.
//!
//! The first read still clones into the cache (the conversion needs an owned value); later reads
//! are a dictionary lookup (plus an O(n) shallow copy for containers). Fields that are cheap to
//! read — primitives, `Option<primitive>`, durations — keep the plain `#[pyo3(get)]`; caching them
//! would add a property call and a dict entry for no gain.

use crate::backends::pyo3::gen_bindings::python_visible_field_name;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{TypeDef, TypeRef};
use ahash::AHashSet;

/// A field whose Python value is expensive enough to build that it is worth caching.
pub(super) struct HostGetter {
    /// Name of the field as declared on the generated Rust struct.
    rust_field: String,
    /// Name Python sees: the `#[pyo3(get, name = ...)]` name, or the Rust name when unrenamed.
    python_name: String,
    /// Whether the cached Python object is a mutable outer container (`list`/`dict`) that must be
    /// shallow-copied per read, or an immutable/shared value returned as-is.
    container: ContainerKind,
}

/// How a cached value must be handed back to Python.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContainerKind {
    /// `String`, `Json`, `Bytes`, `Named`: return the cached object itself.
    Scalar,
    /// `Vec`: the cache holds a list; return a new list of the same elements.
    List,
    /// `Map`: the cache holds a dict; return a new dict of the same entries.
    Dict,
    /// `Option<Vec>` / `Option<Map>`: the cache may hold `None`, which is returned as-is.
    OptionalList,
    /// `Option<Map>`: like [`ContainerKind::OptionalList`] for a dict.
    OptionalDict,
}

impl ContainerKind {
    /// Classify a field. The IR records `Option<T>` either as `TypeRef::Optional(T)` or as
    /// `T` with `FieldDef::optional` set; both must take the `None`-safe branch, or a cached
    /// `None` gets `.copy()` called on it.
    fn of_field(field: &crate::core::ir::FieldDef) -> Self {
        if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
            Self::of(&TypeRef::Optional(Box::new(field.ty.clone())))
        } else {
            Self::of(&field.ty)
        }
    }

    fn of(ty: &TypeRef) -> Self {
        fn inner(ty: &TypeRef) -> Option<ContainerKind> {
            match ty {
                TypeRef::Vec(_) => Some(ContainerKind::List),
                TypeRef::Map(_, _) => Some(ContainerKind::Dict),
                _ => None,
            }
        }
        match ty {
            TypeRef::Optional(inner_ty) => match inner(inner_ty) {
                Some(ContainerKind::List) => ContainerKind::OptionalList,
                Some(ContainerKind::Dict) => ContainerKind::OptionalDict,
                _ => ContainerKind::Scalar,
            },
            _ => inner(ty).unwrap_or(ContainerKind::Scalar),
        }
    }
}

/// Whether a field's `#[pyo3(get)]` should become a cached `#[getter]`.
///
/// `opaque_types` are skipped: their binding-side value is an `Arc`-backed handle whose `Clone`
/// is already cheap, and several are `unsendable` wrappers the host does not own.
fn is_heavy_field(field: &crate::core::ir::FieldDef, opaque_types: &AHashSet<String>) -> bool {
    fn heavy(ty: &TypeRef, opaque_types: &AHashSet<String>) -> bool {
        match ty {
            // `String` and `Json` (rendered as a String) copy their whole contents per read;
            // `Bytes` copies the raster/file payload into a fresh `bytes` object.
            TypeRef::String | TypeRef::Json | TypeRef::Bytes => true,
            // A container clones every element on each read; even `Vec<u32>` allocates a new
            // Python list, and `Vec<Struct>` deep-clones every element.
            TypeRef::Vec(_) | TypeRef::Map(_, _) => true,
            TypeRef::Optional(inner) => heavy(inner, opaque_types),
            // A mirrored struct/enum is a `#[pyclass]` whose `Clone` walks all of its fields.
            TypeRef::Named(name) => !opaque_types.contains(name.as_str()),
            // Primitive/scalar shapes are `Copy` or a single allocation-free conversion.
            TypeRef::Primitive(_) | TypeRef::Char | TypeRef::Path | TypeRef::Duration | TypeRef::Unit => false,
        }
    }
    heavy(&field.ty, opaque_types)
}

/// Fields of `typ` that get a cached getter.
///
/// `frozen` is the answer the struct emitter used for `#[pyclass(...)]`. Only a frozen mirror is
/// get-only after construction; an `unsendable` mirror keeps plain field getters, because a
/// `&mut self` method could otherwise mutate the field behind the cache's back.
pub(super) fn host_getters(
    typ: &TypeDef,
    config: &ResolvedCrateConfig,
    opaque_types: &AHashSet<String>,
    frozen: bool,
) -> Vec<HostGetter> {
    if !frozen {
        return Vec::new();
    }
    crate::codegen::shared::binding_fields(&typ.fields)
        .filter(|field| !crate::codegen::private_accessors::is_private_accessor_field(typ, field))
        .filter(|field| is_heavy_field(field, opaque_types))
        .map(|field| HostGetter {
            rust_field: config
                .resolve_field_name(Language::Python, &typ.name, &field.name)
                .unwrap_or_else(|| field.name.clone()),
            python_name: python_visible_field_name(config, &typ.name, field),
            container: ContainerKind::of_field(field),
        })
        .collect()
}

/// Add `dict` to the type's `#[pyclass(...)]` attribute so the cached objects have somewhere to
/// live. Every generated mirror uses `#[pyclass(frozen, from_py_object)]` (or the `unsendable`
/// variant), so the first `pyclass(` occurrence belongs to the struct being rewritten.
fn add_dict_to_pyclass(struct_code: &str) -> String {
    let marker = "#[pyclass(";
    let Some(start) = struct_code.find(marker) else {
        return struct_code.to_string();
    };
    let args_start = start + marker.len();
    let args_end = struct_code[args_start..]
        .find(')')
        .map_or(struct_code.len(), |end| args_start + end);
    if struct_code[args_start..args_end]
        .split(',')
        .any(|arg| arg.trim() == "dict")
    {
        return struct_code.to_string();
    }
    let mut out = String::with_capacity(struct_code.len() + 6);
    out.push_str(&struct_code[..args_start]);
    out.push_str("dict, ");
    out.push_str(&struct_code[args_start..]);
    out
}

/// Drop the `#[pyo3(get...)]` attribute from one field declaration.
///
/// The getter attribute is emitted first in the field's attribute list (before any
/// `#[serde(...)]`), and attributes are emitted one per line, so walk back from the `pub name:`
/// line over the contiguous attribute lines and remove the one carrying `pyo3(get`.
fn remove_pyo3_get_attr(struct_code: &str, rust_field: &str) -> String {
    let field_marker = format!("pub {rust_field}:");
    let Some(field_pos) = struct_code.find(&field_marker) else {
        return struct_code.to_string();
    };
    let line_start = struct_code[..field_pos].rfind('\n').map_or(0, |index| index + 1);
    let mut cursor = line_start;
    while let Some(previous_newline) = struct_code[..cursor].rfind('\n') {
        let previous_start = struct_code[..previous_newline].rfind('\n').map_or(0, |index| index + 1);
        let line = struct_code[previous_start..previous_newline].trim();
        if !line.starts_with("#[") {
            break;
        }
        if line.starts_with("#[pyo3(get") {
            let mut out = String::with_capacity(struct_code.len());
            out.push_str(&struct_code[..previous_start]);
            out.push_str(&struct_code[previous_newline + 1..]);
            return out;
        }
        cursor = previous_start;
    }
    struct_code.to_string()
}

/// Rewrite the generated struct declaration: enable `__dict__` and replace the heavy fields'
/// field getters with the cached properties emitted by [`render_getters`].
pub(super) fn rewrite_struct(struct_code: &str, getters: &[HostGetter]) -> String {
    if getters.is_empty() {
        return struct_code.to_string();
    }
    let mut out = add_dict_to_pyclass(struct_code);
    for getter in getters {
        out = remove_pyo3_get_attr(&out, &getter.rust_field);
    }
    out
}

/// Render the `#[getter]` methods that cache each heavy field's Python object in the instance
/// `__dict__` under a private key.
///
/// A scalar/`Named`/`Bytes` cache entry is handed back as-is. A `Vec`/`Map` entry is a mutable
/// outer container, so every read returns a shallow copy of it: the host keeps the old
/// "mutating `obj.field` does not mutate the document" behaviour while the elements are shared
/// and the deep conversion still happens once. `Option<Vec>`/`Option<Map>` return the cached
/// `None` unchanged and shallow-copy a present container.
pub(super) fn render_getters(getters: &[HostGetter]) -> String {
    use std::fmt::Write as _;

    let mut out = String::new();
    for getter in getters {
        let rust_field = &getter.rust_field;
        let python_name = &getter.python_name;
        let cache_key = format!("__alef_cached_{rust_field}");
        let (cache_hit, return_built, contract) = match getter.container {
            ContainerKind::Scalar => (
                format!("if let Some(__alef_cached) = __alef_dict.get_item(\"{cache_key}\")? {{\n            return Ok(__alef_cached.unbind());\n        }}"),
                "Ok(__alef_value)".to_string(),
                "// The value is immutable after construction (`#[pyclass(frozen)]`), so the converted\n        // Python object is built at most once per instance and handed out again afterwards.",
            ),
            ContainerKind::List | ContainerKind::Dict => (
                format!("if let Some(__alef_cached) = __alef_dict.get_item(\"{cache_key}\")? {{\n            return Ok(__alef_cached.call_method0(\"copy\")?.unbind());\n        }}"),
                "Ok(__alef_value.bind(py).call_method0(\"copy\")?.unbind())".to_string(),
                "// The cached value is the converted container; hand out a shallow copy so mutating\n        // the outer list/dict cannot change the document. Its elements are the shared cached ones.",
            ),
            ContainerKind::OptionalList | ContainerKind::OptionalDict => (
                format!("if let Some(__alef_cached) = __alef_dict.get_item(\"{cache_key}\")? {{\n            if __alef_cached.is_none() {{\n                return Ok(__alef_cached.unbind());\n            }}\n            return Ok(__alef_cached.call_method0(\"copy\")?.unbind());\n        }}"),
                "if __alef_value.bind(py).is_none() {\n            return Ok(__alef_value);\n        }\n        Ok(__alef_value.bind(py).call_method0(\"copy\")?.unbind())".to_string(),
                "// The cached value is `None` or the converted container; a present container is\n        // shallow-copied so mutating the outer list/dict cannot change the document.",
            ),
        };
        let _ = write!(
            out,
            r#"
    #[getter("{python_name}")]
    fn __alef_get_{rust_field}(slf: &pyo3::Bound<'_, Self>, py: pyo3::Python<'_>) -> pyo3::PyResult<pyo3::Py<pyo3::PyAny>> {{
        {contract}
        // Without caching, every read re-cloned the whole field (see #1044). ~keep
        let __alef_dict = slf.as_any().getattr("__dict__")?.cast_into::<pyo3::types::PyDict>()?;
        {cache_hit}
        let __alef_value = pyo3::IntoPyObjectExt::into_py_any(slf.borrow().{rust_field}.clone(), py)?;
        __alef_dict.set_item("{cache_key}", &__alef_value)?;
        {return_built}
    }}
"#
        );
    }
    out
}

/// Insert the cached getters into the type's `#[pymethods]` block, creating one when the type
/// has no methods of its own.
pub(super) fn inject_into_impl(impl_block: String, type_name: &str, getters: &[HostGetter]) -> String {
    if getters.is_empty() {
        return impl_block;
    }
    let methods = render_getters(getters);
    match impl_block.rfind('}') {
        Some(close) => {
            let mut out = impl_block;
            out.insert_str(close, &methods);
            out
        }
        None => format!("#[pymethods]\nimpl {type_name} {{\n{methods}\n}}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn getter(rust_field: &str, python_name: &str) -> HostGetter {
        container_getter(rust_field, python_name, ContainerKind::Scalar)
    }

    fn container_getter(rust_field: &str, python_name: &str, container: ContainerKind) -> HostGetter {
        HostGetter {
            rust_field: rust_field.to_string(),
            python_name: python_name.to_string(),
            container,
        }
    }

    #[test]
    fn heavy_shapes_are_strings_bytes_containers_and_named_mirrors() {
        let opaque: AHashSet<String> = ["Handle".to_string()].into_iter().collect();
        let field = |ty: TypeRef| crate::core::ir::FieldDef {
            name: "value".to_string(),
            ty,
            ..Default::default()
        };
        for ty in [
            TypeRef::String,
            TypeRef::Json,
            TypeRef::Bytes,
            TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::U32))),
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            TypeRef::Named("Mirror".to_string()),
            TypeRef::Optional(Box::new(TypeRef::String)),
        ] {
            assert!(is_heavy_field(&field(ty.clone()), &opaque), "{ty:?} should be cached");
        }
        for ty in [
            TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
            TypeRef::Duration,
            TypeRef::Optional(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool))),
            TypeRef::Named("Handle".to_string()),
        ] {
            assert!(
                !is_heavy_field(&field(ty.clone()), &opaque),
                "{ty:?} is cheap and must stay a field getter"
            );
        }
    }

    #[test]
    fn rewrite_enables_dict_and_strips_only_the_heavy_field_getter() {
        let source = r#"#[derive(Clone)]
#[pyclass(frozen, from_py_object)]
pub struct Report {
    #[pyo3(get)]
    pub content: String,
    #[pyo3(get)]
    pub page_count: u32,
}
"#;
        let rewritten = rewrite_struct(source, &[getter("content", "content")]);
        assert!(
            rewritten.contains("#[pyclass(dict, frozen, from_py_object)]"),
            "the class must gain a __dict__:\n{rewritten}"
        );
        assert!(
            !rewritten.contains("#[pyo3(get)]\n    pub content: String,"),
            "the heavy field must lose its field getter:\n{rewritten}"
        );
        assert!(
            rewritten.contains("#[pyo3(get)]\n    pub page_count: u32,"),
            "the scalar field must keep its field getter:\n{rewritten}"
        );
    }

    #[test]
    fn getters_cache_under_a_private_key_and_clone_the_field_once() {
        let rendered = render_getters(&[getter("content", "content")]);
        assert!(rendered.contains("#[getter(\"content\")]"), "{rendered}");
        assert!(rendered.contains("__alef_cached_content"), "{rendered}");
        assert!(
            rendered.contains("slf.borrow().content.clone()"),
            "the first read must clone into the host object:\n{rendered}"
        );
        assert!(
            rendered.contains("if let Some(__alef_cached) = __alef_dict.get_item"),
            "later reads must reuse the cached object:\n{rendered}"
        );
    }

    #[test]
    fn container_fields_are_shallow_copied_per_read_while_scalars_are_not() {
        assert_eq!(ContainerKind::of(&TypeRef::String), ContainerKind::Scalar);
        assert_eq!(
            ContainerKind::of(&TypeRef::Vec(Box::new(TypeRef::String))),
            ContainerKind::List
        );
        assert_eq!(
            ContainerKind::of(&TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String))),
            ContainerKind::Dict
        );
        assert_ne!(ContainerKind::List, ContainerKind::Scalar);
        assert_ne!(ContainerKind::OptionalDict, ContainerKind::Dict);
        assert_ne!(ContainerKind::OptionalList, ContainerKind::List);

        let list = render_getters(&[container_getter("results", "results", ContainerKind::List)]);
        assert!(
            list.matches("call_method0(\"copy\")").count() == 2,
            "both the cache-hit and the first read must copy the outer list:\n{list}"
        );
        assert!(
            list.contains("slf.borrow().results.clone()"),
            "the deep conversion still happens once:\n{list}"
        );

        let scalar = render_getters(&[getter("content", "content")]);
        assert!(
            !scalar.contains("copy"),
            "a scalar/String/Bytes value must be handed back as-is:\n{scalar}"
        );

        let optional = render_getters(&[container_getter("items", "items", ContainerKind::OptionalList)]);
        assert!(
            optional.contains("if __alef_cached.is_none()"),
            "an `Option<Vec>` cache may hold None and must return it unchanged:\n{optional}"
        );
        assert!(
            optional.contains("if __alef_value.bind(py).is_none()"),
            "the first read of an `Option<Vec>` may also be None:\n{optional}"
        );
    }

    #[test]
    fn an_optional_flagged_container_field_gets_the_none_safe_getter() {
        let typ = TypeDef {
            name: "Metadata".to_string(),
            fields: vec![
                crate::core::ir::FieldDef {
                    name: "authors".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    optional: true,
                    ..Default::default()
                },
                crate::core::ir::FieldDef {
                    name: "extra".to_string(),
                    ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                    optional: true,
                    ..Default::default()
                },
                crate::core::ir::FieldDef {
                    name: "keywords".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let config = crate::core::config::ResolvedCrateConfig::default();
        let getters = host_getters(&typ, &config, &AHashSet::new(), true);
        let kinds: Vec<_> = getters.iter().map(|g| (g.rust_field.as_str(), g.container)).collect();
        assert_eq!(
            kinds,
            vec![
                ("authors", ContainerKind::OptionalList),
                ("extra", ContainerKind::OptionalDict),
                ("keywords", ContainerKind::List),
            ]
        );
        let rendered = render_getters(&getters[..1]);
        assert!(rendered.contains("if __alef_cached.is_none()"), "{rendered}");
    }

    /// A non-frozen (`unsendable`) mirror has no get-only guarantee, so it must not get a cache;
    /// it keeps the plain field getter instead.
    #[test]
    fn non_frozen_mirrors_do_not_get_cached_getters() {
        let typ = TypeDef {
            name: "Report".to_string(),
            fields: vec![crate::core::ir::FieldDef {
                name: "content".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        };
        let config = crate::core::config::ResolvedCrateConfig::default();
        assert!(host_getters(&typ, &config, &AHashSet::new(), false).is_empty());
        assert_eq!(host_getters(&typ, &config, &AHashSet::new(), true).len(), 1);
    }

    #[test]
    fn getters_are_injected_into_an_existing_or_synthesised_pymethods_block() {
        let getters = [getter("content", "content")];
        let with_methods = inject_into_impl(
            "#[pymethods]\nimpl Report {\n    fn title(&self) -> String { String::new() }\n}\n".to_string(),
            "Report",
            &getters,
        );
        assert!(with_methods.contains("fn title(&self)"), "{with_methods}");
        assert!(with_methods.contains("#[getter(\"content\")]"), "{with_methods}");
        assert!(with_methods.trim_end().ends_with('}'), "{with_methods}");
        let without_methods = inject_into_impl(String::new(), "Report", &getters);
        assert!(
            without_methods.starts_with("#[pymethods]\nimpl Report {"),
            "{without_methods}"
        );
        assert!(without_methods.contains("#[getter(\"content\")]"), "{without_methods}");
    }
}
