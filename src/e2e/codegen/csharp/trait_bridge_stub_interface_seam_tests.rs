//! Cross-generator guard: the C# e2e test-backend stub must implement the exact interface the
//! production C# trait-bridge backend emits.
//!
//! Both the production `I{TraitName}` interface (`backends::csharp::trait_bridge`) and the e2e
//! stub class (`e2e::codegen::csharp::stubs`) build their method signatures independently, once
//! per generator. Before this fix the stub routed through a hand-rolled, duplicate type mapper
//! (`csharp_type_for_stub_visible`) and `heck::ToUpperCamelCase` for names, instead of the
//! production seam (`csharp_type_visible_pub`, `csharp_type_name`, `to_csharp_name`). That
//! duplicate mapper silently drifted from the real one on exactly the shapes exercised here:
//! `Json`, `Duration`, `Option<Duration>`, a `Vec<Named>` type whose name folds under a C#
//! initialism, and a method name that folds under the same initialism. A stub emitted from the
//! diverged mapper does not compile against the real interface (CS0535/CS0246).
//!
//! This test does not assume which side is "correct" — it renders both generators independently
//! and asserts every stub method's parameter *type* list and return type match the interface's,
//! in order. Parameter *names* are intentionally excluded from the comparison: C# does not
//! require parameter names to match between an interface and an implementing class, and the two
//! generators legitimately choose different naming conventions (PascalCase in the interface,
//! camelCase in the stub).

use super::stubs::emit_test_backend;
use crate::backends::csharp::trait_bridge::gen_trait_bridges_file;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{MethodDef, ParamDef, TypeDef, TypeRef};
use crate::e2e::fixture::Fixture;
use std::collections::HashSet;

fn empty_fixture(id: &str) -> Fixture {
    Fixture {
        follow_up: Vec::new(),
        repeat: None,
        docs: None,
        requirements: Vec::new(),
        id: id.to_string(),
        category: None,
        description: "test fixture".to_string(),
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

/// Extract the ordered list of C# parameter *types* (names stripped) for `method_name`'s
/// signature within `text`, plus its return type. Handles both regular-method form
/// (`Ret Name(T1 a, T2 b)`) and C#'s zero-param-property form (`Ret Name { get; }`), since the
/// stub and interface generators both use whichever form the method's arity calls for.
fn canonical_signature(text: &str, method_name: &str) -> (String, Vec<String>) {
    let call_marker = format!(" {method_name}(");
    if let Some(call_idx) = text.find(&call_marker) {
        let ret = text[..call_idx]
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default()
            .to_string();
        let params_start = call_idx + call_marker.len();
        let params_end = text[params_start..]
            .find(')')
            .map(|i| params_start + i)
            .unwrap_or_else(|| panic!("unterminated parameter list for {method_name} in:\n{text}"));
        let inner = text[params_start..params_end].trim();
        let types = if inner.is_empty() {
            Vec::new()
        } else {
            inner
                .split(", ")
                .map(|tok| {
                    tok.rsplit_once(' ')
                        .map(|(ty, _)| ty.to_string())
                        .unwrap_or_else(|| tok.to_string())
                })
                .collect()
        };
        return (ret, types);
    }

    let prop_marker = format!(" {method_name} {{ get; }}");
    let prop_idx = text
        .find(&prop_marker)
        .unwrap_or_else(|| panic!("no signature found for `{method_name}` in:\n{text}"));
    let ret = text[..prop_idx]
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or_default()
        .to_string();
    (ret, Vec::new())
}

fn param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        ..ParamDef::default()
    }
}

fn method(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..MethodDef::default()
    }
}

