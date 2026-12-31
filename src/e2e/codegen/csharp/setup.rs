//! C# argument setup rendering for generated e2e tests.

use crate::codegen::naming::{csharp_type_name, csharp_variant_name, to_csharp_name, wire_variant_value};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{EnumDef, TypeRef};
use crate::e2e::codegen::call_ir::TargetParams;
use crate::e2e::escape::escape_csharp;
use heck::{ToLowerCamelCase, ToUpperCamelCase};
use std::collections::HashMap;

use super::stubs::emit_test_backend_with_class_name;
use super::values::{
    ByteWire, byte_array, csharp_scalar_type, json_array_to_csharp_list, render_typed_collection,
    resolve_csharp_field_type_from_struct,
};
use super::{classify_bytes_value_csharp, json_to_csharp, resolve_handle_config_type};

fn json_object_csharp_type<'a>(
    arg: &'a crate::e2e::config::ArgMapping,
    options_type: Option<&'a str>,
    value: &serde_json::Value,
) -> Option<&'a str> {
    crate::e2e::codegen::recipe::json_object_constructor_type(arg, options_type, value)
}

/// Build setup lines (e.g. handle creation) and the argument list for the function call.
///
/// Returns `(setup_lines, args_string)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_args_and_setup(
    args: &[crate::e2e::config::ArgMapping],
    class_name: &str,
    options_type: Option<&str>,
    options_via: Option<&str>,
    enum_fields: &HashMap<String, String>,
    nested_types: &HashMap<String, String>,
    fixture: &crate::e2e::fixture::Fixture,
    adapter_request_type: Option<&str>,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
    target_params: TargetParams<'_>,
    class_decls: &mut Vec<String>,
    teardown_lines: &mut Vec<String>,
) -> (Vec<String>, String) {
    let fixture_id = &fixture.id;
    if args.is_empty() {
        return (Vec::new(), String::new());
    }

    let mut setup_lines: Vec<String> = Vec::new();
    let mut parts: Vec<String> = Vec::new();

    for (index, arg) in args.iter().enumerate() {
        if arg.arg_type == "bytes" {
            // bytes args must be passed as byte[] in C#.
            let val = fixture.resolve_field_opt(&arg.field);
            match val {
                None | Some(serde_json::Value::Null) if arg.optional => {
                    parts.push("null".to_string());
                }
                None | Some(serde_json::Value::Null) => {
                    parts.push("System.Array.Empty<byte>()".to_string());
                }
                Some(v) => {
                    // Classify the value to determine how to interpret it:
                    // - File paths (like "pdf/fake.pdf") → File.ReadAllBytes(path)
                    // - Inline text → System.Text.Encoding.UTF8.GetBytes()
                    // - Base64 → Convert.FromBase64String()
                    if let Some(s) = v.as_str() {
                        let bytes_code = classify_bytes_value_csharp(s);
                        parts.push(bytes_code);
                    } else if let Some(bytes) = byte_array(v) {
                        let items: Vec<String> = bytes.iter().map(u8::to_string).collect();
                        parts.push(format!("new byte[] {{ {} }}", items.join(", ")));
                    } else {
                        // Literal arrays or other non-string types: use as-is
                        let cs_str = json_to_csharp(v);
                        parts.push(format!("System.Text.Encoding.UTF8.GetBytes({cs_str})"));
                    }
                }
            }
            continue;
        }

        if arg.arg_type == "mock_url" {
            let value = fixture.resolve_field(&arg.field);
            if let Some(url) = crate::e2e::codegen::preserved_url_literal(fixture.preserve_input_urls, value) {
                setup_lines.push(format!("var {} = \"{}\";", arg.name, escape_csharp(url)));
                if let Some(req_type) = adapter_request_type {
                    let req_var = format!("{}Req", arg.name);
                    setup_lines.push(format!("var {req_var} = new {req_type} {{ Url = {} }};", arg.name));
                    parts.push(req_var);
                } else {
                    parts.push(arg.name.clone());
                }
                continue;
            }
            if fixture.has_host_root_route() {
                let env_key = format!("MOCK_SERVER_{}", fixture_id.to_uppercase());
                setup_lines.push(format!(
                    "var _pfUrl_{name} = Environment.GetEnvironmentVariable(\"{env_key}\");",
                    name = arg.name,
                ));
                setup_lines.push(format!(
                    "var {} = !string.IsNullOrEmpty(_pfUrl_{name}) ? _pfUrl_{name} : Environment.GetEnvironmentVariable(\"MOCK_SERVER_URL\") + \"/fixtures/{fixture_id}\";",
                    arg.name,
                    name = arg.name,
                ));
            } else {
                setup_lines.push(format!(
                    "var {} = Environment.GetEnvironmentVariable(\"MOCK_SERVER_URL\") + \"/fixtures/{fixture_id}\";",
                    arg.name,
                ));
            }
            if let Some(req_type) = adapter_request_type {
                let req_var = format!("{}Req", arg.name);
                setup_lines.push(format!("var {req_var} = new {req_type} {{ Url = {} }};", arg.name));
                parts.push(req_var);
            } else {
                parts.push(arg.name.clone());
            }
            continue;
        }

        if arg.arg_type == "mock_url_list" {
            // List<string> of URLs: each element is either a bare path (`/seed1`) — prefixed
            // with the per-fixture mock-server URL at runtime — or an absolute URL kept as-is.
            // Mirrors `mock_url` resolution: `MOCK_SERVER_<FIXTURE_ID>` first, then
            // `MOCK_SERVER_URL/fixtures/<id>`. Emitted as a typed `List<string>` so it matches
            // the C# binding signature (`Task<BatchScrapeResults> BatchScrapeAsync(handle, List<string> urls)`),
            // which does not accept `string[]`.
            let env_key = format!("MOCK_SERVER_{}", fixture_id.to_uppercase());
            // Try both the declared field and common aliases (batch_urls, urls, etc.)
            let val = fixture.resolve_urls_field(&arg.field).clone();
            if let Some(urls) = crate::e2e::codegen::preserved_url_list(fixture.preserve_input_urls, &val) {
                let literals: Vec<String> = urls.iter().map(|url| format!("\"{}\"", escape_csharp(url))).collect();
                let name = &arg.name;
                setup_lines.push(format!(
                    "var {name} = new System.Collections.Generic.List<string>(new string[] {{ {} }});",
                    literals.join(", ")
                ));
                if let Some(req_type) = adapter_request_type {
                    let req_var = format!("{name}Req");
                    setup_lines.push(format!("var {req_var} = new {req_type} {{ Urls = {name} }};"));
                    parts.push(req_var);
                } else {
                    parts.push(name.clone());
                }
                continue;
            }
            let paths: Vec<String> = if let Some(arr) = val.as_array() {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| format!("\"{}\"", escape_csharp(s))))
                    .collect()
            } else {
                Vec::new()
            };
            let paths_literal = paths.join(", ");
            let name = &arg.name;
            setup_lines.push(format!(
                "var _pfBase_{name} = Environment.GetEnvironmentVariable(\"{env_key}\");"
            ));
            setup_lines.push(format!(
                "var _base_{name} = !string.IsNullOrEmpty(_pfBase_{name}) ? _pfBase_{name} : Environment.GetEnvironmentVariable(\"MOCK_SERVER_URL\") + \"/fixtures/{fixture_id}\";"
            ));
            setup_lines.push(format!(
                "var {name} = new System.Collections.Generic.List<string>(new string[] {{ {paths_literal} }}.Select(p => p.StartsWith(\"http\") ? p : _base_{name} + p));"
            ));
            // Wrap the URL list in the adapter's declared request type when one is
            // configured (batch streaming/adapter calls take a typed request, not the
            // bare `List<string>` the binding itself would reject) -- mirrors the
            // `mock_url` wrapping just above and Java's identical `mock_url_list`
            // handling in `java/args.rs`. This used to be a separate post-processing
            // step bolted onto `csharp/streaming.rs` alone, which is exactly the kind
            // of second derivation that silently drifted out of sync with every other
            // caller of `build_args_and_setup` (e.g. the docs snippet renderer). ~keep
            if let Some(req_type) = adapter_request_type {
                let req_var = format!("{name}Req");
                setup_lines.push(format!("var {req_var} = new {req_type} {{ Urls = {name} }};"));
                parts.push(req_var);
            } else {
                parts.push(name.clone());
            }
            continue;
        }

        if arg.arg_type == "handle" {
            // Generate a CreateEngine (or equivalent) call and pass the variable.
            let constructor_name = format!("Create{}", arg.name.to_upper_camel_case());
            let config_value = fixture.resolve_field(&arg.field);
            if config_value.is_null()
                || config_value.is_object() && config_value.as_object().is_some_and(|o| o.is_empty())
            {
                // When config is null or empty object:
                // - If the config type is default-constructible, emit new T()
                // - Otherwise, emit null (will fail at runtime with ArgumentNullException)
                let config_type = resolve_handle_config_type(arg, options_type, type_defs);
                let default_config = if let Some(ctype) = &config_type {
                    if is_default_constructible(ctype, type_defs) {
                        format!("new {ctype}()")
                    } else {
                        "null".to_string()
                    }
                } else {
                    "null".to_string()
                };
                setup_lines.push(format!(
                    "var {} = {class_name}.{constructor_name}({default_config});",
                    arg.name,
                ));
            } else {
                // Sort discriminator fields ("type") to appear first in nested objects so
                // System.Text.Json [JsonPolymorphic] can find the type discriminator before
                // reading other properties (a requirement as of .NET 8).
                let config_type = resolve_handle_config_type(arg, options_type, type_defs);
                let wire_value = match &config_type {
                    Some(config_type) => ByteWire { type_defs, enums }.named(config_value, config_type),
                    None => config_value.clone(),
                };
                let sorted = sort_discriminator_first(wire_value);
                let json_str = serde_json::to_string(&sorted).unwrap_or_default();
                let name = &arg.name;
                if let Some(config_type) = config_type {
                    setup_lines.push(format!(
                        "var {name}Config = JsonSerializer.Deserialize<{config_type}>(\"{}\", ConfigOptions)!;",
                        escape_csharp(&json_str),
                    ));
                    setup_lines.push(format!(
                        "var {} = {class_name}.{constructor_name}({name}Config);",
                        arg.name,
                        name = name,
                    ));
                } else {
                    setup_lines.push(format!("var {} = {class_name}.{constructor_name}(null);", arg.name,));
                }
            }
            parts.push(arg.name.clone());
            continue;
        }

        if arg.arg_type == "test_backend" {
            if let Some(trait_name) = &arg.trait_name
                && let Some(trait_bridge) = config
                    .trait_bridges_for(crate::core::config::Language::Csharp)
                    .find(|tb| tb.trait_name == *trait_name)
            {
                // Collect methods from both the main trait and its super-trait (if present).
                // The super-trait methods are needed so stubs implement the full interface.
                let mut methods: Vec<&crate::core::ir::MethodDef> = type_defs
                    .iter()
                    .find(|t| t.name == *trait_name)
                    .map(|t| t.methods.iter().collect())
                    .unwrap_or_default();

                // If there's a super-trait, also collect its methods.
                let mut inherited_methods: Vec<crate::core::ir::MethodDef> = Vec::new();
                if let Some(super_trait) = &trait_bridge.super_trait {
                    // Extract the simple name from the full path (e.g., "Plugin" from "crate::plugins::Plugin").
                    let super_trait_simple = super_trait.rsplit("::").next().unwrap_or(super_trait.as_str());
                    if let Some(super_type) = type_defs.iter().find(|t| t.name == super_trait_simple) {
                        for method in &super_type.methods {
                            // Only add if not already present (avoid duplicates).
                            if !methods.iter().any(|m| m.name == method.name) {
                                let mut inherited = method.clone();
                                inherited.trait_source = Some(super_trait.clone());
                                inherited_methods.push(inherited);
                            }
                        }
                    }
                }
                for method in &inherited_methods {
                    methods.push(method);
                }

                let enum_names: std::collections::HashSet<&str> = enums.iter().map(|e| e.name.as_str()).collect();
                let excluded_named = crate::e2e::codegen::recipe::trait_bridge_excluded_type_names_with_enums(
                    config,
                    crate::core::config::Language::Csharp,
                    type_defs,
                    &methods,
                    &enum_names,
                );
                let emission = emit_test_backend_with_class_name(
                    trait_bridge,
                    &methods,
                    fixture,
                    class_name,
                    &excluded_named,
                    &crate::e2e::codegen::recipe::opaque_type_names(type_defs),
                    &enums
                        .iter()
                        .filter(|e| e.variants.iter().any(|variant| !variant.fields.is_empty()))
                        .map(|e| e.name.as_str())
                        .collect(),
                );
                // setup_block is a private nested class declaration — must be at class
                // scope in C#, not inside the method body.
                class_decls.push(emission.setup_block);
                parts.push(emission.arg_expr);
                if !emission.teardown_block.is_empty() {
                    teardown_lines.push(emission.teardown_block);
                }
                continue;
            }
            // A `test_backend` arg fills a non-null C# stub parameter — there is no
            // compilable value to fall back to when the trait isn't configured. Fail
            // generation loudly instead of silently splicing a `null` argument with a
            // comment where the real stub belongs. ~keep
            panic!(
                "C# e2e generator: fixture `{}` declares a `test_backend` arg `{}` with trait `{:?}`, but either it has no `trait_name` configured or no `[[crates.trait_bridges]]` entry matches it; cannot generate a C# stub without a resolvable trait bridge",
                fixture.id, arg.name, arg.trait_name
            );
        }

        let val: Option<&serde_json::Value> = fixture.resolve_field_opt(&arg.field);
        match val {
            None | Some(serde_json::Value::Null) => {
                // No fixture value provided. Determine what to emit:
                // - For explicitly optional parameters, emit null
                // - For json_object args, emit default-constructed value (struct/record) or null (reference type)
                // - For other types, use language-appropriate defaults
                let default_val = match arg.arg_type.as_str() {
                    // Optional string args (e.g. `mime_type: Option<String>`) must be
                    // emitted as `null` so the binding can dispatch the auto-detect
                    // path. Emitting `""` triggers `UnsupportedFormatException` because
                    // the Rust core treats it as an explicit (empty) MIME type.
                    "string" if arg.optional => "null".to_string(),
                    "string" => "\"\"".to_string(),
                    "int" | "integer" => "0".to_string(),
                    "float" | "number" => "0.0d".to_string(),
                    "bool" | "boolean" => "false".to_string(),
                    "json_object" => {
                        // For optional `json_object` args we used to emit bare `null`, but the C#
                        // bindings declare their config parameters as non-nullable reference types
                        // (e.g. `ExtractionConfig config`), so passing null trips
                        // `ArgumentNullException : Value cannot be null. (Parameter 'config')`.
                        // Instead default-construct when we know the type. When `options_via ==
                        // "from_json"` (P/Invoke ABI requires the JSON wire format) emit the
                        // `FromJson("{}")` factory; otherwise emit `new <Type>()`. Fall back to
                        // null only when nothing constructible can be resolved.
                        if options_via == Some("from_json") {
                            if let Some(opts_type) =
                                json_object_csharp_type(arg, options_type, &serde_json::Value::Null)
                            {
                                format!("{opts_type}.FromJson(\"{{}}\")")
                            } else {
                                resolve_json_object_default(
                                    options_type,
                                    &arg.element_type,
                                    &arg.name,
                                    type_defs,
                                    options_via,
                                )
                            }
                        } else {
                            resolve_json_object_default(
                                options_type,
                                &arg.element_type,
                                &arg.name,
                                type_defs,
                                options_via,
                            )
                        }
                    }
                    _ => "null".to_string(),
                };
                parts.push(default_val);
            }
            Some(v) => {
                if arg.arg_type == "json_object" {
                    let json_object_type = json_object_csharp_type(arg, options_type, v);
                    // `options_via = "from_json"`: deserialize the entire value (object,
                    // array, or scalar) as the options type. This sidesteps per-field
                    // type ambiguity — e.g. `JsonElement?` (untagged unions) or
                    // `List<NamedRecord>` whose element type cannot be inferred from
                    // JSON shape alone — by delegating to System.Text.Json.
                    if options_via == Some("from_json")
                        && let Some(opts_type) = json_object_type
                    {
                        let sorted = sort_discriminator_first(ByteWire { type_defs, enums }.named(v, opts_type));
                        let json_str = serde_json::to_string(&sorted).unwrap_or_default();
                        let escaped = escape_csharp(&json_str);
                        // Use the binding-emitted `<Type>.FromJson(...)` factory so any
                        // System.Text.Json deserialization failure is wrapped in
                        // `<Crate>Exception`, allowing error fixtures asserting
                        // `Assert.ThrowsAny<<Crate>Exception>(...)` to catch the parse
                        // failure (e.g. `Unknown FilePurpose value: invalid-purpose`).
                        if crate::e2e::codegen::value_contains_mock_url_placeholder(&sorted) {
                            let env_key = crate::e2e::codegen::mock_url_env_key(fixture_id);
                            let base_var = format!("{}_MockBaseUrl", arg.name.to_upper_camel_case());
                            let json_var = format!("{}_Json", arg.name.to_upper_camel_case());
                            setup_lines.push(format!(
                                "var {base_var} = Environment.GetEnvironmentVariable(\"{env_key}\") ?? Environment.GetEnvironmentVariable(\"MOCK_SERVER_URL\") + \"/fixtures/{fixture_id}\";"
                            ));
                            setup_lines.push(format!(
                                "var {json_var} = \"{escaped}\".Replace(\"{}\", {base_var});",
                                crate::e2e::codegen::MOCK_URL_PLACEHOLDER
                            ));
                            parts.push(format!("{opts_type}.FromJson({json_var})"));
                        } else {
                            parts.push(format!("{opts_type}.FromJson(\"{escaped}\")",));
                        }
                        continue;
                    }
                    // Array value: generate a typed List<T> based on element_type.
                    if v.is_array() {
                        let wire_value = match &arg.element_type {
                            Some(element_type) => ByteWire { type_defs, enums }.named(v, element_type),
                            None => v.clone(),
                        };
                        let arr = wire_value.as_array().map(Vec::as_slice).unwrap_or_default();
                        if crate::e2e::codegen::value_contains_mock_url_placeholder(v) {
                            let env_key = crate::e2e::codegen::mock_url_env_key(fixture_id);
                            let base_var = format!("{}_MockBaseUrl", arg.name.to_upper_camel_case());
                            let json_var = format!("{}_Json", arg.name.to_upper_camel_case());
                            let json_str = serde_json::to_string(&wire_value).unwrap_or_default();
                            let escaped = escape_csharp(&json_str);
                            let element_type = arg.element_type.as_deref().unwrap_or("object");
                            let element_type = csharp_scalar_type(element_type).unwrap_or(element_type);
                            setup_lines.push(format!(
                                "var {base_var} = Environment.GetEnvironmentVariable(\"{env_key}\") ?? Environment.GetEnvironmentVariable(\"MOCK_SERVER_URL\") + \"/fixtures/{fixture_id}\";"
                            ));
                            setup_lines.push(format!(
                                "var {json_var} = \"{escaped}\".Replace(\"{}\", {base_var});",
                                crate::e2e::codegen::MOCK_URL_PLACEHOLDER
                            ));
                            parts.push(format!(
                                "JsonSerializer.Deserialize<List<{element_type}>>({json_var}, ConfigOptions)!"
                            ));
                            continue;
                        }
                        // With no hint, only the declared parameter knows the element type.
                        let declared = target_params
                            .param_for(&arg.name, index)
                            .filter(|_| arg.element_type.is_none())
                            .and_then(|param| render_typed_collection(v, &param.ty, ByteWire { type_defs, enums }));
                        parts.push(
                            declared.unwrap_or_else(|| json_array_to_csharp_list(arr, arg.element_type.as_deref())),
                        );
                        continue;
                    }
                    // Object value with known type: generate idiomatic C# object initializer.
                    if let Some(opts_type) = json_object_type
                        && let Some(obj) = v.as_object()
                    {
                        parts.push(csharp_object_initializer_with_enums(
                            obj,
                            opts_type,
                            enum_fields,
                            nested_types,
                            type_defs,
                            enums,
                            &fixture.docs_files_for_arg(&arg.field),
                            "",
                        ));
                        continue;
                    }
                }
                if let Some(typed) = ir_typed_csharp_expression(arg, index, v, target_params, type_defs, enums) {
                    parts.push(typed);
                    continue;
                }
                parts.push(json_to_csharp(v));
            }
        }
    }

    (setup_lines, parts.join(", "))
}

