use super::*;

/// The core IR type of a `handle` argument's config object, or `None` when the IR does not
/// determine one.
///
/// Resolved from the constructor the emitted call actually names: a `handle` argument `engine`
/// renders as `createEngine(engineConfig)`, whose core symbol is the free function
/// `create_engine`, whose declared parameter is `config: Option<CrawlConfig>`. Asking the IR is
/// what closes the gap this generator had: the binding emitter derived `createEngine` from that
/// same signature, while the e2e emitter had no way to reach it and dumped the config object
/// untyped. `options_type` is deliberately NOT a fallback here — on the test-file path it
/// resolves to the file-level `[e2e.call.overrides.<lang>]` default, which is a claim about a
/// call's *options* parameter and not about the handle's constructor, so reading it as one would
/// re-type the config against a struct nobody said it was. ~keep
///
/// A signature the IR does not carry, a parameter that names no struct, or a name absent from
/// `type_defs` all yield `None`, which leaves the caller on exactly the untyped path it took
/// before this seam existed.
fn handle_config_ir_type<'a>(
    arg: &ArgMapping,
    ir: crate::e2e::codegen::call_ir::CallIr<'a>,
    type_defs: &'a [TypeDef],
) -> Option<&'a str> {
    let signature = ir.signature(&format!(
        "create_{}",
        heck::ToSnakeCase::to_snake_case(arg.name.as_str())
    ))?;
    let field = arg.field.strip_prefix("input.").unwrap_or(&arg.field);
    let param = signature
        .params
        .iter()
        .find(|param| param.name == field)
        .or(match signature.params {
            [only] => Some(only),
            _ => None,
        })?;
    let type_name = crate::e2e::codegen::call_ir::named_type(&param.ty)?;
    type_defs
        .iter()
        .any(|definition| definition.name == type_name)
        .then_some(type_name)
}

/// `target` is what the core IR declares about the parameters these arguments fill. Both the
/// documentation-snippet caller and the e2e test-file caller supply a real one (via
/// `ResolvedE2eCallRecipe::target_params`, opted into IR-aware lowering with `.with_functions`);
/// a handful of unit tests below still pass
/// [`crate::e2e::codegen::call_ir::TargetParams::IrAbsent`] directly, which licenses no claim, so
/// every rendering falls back to exactly what it emitted before the seam existed for those.
/// Mirrors the `go` emitter, which threads the same seam to the same two kinds of caller. ~keep
/// Whether a config object carries a field whose IR type is an enum (directly or through
/// `Option`/`Vec`). Such a literal is rendered from JSON with bare strings, which TypeScript's
/// generated enum type rejects, so the typed binding needs an assertion. A literal whose fields
/// are all scalar or struct-typed is already assignable and keeps the annotation alone.
fn object_has_enum_valued_field(
    value: &serde_json::Value,
    type_name: &str,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(type_def) = type_defs.iter().find(|definition| definition.name == type_name) else {
        return false;
    };
    type_def.fields.iter().any(|field| {
        object.contains_key(&field.name)
            && crate::e2e::codegen::call_ir::named_type(&field.ty)
                .is_some_and(|named| enums.iter().any(|definition| definition.name == named))
    })
}

