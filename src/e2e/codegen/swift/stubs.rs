//! Swift e2e test-backend stub emission.

use crate::e2e::codegen::TestBackendEmission;

/// Emit a Swift test backend stub class for a trait bridge.
///
/// Generates a class conforming to `Swift{TraitName}Bridge`. Required methods
/// are overridden with Swift-idiomatic defaults. Async methods use `async throws`
/// and return the default value directly. The `name` computed property is emitted
/// when a Plugin super-trait is configured.
pub fn emit_test_backend(
    trait_bridge: &crate::core::config::TraitBridgeConfig,
    methods: &[&crate::core::ir::MethodDef],
    fixture: &crate::e2e::fixture::Fixture,
    enums: &[crate::core::ir::EnumDef],
) -> TestBackendEmission {
    emit_test_backend_with_opaque_types(trait_bridge, methods, fixture, enums, &Default::default())
}

/// [`emit_test_backend`] with the opaque handle names, which the binding never writes back.
pub(in crate::e2e::codegen) fn emit_test_backend_with_opaque_types(
    trait_bridge: &crate::core::config::TraitBridgeConfig,
    methods: &[&crate::core::ir::MethodDef],
    fixture: &crate::e2e::fixture::Fixture,
    enums: &[crate::core::ir::EnumDef],
    opaque_types: &std::collections::HashSet<String>,
) -> TestBackendEmission {
    use crate::backends::swift::type_map::SwiftMapper;
    use crate::codegen::defaults::language_defaults;
    use crate::codegen::type_mapper::TypeMapper as _;
    use heck::{ToLowerCamelCase, ToSnakeCase, ToUpperCamelCase};
    use std::fmt::Write as _;

    let pascal_id = fixture.id.to_upper_camel_case();
    let class_name = format!("TestStub{pascal_id}");
    // Use the canonical naming helper so this stays in sync with the production
    // codegen in `src/backends/swift/gen_bindings/trait_bridge.rs`.
    let protocol_name = crate::backends::swift::naming::bridge_protocol_name(&trait_bridge.trait_name);

    // Prefer the fixture's input "name" field (e.g. "test-extractor") over the
    // fixture id, which is an internal snake_case identifier, not a backend name.
    let plugin_name = fixture
        .input
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or(&fixture.id)
        .to_string();

    // Extract the backend input block if present (e.g., fixture.input.backend).
    // Used to populate method defaults like dimensions(), backend name, etc.
    let backend_input = fixture.input.get("backend").and_then(|v| v.as_object());

    let defaults = language_defaults("swift");
    let mapper = SwiftMapper;

    let mut setup = String::new();
    let _ = writeln!(setup, "class {class_name}: {protocol_name} {{");

    // Plugin super-trait conformance: emit all SwiftPluginBridge required methods
    if trait_bridge.super_trait.is_some() {
        let _ = writeln!(setup, "    var name: String {{ \"{plugin_name}\" }}");
        let _ = writeln!(setup, "    func version() -> String {{ \"1.0.0\" }}");
        let _ = writeln!(setup, "    func initialize() throws {{}}");
        let _ = writeln!(setup, "    func shutdown() throws {{}}");
    }

    // Required methods: trait bridge protocols marshal excluded types as JSON strings.
    // Use concrete Swift types, converting Named types to String (JSON marshalling).
    //
    // Rust-defaulted trait methods are optional on the protocol (a protocol extension
    // supplies the sentinel that maps to the Rust default), but this stub still implements
    // them with fixture-configured defaults so e2e tests can observe the host values.
    // Non-defaulted methods must be implemented to conform. ~keep
    for method in methods {
        let method_name = method.name.to_lower_camel_case();

        // Build parameter list. Named types (excluded/internal) are marshalled as String in trait bridges.
        let params: Vec<String> = method
            .params
            .iter()
            .map(|param| {
                let param_type = match &param.ty {
                    crate::core::ir::TypeRef::Named(_) => "String".to_string(),
                    _ => mapper.map_type(&param.ty).to_string(),
                };
                format!("{}: {}", param.name.to_lower_camel_case(), param_type)
            })
            .collect();
        let params_str = params.join(", ");

        // A `&mut` DTO write-back method returns the optional updated document to the bridge
        // (`nil` leaves it unchanged). The generated protocol declares its JSON-marshalled
        // write-back parameter type as `String?`, so the stub must match it instead of returning
        // `Void` from the Rust trait's unit return (#1115). Resolved through the same helper the
        // binding uses. ~keep
        let writeback = crate::codegen::generators::trait_bridge::writeback_param(method, opaque_types);

        // Return type: Named types are marshalled as String (JSON).
        let return_type = if let Some(wb) = writeback {
            let wb_type = match &wb.ty {
                crate::core::ir::TypeRef::Named(_) => "String".to_string(),
                _ => mapper.map_type(&wb.ty).to_string(),
            };
            format!("{wb_type}?")
        } else {
            match &method.return_type {
                crate::core::ir::TypeRef::Named(_) => "String".to_string(),
                _ => mapper.map_type(&method.return_type).to_string(),
            }
        };

        // Default value: try to extract from fixture.input.backend first,
        // then fall back to language defaults. For primitives that would emit 0,
        // emit 1 instead (downstream rejects 0 for counts like dimensions()).
        let default_val = if writeback.is_some() {
            "nil".to_string()
        } else {
            match &method.return_type {
                crate::core::ir::TypeRef::Named(name) => {
                    // Check if this Named type is an enum in the IR
                    if let Some(enum_def) = enums.iter().find(|e| e.name == *name) {
                        // Emit JSON-encoded first variant of the enum
                        if let Some(first_variant) = enum_def.variants.first() {
                            format!("\"\\\"{}\\\"\"", first_variant.name)
                        } else {
                            // Enum with no variants (shouldn't happen), fall back to null
                            "\"null\"".to_string()
                        }
                    } else {
                        // Named type is a struct or other non-enum: emit null
                        "\"null\"".to_string()
                    }
                }
                _ => {
                    // Try to find the fixture value keyed by snake_case method name.
                    let fixture_val = backend_input
                        .and_then(|b| b.get(&method.name.to_snake_case()))
                        .or_else(|| {
                            // Also try the lower_camel_case variant in case fixture uses that.
                            backend_input.and_then(|b| b.get(&method_name))
                        });

                    if let Some(val) = fixture_val {
                        // Emit the fixture value directly (primitives, numbers, etc.)
                        match val {
                            serde_json::Value::Number(n) => n.to_string(),
                            serde_json::Value::String(s) => format!("\"{}\"", s),
                            serde_json::Value::Bool(b) => b.to_string(),
                            _ => {
                                // Complex types: fall back to default, but inject 1 for 0 values
                                let def = defaults.emit_default(&method.return_type);
                                if def == "0" { "1".to_string() } else { def }
                            }
                        }
                    } else {
                        // No fixture value: use language default, but emit 1 instead of 0
                        // for numeric types (downstream requires counts > 0).
                        let def = defaults.emit_default(&method.return_type);
                        if def == "0" { "1".to_string() } else { def }
                    }
                }
            }
        };

        // NOTE: Swift trait bridge methods are always sync (no async), even if the Rust trait
        // declares async. The adapter/bridge layer handles async-to-sync conversion.
        if method.error_type.is_some() {
            let _ = writeln!(
                setup,
                "    func {method_name}({params_str}) throws -> {return_type} {{ {default_val} }}"
            );
        } else {
            let _ = writeln!(
                setup,
                "    func {method_name}({params_str}) -> {return_type} {{ {default_val} }}"
            );
        }
    }

    let _ = writeln!(setup, "}}");

    // Emit teardown: unregister call to prevent test backends from leaking into subsequent tests.
    // Use the actual plugin_name that the stub declares via its `name` property, not a
    // generic adapter name. This ensures the unregister matches what was registered.
    let unregister_fn = format!("unregister{}", trait_bridge.trait_name.to_upper_camel_case());
    // Emit without module qualification: caller will add it when needed.
    let teardown = format!("try? {unregister_fn}(\"{plugin_name}\")");

    TestBackendEmission {
        setup_block: setup,
        arg_expr: format!("{class_name}()"),
        type_imports: Vec::new(),
        teardown_block: teardown,
    }
}