/// Builds the fixture trait exercised by every assertion below: `Json`, `Duration`,
/// `Option<Duration>`, and `Vec<Named>` params on one method, plus a zero-param `get_uuid`
/// method returning a `Named` type — the exact shapes the divergent stub mapper got wrong.
fn fixture_trait_and_bridge() -> (TypeDef, TraitBridgeConfig) {
    let configure = method(
        "configure",
        vec![
            param("payload", TypeRef::Json),
            param("max_wait", TypeRef::Duration),
            param("timeout", TypeRef::Optional(Box::new(TypeRef::Duration))),
            param("pairs", TypeRef::Vec(Box::new(TypeRef::Named("UuidPair".to_string())))),
        ],
        TypeRef::Unit,
    );
    let get_uuid = method("get_uuid", Vec::new(), TypeRef::Named("UuidPair".to_string()));

    let trait_def = TypeDef {
        name: "XMLBackend".to_string(),
        is_trait: true,
        methods: vec![configure, get_uuid],
        ..TypeDef::default()
    };

    let bridge = TraitBridgeConfig {
        trait_name: "XMLBackend".to_string(),
        register_fn: Some("register_xml_backend".to_string()),
        ..TraitBridgeConfig::default()
    };

    (trait_def, bridge)
}

#[test]
fn stub_signatures_are_a_subset_of_the_production_interface_signatures() {
    let (trait_def, bridge) = fixture_trait_and_bridge();
    let visible_type_names: HashSet<&str> = ["UuidPair"].into_iter().collect();

    let interface_file = gen_trait_bridges_file(
        "TestNamespace",
        "test_prefix",
        &[("XMLBackend".to_string(), &bridge, &trait_def)],
        &visible_type_names,
    );
    let interface_text = interface_file.content;

    let methods: Vec<&MethodDef> = trait_def.methods.iter().collect();
    let fixture = empty_fixture("xml_backend_stub");
    let emission = emit_test_backend(&bridge, &methods, &fixture);
    let stub_text = emission.setup_block;

    // The interface name itself must use the same initialism-aware casing as the interface
    // generator (`csharp_type_name`), not a bare `heck::ToUpperCamelCase` of the trait name.
    assert!(
        interface_text.contains("interface IXMLBackend"),
        "production interface should be named IXMLBackend, got:\n{interface_text}"
    );
    assert!(
        stub_text.contains(": IXMLBackend"),
        "stub should implement IXMLBackend, got:\n{stub_text}"
    );

    for method_name in ["Configure", "GetUUID"] {
        let (interface_ret, interface_params) = canonical_signature(&interface_text, method_name);
        let (stub_ret, stub_params) = canonical_signature(&stub_text, method_name);

        assert_eq!(
            stub_ret, interface_ret,
            "return type for {method_name}: stub emitted `{stub_ret}`, interface declares `{interface_ret}`"
        );
        assert_eq!(
            stub_params, interface_params,
            "parameter types for {method_name}: stub emitted {stub_params:?}, interface declares {interface_params:?}"
        );
    }
}

#[test]
fn defaulted_method_stub_implements_optional_provider_interface() {
    let (mut trait_def, bridge) = fixture_trait_and_bridge();
    trait_def.methods[1].has_default_impl = true;
    let visible_type_names: HashSet<&str> = ["UuidPair"].into_iter().collect();

    let interface_file = gen_trait_bridges_file(
        "TestNamespace",
        "test_prefix",
        &[("XMLBackend".to_string(), &bridge, &trait_def)],
        &visible_type_names,
    );

    assert!(
        interface_file
            .content
            .contains("public interface IXMLBackendGetUUIDProvider"),
        "production interface should expose an optional provider for the defaulted method:\n{}",
        interface_file.content
    );
    assert!(
        interface_file
            .content
            .contains("public interface IXMLBackend : IXMLBackendGetUUIDProvider {"),
        "main interface should extend the provider so existing implementations keep reaching the host:\n{}",
        interface_file.content
    );
    assert!(
        interface_file
            .content
            .contains("UUIDPair GetUUID => throw new global::System.NotSupportedException"),
        "provider member should have a default implementation for new hosts:\n{}",
        interface_file.content
    );
    assert!(
        interface_file
            .content
            .contains("new UUIDPair GetUUID => ((IXMLBackendGetUUIDProvider)this).GetUUID;"),
        "main interface must also declare the defaulted member for explicit implementations:\n{}",
        interface_file.content
    );

    let methods: Vec<&MethodDef> = trait_def.methods.iter().collect();
    let emission = emit_test_backend(&bridge, &methods, &empty_fixture("xml_backend_defaulted"));
    assert!(
        emission
            .setup_block
            .contains(": IXMLBackend, IXMLBackendGetUUIDProvider"),
        "stub must implement the optional provider so its override is visible:\n{}",
        emission.setup_block
    );
}

