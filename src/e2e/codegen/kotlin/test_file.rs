use crate::core::config::ResolvedCrateConfig;
use crate::core::hash::{self, CommentStyle};
use crate::e2e::codegen::scalar_element::scalar_element;
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::sanitize_filename;
use crate::e2e::fixture::Fixture;
use heck::ToUpperCamelCase;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as FmtWrite;

/// Emit a Kotlin snippet that calls `System.setProperty(KEY, VALUE)` for every
/// `[e2e.env]` entry when not already set. JVM OS env is immutable from inside
/// the process; system properties are the runtime-mutable analog. The
/// `getProperty(...) == null` guard preserves any value supplied externally via
/// `-D` flags (setdefault semantics). Emitted inside the companion `init {}`
/// block before `System.loadLibrary`. Returns an empty string when the env
/// map is empty. `env` is a `BTreeMap`, so this already iterates in key order -- no
/// separate sort needed. ~keep
pub(super) fn render_kotlin_env_init(env: &BTreeMap<String, String>) -> String {
    if env.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "            // Suite-level environment defaults from [e2e.env]. JVM OS env is"
    );
    let _ = writeln!(
        out,
        "            // immutable; System.setProperty is the runtime-mutable analog. Each"
    );
    let _ = writeln!(
        out,
        "            // entry uses setdefault semantics: only applied when not already set."
    );
    for (key, value) in env {
        // Kotlin double-quoted strings: escape `\`, `"`, and `$` (string template).
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
        let _ = writeln!(out, "            if (System.getProperty(\"{key}\") == null) {{");
        let _ = writeln!(out, "                System.setProperty(\"{key}\", \"{escaped}\")");
        let _ = writeln!(out, "            }}");
    }
    out
}