#[cfg(test)]
mod tests {
    use super::emit_test_backend;
    use crate::core::config::TraitBridgeConfig;
    use crate::core::ir::{MethodDef, PrimitiveType, TypeRef};
    use crate::e2e::fixture::Fixture;

    fn make_trait_bridge(trait_name: &str) -> TraitBridgeConfig {
        TraitBridgeConfig {
            trait_name: trait_name.to_string(),
            super_trait: Some("Plugin".to_string()),
            register_fn: Some(format!("register_{}", trait_name.to_lowercase())),
            ..Default::default()
        }
    }

    fn make_method(name: &str, required: bool) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![],
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
            doc: String::new(),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: !required,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    fn make_fixture(id: &str) -> Fixture {
        Fixture {
            follow_up: Vec::new(),
            repeat: None,
            docs: None,
            requirements: Vec::new(),
            id: id.to_string(),
            category: None,
            description: "test".to_string(),
            tags: vec![],
            skip: None,
            env: None,
            setup: Vec::new(),
            call: None,
            input: serde_json::Value::Null,
            mock_response: None,
            source: String::new(),
            http: None,
            asyncapi: None,
            websocket: None,
            client_options: None,
            preserve_input_urls: false,
            assertions: vec![],
            visitor: None,
            args: vec![],
            assertion_recipes: vec![],
            config: None,
        }
    }

