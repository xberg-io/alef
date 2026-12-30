//! Public-type conversion for the methods of classes whose public name is the native class.
//!
//! `__init__.py` re-exports such a class from the extension module, so a caller reaches its
//! methods directly. A method that takes or returns a type `options.py` publishes as a
//! `@dataclass` needs the `_to_rust_*` / `_from_native_*` conversion `api.py` applies to free
//! functions. `api.py` installs a converting wrapper on the native class, which keeps class
//! identity: an instance returned by any function behaves the same as a constructed one.

use super::types::{
    from_native_converter_name, from_native_field_expr, options_dataclass_type_names, options_return_dataclass_names,
    renders_dataclass,
};
use crate::backends::pyo3::enum_methods::bound_enum_methods;
use crate::backends::pyo3::gen_bindings::enums::Wrapping;
use crate::codegen::shared::binding_fields;
use crate::core::config::{AdapterConfig, AdapterPattern, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};
use heck::ToSnakeCase;

/// What a converted method hands back.
pub(in crate::backends::pyo3) enum MethodResult {
    /// The native value is already the public one.
    Unchanged,
    /// A value of this shape holds published types and is converted.
    Value(TypeRef),
    /// A streaming method whose items are of this published type.
    Items(String),
}

/// One native method that needs a wrapper.
pub(in crate::backends::pyo3) struct MethodConversion<'a> {
    pub owner: &'a str,
    pub method: &'a MethodDef,
    /// The attribute the native class binds the method to.
    attribute: String,
    /// For each parameter, the published type it holds and how it is wrapped.
    pub(super) params: Vec<Option<(&'a str, Wrapping)>>,
    pub result: MethodResult,
    is_async: bool,
}

impl MethodConversion<'_> {
    /// The `_to_rust_*` converters' type names.
    pub fn param_types(&self) -> impl Iterator<Item = &str> {
        self.params.iter().flatten().map(|(name, _)| *name)
    }
}

/// Every method that needs a wrapper, in type and method order.
pub(in crate::backends::pyo3) fn converted_methods<'a>(
    api: &'a ApiSurface,
    config: &'a ResolvedCrateConfig,
) -> Vec<MethodConversion<'a>> {
    let public = public_dataclass_names(api, config);
    if public.is_empty() {
        return Vec::new();
    }
    let absent = super::binding_exclusions::pyclass_absent_type_names(config, &api.types, &api.errors);
    let mut seen = AHashSet::new();
    let mut conversions = Vec::new();
    for typ in &api.types {
        if typ.is_trait || absent.contains(&typ.name) || public.contains(&typ.name) || !seen.insert(typ.name.as_str()) {
            continue;
        }
        let shadowed = field_getter_names(typ, config);
        for method in &typ.methods {
            if !typ.is_opaque && !method.is_static && shadowed.contains(method.name.as_str()) {
                continue;
            }
            if let Some(conversion) = method_conversion(typ, method, config, &public) {
                conversions.push(conversion);
            }
        }
    }
    for enum_def in &api.enums {
        for binding in bound_enum_methods(enum_def, api, config) {
            let method = binding.method;
            let attribute = crate::core::keywords::python_ident(&method.name);
            conversions.extend(convert_method(&enum_def.name, attribute, method, None, &public));
        }
    }
    conversions
}

/// The types whose public name is the `options.py` dataclass, mirroring the `from .options`
/// list of `__init__.py`.
fn public_dataclass_names(api: &ApiSurface, config: &ResolvedCrateConfig) -> AHashSet<String> {
    let reexported_types = config
        .python
        .as_ref()
        .map(|python| python.reexported_types.clone())
        .unwrap_or_default();
    let reexported: AHashSet<&str> = reexported_types.iter().map(String::as_str).collect();
    let input_names = options_dataclass_type_names(api, &reexported_types);
    let return_names = options_return_dataclass_names(api, &config.dto, &reexported_types);
    let output_style = config.dto.python_output_style();
    api.types
        .iter()
        .filter(|typ| {
            !typ.binding_excluded
                && !typ.fields.is_empty()
                && !typ.name.ends_with("Builder")
                && renders_dataclass(typ, &input_names, &return_names, &reexported_types)
                && (input_names.contains(&typ.name) || return_names.contains(&typ.name))
                && (!typ.has_default || super::errors::is_dataclass_backed_config(typ, output_style, &reexported))
        })
        .map(|typ| typ.name.clone())
        .collect()
}