/// The DTO `ty` lists, directly or through `Option`.
fn list_item_dto<'a>(ty: &'a TypeRef, type_defs: &[TypeDef]) -> Option<&'a str> {
    let ty = match ty {
        TypeRef::Optional(inner) => inner,
        other => other,
    };
    let TypeRef::Vec(item) = ty else {
        return None;
    };
    match item.as_ref() {
        TypeRef::Named(name) => type_defs
            .iter()
            .any(|definition| definition.name == *name)
            .then_some(name.as_str()),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::e2e::codegen::typescript::test_file) fn build_args_and_setup(
    input: &serde_json::Value,
    args: &[ArgMapping],
    options_type: Option<&str>,
    fixture: &crate::e2e::fixture::Fixture,
    nested_types: &std::collections::HashMap<String, String>,
    lang: &str,
    enum_fields: &std::collections::HashMap<String, String>,
    bigint_fields: &std::collections::BTreeSet<String>,
    handle_config_type: Option<&str>,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
    wasm_type_prefix: &str,
    config: &crate::core::config::ResolvedCrateConfig,
    bind_typed_json_objects: bool,
    referenced_enums: &mut std::collections::BTreeSet<String>,
    target: crate::e2e::codegen::call_ir::TargetParams<'_>,
    ir: crate::e2e::codegen::call_ir::CallIr<'_>,
) -> (Vec<String>, String) {
    let mut synced_fixture;
    let fixture = if fixture.input == *input {
        fixture
    } else {
        synced_fixture = fixture.clone();
        synced_fixture.input = input.clone();
        &synced_fixture
    };
    let fixture_id = &fixture.id;
    if args.is_empty() && matches!(target, crate::e2e::codegen::call_ir::TargetParams::Known([])) {
        return (Vec::new(), String::new());
    }
    if args.is_empty() {
        // When the call has no configured args and the fixture input is an
        // empty object, emit no positional arguments. This lets `extra_args`
        // (e.g. `undefined`) become the sole call argument — matching the
        // shape expected by zero-arg or single-optional-arg functions like
        // `listFiles(query?)` in WASM, where passing `{}` would fail the
        // `instanceof` check.
        let runtime_input = strip_setup_metadata(input);
        if runtime_input
            .as_object()
            .map(|m| m.is_empty())
            .unwrap_or_else(|| runtime_input.is_null())
        {
            return (Vec::new(), String::new());
        }
        return (Vec::new(), json_to_js(&runtime_input));
    }

    let mut setup_lines: Vec<String> = Vec::new();
    let mut parts: Vec<String> = Vec::new();

    // Check if any later arg (after current) is a json_object that will get a default value
    // (needed to insert undefineds as placeholders for earlier missing optional args)
    fn has_later_json_object_default(
        args: &[ArgMapping],
        from_idx: usize,
        fixture: &crate::e2e::fixture::Fixture,
    ) -> bool {
        args[from_idx..].iter().any(|arg| {
            if arg.arg_type != "json_object" || !arg.optional {
                return false;
            }
            matches!(
                fixture.resolve_field_opt(&arg.field),
                None | Some(serde_json::Value::Null)
            )
        })
    }

    let mut starts: Vec<(usize, usize, usize)> = Vec::new();

    for (idx, arg) in args.iter().enumerate() {
        starts.push((idx, setup_lines.len(), parts.len()));
        if arg.arg_type == "mock_url" {
            let value = fixture.resolve_field(&arg.field);
            let url_expr =
                if let Some(url) = crate::e2e::codegen::preserved_url_literal(fixture.preserve_input_urls, value) {
                    format!("\"{}\"", escape_js(url))
                } else if fixture.has_host_root_route() {
                    format!(
                        "process.env.MOCK_SERVER_{} ?? `${{process.env.MOCK_SERVER_URL}}/fixtures/{fixture_id}`",
                        fixture_id.to_uppercase()
                    )
                } else {
                    format!("`${{process.env.MOCK_SERVER_URL}}/fixtures/{fixture_id}`")
                };
            setup_lines.push(format!("const {} = {url_expr};", arg.name));
            parts.push(arg.name.clone());
            continue;
        }

        if arg.arg_type == "mock_url_list" {
            // string[] of URLs: each element is either a bare path (`/seed1`) — prefixed
            // with the per-fixture mock-server URL at runtime — or an absolute URL kept
            // as-is. Mirrors `mock_url` resolution: `MOCK_SERVER_<FIXTURE_ID>` first,
            // then `MOCK_SERVER_URL/fixtures/<id>`. Without this branch the codegen
            // falls back to a JSON-array literal of bare relative paths and the Rust
            // HTTP client rejects them.
            let fixture_id = &fixture.id;
            let env_upper = fixture_id.to_uppercase();
            // Try both the declared field and common aliases (batch_urls, urls, etc.)
            let val = fixture.resolve_urls_field(&arg.field).clone();
            let name = &arg.name;
            if let Some(urls) = crate::e2e::codegen::preserved_url_list(fixture.preserve_input_urls, &val) {
                let literals = urls
                    .iter()
                    .map(|url| format!("\"{}\"", escape_js(url)))
                    .collect::<Vec<_>>()
                    .join(", ");
                // A bare `const urls = [];` never has an element pushed onto it in this scope, so
                // under `strict`/`noImplicitAny` TypeScript cannot resolve its element type and
                // reports TS7034 at the declaration and TS7005 at every read (the "evolving array"
                // diagnostic, which only fires for an unannotated `[]` initializer -- a non-empty
                // literal already carries `string[]` from its own elements, so this must not touch
                // that case). `mock_url_list` is always a URL string list by construction -- the
                // same fact `mock_url`'s scalar sibling already leans on above -- so `string[]` is
                // not a guess. ~keep
                let declaration = if urls.is_empty() {
                    format!("const {name}: string[] = [];")
                } else {
                    format!("const {name} = [{literals}];")
                };
                setup_lines.push(declaration);
                parts.push(name.clone());
                continue;
            }
            let paths: Vec<String> = if let Some(arr) = val.as_array() {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| format!("\"{}\"", escape_js(s))))
                    .collect()
            } else {
                Vec::new()
            };
            let paths_literal = paths.join(", ");
            setup_lines.push(format!(
                "const {name}Base = process.env.MOCK_SERVER_{env_upper} ?? `${{process.env.MOCK_SERVER_URL}}/fixtures/{fixture_id}`;"
            ));
            setup_lines.push(format!(
                "const {name} = [{paths_literal}].map((p) => p.startsWith(\"http\") ? p : {name}Base + p);"
            ));
            parts.push(name.clone());
            continue;
        }

        if arg.arg_type == "test_backend" {
            if let Some(trait_name) = &arg.trait_name
                && let Some(trait_bridge) = config
                    .trait_bridges_for(crate::core::config::Language::Node)
                    .find(|tb| tb.trait_name == *trait_name)
            {
                let methods: Vec<&crate::core::ir::MethodDef> = type_defs
                    .iter()
                    .find(|t| t.name == *trait_name)
                    .map(|t| t.methods.iter().collect())
                    .unwrap_or_default();
                let emission = crate::e2e::codegen::typescript::emit_test_backend(
                    trait_bridge,
                    &methods,
                    fixture,
                    enums,
                    type_defs,
                    if lang == "wasm" { wasm_type_prefix } else { "" },
                );
                setup_lines.push(emission.setup_block);
                // Assign the bridge to a variable for NAPI cleanup
                if lang == "node" {
                    let bridge_var = format!("_bridge_{}", arg.name);
                    setup_lines.push(format!("const {} = {};", bridge_var, emission.arg_expr));
                    parts.push(bridge_var);
                } else {
                    parts.push(emission.arg_expr);
                }
                continue;
            }
            // A `test_backend` arg fills a required stub parameter — there is no
            // compilable value to fall back to when the trait isn't configured. Fail
            // generation loudly instead of silently splicing a `null` argument with a
            // comment where the real stub belongs. ~keep
            panic!(
                "{lang} e2e generator: fixture `{}` declares a `test_backend` arg `{}` with trait `{:?}`, but either it has no `trait_name` configured or no `[[crates.trait_bridges]]` entry matches it; cannot generate a {lang} stub without a resolvable trait bridge",
                fixture.id, arg.name, arg.trait_name
            );
        }

        if arg.arg_type == "handle" {
            let constructor_name = format!("create{}", arg.name.to_upper_camel_case());
            let config_value = fixture.resolve_field(&arg.field);
            let is_null_config = config_value.is_null()
                || config_value.is_object() && config_value.as_object().is_some_and(|o| o.is_empty());
            // WASM: std::env::var is unavailable on wasm32, so a config field whose Rust default
            // reads an environment variable silently falls back to its compiled-in default under
            // wasm-bindgen, even though the same fixture's node/native targets see the real
            // environment. `[crates.e2e] wasm_config_overrides` names the field paths (if any)
            // that must be forced to a fixture-independent value for this reason; whether any
            // such field exists is a project-specific fact stated in config, not something this
            // generator infers from a type or field name. Empty by default, so a project with no
            // env-defaulted config field configures nothing and this gate never fires.
            let wasm_config_overrides = (lang == "wasm" && handle_config_type.is_some())
                .then_some(config.e2e.as_ref())
                .flatten()
                .map(|e2e| &e2e.wasm_config_overrides)
                .filter(|overrides| !overrides.is_empty());
            let has_wasm_config_overrides = wasm_config_overrides.is_some();
            if is_null_config && !has_wasm_config_overrides {
                setup_lines.push(format!("const {} = {constructor_name}(null);", arg.name));
            } else if let Some(config_type) = handle_config_type {
                // WASM: factory pattern + setters. Covers both a populated config (the
                // fixture's own object, `is_null_config == false`) and a null/empty config that
                // still needs a configured override (`is_null_config && has_wasm_config_overrides`,
                // which guarantees `handle_config_type.is_some()` — see the gate above).
                setup_lines.push(format!(
                    "const {name}Config = {config_type}.default();",
                    name = arg.name
                ));
                let mut fields = config_value.as_object().cloned().unwrap_or_default();
                // Fold each configured override into the fixture's own value at that path (or
                // synthesize one) so it renders through the same `<field> = <value>` setter every
                // other class-typed field below uses, rather than as a second, later assignment
                // that a wasm-bindgen getter's detached-clone semantics would silently discard.
                // See `apply_wasm_config_overrides`.
                if let Some(overrides) = wasm_config_overrides {
                    apply_wasm_config_overrides(&mut fields, overrides);
                }
                if !fields.is_empty() {
                    // Derive nested types for the handle config type so nested objects
                    // are wrapped with their proper class constructors
                    let derived_nested = derive_nested_types_for_wasm(config_type, type_defs, wasm_type_prefix);
                    let effective_nested: std::collections::HashMap<String, String> = {
                        let mut m = derived_nested;
                        for (k, v) in nested_types {
                            m.insert(k.clone(), v.clone());
                        }
                        m
                    };

                    // One traversal owns the whole value, at every depth and through arrays —
                    // see `handle_values`. The three-way `Object`/`else` split this replaced
                    // consulted the class map only for a directly nested object, so an object
                    // inside a list fell to `json_to_js_camel` and stayed a bare literal that
                    // wasm-bindgen rejects, even though the map already held the element's
                    // class (`derive_nested_types_for_wasm` unwraps `Vec<Named>`). ~keep
                    // Strip the wasm binding prefix (`WasmEngineConfig` -> `EngineConfig`) so
                    // scalar fields can be resolved against the IR's own type name, the same
                    // way `ts_builder_expression_inner` derives `ir_owner_name`.
                    let owner_type = config_type.strip_prefix(wasm_type_prefix).unwrap_or(config_type);
                    let context = HandleConfigContext {
                        nested_types,
                        effective_nested_types: &effective_nested,
                        lang,
                        enum_fields,
                        bigint_fields,
                        type_defs,
                        enums,
                        wasm_type_prefix,
                        owner_type: Some(owner_type),
                    };
                    for (key, val) in &fields {
                        if !wasm_owner_field_is_emitted(owner_type, key, type_defs) {
                            continue;
                        }
                        let camel_key = underscore_camel_case(key);
                        let value_expr = build_handle_config_value(key, val, &context, &mut *referenced_enums);
                        setup_lines.push(format!("{name}Config.{camel_key} = {value_expr};", name = arg.name));
                    }
                }
                setup_lines.push(format!(
                    "const {} = {constructor_name}({name}Config);",
                    arg.name,
                    name = arg.name,
                ));
            } else {
                // Other languages: pass config object directly or via constructor.
                //
                // node routes through the typed renderer whenever the IR determines the
                // constructor's config struct — see `node_typed_value_expression` for the
                // enum literal the untyped dump got wrong. Everything else, and node with an
                // unresolvable config type, keeps the plain key-casing dump.
                let literal = match handle_config_ir_type(arg, ir, type_defs).filter(|_| lang == "node") {
                    Some(config_type) => node_typed_value_expression(
                        config_value,
                        config_type,
                        enum_fields,
                        bigint_fields,
                        type_defs,
                        enums,
                        &mut *referenced_enums,
                    ),
                    None => json_to_js_camel(config_value),
                };
                setup_lines.push(format!("const {name}Config = {literal};", name = arg.name));
                setup_lines.push(format!(
                    "const {} = {constructor_name}({name}Config);",
                    arg.name,
                    name = arg.name,
                ));
            }
            parts.push(arg.name.clone());
            continue;
        }

        let field = arg.field.strip_prefix("input.").unwrap_or(&arg.field);
        let runtime_input;
        let val = if field == "input" {
            runtime_input = strip_setup_metadata(input);
            Some(&runtime_input)
        } else {
            fixture.resolve_field_opt(&arg.field)
        };
        match val {
            None | Some(serde_json::Value::Null) if arg.optional => {
                // For an absent optional arg, pass `undefined` so the arguments that follow keep
                // their positions. The previous `{} as OptionsType` pattern broke wasm-bindgen,
                // whose runtime `instanceof` check rejects plain object literals — wasm exposes
                // options as opaque classes, not interfaces.
                //
                // Nothing following means nothing to hold in place: an `arg_type == "json_object"`
                // disjunct used to force the placeholder regardless of position, so the trailing
                // options argument — the overwhelmingly common shape — rendered as
                // `convert(html, undefined)` against a signature that already reads `options?:`.
                // Only a real later argument justifies it. ~keep
                //
                // ...or the target declaring the parameter required. `optional` here is the
                // *fixture author's* claim that the value may be left out of the input, which is
                // not a claim about any binding's signature: node's `.d.ts` widens a parameter
                // whose type derives `Default` to `settings?:`, and wasm-bindgen widens nothing.
                // Reading the fixture's flag as if it were both targets' arity is what emitted the
                // node call shape into a wasm snippet — `TS2554: Expected 2 arguments, but got 1`
                // under the same `tsc` that accepts the node one. ~keep
                let target_requires_argument =
                    target.declares_param_optional(lang, &arg.name, idx, type_defs) == Some(false);
                if target_requires_argument
                    || has_later_arg_value(args, idx + 1, fixture)
                    || has_later_json_object_default(args, idx + 1, fixture)
                {
                    parts.push("undefined".to_string());
                }
            }
            None | Some(serde_json::Value::Null) => {
                let default_val = match arg.arg_type.as_str() {
                    "string" => "\"\"".to_string(),
                    "int" | "integer" => "0".to_string(),
                    "float" | "number" => "0.0".to_string(),
                    "bool" | "boolean" => "false".to_string(),
                    _ => "null".to_string(),
                };
                parts.push(default_val);
            }
            Some(v) => {
                if lang == "node"
                    && let Some(literal) = target
                        .named_or_aligned_param(&arg.name, idx, args.len())
                        .and_then(|param| node_float32_literal(v, &param.ty))
                {
                    parts.push(literal);
                } else if arg.arg_type == "bytes" {
                    // For bytes type, if value is a string path, read the file
                    if let Some(path) = v.as_str() {
                        let var_name = format!("_{}_content", sanitize_ident(&arg.name));
                        setup_lines.push(format!(
                            "const {var_name} = await (await import(\"node:fs/promises\")).readFile(\"{}\");",
                            escape_js(path)
                        ));
                        parts.push(var_name);
                    } else {
                        // Binary array fallback
                        parts.push(format!("Buffer.from({})", json_to_js(v)));
                    }
                } else if arg.arg_type == "json_object" {
                    let wasm_class = (lang == "wasm")
                        .then(|| target.declared_type_name(&arg.name, idx))
                        .flatten()
                        .filter(|name| type_defs.iter().any(|definition| definition.name == *name));
                    if v.is_array() {
                        // A raw `json_to_js_camel` dump only camelCases keys — it does not know
                        // that a node/napi element type can be a tagged-data enum whose payload
                        // napi nests under a synthesized per-variant field (see
                        // `build_node_tagged_enum_variant_literal`), nor that a field typed as
                        // `bytes` or as an enum needs a real `Uint8Array`/host identifier rather
                        // than the bare wire value. Route each element through the same typed
                        // builder single objects use, so an array of e.g. `Message` matches the
                        // shape napi's `.d.ts` union actually declares.
                        //
                        // wasm needs the identical routing for a second reason: every
                        // wasm-bindgen struct is lowered to a JS *class* with a positional
                        // constructor (`gen_new_method` in backends/wasm/gen_bindings/types.rs),
                        // never a plain interface -- so a bare object literal fails
                        // wasm-bindgen's `instanceof` guard at runtime and `tsc` at compile time
                        // (`TS2739: missing properties`). The single-object branch below already
                        // prefixes wasm element types via `wasm_prefixed_wrapped_type`; array
                        // elements must do the same rather than falling through to
                        // `json_to_js_camel`'s plain literal.
                        //
                        // This typed literal is built BEFORE the mock-url check below, and reused
                        // for both outcomes: a `$mock_url` placeholder changes how the literal
                        // reaches the runtime value (JSON.stringify/replaceAll/JSON.parse, so a
                        // template string can be substituted into it) but must never change what
                        // that value IS -- an enum field's wire shape is a fact this literal
                        // builder resolves through the same IR the napi binding was generated
                        // from, and letting the mock-url path fall back to `json_to_js_camel`
                        // once already dropped a tagged-data enum's `type` discriminator
                        // entirely, because plain `json_to_js_camel` does not know that the
                        // binding's `#[napi(object)]` type expects one. ~keep
                        let element_type = wasm_class
                            .or(arg.element_type.as_deref())
                            .map(|raw| canonical_ts_type_name(lang, raw, config));
                        let is_known_element_type = element_type.as_deref().is_some_and(|name| {
                            type_defs.iter().any(|t| t.name == name) || enums.iter().any(|e| e.name == name)
                        });
                        // With no configured `element_type`, a node `Vec<Dto>` parameter is typed
                        // from the signature: its float vectors are typed arrays. ~keep
                        let declared_item = target
                            .named_or_aligned_param(&arg.name, idx, args.len())
                            .filter(|_| lang == "node")
                            .and_then(|param| list_item_dto(&param.ty, type_defs));
                        let array_literal = if (lang == "node" || lang == "wasm")
                            && let Some(element_type) = element_type.filter(|_| is_known_element_type)
                        {
                            let builder_type_name = if lang == "wasm" {
                                wasm_prefixed_wrapped_type(lang, &element_type, type_defs, enums, wasm_type_prefix)
                            } else {
                                element_type
                            };
                            let items: Vec<String> = v
                                .as_array()
                                .expect("checked is_array above")
                                .iter()
                                .map(|item| match item.as_object() {
                                    Some(item_obj) => ts_builder_expression(
                                        item_obj,
                                        &builder_type_name,
                                        nested_types,
                                        lang,
                                        enum_fields,
                                        bigint_fields,
                                        type_defs,
                                        enums,
                                        wasm_type_prefix,
                                        &fixture.docs_files_for_arg(&arg.field),
                                        &mut *referenced_enums,
                                    ),
                                    None if lang == "node" => item.as_str().map_or_else(
                                        || json_to_js(item),
                                        |wire_value| {
                                            node_enum_string_literal(
                                                &builder_type_name,
                                                enums,
                                                wire_value,
                                                &mut *referenced_enums,
                                                type_defs,
                                            )
                                        },
                                    ),
                                    None => json_to_js(item),
                                })
                                .collect();
                            format!("[{}]", items.join(", "))
                        } else if let Some(item_type) = declared_item {
                            let items: Vec<String> = v
                                .as_array()
                                .expect("checked is_array above")
                                .iter()
                                .map(|item| {
                                    node_typed_value_expression(
                                        item,
                                        item_type,
                                        enum_fields,
                                        bigint_fields,
                                        type_defs,
                                        enums,
                                        &mut *referenced_enums,
                                    )
                                })
                                .collect();
                            format!("[{}]", items.join(", "))
                        } else {
                            json_to_js_camel(v)
                        };
                        if crate::e2e::codegen::value_contains_mock_url_placeholder(v) {
                            let env_key = crate::e2e::codegen::mock_url_env_key(fixture_id);
                            let var_prefix = sanitize_ident(&arg.name);
                            let base_var = format!("{var_prefix}MockBaseUrl");
                            setup_lines.push(format!(
                                "const {base_var} = process.env.{env_key} ?? `${{process.env.MOCK_SERVER_URL}}/fixtures/{fixture_id}`;"
                            ));
                            // The typed builder already constructed the real values above --
                            // splice the runtime URL into that source instead of round-tripping it
                            // through JSON. node used to take the JSON path on the theory that
                            // napi's structural types tolerate a plain object; that holds only for
                            // JSON-representable values. A `bytes` field emitted as
                            // `Uint8Array.from([...])` came back from JSON.parse as
                            // `{"0":66,"1":97,...}` and napi rejected it. See `mock_url_splice`. ~keep
                            parts.push(splice_mock_url_into_builder_code(&array_literal, &base_var));
                        } else {
                            parts.push(array_literal);
                        }
                    } else if let Some(raw_type) = wasm_class
                        .or_else(|| crate::e2e::codegen::recipe::json_object_constructor_type(arg, options_type, v))
                    {
                        // The wasm binding exposes every wrapped struct/enum under the
                        // `wasm_type_prefix` (e.g. `ExtractInput` -> `WasmExtractInput`).
                        // Config option types already arrive prefixed via the
                        // `options_type` override, but a bare input-builder type
                        // (`ExtractInput`) does not, so `new ExtractInput()` throws
                        // "not a constructor" at runtime. The import statement is
                        // prefixed with the same helper in `render_test_file`, so the
                        // constructor reference and its import stay in sync.
                        let opts_type = wasm_prefixed_wrapped_type(
                            lang,
                            &canonical_ts_type_name(lang, raw_type, config),
                            type_defs,
                            enums,
                            wasm_type_prefix,
                        );
                        // Object value with known options type — construct properly for wasm-bindgen.
                        if v.as_object().is_some_and(|object| object.is_empty())
                            && (lang != "wasm"
                                || (arg.optional
                                    && target.declares_param_optional(lang, &arg.name, idx, type_defs) != Some(false)))
                        {
                            // Empty options: pass undefined so wasm-bindgen's instanceof
                            // guard accepts the call (a `{}` cast produces a plain literal
                            // that fails the runtime class check) -- but only when a later
                            // argument needs the position held, exactly as the absent-value arm
                            // above. A trailing `{}` is the same nothing an omitted argument is. ~keep
                            if has_later_arg_value(args, idx + 1, fixture)
                                || has_later_json_object_default(args, idx + 1, fixture)
                            {
                                parts.push("undefined".to_string());
                            }
                        } else if let Some(obj) = v.as_object() {
                            // Build TypeScript code to construct the options object properly,
                            // handling nested types via their static factory methods. Built
                            // BEFORE the mock-url check below and reused for both outcomes: a
                            // `$mock_url` placeholder only changes how the literal reaches the
                            // runtime value (JSON.stringify/replaceAll/JSON.parse, so a template
                            // string can be substituted into it), never what that value IS -- an
                            // enum-typed field's wire shape is a fact this builder resolves
                            // through the same IR the napi binding was generated from, and a raw
                            // `json_to_js_camel` dump here (as before) does not know a tagged-data
                            // enum needs a `type` discriminator at all. ~keep
                            let ts_code = ts_builder_expression(
                                obj,
                                &opts_type,
                                nested_types,
                                lang,
                                enum_fields,
                                bigint_fields,
                                type_defs,
                                enums,
                                wasm_type_prefix,
                                &fixture.docs_files_for_arg(&arg.field),
                                &mut *referenced_enums,
                            );
                            if crate::e2e::codegen::value_contains_mock_url_placeholder(v) {
                                let env_key = crate::e2e::codegen::mock_url_env_key(fixture_id);
                                let var_prefix = sanitize_ident(&arg.name);
                                let base_var = format!("{var_prefix}MockBaseUrl");
                                setup_lines.push(format!(
                                    "const {base_var} = process.env.{env_key} ?? `${{process.env.MOCK_SERVER_URL}}/fixtures/{fixture_id}`;"
                                ));
                                {
                                    // See the array branch above and `mock_url_splice`: splice into
                                    // the builder's own source rather than round-tripping through
                                    // JSON, which is lossy for any non-JSON-representable value. ~keep
                                    let spliced = splice_mock_url_into_builder_code(&ts_code, &base_var);
                                    if bind_typed_json_objects {
                                        let suffix = format!(" as {opts_type}");
                                        let needs_cast = spliced.ends_with(&suffix)
                                            && object_has_enum_valued_field(v, &opts_type, type_defs, enums);
                                        let expression = spliced.strip_suffix(&suffix).unwrap_or(&spliced);
                                        setup_lines.push(crate::e2e::template_env::render(
                                            "typescript/typed_binding.jinja",
                                            crate::alef_context! { name => arg.name, type_name => opts_type, expression => expression, needs_cast => needs_cast },
                                        ).trim_end().to_string());
                                        parts.push(arg.name.clone());
                                    } else {
                                        parts.push(spliced);
                                    }
                                }
                            } else if bind_typed_json_objects {
                                let suffix = format!(" as {opts_type}");
                                let needs_cast = ts_code.ends_with(&suffix)
                                    && object_has_enum_valued_field(v, &opts_type, type_defs, enums);
                                let expression = ts_code.strip_suffix(&suffix).unwrap_or(&ts_code);
                                setup_lines.push(crate::e2e::template_env::render(
                                    "typescript/typed_binding.jinja",
                                    crate::alef_context! { name => arg.name, type_name => opts_type, expression => expression, needs_cast => needs_cast },
                                ).trim_end().to_string());
                                parts.push(arg.name.clone());
                            } else {
                                parts.push(ts_code);
                            }
                        } else if lang == "wasm"
                            && let Some(member) = v.as_str().and_then(|wire| {
                                let expects_error = fixture.assertions.iter().any(|a| a.assertion_type == "error");
                                wasm_unit_enum_member(
                                    &opts_type,
                                    enums,
                                    wire,
                                    wasm_type_prefix,
                                    referenced_enums,
                                    expects_error,
                                )
                            })
                        {
                            parts.push(member);
                        } else {
                            parts.push(format!("{} as {opts_type}", json_to_js_camel(v)));
                        }
                    } else {
                        // ~keep Node inputs need typed lowering even without a constructor override:
                        // tagged tuple variants nest their payload in the binding's named field.
                        let declared_type_name = target
                            .declared_type_name(&arg.name, idx)
                            .filter(|declared| type_defs.iter().any(|definition| &definition.name == declared));
                        if lang == "node" {
                            if let Some(type_name) = declared_type_name {
                                parts.push(node_typed_value_expression(
                                    v,
                                    type_name,
                                    enum_fields,
                                    bigint_fields,
                                    type_defs,
                                    enums,
                                    referenced_enums,
                                ));
                            } else {
                                let preprocessed = rename_napi_serde_tags_to_kind(v, enums);
                                parts.push(json_to_js_camel_with_types(&preprocessed, None, type_defs));
                            }
                        } else {
                            parts.push(json_to_js_camel_with_types(v, declared_type_name, type_defs));
                        }
                    }
                    continue;
                } else {
                    let declared = target.param_for(&arg.name, idx).map(|param| match &param.ty {
                        TypeRef::Optional(inner) => inner.as_ref(),
                        ty => ty,
                    });
                    parts.push(node_bigint_literal(v, declared, bigint_fields).unwrap_or_else(|| json_to_js(v)));
                }
            }
        }
    }

    splice_remaining_mock_urls(args, &starts, fixture_id, &mut setup_lines, &mut parts);

    (setup_lines, parts.join(", "))
}

