mod classes;
#[cfg(test)]
mod constructibility_tests;
mod enums;
mod errors;
mod functions;
#[cfg(test)]
mod property_tests;
mod protocol;

use crate::backends::pyo3::gen_bindings::enums::sanitize_python_doc;
use crate::backends::pyo3::type_map::python_type;
use crate::core::config::{AdapterPattern, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

type OptionsFieldBridges<'a> = std::collections::HashMap<&'a str, (&'a str, Option<&'a str>, Option<&'a str>)>;

use classes::{gen_opaque_type_stub, gen_type_stub};
use enums::gen_enum_stub;
use functions::{FunctionStubEnv, gen_function_stub};
use protocol::gen_visitor_protocol_stub;

/// indented for inclusion inside a class body. Returns `None` when `doc` is
/// empty so callers can skip emission.
pub(super) fn pyi_docstring(doc: &str, indent: &str) -> Option<String> {
    let trimmed = doc.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first_paragraph = trimmed.split("\n\n").next().unwrap_or(trimmed);
    let joined: String = first_paragraph
        .lines()
        .map(|l| l.trim().trim_start_matches("///").trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if joined.is_empty() {
        return None;
    }
    let sanitized = sanitize_python_doc(&joined);
    let escaped = sanitized.replace('\\', "\\\\").replace("\"\"\"", "\\\"\\\"\\\"");
    Some(format!("{indent}\"\"\"{escaped}\"\"\""))
}

/// Convert an identifier to a Python-safe name by escaping reserved keywords.
///
/// Delegates to the shared keyword list in `crate::core::keywords` so there is a single
/// source of truth for Python reserved words.  Use `resolve_field_name` on the config
/// when a per-field explicit rename is possible; this function handles the automatic
/// keyword-escape fallback for method names, enum variant names, etc.
pub(super) fn python_safe_name(name: &str) -> String {
    crate::core::keywords::python_ident(name)
}

/// The `__init__` of a class whose native counterpart has no `#[new]`. Without one a type checker
/// assumes the class takes no arguments; a `Never` parameter leaves no call that checks. ~keep
pub(super) const NOT_CONSTRUCTIBLE_INIT: &str = "    def __init__(self, uninstantiable: Never, /) -> None: ...";

/// The decorator for a property of a class declaring `member_names`: a member named `property`
/// shadows the builtin for the rest of the class body.
pub(super) fn property_decorator<'a>(mut member_names: impl Iterator<Item = &'a str>) -> &'static str {
    if member_names.any(|name| name == "property") {
        "builtins.property"
    } else {
        "property"
    }
}

/// A read-only attribute. The native getters have no setters, so a plain annotation would let a
/// type checker accept an assignment that raises `AttributeError`.
pub(super) fn property_stub(decorator: &str, name: &str, return_type: &str, doc: Option<&str>) -> String {
    crate::backends::pyo3::template_env::render(
        "stub_property.jinja",
        crate::alef_context! {
            decorator => decorator,
            name => name,
            return_type => return_type,
            docstring => doc.and_then(|doc| pyi_docstring(doc, "        ")),
        },
    )
    .trim_end()
    .to_string()
}

/// Check if a parameter name shadows a Python builtin (triggers ruff A002).
pub fn is_python_builtin_name(name: &str) -> bool {
    const BUILTINS: &[&str] = &[
        "id",
        "type",
        "input",
        "hash",
        "format",
        "dir",
        "help",
        "list",
        "map",
        "filter",
        "range",
        "set",
        "dict",
        "str",
        "int",
        "float",
        "bool",
        "bytes",
        "tuple",
        "len",
        "max",
        "min",
        "sum",
        "abs",
        "all",
        "any",
        "print",
        "open",
        "next",
        "iter",
        "vars",
        "zip",
        "object",
        "property",
        "super",
        "staticmethod",
        "classmethod",
        "compile",
        "exec",
        "eval",
        "license",
        "credits",
        "copyright",
    ];
    BUILTINS.contains(&name)
}

pub(super) const SHADOWABLE_BUILTIN_TYPES: &[&str] = &[
    "bytes",
    "bytearray",
    "str",
    "int",
    "float",
    "bool",
    "type",
    "list",
    "dict",
    "set",
    "tuple",
    "frozenset",
    "object",
];

pub(super) fn qualify_shadowed_builtin_types(annotation: &str, shadowed: &[&str]) -> String {
    let mut qualified = annotation.to_string();
    for builtin in shadowed {
        qualified = replace_bare_ident(&qualified, builtin, &format!("builtins.{builtin}"));
    }
    qualified
}

/// The builtins that a member of the stubbed class in `class_body` shadows.
fn shadowed_by_members(class_body: &str) -> Vec<&'static str> {
    SHADOWABLE_BUILTIN_TYPES
        .iter()
        .copied()
        .filter(|builtin| {
            class_body.lines().any(|line| {
                line.strip_prefix("    ").is_some_and(|member| {
                    let attribute = member.strip_prefix(builtin).is_some_and(|rest| rest.starts_with(':'));
                    let method = member
                        .strip_prefix("async ")
                        .unwrap_or(member)
                        .strip_prefix("def ")
                        .and_then(|rest| rest.strip_prefix(builtin))
                        .is_some_and(|rest| rest.starts_with('('));
                    attribute || method
                })
            })
        })
        .collect()
}