/// Python attribute names the field getters of a non-opaque class bind. The binding drops an
/// instance method of the same name, so there is nothing to wrap.
fn field_getter_names(typ: &TypeDef, config: &ResolvedCrateConfig) -> AHashSet<String> {
    binding_fields(&typ.fields)
        .filter(|field| !crate::codegen::private_accessors::is_private_accessor_field(typ, field))
        .map(|field| {
            config
                .resolve_field_name(Language::Python, &typ.name, &field.name)
                .unwrap_or_else(|| field.name.clone())
        })
        .collect()
}

fn method_conversion<'a>(
    typ: &'a TypeDef,
    method: &'a MethodDef,
    config: &'a ResolvedCrateConfig,
    public: &AHashSet<String>,
) -> Option<MethodConversion<'a>> {
    let python = Language::Python.to_string();
    let adapter = config.adapters.iter().find(|adapter| {
        adapter.owner_type.as_deref() == Some(typ.name.as_str())
            && adapter.name == method.name
            && match adapter.pattern {
                AdapterPattern::Streaming => !adapter.skip_languages.contains(&python),
                AdapterPattern::AsyncMethod | AdapterPattern::SyncFunction => true,
                AdapterPattern::CallbackBridge => false,
            }
    });
    let attribute = method
        .is_static
        .then(|| crate::codegen::generators::methods::python_static_export_name_in(typ, &method.name, config))
        .flatten()
        .unwrap_or_else(|| crate::core::keywords::python_ident(&method.name));
    convert_method(&typ.name, attribute, method, adapter, public)
}

/// The wrapper `method` of the class `owner` needs, if any of its values is published.
fn convert_method<'a>(
    owner: &'a str,
    attribute: String,
    method: &'a MethodDef,
    adapter: Option<&'a AdapterConfig>,
    public: &AHashSet<String>,
) -> Option<MethodConversion<'a>> {
    if method.sanitized && adapter.is_none() {
        return None;
    }

    let params: Vec<Option<(&str, Wrapping)>> = method
        .params
        .iter()
        .map(|param| super::functions::classify_param_type(&param.ty).filter(|(name, _)| public.contains(*name)))
        .collect();

    let streaming_item = adapter
        .filter(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming))
        .and_then(|adapter| adapter.item_type.as_deref());
    let result = if adapter.is_some_and(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming)) {
        match streaming_item {
            Some(item) if public.contains(item) => MethodResult::Items(item.to_string()),
            _ => MethodResult::Unchanged,
        }
    } else {
        let return_type = adapter
            .and_then(|adapter| adapter.returns.as_deref())
            .filter(|name| public.contains(*name))
            .map_or_else(|| method.return_type.clone(), |name| TypeRef::Named(name.to_string()));
        if converts_result(&return_type, public) {
            MethodResult::Value(return_type)
        } else {
            MethodResult::Unchanged
        }
    };

    if params.iter().all(Option::is_none) && matches!(result, MethodResult::Unchanged) {
        return None;
    }
    Some(MethodConversion {
        owner,
        method,
        attribute,
        params,
        result,
        is_async: method.is_async
            || adapter.is_some_and(|adapter| matches!(adapter.pattern, AdapterPattern::AsyncMethod)),
    })
}

fn converts_result(ty: &TypeRef, public: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => public.contains(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => converts_result(inner, public),
        TypeRef::Map(_, value) => converts_result(value, public),
        _ => false,
    }
}