/// Substitute the mock server's address wherever an argument still spells its placeholder in a
/// string literal: a plain object or list is lowered without a builder to splice into.
fn splice_remaining_mock_urls(
    args: &[crate::e2e::config::ArgMapping],
    starts: &[(usize, usize, usize)],
    fixture_id: &str,
    setup_lines: &mut Vec<String>,
    parts: &mut [String],
) {
    let mut setup_end = setup_lines.len();
    let mut part_end = parts.len();
    for &(arg, setup_start, part_start) in starts.iter().rev() {
        let base_var = format!("{}MockBaseUrl", sanitize_ident(&args[arg].name));
        let mut used = false;
        for text in setup_lines[setup_start..setup_end]
            .iter_mut()
            .chain(parts[part_start..part_end].iter_mut())
        {
            if text.contains(crate::e2e::codegen::MOCK_URL_PLACEHOLDER) {
                let spliced = splice_mock_url_into_builder_code(text, &base_var);
                used |= spliced != *text;
                *text = spliced;
            }
        }
        if used {
            let env_key = crate::e2e::codegen::mock_url_env_key(fixture_id);
            let declaration = format!(
                "const {base_var} = process.env.{env_key} ?? `${{process.env.MOCK_SERVER_URL}}/fixtures/{fixture_id}`;"
            );
            if !setup_lines.contains(&declaration) {
                setup_lines.insert(setup_start, declaration);
            }
        }
        setup_end = setup_start;
        part_end = part_start;
    }
}

#[cfg(test)]
mod tests;