pub(super) fn qualify_parameter_type(name: &str, annotation: &str) -> String {
    if SHADOWABLE_BUILTIN_TYPES.contains(&name) {
        qualify_shadowed_builtin_types(annotation, &[name])
    } else {
        annotation.to_string()
    }
}

fn replace_bare_ident(haystack: &str, ident: &str, replacement: &str) -> String {
    let bytes = haystack.as_bytes();
    let mut output = String::with_capacity(haystack.len());
    let mut index = 0;
    while index < bytes.len() {
        if haystack[index..].starts_with(ident) {
            let before_is_boundary = index == 0 || {
                let byte = bytes[index - 1];
                !(byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.')
            };
            let end = index + ident.len();
            let after_is_boundary = end >= bytes.len() || {
                let byte = bytes[end];
                !(byte.is_ascii_alphanumeric() || byte == b'_')
            };
            if before_is_boundary && after_is_boundary {
                output.push_str(replacement);
                index = end;
                continue;
            }
        }
        output.push(bytes[index] as char);
        index += 1;
    }
    output
}

/// Map a raw Rust type string from [`ClientConstructorConfig`] to its Python equivalent.
///
/// Constructor params come from `alef.toml` as raw Rust type strings (e.g. `"&str"`).
/// Falls back to `Any` for types that cannot be translated statically so the stub
/// remains valid Python even when exotic Rust types appear.
pub(super) fn constructor_rust_type_to_python(rust_type: &str) -> &str {
    match rust_type {
        "String" | "&str" | "&'static str" | "std::string::String" => "str",
        "bytes::Bytes" | "Vec<u8>" | "&[u8]" => "bytes",
        "bool" => "bool",
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize" => "int",
        "f32" | "f64" => "float",
        "()" => "None",
        _ => "Any",
    }
}

/// Struct constructors use typed PyO3 extraction, including enum fields.
/// An enum's own `Enum(value)` constructor accepting str/int does not make
/// extraction of that enum from a containing constructor coerce raw values.
///
/// A `bytes` parameter also takes `bytearray`, which the native extraction accepts and the
/// generated facade's `_alef_to_bytes` returns. Containers of `bytes` are left alone: widening an
/// invariant `list` or `dict` element would reject a caller's `list[bytes]`. ~keep
pub(super) fn constructor_param_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Bytes => "bytes | bytearray".to_string(),
        TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => "bytes | bytearray | None".to_string(),
        _ => python_type(ty),
    }
}

/// Append the `to_json` entry for the types `gen_bindings::mod` injects that method into.
fn with_to_json_stub<'a>(
    typ: std::borrow::Cow<'a, TypeDef>,
    to_json_types: &ahash::AHashSet<String>,
) -> std::borrow::Cow<'a, TypeDef> {
    if !to_json_types.contains(&typ.name) {
        return typ;
    }
    let mut augmented = typ.into_owned();
    augmented.methods.push(MethodDef {
        name: "to_json".to_string(),
        return_type: TypeRef::String,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    });
    std::borrow::Cow::Owned(augmented)
}