    /// Verify that no sample-domain names leak into the generated output when
    /// the trait bridge is configured for a synthetic `TestTrait` in `testlib`.
    #[test]
    fn swift_stub_contains_no_sample_crate_domain_names() {
        let bridge = make_trait_bridge("TestTrait");
        let required_method = make_method("do_work", true);
        let methods = [&required_method];
        let fixture = make_fixture("my_test_fixture");

        let emission = emit_test_backend(&bridge, &methods, &fixture, &[]);

        let output = format!("{}\n{}", emission.setup_block, emission.arg_expr);

        assert!(
            !output.contains("SampleCrate"),
            "must not contain literal 'SampleCrate', got:\n{output}"
        );
        assert!(
            !output.contains("sample_crate::"),
            "must not contain 'sample_crate::', got:\n{output}"
        );
        assert!(
            !output.contains("SampleCrateBridge"),
            "must not contain 'SampleCrateBridge', got:\n{output}"
        );
        assert!(
            output.contains("TestStubMyTestFixture"),
            "class name must be derived from fixture id, got:\n{output}"
        );
        assert!(
            output.contains("SwiftTestTraitBridge"),
            "class must conform to the Swift protocol derived from trait name, got:\n{output}"
        );
        assert!(
            output.contains("doWork"),
            "required method must be emitted in camelCase, got:\n{output}"
        );
    }

    fn make_param(name: &str, ty: TypeRef) -> crate::core::ir::ParamDef {
        crate::core::ir::ParamDef {
            name: name.to_string(),
            ty,
            optional: false,
            default: None,
            sanitized: false,
            typed_default: None,
            is_ref: false,
            is_mut: false,
            newtype_wrapper: None,
            original_type: None,
            map_is_ahash: false,
            map_key_is_cow: false,
            vec_inner_is_ref: false,
            map_is_btree: false,
            core_wrapper: crate::core::ir::CoreWrapper::None,
        }
    }

    fn make_method_with_params(name: &str, required: bool) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![
                make_param("image_bytes", TypeRef::Bytes),
                make_param("mime_type", TypeRef::String),
            ],
            return_type: TypeRef::Named("ProcessingResult".to_string()),
            original_return_type: None,
            is_async: true,
            is_static: false,
            error_type: Some("anyhow::Error".to_string()),
            doc: String::new(),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: !required,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    /// Verify params use concrete Swift types (not `Any`) and named return types marshal as JSON strings.
    #[test]
    fn swift_stub_uses_typed_params_and_marshaled_named_return() {
        let bridge = make_trait_bridge("TestTrait");
        let required_method = make_method_with_params("processImage", true);
        let methods = [&required_method];
        let fixture = make_fixture("my_test_fixture");

        let emission = emit_test_backend(&bridge, &methods, &fixture, &[]);
        let output = format!("{}\n{}", emission.setup_block, emission.arg_expr);

        assert!(
            !output.contains(": Any"),
            "param type must not be `Any`, got:\n{output}"
        );
        assert!(
            output.contains("imageBytes: Data"),
            "bytes param must map to Data, got:\n{output}"
        );
        assert!(
            output.contains("mimeType: String"),
            "string param must map to String, got:\n{output}"
        );
        assert!(
            output.contains("-> String"),
            "named return type must marshal as String, got:\n{output}"
        );
        assert!(
            output.contains("\"null\""),
            "named return type default must be JSON-valid (\\\"null\\\"), got:\n{output}"
        );
    }