/// The C# expression for an argument whose *declared* parameter type the core IR resolved, or
/// `None` to keep the existing `arg_type`-only lowering.
///
/// This is the C# answer to the shared question [`TargetParams`] poses, not a shared verdict.
/// `ArgMapping::arg_type` defaults to `"string"`, so before the seam a fixture value bound for a
/// DTO- or enum-typed parameter fell through to [`json_to_csharp`], which renders an object as a
/// *quoted JSON string literal* and a string as a *quoted string literal*; `csc` rejects both
/// against a record or `enum` parameter. Both replacements are spellings this file already emits
/// elsewhere, and both match what `backends::csharp::gen_bindings` writes: a record comes back
/// through `JsonSerializer.Deserialize<T>(json, ConfigOptions)!` (the snippet template declares its
/// own `ConfigOptions` whenever `JsonSerializer` appears in the rendered body), and an enum is
/// named by its member, exactly as the `enum_fields` branch of [`csharp_object_initializer`] does.
///
/// The member is resolved through the enum's own IR rather than by case-converting the wire value:
/// `gen_enum` pairs `[JsonPropertyName(json_name)]` with the member `to_csharp_name(variant.name)`,
/// where `json_name` is the variant's `serde(rename)` if it has one and `wire_variant_value`
/// otherwise. Case-converting the wire value happens to agree for `snake_case`, and disagrees for
/// `kebab-case` and for any explicit rename, so the pairing is read off the emitter instead. ~keep
///
/// Deliberately narrow, matching the Java conversion. Only a bare `TypeRef::Named` qualifies -- an
/// `Option<T>`/`Vec<T>` parameter wants a wrapper this expression does not build. Only a *value
/// shape that matches* qualifies: an object for a record, a string for an enum. Only a **unit-only**
/// enum qualifies, because `gen_enum` turns a data-carrying enum into a record hierarchy with no
/// members to name. And a wire value naming no variant keeps its literal: a fixture may be feeding
/// a deliberately invalid value to exercise the binding's own validation, and inventing a member for
/// it would both fail to compile and delete the test's point. ~keep
fn ir_typed_csharp_expression(
    arg: &crate::e2e::config::ArgMapping,
    index: usize,
    value: &serde_json::Value,
    target_params: TargetParams<'_>,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[EnumDef],
) -> Option<String> {
    let TypeRef::Named(declared) = &target_params.param_for(&arg.name, index)?.ty else {
        return None;
    };
    if let Some(text) = value.as_str()
        && let Some(enum_def) = enums
            .iter()
            .find(|enum_def| &enum_def.name == declared && enum_def.variants.iter().all(|v| v.fields.is_empty()))
    {
        let variant = enum_def
            .variants
            .iter()
            .find(|variant| csharp_enum_wire_value(enum_def, variant) == text)?;
        return Some(format!(
            "{}.{}",
            csharp_type_name(declared),
            to_csharp_name(&variant.name)
        ));
    }
    if value.is_object() && type_defs.iter().any(|type_def| &type_def.name == declared) {
        let json = serde_json::to_string(&ByteWire { type_defs, enums }.named(value, declared)).unwrap_or_default();
        return Some(format!(
            "JsonSerializer.Deserialize<{}>(\"{}\", ConfigOptions)!",
            csharp_type_name(declared),
            escape_csharp(&json)
        ));
    }
    None
}