/// Return `typ` unchanged, or a clone carrying a synthetic `from_json` static method entry when
/// `gen_bindings::mod` would inject that staticmethod into the compiled `#[pymethods]` block
/// (see [`crate::backends::pyo3::gen_bindings::type_has_from_json`]). Routing through a real
/// `MethodDef` lets `gen_method_stub` render the declaration the same way it renders every other
/// staticmethod, instead of a hand-written stub line that could drift from that format. ~keep
fn with_from_json_stub<'a>(typ: &'a TypeDef, api: &ApiSurface, has_serde: bool) -> std::borrow::Cow<'a, TypeDef> {
    if !crate::backends::pyo3::gen_bindings::type_has_from_json(typ, api, has_serde) {
        return std::borrow::Cow::Borrowed(typ);
    }
    let mut augmented = typ.clone();
    augmented.methods.push(MethodDef {
        name: "from_json".to_string(),
        params: vec![ParamDef {
            name: "json_str".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        return_type: TypeRef::Named(typ.name.clone()),
        is_static: true,
        ..Default::default()
    });
    std::borrow::Cow::Owned(augmented)
}

pub fn gen_stubs(
    api: &ApiSurface,
    trait_bridges: &[TraitBridgeConfig],
    config: &ResolvedCrateConfig,
    exclude_functions: &ahash::AHashSet<String>,
) -> anyhow::Result<String> {
    let header = hash::header(CommentStyle::Hash);
    let mut header_lines: Vec<String> = header.lines().map(str::to_string).collect();
    header_lines.push("".to_string());

    let bridge_param_names: std::collections::HashSet<&str> =
        trait_bridges.iter().filter_map(|b| b.param_name.as_deref()).collect();

    // Mirrors the opaque-type set `gen_bindings/mod.rs` computes for the same purpose: the write-
    // back rewrite (`mut_writeback`) must never fire for an opaque type, whose host handle is
    // already a live reference. ~keep
    let opaque_types: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();

    // Language-filtered before anything reads it: a bridge that excludes python must not
    // reach the stub either, or the `.pyi` documents a keyword the binding never emits. ~keep
    let active_bridges: Vec<TraitBridgeConfig> = trait_bridges
        .iter()
        .filter(|b| {
            crate::codegen::generators::trait_bridge::bridge_targets_language(
                b,
                &crate::backends::pyo3::trait_bridge::TARGET_SPELLINGS,
            )
        })
        .cloned()
        .collect();

    let options_field_bridges: OptionsFieldBridges<'_> = active_bridges
        .iter()
        .filter(|b| b.bind_via == crate::core::config::BridgeBinding::OptionsField)
        .filter_map(|b| {
            let options_type = b.options_type.as_deref()?;
            let param_name = b.param_name.as_deref()?;
            let type_alias = b.type_alias.as_deref();
            let trait_name = if api.types.iter().any(|t| t.name == b.trait_name) {
                Some(b.trait_name.as_str())
            } else {
                None
            };
            Some((options_type, (param_name, type_alias, trait_name)))
        })
        .collect();

    let streaming_return_types: std::collections::HashMap<(Option<String>, String), String> = config
        .adapters
        .iter()
        .filter(|a| matches!(a.pattern, AdapterPattern::Streaming))
        .map(|a| {
            let item = a.item_type.as_deref().unwrap_or("Any").to_string();
            ((a.owner_type.clone(), a.name.clone()), item)
        })
        .collect();

    let capsule_names: std::collections::HashSet<&str> = config
        .python
        .as_ref()
        .map(|p| p.capsule_types.keys().map(String::as_str).collect())
        .unwrap_or_default();

    let emit_docstrings = config
        .python
        .as_ref()
        .and_then(|p| p.stubs.as_ref())
        .is_some_and(|s| s.emit_docstrings);

    let pyclass_absent_types = crate::backends::pyo3::gen_bindings::binding_exclusions::pyclass_absent_type_names(
        config,
        &api.types,
        &api.errors,
    );
    let (opaque, non_opaque): (Vec<_>, Vec<_>) = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait && !pyclass_absent_types.contains(&typ.name))
        .partition(|typ| typ.is_opaque);

    let has_serde = crate::backends::pyo3::gen_bindings::crate_has_serde(config);
    let to_json_types = crate::codegen::conversions::pyo3_to_json_type_names(api, has_serde);

    let mut body_lines: Vec<String> = Vec::new();

    let mut protocol_trait_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let stub_reexported_types = config
        .python
        .as_ref()
        .map(|c| c.reexported_types.clone())
        .unwrap_or_default();
    let options_types = crate::backends::pyo3::gen_bindings::options_dataclass_type_names(api, &stub_reexported_types);
    // Precomputed once for this stub-generation pass rather than inside `context_binding_class`
    // per bridge -- the fixpoint is transitive over every type and field in `api`, so a per-bridge
    // recompute scales as bridges x fixpoint instead of once. ~keep
    let core_to_binding_convertible_types = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
    for bridge in trait_bridges {
        if crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge, api).is_none() {
            continue;
        }
        let is_protocol_bridge =
            bridge.bind_via == crate::core::config::BridgeBinding::OptionsField || bridge.register_fn.is_some();
        if !is_protocol_bridge {
            continue;
        }
        if let Some(stub) = gen_visitor_protocol_stub(
            bridge,
            api,
            &capsule_names,
            emit_docstrings,
            &options_types,
            &pyclass_absent_types,
            &core_to_binding_convertible_types,
        ) {
            body_lines.push(stub);
            body_lines.push("".to_string());
            protocol_trait_names.insert(bridge.trait_name.clone());
        }
    }

    // This stub describes the native module; public dataclass twins are typed by options.py.
    // A wrapped method names the public types its wrapper accepts and returns. ~keep
    use crate::backends::pyo3::gen_bindings::method_conversions as conversions;
    let method_conversions = conversions::converted_methods(api, config);
    let mut streaming_return_types = streaming_return_types;
    let non_opaque =
        conversions::stub_types_with_public_methods(non_opaque, &method_conversions, &mut streaming_return_types);
    let opaque = conversions::stub_types_with_public_methods(opaque, &method_conversions, &mut streaming_return_types);
    let convertible = crate::codegen::conversions::convertible_types(api);
    for typ in &non_opaque {
        let typ_for_stub = with_to_json_stub(with_from_json_stub(typ, api, has_serde), &to_json_types);
        let class_start = body_lines.len();
        body_lines.push(gen_type_stub(
            &typ_for_stub,
            api,
            config,
            &capsule_names,
            &options_field_bridges,
            emit_docstrings,
            &streaming_return_types,
        ));
        if let Some(comparisons) = crate::backends::pyo3::value_traits::type_comparisons(typ, api, config, &convertible)
        {
            let shadowed = shadowed_by_members(&body_lines[class_start..].join("\n"));
            body_lines.push(qualify_shadowed_builtin_types(
                &comparisons.stub_methods(&typ.name),
                &shadowed,
            ));
        }
        body_lines.push("".to_string());
    }

    let opaque_non_capsule: Vec<_> = opaque
        .iter()
        .filter(|typ| !capsule_names.contains(typ.name.as_str()))
        .collect();
    if !opaque_non_capsule.is_empty() {
        for typ in &opaque_non_capsule {
            let ctor = config.client_constructors.get(&typ.name);
            let class_start = body_lines.len();
            body_lines.push(gen_opaque_type_stub(typ, &capsule_names, &streaming_return_types, ctor));
            if let Some(comparisons) =
                crate::backends::pyo3::value_traits::type_comparisons(typ, api, config, &convertible)
            {
                let shadowed = shadowed_by_members(&body_lines[class_start..].join("\n"));
                body_lines.push(qualify_shadowed_builtin_types(
                    &comparisons.stub_methods(&typ.name),
                    &shadowed,
                ));
            }
        }
        body_lines.push("".to_string());
    }

    // `options.py` `@dataclass`, not the compiled `#[pyclass]` this stub declares. A data-enum
    let coercible_dtos = crate::backends::pyo3::gen_bindings::wire_schema::coercible_dto_names(api, config);

    let core_import = config.core_import_name();
    let features = crate::codegen::cfg::enabled_features_for_language(config, crate::core::config::Language::Python);
    let features = features.iter().map(String::as_str).collect();
    for enum_def in &api.enums {
        let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(&core_import, &enum_def.rust_path);
        let mut declared_enum = enum_def.clone();
        declared_enum.variants.retain(|variant| {
            !matches!(
                crate::codegen::conversions::enum_variant_declaration(variant, is_host_enum, Some(&features)),
                crate::codegen::conversions::VariantDeclaration::Drop
            )
        });
        let class_start = body_lines.len();
        body_lines.push(gen_enum_stub(
            &declared_enum,
            emit_docstrings,
            &coercible_dtos,
            is_host_enum,
            &api.types,
        ));
        body_lines.extend(classes::gen_enum_method_stubs(enum_def, api, config, &capsule_names));
        let comparisons = crate::backends::pyo3::value_traits::enum_comparisons(enum_def, api, config).or_else(|| {
            crate::backends::pyo3::value_traits::fieldless_comparisons(enum_def, api, config)
                .ok()
                .flatten()
        });
        if let Some(comparisons) = comparisons {
            let shadowed = shadowed_by_members(&body_lines[class_start..].join("\n"));
            body_lines.push(qualify_shadowed_builtin_types(
                &comparisons.stub_methods(&enum_def.name),
                &shadowed,
            ));
        }
        body_lines.push("".to_string());
    }

    body_lines.extend(errors::gen_error_stubs(api)?);

    // Companion `{Error}Info` class + `{error}_info` free function for each error with
    // whitelisted introspection methods -- see `gen_init_py`'s matching block in
    // `gen_bindings/errors.rs` for why these must be declared here too (they never flow
    // through `api.functions`/`api.types`, so nothing else in this file would emit them).
    {
        let mut info_lines: Vec<String> = Vec::new();
        for error in &api.errors {
            if !crate::codegen::error_gen::pyo3_error_has_methods(error) {
                continue;
            }
            let struct_name = crate::codegen::error_gen::pyo3_error_info_struct_name(error);
            let fn_name = crate::codegen::error_gen::pyo3_error_info_fn_name(error);
            info_lines.push(format!("class {struct_name}:"));
            let specs = crate::codegen::error_gen::pyo3_error_info_field_specs(error);
            let decorator = property_decorator(specs.iter().map(|(field, _)| field.as_str()));
            for (field, py_type) in &specs {
                info_lines.push(property_stub(decorator, field, py_type, None));
            }
            info_lines.push(NOT_CONSTRUCTIBLE_INIT.to_string());
            info_lines.push("".to_string());
            info_lines.push(format!("def {fn_name}(err: Any) -> {struct_name}: ..."));
        }
        if !info_lines.is_empty() {
            body_lines.extend(info_lines);
            body_lines.push("".to_string());
        }
    }

    for func in api.functions.iter().filter(|f| !exclude_functions.contains(&f.name)) {
        body_lines.push(gen_function_stub(
            func,
            &FunctionStubEnv {
                bridge_param_names: &bridge_param_names,
                capsule_names: &capsule_names,
                options_field_bridges: &options_field_bridges,
                trait_bridges: &active_bridges,
                streaming_return_types: &streaming_return_types,
                opaque_types: &opaque_types,
            },
        ));
    }

    {
        use heck::ToSnakeCase as _;
        for service in &api.services {
            let service_snake = service.name.to_snake_case();
            for ep in &service.entrypoints {
                let func_name = format!("{service_snake}_{}", ep.method);
                let return_annot = match &ep.return_type {
                    TypeRef::Unit => "None".to_string(),
                    _ => "Any".to_string(),
                };
                body_lines.push(format!(
                    "def {func_name}(registrations: list[Any]) -> {return_annot}: ..."
                ));
            }
        }
    }
    let declared_function_names: std::collections::HashSet<&str> = api
        .functions
        .iter()
        .filter(|f| !exclude_functions.contains(&f.name))
        .map(|f| f.name.as_str())
        .collect();
    for bridge in trait_bridges {
        if crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge, api).is_none() {
            continue;
        }
        if let Some(register_fn) = crate::codegen::generators::trait_bridge::bridge_register_symbol(bridge)
            && !declared_function_names.contains(register_fn)
        {
            let backend_type = if protocol_trait_names.contains(&bridge.trait_name) {
                bridge.trait_name.as_str()
            } else {
                "object"
            };
            body_lines.push(format!("def {register_fn}(backend: {backend_type}) -> None: ..."));
        }
        if let Some(unregister_fn) = bridge.unregister_fn.as_deref()
            && !declared_function_names.contains(unregister_fn)
        {
            body_lines.push(format!("def {unregister_fn}(name: str) -> None: ..."));
        }
        if let Some(clear_fn) = bridge.clear_fn.as_deref()
            && !declared_function_names.contains(clear_fn)
        {
            body_lines.push(format!("def {clear_fn}() -> None: ..."));
        }
    }

    let body_joined = body_lines.join("\n");
    let mut used_typing: Vec<&str> = [
        "Any",
        "AsyncIterator",
        "Iterable",
        "Literal",
        "Protocol",
        "TypeAlias",
        "TypedDict",
    ]
    .iter()
    .copied()
    .filter(|name| contains_word(&body_joined, name))
    // `Never` is also an English word docstrings use, so look for the declaration that needs it.
    .chain(body_joined.contains(NOT_CONSTRUCTIBLE_INIT).then_some("Never"))
    .collect();
    used_typing.sort_unstable();
    let mut lines = header_lines;
    if contains_word(&body_joined, "builtins") {
        lines.push("import builtins".to_string());
        lines.push("".to_string());
    }
    if body_joined.contains("options.") {
        lines.push("from . import options".to_string());
        lines.push("".to_string());
    }
    if !used_typing.is_empty() {
        lines.push(format!("from typing import {}", used_typing.join(", ")));
        lines.push("".to_string());
    }
    lines.extend(body_lines);

    Ok(lines.join("\n"))
}