#[test]
fn inherited_supertrait_defaulted_method_does_not_emit_provider_interface_on_stub() {
    let (mut trait_def, mut bridge) = fixture_trait_and_bridge();
    bridge.super_trait = Some("Plugin".to_string());
    trait_def.methods[1].has_default_impl = true;
    let mut version = method("version", Vec::new(), TypeRef::String);
    version.has_default_impl = true;
    version.trait_source = Some("Plugin".to_string());
    trait_def.methods.push(version);
    let visible_type_names: HashSet<&str> = ["UuidPair"].into_iter().collect();

    let interface_file = gen_trait_bridges_file(
        "TestNamespace",
        "test_prefix",
        &[("XMLBackend".to_string(), &bridge, &trait_def)],
        &visible_type_names,
    );
    assert!(
        interface_file
            .content
            .contains("public interface IXMLBackendGetUUIDProvider"),
        "own defaulted method should emit a provider interface:\n{}",
        interface_file.content
    );
    assert!(
        !interface_file.content.contains("IXMLBackendVersionProvider"),
        "binding must not emit a provider interface for a super-trait method:\n{}",
        interface_file.content
    );

    let methods: Vec<&MethodDef> = trait_def.methods.iter().collect();
    let emission = emit_test_backend(&bridge, &methods, &empty_fixture("xml_backend_supertrait_default"));
    assert!(
        emission
            .setup_block
            .contains(": IXMLBackend, IXMLBackendGetUUIDProvider"),
        "stub should implement only the provider interfaces the binding emits:\n{}",
        emission.setup_block
    );
    assert!(
        !emission.setup_block.contains("IXMLBackendVersionProvider"),
        "stub must not implement a provider interface for a super-trait method:\n{}",
        emission.setup_block
    );
}

#[test]
fn non_forwardable_defaulted_method_stays_on_main_interface_for_stub() {
    let (mut trait_def, bridge) = fixture_trait_and_bridge();
    trait_def.methods[1].has_default_impl = true;
    trait_def.methods[1].receiver = Some(crate::core::ir::ReceiverKind::RefMut);
    let visible_type_names: HashSet<&str> = ["UuidPair"].into_iter().collect();

    let interface_file = gen_trait_bridges_file(
        "TestNamespace",
        "test_prefix",
        &[("XMLBackend".to_string(), &bridge, &trait_def)],
        &visible_type_names,
    );
    assert!(
        interface_file.content.contains("GetUUID"),
        "defaulted &mut self method must stay on the main interface:\n{}",
        interface_file.content
    );
    assert!(
        interface_file.content.contains("UUIDPair GetUUID { get; }")
            && !interface_file.content.contains("new UUIDPair GetUUID =>"),
        "non-forwardable defaulted method must stay a required abstract member without a default body:\n{}",
        interface_file.content
    );
    assert!(
        !interface_file.content.contains("IXMLBackendGetUUIDProvider"),
        "non-forwardable defaulted method must not expose a provider interface:\n{}",
        interface_file.content
    );

    let methods: Vec<&MethodDef> = trait_def.methods.iter().collect();
    let emission = emit_test_backend(&bridge, &methods, &empty_fixture("xml_backend_refmut_default"));
    assert!(
        emission.setup_block.contains(": IXMLBackend")
            && !emission
                .setup_block
                .contains(": IXMLBackend, IXMLBackendGetUUIDProvider"),
        "stub must implement the main interface without an optional provider:\n{}",
        emission.setup_block
    );
}