/// The JSON value `backends::csharp::gen_bindings::enums::gen_enum` stamps onto a variant's
/// `[JsonPropertyName]`. Duplicating its precedence here (explicit `serde(rename)` first, then
/// `wire_variant_value` under the enum's `rename_all`) is what keeps the e2e member lookup and the
/// emitted binding from disagreeing about which variant a fixture value names. ~keep
fn csharp_enum_wire_value(enum_def: &EnumDef, variant: &crate::core::ir::EnumVariant) -> String {
    variant
        .serde_rename
        .clone()
        .unwrap_or_else(|| wire_variant_value(&variant.name, None, enum_def.serde_rename_all.as_deref()))
}

/// Check if a type can be default-constructed in C#.
/// A type can be default-constructed if all its fields are either optional or have defaults.
fn is_default_constructible(type_name: &str, type_defs: &[crate::core::ir::TypeDef]) -> bool {
    type_defs.iter().find(|ty| ty.name == type_name).is_some_and(|ty| {
        // Empty types are always constructible
        ty.fields.is_empty() || ty.fields.iter().all(|field| field.optional || field.default.is_some())
    })
}

/// Resolve the default value for a json_object parameter when no fixture value is provided.
///
/// This is called for required (non-optional) json_object parameters. In C#, any type
/// with a parameterless constructor can be default-constructed with `new T()`. This includes
/// records and structs where all fields are optional or have defaults.
///
/// When `options_via == "from_json"`, emit the factory method (e.g., `ExtractionConfig.FromJson("{}")`)
/// instead of the default constructor, as the binding may require this pattern for proper initialization.
///
/// Strategy:
/// 1. Prefer explicit options_type from call config with options_via check
/// 2. Fall back to arg.element_type (must be constructible)
/// 3. Infer from parameter name: try "ParamName" and "ParamNameConfig" (must be constructible)
/// 4. Last resort: `null` (will fail at runtime with ArgumentNullException)
fn resolve_json_object_default(
    options_type: Option<&str>,
    element_type: &Option<String>,
    param_name: &str,
    type_defs: &[crate::core::ir::TypeDef],
    options_via: Option<&str>,
) -> String {
    // Explicit options_type from call config: highest priority
    if let Some(opts_type) = options_type
        && is_default_constructible(opts_type, type_defs)
    {
        // When options_via == "from_json", use the factory method for consistency
        if options_via == Some("from_json") {
            return format!("{opts_type}.FromJson(\"{{}}\")");
        }
        return format!("new {opts_type}()");
    }
    // Explicit type exists but cannot be default-constructed; fall through

    // Fall back to element_type from arg mapping
    if let Some(elem_type) = element_type
        && is_default_constructible(elem_type, type_defs)
    {
        // When options_via == "from_json", use the factory method for consistency
        if options_via == Some("from_json") {
            return format!("{elem_type}.FromJson(\"{{}}\")");
        }
        return format!("new {elem_type}()");
    }

    // Try to infer type name from parameter name:
    // - Try direct match first (e.g., "config" → "Config")
    // - Then try with "Config" suffix (e.g., "options" → "OptionsConfig")
    // - Also try "Options" and "Settings" suffixes
    let name_upper = param_name.to_upper_camel_case();
    let candidates = [
        name_upper.clone(),
        format!("{name_upper}Config"),
        format!("{name_upper}Options"),
        format!("{name_upper}Settings"),
    ];

    // Helper closure to format result based on options_via
    let format_with_via = |type_name: &str| {
        if options_via == Some("from_json") {
            format!("{type_name}.FromJson(\"{{}}\")")
        } else {
            format!("new {type_name}()")
        }
    };

    // Find a constructible type in candidates
    if let Some(inferred) = candidates
        .iter()
        .find(|cand| is_default_constructible(cand, type_defs))
        .cloned()
    {
        return format_with_via(&inferred);
    }

    // If explicit options_type was provided but not found in type_defs, still trust it
    // (type_defs may not include all C# binding types)
    if let Some(opts_type) = options_type {
        return format_with_via(opts_type);
    }

    // Cannot determine any type name; pass null
    // This will fail at runtime with ArgumentNullException on non-nullable params
    "null".to_string()
}