/// The `_from_native_*` converters the wrappers call, for `api.py`'s import list.
pub(in crate::backends::pyo3) fn result_converter_imports(
    conversions: &[MethodConversion<'_>],
    api: &ApiSurface,
) -> Vec<String> {
    fn collect(ty: &TypeRef, names: &AHashSet<&str>, out: &mut Vec<String>) {
        match ty {
            TypeRef::Named(name) if names.contains(name.as_str()) => out.push(from_native_converter_name(name)),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect(inner, names, out),
            TypeRef::Map(_, value) => collect(value, names, out),
            _ => {}
        }
    }
    let names: AHashSet<&str> = api.types.iter().map(|typ| typ.name.as_str()).collect();
    let mut imports = Vec::new();
    for conversion in conversions {
        match &conversion.result {
            MethodResult::Value(ty) => collect(ty, &names, &mut imports),
            MethodResult::Items(item) => imports.push(from_native_converter_name(item)),
            MethodResult::Unchanged => {}
        }
    }
    imports
}

/// The `(owner, method)` pairs whose wrapper already returns the public value, so a module-level
/// adapter function must not convert it again.
pub(in crate::backends::pyo3) fn converted_results<'a>(
    conversions: &[MethodConversion<'a>],
) -> AHashSet<(&'a str, &'a str)> {
    conversions
        .iter()
        .filter(|conversion| !matches!(conversion.result, MethodResult::Unchanged))
        .map(|conversion| (conversion.owner, conversion.method.name.as_str()))
        .collect()
}

/// The default the native signature gives a parameter, spelled in Python. `None` means the
/// parameter is required. Mirrors `codegen::shared::function_sig_defaults`: a primitive that
/// follows an optional parameter defaults to zero, not `None`. ~keep
fn native_default(params: &[ParamDef], index: usize) -> Option<&'static str> {
    let param = &params[index];
    if param.optional {
        return Some("None");
    }
    if !params[..index].iter().any(|earlier| earlier.optional) {
        return None;
    }
    Some(match param.ty {
        TypeRef::Primitive(PrimitiveType::Bool) => "False",
        TypeRef::Primitive(_) => "0",
        _ => "None",
    })
}

/// The argument expression for one published parameter. A native instance passes through.
fn argument_expr(name: &str, type_name: &str, wrapping: &Wrapping) -> String {
    let converter = format!("_to_rust_{}", type_name.to_snake_case());
    let element = |value: &str| format!("{value} if isinstance({value}, _rust.{type_name}) else {converter}({value})");
    match wrapping {
        Wrapping::Plain | Wrapping::Optional => {
            format!("{name} if {name} is None or isinstance({name}, _rust.{type_name}) else {converter}({name})")
        }
        Wrapping::Vec | Wrapping::OptionalVec => {
            format!("{name} if {name} is None else [{} for __v in {name}]", element("__v"))
        }
    }
}