pub(super) fn resolve_handle_config_type(
    arg: &crate::e2e::config::ArgMapping,
    options_type: Option<&str>,
    type_defs: &[crate::core::ir::TypeDef],
) -> Option<String> {
    if arg.arg_type != "handle" {
        return None;
    }
    // Explicit options_type override takes priority.
    if let Some(opts) = options_type {
        return Some(opts.to_string());
    }

    // Fallback: try to match the arg.field (e.g., "input.config") against known type names.
    // This handles cases where the parameter name is "config" but the actual type is different.
    let field_name = arg.field.strip_prefix("input.").unwrap_or(&arg.field);

    // Try exact match first (e.g., "ExtractionConfig" if field is "extraction_config")
    let candidate_from_field = field_name.to_upper_camel_case();
    if type_defs.iter().any(|ty| ty.name == candidate_from_field) {
        return Some(candidate_from_field);
    }

    // For fields containing "config", check for "{prefix}Config" pattern.
    if field_name.contains("config") {
        // First try the derived "{field}Config" pattern
        let candidate = format!("{}Config", field_name.to_upper_camel_case());
        if type_defs.iter().any(|ty| ty.name == candidate) {
            return Some(candidate);
        }

        // For generic "config" field, look for a config type in type_defs.
        // Prefer types without underscores (e.g., "ExtractionConfig" over "Extraction_Config"),
        // then fall back to any available config type (alphabetically sorted for stability).
        if field_name == "config" {
            // Find all available config types
            let mut config_types: Vec<_> = type_defs
                .iter()
                .filter(|ty| ty.name.ends_with("Config"))
                .map(|ty| ty.name.clone())
                .collect();

            if config_types.is_empty() {
                return None;
            }

            // Sort: prefer types without underscores and containing primary keywords like "Extraction",
            // then alphabetically for stability.
            config_types.sort_by(|a, b| {
                let a_has_underscore = a.contains('_');
                let b_has_underscore = b.contains('_');
                let a_has_extraction = a.to_lowercase().contains("extraction");
                let b_has_extraction = b.to_lowercase().contains("extraction");

                // Prefer types without underscores
                if a_has_underscore != b_has_underscore {
                    return a_has_underscore.cmp(&b_has_underscore);
                }
                // Prefer types with "extraction" keyword
                if a_has_extraction != b_has_extraction {
                    return b_has_extraction.cmp(&a_has_extraction); // b first if it has extraction
                }
                // Finally, alphabetical order
                a.cmp(b)
            });

            return config_types.first().cloned();
        }
    }

    None
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_test_file(
    category: &str,
    fixtures: &[&Fixture],
    class_name: &str,
    function_name: &str,
    kotlin_pkg_id: &str,
    result_var: &str,
    args: &[crate::e2e::config::ArgMapping],
    options_type: Option<&str>,
    result_is_simple: bool,
    e2e_config: &E2eConfig,
    type_enum_fields: &std::collections::HashMap<String, HashSet<String>>,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
    functions: &[crate::core::ir::FunctionDef],
) -> anyhow::Result<String> {
    render_test_file_inner(
        category,
        fixtures,
        class_name,
        function_name,
        kotlin_pkg_id,
        result_var,
        args,
        options_type,
        result_is_simple,
        e2e_config,
        type_enum_fields,
        false,
        config,
        type_defs,
        enums,
        functions,
    )
}

/// Variant of [`render_test_file`] used by the kotlin_android backend.
///
/// `kotlin_android_style = true` shifts two emission decisions:
///
/// 1. Every emitted `@Test` body is wrapped in `runBlocking { ... }` so the
///    suspend-only public API (the kotlin_android AAR exposes most
///    extraction entry points as `suspend fun`) can be invoked from
///    JUnit's non-suspend `@Test` methods. JVM Kotlin tests keep the
///    previous behaviour and only wrap when a `client_factory` is in play.
/// 2. Option-returning APIs are treated as Kotlin nullable `T?` (the
///    kotlin-android wrapper unwraps Java `Optional<T>` to `T?` at the
///    boundary), so `is_empty` / `not_empty` assertions on a bare option
///    result emit `== null` / `!= null` instead of `.isEmpty` /
///    `.isPresent`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_test_file_android(
    category: &str,
    fixtures: &[&Fixture],
    class_name: &str,
    function_name: &str,
    kotlin_pkg_id: &str,
    result_var: &str,
    args: &[crate::e2e::config::ArgMapping],
    options_type: Option<&str>,
    result_is_simple: bool,
    e2e_config: &E2eConfig,
    type_enum_fields: &std::collections::HashMap<String, HashSet<String>>,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
    functions: &[crate::core::ir::FunctionDef],
) -> anyhow::Result<String> {
    render_test_file_inner(
        category,
        fixtures,
        class_name,
        function_name,
        kotlin_pkg_id,
        result_var,
        args,
        options_type,
        result_is_simple,
        e2e_config,
        type_enum_fields,
        true,
        config,
        type_defs,
        enums,
        functions,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_test_file_inner(
    category: &str,
    fixtures: &[&Fixture],
    class_name: &str,
    function_name: &str,
    kotlin_pkg_id: &str,
    result_var: &str,
    args: &[crate::e2e::config::ArgMapping],
    options_type: Option<&str>,
    result_is_simple: bool,
    e2e_config: &E2eConfig,
    type_enum_fields: &std::collections::HashMap<String, HashSet<String>>,
    kotlin_android_style: bool,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
    functions: &[crate::core::ir::FunctionDef],
) -> anyhow::Result<String> {
    // Imports, the mapper and helpers cover every call the file makes, `follow_up` ones included;
    // only `rendered` get a test method of their own. ~keep
    let rendered = fixtures;
    let follow_ups: Vec<Fixture> = rendered.iter().flat_map(|f| f.follow_up_fixtures()).collect();
    let calls: Vec<&Fixture> = rendered.iter().copied().chain(&follow_ups).collect();
    let fixtures: &[&Fixture] = &calls;

    let mut out = String::new();
    out.push_str(&hash::e2e_header(CommentStyle::DoubleSlash));
    let test_class_name = format!("{}Test", sanitize_filename(category).to_upper_camel_case());

    // If the class_name is fully qualified (contains '.'), import it and use
    // only the simple name for method calls. Otherwise use it as-is.
    let (import_path, simple_class) = if class_name.contains('.') {
        let simple = class_name.rsplit('.').next().unwrap_or(class_name);
        (class_name, simple)
    } else {
        ("", class_name)
    };

    let _ = writeln!(out, "package {kotlin_pkg_id}.e2e");
    let _ = writeln!(out);

    // Detect if any fixture in this group is an HTTP server test.
    let has_http_fixtures = fixtures.iter().any(|f| f.is_http_test());

    // Detect if any non-HTTP fixture uses a client_factory (coroutine-based client).
    // When true, test functions must use `= runBlocking { ... }` to call suspend fns.
    let has_client_factory_fixtures = fixtures.iter().any(|f| {
        if f.is_http_test() {
            return false;
        }
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        let per_call_factory = cc.overrides.get("kotlin").and_then(|o| o.client_factory.as_deref());
        let global_factory = e2e_config
            .call
            .overrides
            .get("kotlin")
            .and_then(|o| o.client_factory.as_deref());
        per_call_factory.or(global_factory).is_some()
    });

    // Collect every (per-call) options_type referenced by fixtures in this file.
    // Per-call kotlin overrides win over the file-level options_type passed in.
    // Each entry is a json_object arg's options_type — we need to import each one.
    let mut per_fixture_options_types: HashSet<String> = HashSet::new();
    for f in fixtures.iter() {
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        // ~keep The same precedence `test_method` resolves the constructed type with: a type it
        // names must be imported, and the mapper that builds it declared.
        let android_overrides = cc.overrides.get("kotlin_android").filter(|_| kotlin_android_style);
        let call_overrides = android_overrides.or_else(|| cc.overrides.get("kotlin"));
        let effective_opts: Option<String> = call_overrides
            .and_then(|o| o.options_type.clone())
            .or_else(|| {
                crate::e2e::codegen::recipe::inherited_options_type(cc, f.resolved_args(cc), options_type)
                    .map(str::to_string)
            })
            .or_else(|| {
                for cand in ["kotlin", "csharp", "c", "go", "php", "python"] {
                    if let Some(o) = cc.overrides.get(cand)
                        && let Some(t) = &o.options_type
                    {
                        return Some(t.clone());
                    }
                }
                None
            });
        if let Some(opts) = effective_opts {
            // Prefer the per-call args (which carry the correct arg_type + field for the
            // resolved call); fall back to the file-level args only when the call has none.
            let fixture_args = if cc.args.is_empty() { args } else { cc.args.as_slice() };
            // Import the options type if the fixture either supplies a json_object value
            // (deserialised via ObjectMapper) OR has an *optional* json_object arg with
            // no value — the generator emits `OptionsType.builder().build()` in that
            // case to keep the call arity correct.
            let needs_opts_type = fixture_args.iter().any(|arg| {
                if arg.arg_type != "json_object" {
                    return false;
                }
                let v = f.resolve_field(&arg.field);
                !v.is_null() || arg.optional
            });
            if needs_opts_type {
                per_fixture_options_types.insert(opts.to_string());
            }
        }
    }
    let needs_object_mapper_for_options = !per_fixture_options_types.is_empty();

    // Collect trait bridge class names used by fixtures in this file (kotlin_android only).
    // These are specified via call overrides, e.g., class = "ValidatorBridge".
    let mut trait_bridge_classes: HashSet<String> = HashSet::new();
    // Collect plugin interface names (e.g., IDocumentExtractor, IValidator) for test stubs.
    let mut plugin_interfaces: HashSet<String> = HashSet::new();
    if kotlin_android_style {
        for f in fixtures.iter() {
            let cc = e2e_config.resolve_call_for_fixture(
                f.call.as_deref(),
                &f.id,
                &f.resolved_category(),
                &f.tags,
                &f.input,
            );
            if let Some(overrides) = cc.overrides.get("kotlin_android")
                && let Some(bridge_class) = &overrides.class
            {
                trait_bridge_classes.insert(bridge_class.clone());
                // Map bridge classes to their plugin interfaces
                match bridge_class.as_str() {
                    "DocumentExtractorBridge" => {
                        plugin_interfaces.insert("IDocumentExtractor".to_string());
                    }
                    "EmbeddingBackendBridge" => {
                        plugin_interfaces.insert("IEmbeddingBackend".to_string());
                    }
                    "OcrBackendBridge" => {
                        plugin_interfaces.insert("IOcrBackend".to_string());
                    }
                    "PostProcessorBridge" => {
                        plugin_interfaces.insert("IPostProcessor".to_string());
                    }
                    "RendererBridge" => {
                        plugin_interfaces.insert("IRenderer".to_string());
                    }
                    "ValidatorBridge" => {
                        plugin_interfaces.insert("IValidator".to_string());
                    }
                    _ => {}
                }
            }
        }
    }

    // Collect element_type classes used by json_object array args (e.g., BatchBytesItem, BatchFileItem).
    // These are needed for both ObjectMapper deserialization and for importing at the top of the file.
    let mut element_type_classes: HashSet<String> = HashSet::new();
    for f in fixtures.iter() {
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        let lang_for_recipe = if kotlin_android_style {
            "kotlin_android"
        } else {
            "kotlin"
        };
        let recipe = crate::e2e::codegen::recipe::ResolvedE2eCallRecipe::resolve(lang_for_recipe, f, cc, type_defs);
        for a in recipe.args.iter() {
            if a.arg_type == "json_object"
                && let Some(element_type) = a.element_type.as_deref()
            {
                // Skip Kotlin built-in primitive types — they don't need imports.
                const KOTLIN_BUILTINS: &[&str] = &[
                    "String", "Int", "Long", "Short", "Byte", "Boolean", "Char", "Float", "Double", "Unit", "Any",
                    "Nothing", "List", "Map", "Set",
                ];
                if !KOTLIN_BUILTINS.contains(&element_type) && scalar_element(element_type).is_none() {
                    element_type_classes.insert(element_type.to_string());
                }
            }
        }
    }

    // Also need ObjectMapper when a handle arg has a non-null config.
    let needs_object_mapper_for_handle = fixtures.iter().any(|f| {
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        let lang_for_recipe = if kotlin_android_style {
            "kotlin_android"
        } else {
            "kotlin"
        };
        let recipe = crate::e2e::codegen::recipe::ResolvedE2eCallRecipe::resolve(lang_for_recipe, f, cc, type_defs);
        recipe.args.iter().filter(|a| a.arg_type == "handle").any(|a| {
            let v = f.resolve_field(&a.field);
            !(v.is_null() || v.is_object() && v.as_object().is_some_and(|o| o.is_empty()))
        })
    });
    // Also need ObjectMapper when a json_object arg has array elements with element_type.
    let needs_object_mapper_for_array_elements = fixtures.iter().any(|f| {
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        let lang_for_recipe = if kotlin_android_style {
            "kotlin_android"
        } else {
            "kotlin"
        };
        let recipe = crate::e2e::codegen::recipe::ResolvedE2eCallRecipe::resolve(lang_for_recipe, f, cc, type_defs);
        recipe
            .args
            .iter()
            .any(|a| a.arg_type == "json_object" && a.element_type.is_some() && !f.resolve_field(&a.field).is_null())
    });
    // HTTP fixtures always need ObjectMapper for JSON body comparison.
    let needs_object_mapper = needs_object_mapper_for_options
        || needs_object_mapper_for_handle
        || needs_object_mapper_for_array_elements
        || has_http_fixtures;

    // Detect if any non-error fixture in this group is a streaming call.  The
    // kotlin_android target collects a Flow<T> into a List via `.toList()`, which
    // requires `import kotlinx.coroutines.flow.toList`.
    let has_streaming_fixtures = kotlin_android_style
        && fixtures.iter().any(|f| {
            if f.is_http_test() {
                return false;
            }
            let cc = e2e_config.resolve_call_for_fixture(
                f.call.as_deref(),
                &f.id,
                &f.resolved_category(),
                &f.tags,
                &f.input,
            );
            crate::e2e::codegen::streaming_assertions::resolve_is_streaming(f, cc.streaming_enabled())
        });
    let streaming_request_types: std::collections::BTreeSet<String> = fixtures
        .iter()
        .filter_map(|fixture| {
            let call = e2e_config.resolve_call_for_fixture(
                fixture.call.as_deref(),
                &fixture.id,
                &fixture.resolved_category(),
                &fixture.tags,
                &fixture.input,
            );
            let lang_for_recipe = if kotlin_android_style {
                "kotlin_android"
            } else {
                "kotlin"
            };
            let adapter_lookup_name = call.core_lookup_name(lang_for_recipe);
            adapter_lookup_name
                .as_deref()
                .and_then(|name| {
                    config.adapters.iter().find(|adapter| {
                        adapter.name == name
                            && matches!(adapter.pattern, crate::core::config::extras::AdapterPattern::Streaming)
                            && adapter.owner_type.is_some()
                    })
                })
                .and_then(|adapter| adapter.params.first())
                .map(|param| param.ty.rsplit("::").next().unwrap_or(&param.ty).to_string())
        })
        .collect();

    // The streaming event-union types a `stream.has_*_event` assertion names. Collected only for
    // fixtures that actually declare such an assertion: the variant check (`it is CrawlEvent.Page`)
    // is the sole place the union is spelled, so importing it unconditionally would leave a dead
    // import on every other streaming file, which Kotlin's unused-import lint flags. ~keep
    let streaming_item_types: std::collections::BTreeSet<String> = fixtures
        .iter()
        .filter(|fixture| {
            fixture.assertions.iter().any(|assertion| {
                assertion
                    .field
                    .as_deref()
                    .is_some_and(|field| field.starts_with("stream.has_") && field.ends_with("_event"))
            })
        })
        .filter_map(|fixture| {
            let call = e2e_config.resolve_call_for_fixture(
                fixture.call.as_deref(),
                &fixture.id,
                &fixture.resolved_category(),
                &fixture.tags,
                &fixture.input,
            );
            let lang_for_recipe = if kotlin_android_style {
                "kotlin_android"
            } else {
                "kotlin"
            };
            let adapter_lookup_name = call.core_lookup_name(lang_for_recipe);
            let adapter_lookup_names: Vec<&str> = adapter_lookup_name.as_deref().into_iter().collect();
            crate::e2e::codegen::recipe::streaming_item_type(call, &config.adapters, &adapter_lookup_names)
                .map(str::to_string)
        })
        .collect();

    // `assertNotNull` is only emitted by `not_error::render_not_error`'s non-streaming
    // branch (the streaming branch asserts on the drained `chunks` list via `assertTrue`
    // instead, see that function's doc comment). A file whose fixtures never reach that
    // branch -- no `not_error` assertion at all, or only streaming ones -- must not import
    // an identifier it never spells; an unconditional import here is exactly that dead
    // import, flagged by Kotlin's unused-import lint the same way checkstyle flags it in
    // the java backend. ~keep
    let needs_assert_not_null = fixtures.iter().any(|f| {
        if f.is_http_test() {
            return false;
        }
        if !f
            .assertions
            .iter()
            .any(|assertion| assertion.assertion_type == "not_error")
        {
            return false;
        }
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        !crate::e2e::codegen::streaming_assertions::resolve_is_streaming(f, cc.streaming_enabled())
    });

    // Effective binding package for FQN imports. When the binding `class_name` is
    // not fully-qualified, fall back to `kotlin_pkg_id` — the kotlin binding emits
    // top-level typealiases at that package (e.g. `package com.github.sample_core_dev`)
    // while the test files live at `<kotlin_pkg_id>.e2e`. Child packages do NOT
    // import their parent's symbols implicitly, so explicit imports are required.
    let binding_pkg_for_imports: String = if !import_path.is_empty() {
        import_path
            .rsplit_once('.')
            .map(|(p, _)| p.to_string())
            .unwrap_or_else(|| kotlin_pkg_id.to_string())
    } else {
        kotlin_pkg_id.to_string()
    };
    let mut imports = super::imports::ImportBlock::new(binding_pkg_for_imports);

    imports.push("org.junit.jupiter.api.Test");
    imports.push("kotlin.test.assertEquals");
    imports.push("kotlin.test.assertTrue");
    imports.push("kotlin.test.assertFalse");
    imports.push("kotlin.test.assertFailsWith");
    if needs_assert_not_null {
        imports.push("kotlin.test.assertNotNull");
    }
    if has_client_factory_fixtures || kotlin_android_style {
        imports.push("kotlinx.coroutines.runBlocking");
    }
    // `Flow<T>.toList()` is only available via this import — it is not part of the
    // standard Flow API in Kotlin 1.x/2.x without the explicit import.
    if has_streaming_fixtures {
        imports.push_extension("kotlinx.coroutines.flow.toList");
    }
    // Only import the binding class when there are non-HTTP fixtures that call it.
    let has_call_fixtures = fixtures.iter().any(|f| !f.is_http_test());
    if has_call_fixtures && !class_name.is_empty() {
        imports.push_binding_type(class_name);
    }
    for request_type in streaming_request_types {
        imports.push_binding_type(&request_type);
    }
    for item_type in streaming_item_types {
        imports.push_binding_type(&item_type);
    }
    let needs_format_metadata_import = fixtures.iter().any(|fixture| {
        fixture.assertions.iter().any(|assertion| {
            assertion
                .field
                .as_deref()
                .is_some_and(|field| super::discriminated::parse_discriminated_union_access(field).is_some())
        })
    });
    if has_call_fixtures && needs_format_metadata_import {
        imports.push_binding_type("FormatMetadata");
    }
    if needs_object_mapper {
        imports.push("com.fasterxml.jackson.databind.ObjectMapper");
        imports.push("com.fasterxml.jackson.datatype.jdk8.Jdk8Module");
        // `registerKotlinModule()` is required on the kotlin_android target so that
        // Jackson can deserialise Kotlin data classes (which have no default
        // constructor). The extension function lives in jackson-module-kotlin.
        if kotlin_android_style {
            imports.push_extension("com.fasterxml.jackson.module.kotlin.registerKotlinModule");
            // `kotlin.time.Duration` is a value class with no natural JSON shape: Jackson has
            // no built-in codec for it, and a fixture literal always spells a duration-typed
            // field as a plain millisecond number (the wire shape `render_kotlin_default`
            // already uses for a `Duration` field's own default — `{n}.milliseconds`, same
            // import). Without a registered (de)serializer, `MAPPER.readValue` on any fixture
            // that touches a `Duration` field throws trying to bind a JSON number onto a type
            // it cannot construct. `Duration.Companion.milliseconds` is the extension the
            // registered deserializer below uses to build one back from that number. ~keep
            imports.push_extension("kotlin.time.Duration.Companion.milliseconds");
        }
    }
    // Import every options type referenced by per-call kotlin overrides in this file.
    // Options-type imports are needed for both ObjectMapper deserialisation and for
    // optional-arg defaults emitted as `OptionsType.builder().build()`.
    if has_call_fixtures {
        let mut sorted_opts: Vec<&String> = per_fixture_options_types.iter().collect();
        sorted_opts.sort();
        for opts_type in sorted_opts {
            imports.push_binding_type(opts_type);
        }
    }
    // Import element_type classes used by json_object array args (e.g., BatchBytesItem, BatchFileItem).
    let mut sorted_elements: Vec<&String> = element_type_classes.iter().collect();
    sorted_elements.sort();
    for element_type in sorted_elements {
        imports.push_binding_type(element_type);
    }
    // Import trait bridge classes used by fixtures (kotlin_android only).
    let mut sorted_bridges: Vec<&String> = trait_bridge_classes.iter().collect();
    sorted_bridges.sort();
    for bridge_class in sorted_bridges {
        imports.push_binding_type(bridge_class);
    }
    // Import plugin interfaces used by test stubs (kotlin_android only).
    if !plugin_interfaces.is_empty() {
        let mut sorted_interfaces: Vec<&String> = plugin_interfaces.iter().collect();
        sorted_interfaces.sort();
        for iface in sorted_interfaces {
            imports.push_binding_type(iface);
        }
        // Wildcard import to cover all plugin-related types (ExtractionResult, ExtractionConfig,
        // OcrConfig, OcrBackendType, ProcessingStage, etc.) used by trait bridge test stubs.
        imports.push_binding_type("*");
    }
    let mut handle_config_types: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for f in fixtures.iter() {
        let cc =
            e2e_config.resolve_call_for_fixture(f.call.as_deref(), &f.id, &f.resolved_category(), &f.tags, &f.input);
        let lang_for_recipe = if kotlin_android_style {
            "kotlin_android"
        } else {
            "kotlin"
        };
        let recipe = crate::e2e::codegen::recipe::ResolvedE2eCallRecipe::resolve(lang_for_recipe, f, cc, type_defs);
        for arg in recipe.args.iter().filter(|arg| arg.arg_type == "handle") {
            let value = f.resolve_field(&arg.field);
            if value.is_null() || value.is_object() && value.as_object().is_some_and(|o| o.is_empty()) {
                continue;
            }
            if let Some(config_type) = resolve_handle_config_type(arg, recipe.options_type, type_defs) {
                handle_config_types.insert(config_type);
            }
        }
    }
    for config_type in handle_config_types {
        imports.push_binding_type(&config_type);
    }
    let imports_start = out.len();
    out.push_str(&imports.render());
    let imports_end = out.len();
    let _ = writeln!(out);

    let _ = writeln!(out, "/** E2e tests for category: {category}. */");
    let _ = writeln!(out, "class {test_class_name} {{");

    // kotlin_android tests always need JNI library loading in a companion object.
    // JVM-only (non-android) tests only create companion object if ObjectMapper is needed.
    let needs_companion = needs_object_mapper || kotlin_android_style;

    if needs_companion {
        let _ = writeln!(out);
        let _ = writeln!(out, "    companion object {{");

        // Load native JNI library for kotlin_android tests.
        // Use the resolved JNI library name (matches `[crates.ffi] prefix`
        // when set, falling back to the crate name) so it stays in sync with
        // the cdylib name baked into the generated JNI Cargo.toml's
        // `[lib] name`. Hard-coding `{crate_name}_jni` here breaks for crates
        // that override `[crates.ffi] prefix`, causing tests to
        // System.loadLibrary the wrong name and fail with UnsatisfiedLinkError
        // at class init.
        if kotlin_android_style {
            let jni_lib_name = config.jni_lib_name();
            let _ = writeln!(out, "        init {{");
            // Inject every `[e2e.env]` entry before System.loadLibrary so any
            // JNI ctor that reads JVM system properties sees the configured
            // values. JVM System.setProperty is the runtime-mutable analog of
            // OS env (OS env is immutable from inside the JVM). `setdefault`
            // semantics: existing properties are preserved.
            let env_block = render_kotlin_env_init(&e2e_config.env);
            if !env_block.is_empty() {
                out.push_str(&env_block);
            }
            let _ = writeln!(out, "            try {{");
            let _ = writeln!(out, "                System.loadLibrary(\"{jni_lib_name}\")");
            let _ = writeln!(out, "            }} catch (e: UnsatisfiedLinkError) {{");
            let _ = writeln!(
                out,
                "                System.err.println(\"Failed to load {jni_lib_name} library: ${{e.message}}\")"
            );
            let _ = writeln!(
                out,
                "                val libPath = System.getProperty(\"java.library.path\")"
            );
            let _ = writeln!(
                out,
                "                System.err.println(\"java.library.path: $libPath\")"
            );
            let _ = writeln!(out, "                throw e");
            let _ = writeln!(out, "            }}");
            let _ = writeln!(out, "        }}");
        }

        // `kotlin_android_style` tests include Kotlin data classes (e.g. ChatCompletionRequest)
        // that have no default constructor. Jackson needs `registerKotlinModule()` to use the
        // primary constructor for deserialization. Non-android (JVM) targets use Java records
        // and builders, which Jackson handles without the extra module.
        if needs_object_mapper {
            // `kotlin.time.Duration` has no natural JSON shape, so a fixture that touches a
            // `Duration`-typed field (e.g. `BrowserConfig.extraWait`) needs an explicit codec
            // registered before `MAPPER.readValue`/`writeValueAsString` can round-trip it —
            // see the `imports.push("kotlin.time.Duration.Companion.milliseconds")` call
            // above for why the wire shape is a plain millisecond number. Only relevant for
            // `kotlin_android_style`: the non-android JVM target's Java-record DTOs never
            // surface `kotlin.time.Duration`. ~keep
            if kotlin_android_style {
                let _ = writeln!(
                    out,
                    "        private val MAPPER = ObjectMapper().registerModule(Jdk8Module()).registerModule("
                );
                let _ = writeln!(out, "            com.fasterxml.jackson.databind.module.SimpleModule()");
                let _ = writeln!(
                    out,
                    "                .addSerializer(kotlin.time.Duration::class.java, object : com.fasterxml.jackson.databind.JsonSerializer<kotlin.time.Duration>() {{"
                );
                let _ = writeln!(
                    out,
                    "                    override fun serialize(value: kotlin.time.Duration, gen: com.fasterxml.jackson.core.JsonGenerator, serializers: com.fasterxml.jackson.databind.SerializerProvider) {{"
                );
                let _ = writeln!(
                    out,
                    "                        gen.writeNumber(value.inWholeMilliseconds)"
                );
                let _ = writeln!(out, "                    }}");
                let _ = writeln!(out, "                }})");
                let _ = writeln!(
                    out,
                    "                .addDeserializer(kotlin.time.Duration::class.java, object : com.fasterxml.jackson.databind.JsonDeserializer<kotlin.time.Duration>() {{"
                );
                let _ = writeln!(
                    out,
                    "                    override fun deserialize(p: com.fasterxml.jackson.core.JsonParser, ctxt: com.fasterxml.jackson.databind.DeserializationContext): kotlin.time.Duration {{"
                );
                let _ = writeln!(out, "                        return p.longValue.milliseconds");
                let _ = writeln!(out, "                    }}");
                let _ = writeln!(out, "                }})");
                let _ = writeln!(
                    out,
                    "        ).registerKotlinModule().setPropertyNamingStrategy(com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE)"
                );
            } else {
                let _ = writeln!(
                    out,
                    "        private val MAPPER = ObjectMapper().registerModule(Jdk8Module()).setPropertyNamingStrategy(com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE)"
                );
            }
        }
        let _ = writeln!(out, "    }}");
    }

    let fixtures_start = out.len();
    for fixture in rendered {
        super::test_method::render_test_method(
            &mut out,
            fixture,
            simple_class,
            function_name,
            result_var,
            args,
            options_type,
            result_is_simple,
            e2e_config,
            type_enum_fields,
            kotlin_android_style,
            config,
            type_defs,
            enums,
            functions,
        )?;
        let _ = writeln!(out);
    }

    // Emit the `mock.*` once-per-suite request-count helper (alef issue #443) iff this file's
    // rendered test methods actually call it. Mirrors `java::test_file`'s identical gate: a
    // private member function appended directly to the class body, not gated behind any of the
    // `needs_*` import flags above, since the helper uses fully-qualified `java.net.http` types
    // and needs no import.
    let mock_lang = if kotlin_android_style {
        "kotlin_android"
    } else {
        "kotlin"
    };
    if let Ok(capture) = crate::e2e::codegen::mock_assertions::mock_capture(mock_lang)
        && out[fixtures_start..].contains(capture.helper_name)
        && let Some(rendered) = crate::e2e::codegen::mock_assertions::render_helper(mock_lang)
    {
        out.push('\n');
        out.push_str(&rendered);
    }

    if kotlin_android_style {
        for type_name in super::assertion_imports::candidates(fixtures, e2e_config, type_defs, enums, functions) {
            imports.push_binding_type(&type_name);
        }
        imports.retain_referenced(&out[imports_end..]);
        out.replace_range(imports_start..imports_end, &imports.render());
    }

    let _ = writeln!(out, "}}");
    Ok(out)
}

/// Returns true when `ty` is a `Named(T)` reference (or `Optional<Named(T)>`)
/// where `T` is **not** a known struct name. Such fields are enum-typed and
/// must route through `.getValue()` in generated assertions.
pub(super) fn is_enum_typed(ty: &crate::core::ir::TypeRef, struct_names: &HashSet<&str>) -> bool {
    use crate::core::ir::TypeRef;
    match ty {
        TypeRef::Named(name) => !struct_names.contains(name.as_str()),
        TypeRef::Optional(inner) => {
            matches!(inner.as_ref(), TypeRef::Named(name) if !struct_names.contains(name.as_str()))
        }
        _ => false,
    }
}

#[cfg(test)]
mod env_init_tests {
    use super::render_kotlin_env_init;
    use std::collections::BTreeMap;

    #[test]
    fn render_kotlin_env_init_emits_setdefault_with_sorted_keys() {
        let mut env = BTreeMap::new();
        env.insert("E2E_ALLOW_PRIVATE_NETWORK".to_string(), "true".to_string());
        env.insert("ALEF_FOO".to_string(), "bar".to_string());
        let block = render_kotlin_env_init(&env);
        assert!(
            block.contains("if (System.getProperty(\"ALEF_FOO\") == null) {"),
            "got: {block}"
        );
        assert!(
            block.contains("System.setProperty(\"ALEF_FOO\", \"bar\")"),
            "got: {block}"
        );
        assert!(
            block.contains("if (System.getProperty(\"E2E_ALLOW_PRIVATE_NETWORK\") == null) {"),
            "got: {block}"
        );
        assert!(
            block.contains("System.setProperty(\"E2E_ALLOW_PRIVATE_NETWORK\", \"true\")"),
            "got: {block}"
        );
        let alef_pos = block.find("ALEF_FOO").unwrap();
        let e2e_pos = block.find("E2E_ALLOW_PRIVATE_NETWORK").unwrap();
        assert!(alef_pos < e2e_pos, "keys must be sorted alphabetically; got: {block}");
    }

    #[test]
    fn render_kotlin_env_init_empty_when_no_env_configured() {
        let env = BTreeMap::new();
        assert_eq!(render_kotlin_env_init(&env), "");
    }

    #[test]
    fn render_kotlin_env_init_escapes_quotes_and_dollar() {
        let mut env = BTreeMap::new();
        env.insert("Q".to_string(), "a\"b$c\\d".to_string());
        let block = render_kotlin_env_init(&env);
        assert!(
            block.contains("System.setProperty(\"Q\", \"a\\\"b\\$c\\\\d\")"),
            "got: {block}"
        );
    }
}