/// Recursively sort JSON objects so that any key named `"type"` appears first.
///
/// System.Text.Json's `[JsonPolymorphic]` requires the type discriminator to be
/// the first property when deserializing polymorphic types. Fixture config values
/// serialised via serde_json preserve insertion/alphabetical order, which may put
/// `"type"` after other keys (e.g. `"password"` before `"type"` in auth configs).
fn sort_discriminator_first(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut sorted = serde_json::Map::with_capacity(map.len());
            // Insert "type" first if present.
            if let Some(type_val) = map.get("type") {
                sorted.insert("type".to_string(), sort_discriminator_first(type_val.clone()));
            }
            for (k, v) in map {
                if k != "type" {
                    sorted.insert(k, sort_discriminator_first(v));
                }
            }
            serde_json::Value::Object(sorted)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(sort_discriminator_first).collect())
        }
        other => other,
    }
}

/// Emit a C# object initializer for a JSON options object.
///
/// - camelCase fixture keys → PascalCase C# property names
/// - Enum fields (from `enum_fields`) → `EnumType.Member`
/// - Nested objects with known type (from `nested_types`) → `JsonSerializer.Deserialize<T>(...)`
/// - Field types resolved from struct definitions → `JsonSerializer.Deserialize<ActualFieldType>(...)`
/// - Collections → the declared `List<T>`/`Dictionary<K, V>`, see [`render_typed_collection`]
/// - Primitives → C# literals via `json_to_csharp`
///
/// `type_name` and the field type resolved by [`resolve_csharp_field_type_from_struct`] are IR
/// names straight off the Rust source, not C# identifiers — every real
/// `backends::csharp::gen_bindings` emitter runs a type name through
/// [`crate::codegen::naming::csharp_type_name`] before writing it out, and this snippet path must
/// resolve to the identical identifier or the generated C# does not reference a type the binding
/// declares. `csharp_type_name` is idempotent on a name that is already correctly cased, so
/// applying it unconditionally at each splice point below is safe. ~keep
#[cfg(test)]
pub(super) fn csharp_object_initializer(
    obj: &serde_json::Map<String, serde_json::Value>,
    type_name: &str,
    enum_fields: &HashMap<String, String>,
    nested_types: &HashMap<String, String>,
    type_defs: &[crate::core::ir::TypeDef],
    files: &[crate::e2e::fixture::FixtureDocsFileInput],
    pointer: &str,
) -> String {
    csharp_object_initializer_with_enums(
        obj,
        type_name,
        enum_fields,
        nested_types,
        type_defs,
        &[],
        files,
        pointer,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn csharp_object_initializer_with_enums(
    obj: &serde_json::Map<String, serde_json::Value>,
    type_name: &str,
    enum_fields: &HashMap<String, String>,
    nested_types: &HashMap<String, String>,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[EnumDef],
    files: &[crate::e2e::fixture::FixtureDocsFileInput],
    pointer: &str,
) -> String {
    if obj.is_empty() {
        return format!("new {}()", csharp_type_name(type_name));
    }

    // Snake_case fixture keys for fields that are real C# enums in the binding.
    // The fixture string value (e.g. "markdown") maps to `EnumType.Member` (e.g. `OutputFormat.Markdown`).
    static IMPLICIT_ENUM_FIELDS: &[(&str, &str)] = &[("output_format", "OutputFormat")];

    let props: Vec<String> = obj
        .iter()
        .map(|(key, val)| {
            let pascal_key = key.to_upper_camel_case();
            let field_pointer = format!("{pointer}/{key}");
            let implicit_enum_type = IMPLICIT_ENUM_FIELDS
                .iter()
                .find(|(k, _)| *k == key.as_str())
                .map(|(_, t)| *t);
            // Check enum_fields both with the original snake_case key AND with camelCase key.
            // The alef.toml config uses camelCase keys (e.g., "codeBlockStyle"), but fixture
            // JSON uses snake_case keys (e.g., "code_block_style"). So we check both.
            let camel_key = key.to_lower_camel_case();
            // The declared type beats a mapping keyed by the field name alone. ~keep
            let declared_scalar = is_declared_scalar_field(type_name, key, type_defs);
            let cs_val = if files.iter().any(|file| file.field == field_pointer) {
                format!(
                    "System.IO.File.ReadAllBytes(\"{}\")",
                    escape_csharp(val.as_str().unwrap_or_default())
                )
            } else if let Some(enum_type) = enum_fields
                .get(key.as_str())
                .or_else(|| enum_fields.get(camel_key.as_str()))
                .map(String::as_str)
                .or(implicit_enum_type)
                .filter(|_| !val.is_array() && !declared_scalar)
            {
                // Enum: EnumType.Member
                if val.is_null() {
                    "null".to_string()
                } else {
                    let member = val
                        .as_str()
                        .map(|s| s.to_upper_camel_case())
                        .unwrap_or_else(|| "null".to_string());
                    let union = enums.iter().find(|enum_def| {
                        csharp_type_name(&enum_def.name) == enum_type
                            && crate::backends::csharp::gen_bindings::emits_tagged_union(enum_def)
                    });
                    let unit_record = union.and_then(|enum_def| {
                        enum_def.variants.iter().find(|variant| {
                            variant.fields.is_empty()
                                && val
                                    .as_str()
                                    .is_some_and(|text| csharp_enum_wire_value(enum_def, variant) == text)
                        })
                    });
                    // A value that names no unit variant is the payload of the `#[serde(untagged)]`
                    // string variant, the value serde would read it as. ~keep
                    let string_record = union.zip(val.as_str()).and_then(|(enum_def, text)| {
                        let variant = enum_def.variants.iter().find(|variant| {
                            variant.serde_untagged
                                && matches!(variant.fields.as_slice(), [field] if field.ty == TypeRef::String)
                        })?;
                        Some((variant, escape_csharp(text)))
                    });
                    if let Some(variant) = unit_record {
                        format!("new {enum_type}.{}()", csharp_variant_name(&variant.name))
                    } else if let Some((variant, text)) = string_record {
                        format!("new {enum_type}.{}(\"{text}\")", csharp_variant_name(&variant.name))
                    } else {
                        format!("{enum_type}.{member}")
                    }
                }
            } else if let Some(field_type) = resolve_csharp_field_type_from_struct(type_name, key, type_defs) {
                if let Some(object) = val.as_object()
                    && type_defs.iter().any(|definition| definition.name == field_type)
                {
                    csharp_object_initializer_with_enums(
                        object,
                        &field_type,
                        enum_fields,
                        nested_types,
                        type_defs,
                        enums,
                        files,
                        &field_pointer,
                    )
                } else {
                    // Field type resolved from struct definition: deserialize using that type.
                    // This handles model fields (e.g., RerankerConfig.model → RerankerModelType).
                    // Check this BEFORE nested_types to ensure accurate field types take precedence.
                    let normalized = ByteWire { type_defs, enums }
                        .named(&normalize_csharp_enum_values(val, enum_fields), &field_type);
                    let json_str = serde_json::to_string(&normalized).unwrap_or_default();
                    let escaped = escape_csharp(&json_str);
                    let field_type = csharp_type_name(&field_type);
                    format!("JsonSerializer.Deserialize<{field_type}>(\"{escaped}\", ConfigOptions)!")
                }
            } else if let Some(nested_type) = nested_types
                .get(key.as_str())
                .or_else(|| nested_types.get(camel_key.as_str()))
                .filter(|_| !declared_scalar)
            {
                // Explicit nested type mapping: deserialize via JsonSerializer using the binding's custom converters.
                // This handles sealed records, custom JsonConverters, and sealed unions correctly.
                // Only used when field type lookup didn't find a match.
                let normalized =
                    ByteWire { type_defs, enums }.named(&normalize_csharp_enum_values(val, enum_fields), nested_type);
                let json_str = serde_json::to_string(&normalized).unwrap_or_default();
                let escaped = escape_csharp(&json_str);
                format!("JsonSerializer.Deserialize<{nested_type}>(\"{escaped}\", ConfigOptions)!")
            } else if let Some(collection) = type_defs
                .iter()
                .find(|definition| definition.name == type_name)
                .and_then(|definition| definition.fields.iter().find(|field| &field.name == key))
                .and_then(|field| render_typed_collection(val, &field.ty, ByteWire { type_defs, enums }))
            {
                collection
            } else if let Some(arr) = val.as_array() {
                // Only reached when the IR does not declare the field.
                json_array_to_csharp_list(arr, None)
            } else {
                json_to_csharp(val)
            };
            format!("{pascal_key} = {cs_val}")
        })
        .collect();
    format!("new {} {{ {} }}", csharp_type_name(type_name), props.join(", "))
}

/// Whether the IR declares `type_name.field_name` with a type that no binding type can stand in
/// for. A sanitized field's recorded type is a stand-in, so it does not count.
fn is_declared_scalar_field(type_name: &str, field_name: &str, type_defs: &[crate::core::ir::TypeDef]) -> bool {
    type_defs
        .iter()
        .find(|definition| definition.name == type_name)
        .and_then(|definition| definition.fields.iter().find(|field| field.name == field_name))
        .filter(|field| !field.sanitized)
        .is_some_and(|field| {
            let ty = match &field.ty {
                TypeRef::Optional(inner) => inner.as_ref(),
                other => other,
            };
            matches!(
                ty,
                TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Primitive(_)
            )
        })
}

/// Convert enum values in a JSON object to lowercase to match C# [JsonPropertyName] attributes.
/// The JSON deserialization uses JsonPropertyName("lowercase_value"), so fixture enum values
/// (typically PascalCase like "Tildes") must be converted to lowercase ("tildes") for correct
/// deserialization with JsonStringEnumConverter.
fn normalize_csharp_enum_values(value: &serde_json::Value, enum_fields: &HashMap<String, String>) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut result = map.clone();
            for (key, val) in result.iter_mut() {
                // Check both snake_case and camelCase keys, since alef.toml uses camelCase
                // but fixture JSON uses snake_case.
                let camel_key = key.to_lower_camel_case();
                if enum_fields.contains_key(key) || enum_fields.contains_key(camel_key.as_str()) {
                    // This is an enum field; convert the string value to lowercase.
                    if let Some(s) = val.as_str() {
                        *val = serde_json::Value::String(s.to_lowercase());
                    }
                }
            }
            serde_json::Value::Object(result)
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{FieldDef, TypeDef, TypeRef};

    /// `OutputFormat` takes any renderer name through its `#[serde(untagged)]` string variant. A
    /// name that is no unit variant was written as a member the C# record does not have.
    #[test]
    fn an_unknown_name_of_a_string_union_field_constructs_the_string_variant() {
        let output_format = EnumDef {
            name: "OutputFormat".to_string(),
            serde_rename_all: Some("lowercase".to_string()),
            variants: vec![
                crate::core::ir::EnumVariant {
                    name: "Plain".to_string(),
                    ..Default::default()
                },
                crate::core::ir::EnumVariant {
                    name: "Custom".to_string(),
                    fields: vec![FieldDef {
                        name: "_0".to_string(),
                        ty: TypeRef::String,
                        ..FieldDef::default()
                    }],
                    is_tuple: true,
                    serde_untagged: true,
                    ..Default::default()
                },
            ],
            ..EnumDef::default()
        };
        for (value, expected) in [
            ("markdwon", "new OutputFormat.Custom(\"markdwon\")"),
            ("plain", "new OutputFormat.Plain()"),
        ] {
            let obj = serde_json::json!({ "output_format": value });

            let rendered = csharp_object_initializer_with_enums(
                obj.as_object().expect("object"),
                "ExtractConfig",
                &HashMap::new(),
                &HashMap::new(),
                &[],
                std::slice::from_ref(&output_format),
                &[],
                "",
            );

            assert_eq!(rendered, format!("new ExtractConfig {{ OutputFormat = {expected} }}"));
        }
    }

    /// GH#1427: `nested_types` and `enum_fields` are keyed by field name alone, so a `model`
    /// mapping for one struct must not retype another struct's declared `String` field.
    #[test]
    fn a_declared_scalar_field_is_a_literal_whatever_the_name_keyed_maps_say() {
        let type_defs = vec![TypeDef {
            name: "LlmConfig".to_string(),
            fields: vec![
                FieldDef {
                    name: "model".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "fallback_model".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::String)),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        }];
        let obj = serde_json::json!({ "model": "openai/fixture", "fallback_model": "local/fixture" });
        let mapped = HashMap::from([
            ("model".to_string(), "EmbeddingModelType".to_string()),
            ("fallback_model".to_string(), "EmbeddingModelType".to_string()),
        ]);

        for (enum_fields, nested_types) in [(HashMap::new(), mapped.clone()), (mapped, HashMap::new())] {
            let rendered = csharp_object_initializer(
                obj.as_object().expect("object"),
                "LlmConfig",
                &enum_fields,
                &nested_types,
                &type_defs,
                &[],
                "",
            );

            assert!(rendered.contains("Model = \"openai/fixture\""), "{rendered}");
            assert!(rendered.contains("FallbackModel = \"local/fixture\""), "{rendered}");
            assert!(!rendered.contains("EmbeddingModelType"), "{rendered}");
        }
    }

    /// End-to-end regression through the real object-initializer entry point (not just the
    /// element-type resolver in isolation): a `Vec<u8>` struct field given an empty fixture
    /// value must render as an explicitly-typed `byte[]`, never the untyped `List<string>`
    /// default that used to get spliced into a `byte[]`-typed property -- CS0029. ~keep
    #[test]
    fn an_empty_bytes_field_in_an_object_initializer_renders_a_byte_array_not_a_string_list() {
        let type_defs = vec![TypeDef {
            name: "ExtractConfig".to_string(),
            fields: vec![FieldDef {
                name: "payload".to_string(),
                ty: TypeRef::Bytes,
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        }];
        let obj = serde_json::json!({ "payload": [] });
        let obj = obj.as_object().expect("object").clone();

        let rendered = csharp_object_initializer(
            &obj,
            "ExtractConfig",
            &HashMap::new(),
            &HashMap::new(),
            &type_defs,
            &[],
            "",
        );

        assert_eq!(rendered, "new ExtractConfig { Payload = new byte[] {  } }");
        assert!(!rendered.contains("List<string>"), "{rendered}");
    }

    #[test]
    fn test_resolve_json_object_default_with_default_constructible_type() {
        // Create a fixture type that can be default-constructed
        // (all fields are optional or have defaults).
        let my_config = TypeDef {
            name: "MyConfig".to_string(),
            rust_path: "crate::MyConfig".to_string(),
            fields: vec![
                FieldDef {
                    name: "timeout".to_string(),
                    ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
                    optional: true,
                    default: None,
                    doc: String::new(),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "enabled".to_string(),
                    ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                    optional: false,
                    default: Some("true".to_string()),
                    doc: String::new(),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        };

        let type_defs = vec![my_config];

        // Test: when fixture omits a parameter named "my", infer "My" → "MyConfig" and construct it.
        // This tests the pattern that fixed the EmbedTextsAsync(texts, null) failure where
        // omitted config parameters now default-construct instead of passing null.
        let result = resolve_json_object_default(None, &None, "my", &type_defs, None);
        assert_eq!(result, "new MyConfig()", "Expected default construction of MyConfig");
    }

    #[test]
    fn test_resolve_json_object_default_with_from_json_factory() {
        // Create a fixture type that can be default-constructed
        let extraction_config = TypeDef {
            name: "ExtractionConfig".to_string(),
            rust_path: "crate::ExtractionConfig".to_string(),
            fields: vec![],
            ..TypeDef::default()
        };

        let type_defs = vec![extraction_config];

        // Test: when options_via == "from_json", use factory method instead of constructor
        let result =
            resolve_json_object_default(Some("ExtractionConfig"), &None, "config", &type_defs, Some("from_json"));
        assert_eq!(
            result, "ExtractionConfig.FromJson(\"{}\")",
            "Expected factory method for from_json"
        );

        // Test: without options_via, use default constructor
        let result2 = resolve_json_object_default(Some("ExtractionConfig"), &None, "config", &type_defs, None);
        assert_eq!(
            result2, "new ExtractionConfig()",
            "Expected default constructor without from_json"
        );
    }

    #[test]
    fn test_resolve_json_object_default_with_non_default_constructible_type() {
        // Create a type that cannot be default-constructed
        // (has a required field with no default).
        let required_config = TypeDef {
            name: "RequiredConfig".to_string(),
            rust_path: "crate::RequiredConfig".to_string(),
            fields: vec![FieldDef {
                name: "api_key".to_string(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                doc: String::new(),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        };

        let type_defs = vec![required_config];

        // Test: when type cannot be default-constructed, fall back to null
        let result = resolve_json_object_default(None, &None, "config", &type_defs, None);
        assert_eq!(result, "null", "Expected null for non-default-constructible type");
    }

    #[test]
    fn test_resolve_json_object_default_prefers_explicit_type() {
        // Create an explicit options_type and fallback types
        let my_config = TypeDef {
            name: "MyConfig".to_string(),
            rust_path: "crate::MyConfig".to_string(),
            fields: vec![],
            ..TypeDef::default()
        };

        let fallback_config = TypeDef {
            name: "Config".to_string(),
            rust_path: "crate::Config".to_string(),
            fields: vec![],
            ..TypeDef::default()
        };

        let type_defs = vec![my_config, fallback_config];

        // Test: explicit options_type takes highest priority
        let result = resolve_json_object_default(Some("MyConfig"), &None, "config", &type_defs, None);
        assert_eq!(result, "new MyConfig()", "Expected explicit MyConfig");
    }

    #[test]
    fn test_resolve_json_object_default_with_element_type() {
        // Create types for element_type fallback
        let elem_config = TypeDef {
            name: "ElemConfig".to_string(),
            rust_path: "crate::ElemConfig".to_string(),
            fields: vec![],
            ..TypeDef::default()
        };

        let type_defs = vec![elem_config];

        // Test: element_type is preferred over inferred names when explicit options_type is absent
        let result = resolve_json_object_default(None, &Some("ElemConfig".to_string()), "other", &type_defs, None);
        assert_eq!(result, "new ElemConfig()", "Expected ElemConfig from element_type");
    }
}