/// Return true when `text` contains `word` as a standalone identifier (not as a substring of
/// another identifier). Used to decide whether a `from typing import X` is actually referenced
/// by the generated stub body.
fn contains_word(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = word.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while let Some(idx) = text[start..].find(word) {
        let pos = start + idx;
        let before_ok = pos == 0 || !is_ident(bytes[pos - 1]);
        let after_pos = pos + needle.len();
        let after_ok = after_pos == bytes.len() || !is_ident(bytes[after_pos]);
        if before_ok && after_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Replace any standalone capsule type name in a Python type annotation string with `Any`.
///
/// Handles bare names (`Language` -> `Any`), optional forms (`Language | None` -> `Any`),
/// and list forms (`list[Language]` -> `list[Any]`). Matching is whole-word to avoid
/// touching unrelated identifiers that share a prefix.
pub(super) fn substitute_capsule_type(type_str: &str, capsule_names: &std::collections::HashSet<&str>) -> String {
    let mut result = type_str.to_string();
    for name in capsule_names {
        let list_pattern = format!("list[{name}]");
        if result.contains(&list_pattern) {
            result = result.replace(&list_pattern, "list[Any]");
            continue;
        }
        let optional_pattern = format!("{name} | None");
        if result.contains(&optional_pattern) {
            result = result.replace(&optional_pattern, "Any");
            continue;
        }
        let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let needle = name.as_bytes();
        let bytes = result.as_bytes();
        let mut out = String::new();
        let mut start = 0usize;
        while let Some(idx) = result[start..].find(name) {
            let pos = start + idx;
            let before_ok = pos == 0 || !is_ident(bytes[pos - 1]);
            let after_pos = pos + needle.len();
            let after_ok = after_pos == bytes.len() || !is_ident(bytes[after_pos]);
            if before_ok && after_ok {
                out.push_str(&result[start..pos]);
                out.push_str("Any");
                start = after_pos;
            } else {
                out.push_str(&result[start..=pos]);
                start = pos + 1;
            }
        }
        out.push_str(&result[start..]);
        result = out;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{gen_stubs, gen_type_stub, qualify_parameter_type, with_from_json_stub};
    use crate::core::config::ResolvedCrateConfig;
    use crate::core::config::new_config::NewAlefConfig;
    use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

    #[test]
    fn struct_enum_constructor_annotations_require_enum_instances() {
        use crate::core::ir::{EnumDef, EnumVariant};
        let enum_ty = TypeRef::Named("Mode".into());
        let api = ApiSurface {
            enums: vec![EnumDef {
                name: "Mode".into(),
                variants: vec![EnumVariant {
                    name: "Fast".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            types: vec![TypeDef {
                name: "Request".into(),
                fields: vec![
                    FieldDef {
                        name: "mode".into(),
                        ty: enum_ty.clone(),
                        ..Default::default()
                    },
                    FieldDef {
                        name: "maybe".into(),
                        ty: TypeRef::Optional(Box::new(enum_ty.clone())),
                        optional: true,
                        ..Default::default()
                    },
                    FieldDef {
                        name: "modes".into(),
                        ty: TypeRef::Vec(Box::new(enum_ty)),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");
        assert!(stub.contains("mode: Mode,"), "{stub}");
        assert!(stub.contains("maybe: Mode | None = None"), "{stub}");
        assert!(stub.contains("modes: list[Mode],"), "{stub}");
        assert!(!stub.contains("Mode | str"), "{stub}");
        // Explicit enum construction is a separate supported conversion.
        assert!(stub.contains("def __init__(self, value: int | str)"), "{stub}");
    }

    #[test]
    fn parameter_annotations_qualify_every_shadowable_builtin_type() {
        let cases = [
            ("bytes", "bytes | None", "builtins.bytes | None"),
            ("str", "str", "builtins.str"),
            ("int", "int", "builtins.int"),
            ("float", "float", "builtins.float"),
            ("bool", "bool", "builtins.bool"),
            ("type", "type", "builtins.type"),
            ("list", "list[str]", "builtins.list[str]"),
            ("dict", "dict[str, int]", "builtins.dict[str, int]"),
            ("set", "set[str]", "builtins.set[str]"),
            ("tuple", "tuple[str, int]", "builtins.tuple[str, int]"),
            ("frozenset", "frozenset[str]", "builtins.frozenset[str]"),
        ];

        for (name, annotation, expected) in cases {
            assert_eq!(qualify_parameter_type(name, annotation), expected);
        }
        assert_eq!(qualify_parameter_type("license", "str"), "str");
        assert_eq!(qualify_parameter_type("bytes", "bytestring"), "bytestring");
        assert_eq!(qualify_parameter_type("bytes", "builtins.bytes"), "builtins.bytes");
    }

    fn python_config() -> ResolvedCrateConfig {
        let cfg: NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "test_lib"
"#,
        )
        .unwrap();
        cfg.resolve().unwrap().remove(0)
    }

    /// A class-level attribute annotation and a same-named `def` in one `.pyi` class body is a
    /// redefinition of `providers`. The attribute wins, matching the
    /// binding, which drops the same-named `#[pymethods]` wrapper.
    #[test]
    fn class_stub_emits_a_field_and_same_named_method_once() {
        let api = ApiSurface {
            crate_name: "test-lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![TypeDef {
                name: "LlmConfig".to_string(),
                rust_path: "test_lib::LlmConfig".to_string(),
                has_serde: true,
                fields: vec![FieldDef {
                    name: "providers".to_string(),
                    ty: TypeRef::String,
                    optional: true,
                    ..Default::default()
                }],
                methods: vec![MethodDef {
                    name: "providers".to_string(),
                    return_type: TypeRef::String,
                    receiver: Some(ReceiverKind::Ref),
                    cfg: None,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };

        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");

        assert!(
            stub.contains("def providers(self) -> str | None:"),
            "the attribute must still be declared:\n{stub}"
        );
        let declarations = stub.matches("def providers(").count();
        assert_eq!(
            declarations, 1,
            "the same-named method stub must be dropped, found {declarations}:\n{stub}"
        );
    }

    /// Native stubs retain native methods even when the public package exports a dataclass twin. ~keep
    #[test]
    fn native_stub_declares_methods_of_dataclass_backed_types() {
        let validate = MethodDef {
            name: "validate".to_string(),
            return_type: TypeRef::Unit,
            receiver: Some(ReceiverKind::Ref),
            ..Default::default()
        };
        let named_type = |name: &str, has_default: bool| TypeDef {
            name: name.to_string(),
            rust_path: format!("test_lib::{name}"),
            has_default,
            fields: vec![FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            methods: vec![validate.clone()],
            ..Default::default()
        };
        let api = ApiSurface {
            types: vec![named_type("PublicConfig", true), named_type("NativeOnly", false)],
            ..Default::default()
        };
        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");
        let public = stub.split("class NativeOnly").next().expect("split");
        assert!(public.contains("class PublicConfig"), "{stub}");
        assert!(public.contains("def label(self) -> str:"), "{stub}");
        assert!(
            public.contains("def validate("),
            "native class must retain validate:\n{stub}"
        );
        assert!(
            stub.contains("class NativeOnly:") && stub.contains("def validate("),
            "{stub}"
        );
    }

    #[test]
    fn rust_default_constructor_fields_do_not_claim_none_is_accepted() {
        let api = ApiSurface {
            types: vec![TypeDef {
                name: "Defaults".into(),
                has_default: true,
                fields: vec![
                    FieldDef {
                        name: "label".into(),
                        ty: TypeRef::String,
                        ..Default::default()
                    },
                    FieldDef {
                        name: "optional".into(),
                        ty: TypeRef::String,
                        optional: true,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");
        assert!(stub.contains("label: str = ..."), "{stub}");
        assert!(!stub.contains("label: str | None"), "{stub}");
        assert!(stub.contains("optional: str | None = None"), "{stub}");
    }

    fn widget_request() -> TypeDef {
        TypeDef {
            name: "WidgetRequest".to_string(),
            rust_path: "my_lib::WidgetRequest".to_string(),
            has_serde: true,
            fields: vec![FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn render_type_stub(typ: &TypeDef, api: &ApiSurface) -> String {
        gen_type_stub(
            typ,
            api,
            &python_config(),
            &std::collections::HashSet::new(),
            &super::OptionsFieldBridges::default(),
            false,
            &std::collections::HashMap::new(),
        )
    }

    #[test]
    fn type_stub_declares_from_json_for_a_convertible_serde_type() {
        let typ = widget_request();
        let api = ApiSurface {
            types: vec![typ.clone()],
            ..Default::default()
        };

        let typ_for_stub = with_from_json_stub(&typ, &api, true);
        assert!(
            typ_for_stub
                .methods
                .iter()
                .any(|m| m.name == "from_json" && m.is_static),
            "expected a synthetic from_json method entry"
        );

        let stub = render_type_stub(&typ_for_stub, &api);
        assert!(
            stub.contains("    @staticmethod\n    def from_json(json_str: str) -> WidgetRequest: ..."),
            "expected a from_json staticmethod declaration:\n{stub}"
        );
    }

    #[test]
    fn type_stub_omits_from_json_when_crate_has_no_serde() {
        let typ = widget_request();
        let api = ApiSurface {
            types: vec![typ.clone()],
            ..Default::default()
        };

        let typ_for_stub = with_from_json_stub(&typ, &api, false);
        assert!(!typ_for_stub.methods.iter().any(|m| m.name == "from_json"));

        let stub = render_type_stub(&typ_for_stub, &api);
        assert!(
            !stub.contains("def from_json"),
            "unexpected from_json declaration:\n{stub}"
        );
    }

    #[test]
    fn type_stub_omits_from_json_for_an_opaque_type() {
        let typ = TypeDef {
            is_opaque: true,
            ..widget_request()
        };
        let api = ApiSurface {
            types: vec![typ.clone()],
            ..Default::default()
        };

        let typ_for_stub = with_from_json_stub(&typ, &api, true);
        assert!(!typ_for_stub.methods.iter().any(|m| m.name == "from_json"));

        let stub = render_type_stub(&typ_for_stub, &api);
        assert!(
            !stub.contains("def from_json"),
            "unexpected from_json declaration:\n{stub}"
        );
    }

    /// Regression (liter-llm E2E failures): the `.pyi` stub must declare the companion
    /// `{Error}Info` class and `{error}_info` free function alongside every other symbol the
    /// native module exports -- see the matching regression test in `gen_bindings/errors.rs`
    /// for why these are otherwise invisible (they never flow through `api.functions`/
    /// `api.types`).
    #[test]
    fn gen_stubs_declares_error_info_class_and_function() {
        use crate::core::ir::{ErrorDef, MethodDef};

        let api = ApiSurface {
            errors: vec![ErrorDef {
                exception_base: None,
                name: "LiterLlmError".to_string(),
                rust_path: "liter_llm::LiterLlmError".to_string(),
                original_rust_path: String::new(),
                variants: vec![],
                doc: String::new(),
                methods: vec![MethodDef {
                    name: "status_code".to_string(),
                    ..Default::default()
                }],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            ..Default::default()
        };

        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");

        assert!(
            stub.contains("class LiterLlmErrorInfo:"),
            "missing LiterLlmErrorInfo class declaration:\n{stub}"
        );
        assert!(
            stub.contains("    def code(self) -> int:"),
            "missing code: int property:\n{stub}"
        );
        assert!(
            stub.contains("    def status_code(self) -> int:"),
            "missing status_code: int property:\n{stub}"
        );
        assert!(
            stub.contains("def liter_llm_error_info(err: Any) -> LiterLlmErrorInfo: ..."),
            "missing liter_llm_error_info function declaration:\n{stub}"
        );
    }

    /// An error's `Duration` method is typed in milliseconds, `int | None` when optional.
    #[test]
    fn gen_stubs_declares_error_duration_methods_as_optional_ints() {
        use crate::core::ir::{ErrorDef, MethodDef, TypeRef};

        let api = ApiSurface {
            errors: vec![ErrorDef {
                exception_base: None,
                name: "LiterLlmError".to_string(),
                rust_path: "liter_llm::LiterLlmError".to_string(),
                original_rust_path: String::new(),
                variants: vec![],
                doc: String::new(),
                methods: vec![MethodDef {
                    name: "retry_after".to_string(),
                    return_type: TypeRef::Optional(Box::new(TypeRef::Duration)),
                    ..Default::default()
                }],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            ..Default::default()
        };

        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");

        assert!(stub.contains("    def retry_after(self) -> int | None:"), "{stub}");
    }

    /// An error with no whitelisted introspection methods gets no companion info class or
    /// function -- `gen_stubs` must not invent one either.
    #[test]
    fn gen_stubs_omits_error_info_when_error_has_no_methods() {
        use crate::core::ir::ErrorDef;

        let api = ApiSurface {
            errors: vec![ErrorDef {
                exception_base: None,
                name: "PlainError".to_string(),
                rust_path: "lib::PlainError".to_string(),
                original_rust_path: String::new(),
                variants: vec![],
                doc: String::new(),
                methods: vec![],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            ..Default::default()
        };

        let stub = gen_stubs(&api, &[], &python_config(), &ahash::AHashSet::default()).expect("valid stub surface");

        assert!(
            !stub.contains("PlainErrorInfo"),
            "no info class should exist for a method-less error:\n{stub}"
        );
        assert!(
            !stub.contains("plain_error_info"),
            "no info function should exist for a method-less error:\n{stub}"
        );
    }
}