/// The wrappers and the statements that install them on the native classes.
pub(in crate::backends::pyo3) fn render_method_wrappers(
    conversions: &[MethodConversion<'_>],
    api: &ApiSurface,
) -> String {
    let mut out = String::new();
    if conversions
        .iter()
        .any(|conversion| matches!(conversion.result, MethodResult::Items(_)))
    {
        out.push_str(&crate::backends::pyo3::template_env::render(
            "method_stream_converter.py.jinja",
            crate::alef_context! {},
        ));
    }
    let names: std::collections::HashSet<String> = api.types.iter().map(|typ| typ.name.clone()).collect();
    for conversion in conversions {
        render_method_wrapper(&mut out, conversion, &names);
    }
    out
}

/// The parameter list of a wrapper, the arguments it forwards and the values it converts first.
struct WrapperSignature {
    /// Each declaration, and whether it shadows a Python builtin.
    params: Vec<(String, bool)>,
    arguments: Vec<String>,
    conversions: Vec<minijinja::Value>,
}

fn wrapper_signature(conversion: &MethodConversion<'_>) -> WrapperSignature {
    use crate::backends::pyo3::gen_stubs::is_python_builtin_name;

    let method = conversion.method;
    let mut params = Vec::new();
    let mut arguments = Vec::new();
    let mut conversions = Vec::new();
    if !method.is_static {
        params.push(("self: Any".to_string(), false));
        arguments.push("self".to_string());
    }
    for (index, (param, converted)) in method.params.iter().zip(&conversion.params).enumerate() {
        let name = crate::core::keywords::python_ident(&param.name);
        let declaration = match native_default(&method.params, index) {
            Some(default) => format!("{name}: Any = {default}"),
            None => format!("{name}: Any"),
        };
        params.push((declaration, is_python_builtin_name(&name)));
        match converted {
            Some((type_name, wrapping)) => {
                let variable = format!("_rust_{}", param.name);
                let expression = argument_expr(&name, type_name, wrapping);
                conversions.push(crate::alef_context! { variable => &variable, expression => expression });
                arguments.push(variable);
            }
            None => arguments.push(name),
        }
    }
    WrapperSignature {
        params,
        arguments,
        conversions,
    }
}

fn render_method_wrapper(
    out: &mut String,
    conversion: &MethodConversion<'_>,
    names: &std::collections::HashSet<String>,
) {
    let method = conversion.method;
    // ~keep Two underscores: with one, `Reader.text_parse` and `ReaderText.parse` name the same global.
    // A keyword's trailing underscore is dropped from the stem, so the global keeps the Rust name.
    let stem_name = if conversion.attribute == crate::core::keywords::python_ident(&method.name) {
        &method.name
    } else {
        &conversion.attribute
    };
    let stem = format!("{}__{stem_name}", conversion.owner.to_snake_case());
    let original = format!("_alef_native_{stem}");
    let wrapper = format!("_alef_{stem}");

    let WrapperSignature {
        params,
        arguments,
        conversions,
    } = wrapper_signature(conversion);

    // A method that converts only its arguments returns the native awaitable untouched. ~keep
    let awaits = conversion.is_async && matches!(conversion.result, MethodResult::Value(_));
    let keyword = if awaits { "async def" } else { "def" };
    let joined = params
        .iter()
        .map(|(declaration, _)| declaration.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let multiline =
        format!("{keyword} {wrapper}({joined}) -> Any:").len() > 100 || params.iter().any(|(_, builtin)| *builtin);
    let params: Vec<_> = params
        .into_iter()
        .map(|(declaration, builtin)| crate::alef_context! { declaration => declaration, builtin => builtin })
        .collect();
    let (result_expression, item_converter) = match &conversion.result {
        MethodResult::Value(ty) => (from_native_field_expr(ty, names, "result"), String::new()),
        MethodResult::Items(item) => (String::new(), from_native_converter_name(item)),
        MethodResult::Unchanged => (String::new(), String::new()),
    };

    let installed = if method.is_static {
        format!("staticmethod({wrapper})")
    } else {
        wrapper.clone()
    };
    out.push_str(&crate::backends::pyo3::template_env::render(
        "method_wrapper.py.jinja",
        crate::alef_context! {
            owner => conversion.owner,
            attribute => &conversion.attribute,
            call => format!("{original}({})", arguments.join(", ")),
            original => original,
            wrapper => wrapper,
            keyword => keyword,
            multiline => multiline,
            params => params,
            conversions => conversions,
            awaits => awaits,
            result_expression => result_expression,
            item_converter => item_converter,
            installed => installed,
        },
    ));
}

/// The stub view of `types`: wrapped methods name the public types they accept and return.
/// `streaming_return_types` is rewritten for streaming methods that yield a public type.
pub(in crate::backends::pyo3) fn stub_types_with_public_methods(
    types: Vec<&TypeDef>,
    conversions: &[MethodConversion<'_>],
    streaming_return_types: &mut std::collections::HashMap<(Option<String>, String), String>,
) -> Vec<TypeDef> {
    types
        .into_iter()
        .map(|typ| stub_type_with_public_methods(typ, conversions, streaming_return_types))
        .collect()
}

/// The stub view of `typ`: wrapped methods name the public types they accept and return.
fn stub_type_with_public_methods(
    typ: &TypeDef,
    conversions: &[MethodConversion<'_>],
    streaming_return_types: &mut std::collections::HashMap<(Option<String>, String), String>,
) -> TypeDef {
    let mut rewritten = typ.clone();
    let by_method: AHashMap<&str, &MethodConversion<'_>> = conversions
        .iter()
        .filter(|conversion| conversion.owner == typ.name)
        .map(|conversion| (conversion.method.name.as_str(), conversion))
        .collect();
    for method in &mut rewritten.methods {
        let Some(conversion) = by_method.get(method.name.as_str()) else {
            continue;
        };
        for (param, converted) in method.params.iter_mut().zip(&conversion.params) {
            if converted.is_some() {
                rename_leaf(&mut param.ty, &|name| format!("options.{name} | {name}"));
            }
        }
        match &conversion.result {
            MethodResult::Value(ty) => {
                method.return_type = ty.clone();
                rename_leaf(&mut method.return_type, &|name| format!("options.{name}"));
            }
            MethodResult::Items(item) => {
                streaming_return_types.insert((Some(typ.name.clone()), method.name.clone()), format!("options.{item}"));
            }
            MethodResult::Unchanged => {}
        }
    }
    rewritten
}

fn rename_leaf(ty: &mut TypeRef, rename: &dyn Fn(&str) -> String) {
    match ty {
        TypeRef::Named(name) => *name = rename(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => rename_leaf(inner, rename),
        TypeRef::Map(_, value) => rename_leaf(value, rename),
        _ => {}
    }
}