    /// Verify that `fixture.input["name"]` is used as the plugin name when present.
    #[test]
    fn swift_stub_uses_fixture_input_name_for_plugin_name() {
        let bridge = make_trait_bridge("TestTrait");
        let required_method = make_method("do_work", true);
        let methods = [&required_method];
        let mut fixture = make_fixture("my_fixture_id");
        fixture.input = serde_json::json!({ "name": "my-backend-name" });

        let emission = emit_test_backend(&bridge, &methods, &fixture, &[]);
        let output = format!("{}\n{}", emission.setup_block, emission.arg_expr);

        assert!(
            output.contains("\"my-backend-name\""),
            "plugin name must come from fixture.input.name, got:\n{output}"
        );
    }

    /// Regression: `src/backends/swift/gen_bindings/trait_bridge.rs` (`gen_single_trait_bridge_file`)
    /// declares every trait method on `Swift{Trait}Bridge` as a required protocol member, even one
    /// with a Rust default body -- alef cannot carry the default body through the IR, so the real
    /// protocol has nothing to fall back on either. Before this fix, this generator skipped
    /// default-body methods, so a stub compiled against that protocol failed with "does not conform
    /// to protocol". Every method, default-body or not, must be stubbed.
    #[test]
    fn swift_stub_emits_a_default_impl_method_because_the_real_protocol_requires_it_too() {
        let bridge = make_trait_bridge("TestTrait");
        let required_method = make_method("do_work", true);
        let defaulted_method = make_method("optional_hook", false);
        let methods = [&required_method, &defaulted_method];
        let fixture = make_fixture("my_test_fixture");

        let emission = emit_test_backend(&bridge, &methods, &fixture, &[]);
        let output = format!("{}\n{}", emission.setup_block, emission.arg_expr);

        assert!(
            output.contains("optionalHook"),
            "a default-body trait method must still be stubbed, got:\n{output}"
        );
    }

    /// A `&mut` DTO write-back method returns the optional updated document from the generated
    /// protocol (`String?`, `nil` for unchanged); the e2e stub must declare that return type or
    /// it no longer conforms to `Swift{Trait}Bridge` (#1115).
    #[test]
    fn swift_writeback_stub_returns_the_nullable_marshalled_document() {
        let bridge = make_trait_bridge("PostProcessor");
        let mut result = make_param("result", TypeRef::Named("ExtractedDocument".to_string()));
        result.is_ref = true;
        result.is_mut = true;
        let mut process = make_method("process", true);
        process.params = vec![
            result,
            make_param("config", TypeRef::Named("Configuration".to_string())),
        ];
        process.return_type = TypeRef::Unit;
        process.error_type = Some("Error".to_string());
        let methods = [&process];
        let fixture = make_fixture("post_processor");

        let emission = emit_test_backend(&bridge, &methods, &fixture, &[]);

        assert!(
            emission
                .setup_block
                .contains("func process(result: String, config: String) throws -> String? { nil }"),
            "the write-back stub must return the optional document, got:\n{}",
            emission.setup_block
        );
    }

    #[test]
    fn swift_unit_method_without_a_writeback_param_keeps_the_void_stub() {
        let bridge = make_trait_bridge("TestTrait");
        let mut notify = make_method("notify", true);
        notify.params = vec![make_param("result", TypeRef::Named("ExtractedDocument".to_string()))];
        notify.return_type = TypeRef::Unit;
        notify.error_type = Some("Error".to_string());
        let methods = [&notify];
        let fixture = make_fixture("my_test_fixture");

        let emission = emit_test_backend(&bridge, &methods, &fixture, &[]);

        assert!(
            emission
                .setup_block
                .contains("func notify(result: String) throws -> Void { () }"),
            "a non-write-back unit method must keep the void stub, got:\n{}",
            emission.setup_block
        );
    }
}
