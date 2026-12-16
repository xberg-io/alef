//! Regression tests for Swift trait bridge codegen bugs.
//!
//! B2 (`84eaa503d`) — the bridge adapter silently dropped methods, so a protocol
//! method had no `…Call` counterpart and every Swift call site failed to compile.
//! B3 (`428463e86`) — `String` / `Vec<String>` returns were marshalled straight from
//! `RustString`, so the adapter handed back `RustString` where the declared signature
//! promised a native Swift `String`.
//!
//! B4 (JSON-arg dispatch by parameter type) and B5 (throwing-closure `try` placement)
//! are pinned in `gen_bindings::overloads` and `gen_bindings::forwarders` instead:
//! both modules are private to `gen_bindings`, so they are unreachable from here and
//! their assertions live in those modules' own co-located test modules. ~keep

use crate::backends::swift::gen_bindings::trait_bridge::gen_trait_bridge_files;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};
use std::collections::HashSet;

fn param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn method(name: &str, params: Vec<ParamDef>, return_type: TypeRef, error_type: Option<&str>) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        error_type: error_type.map(|name| name.to_string()),
        ..Default::default()
    }
}

fn make_trait(name: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("testcrate::{name}"),
        is_trait: true,
        methods,
        ..Default::default()
    }
}

/// Render the per-trait bridge file (`Swift{Trait}Bridge.swift`), which carries both the
/// protocol declarations and the adapter class.
fn bridge_source(trait_def: &TypeDef) -> String {
    let bridge_cfg = TraitBridgeConfig {
        trait_name: trait_def.name.clone(),
        register_fn: Some(format!("register{}", trait_def.name)),
        ..Default::default()
    };
    let bridges = vec![(trait_def.name.clone(), &bridge_cfg, trait_def)];
    let files = gen_trait_bridge_files(&bridges, &HashSet::new(), &HashSet::new(), &HashSet::new());
    let wanted = format!("Swift{}Bridge.swift", trait_def.name);
    files
        .into_iter()
        .find(|(name, _)| *name == wanted)
        .unwrap_or_else(|| panic!("expected {wanted} among generated trait bridge files"))
        .1
}

/// B2: every protocol method must have a matching `…Call` adapter method.
///
/// The protocol loop and the adapter loop must walk `trait_def.methods` in lockstep;
/// when the adapter skipped a method the protocol still declared it, and Swift failed
/// with "does not conform to protocol" at every registration site.
#[test]
fn adapter_emits_a_call_method_for_every_protocol_method() {
    let source = bridge_source(&make_trait(
        "TextBackend",
        vec![
            method(
                "find_all",
                vec![param("text", TypeRef::String)],
                TypeRef::Vec(Box::new(TypeRef::String)),
                Some("BackendError"),
            ),
            method("scan", vec![], TypeRef::Primitive(PrimitiveType::Bool), None),
        ],
    ));

    assert!(
        source.contains("func findAll(text: String) throws -> [String]"),
        "protocol must declare findAll: {source}"
    );
    assert!(
        source.contains("func findAllCall(text: String) throws -> String {"),
        "adapter must register findAllCall: {source}"
    );
    assert!(
        source.contains("func scan() -> Bool"),
        "protocol must declare scan: {source}"
    );
    assert!(
        source.contains("func scanCall() -> Bool {"),
        "adapter must register scanCall: {source}"
    );
}

/// B3: a `String` return must be converted to a native Swift `String` before marshalling.
#[test]
fn adapter_converts_string_return_to_native_string() {
    let source = bridge_source(&make_trait(
        "TextBackend",
        vec![method("extract_text", vec![], TypeRef::String, Some("BackendError"))],
    ));

    assert!(
        source.contains("return marshal_ok_result(String(result))"),
        "String returns must be wrapped via String(result): {source}"
    );
}

/// B3: a `Vec<String>` return must be converted element-wise, not handed back as `[RustString]`.
#[test]
fn adapter_converts_vec_string_return_element_wise() {
    let source = bridge_source(&make_trait(
        "TextBackend",
        vec![method(
            "find_all",
            vec![],
            TypeRef::Vec(Box::new(TypeRef::String)),
            Some("BackendError"),
        )],
    ));

    assert!(
        source.contains("return marshal_ok_result(result.map { String($0) })"),
        "Vec<String> returns must be converted element-wise: {source}"
    );
}

/// A trait with a defaulted method touching a DTO type in both return and parameter position --
/// the shape alef #258 marshalled incorrectly twice.
fn trait_with_defaulted_dto_methods() -> TypeDef {
    let mut page_layout = method("page_layout", vec![], TypeRef::Named("PageLayout".to_string()), None);
    page_layout.has_default_impl = true;

    let mut describe = method(
        "describe",
        vec![param("layout", TypeRef::Named("PageLayout".to_string()))],
        TypeRef::String,
        None,
    );
    describe.has_default_impl = true;

    let mut is_ready = method("is_ready", vec![], TypeRef::Primitive(PrimitiveType::Bool), None);
    is_ready.has_default_impl = true;

    make_trait("DocumentSink", vec![page_layout, describe, is_ready])
}

/// alef #258, root cause: `excluded_named_type_bridge_policy` exempted `has_default_impl`
/// methods, so a defaulted method's `Named` types kept their real Swift names. Those names do not
/// resolve in `Sources/RustBridge/`, where this file is emitted. Every `Named` type a bridged
/// trait mentions crosses as a JSON `String`, defaulted method or not.
#[test]
fn defaulted_method_named_types_cross_the_boundary_as_json_strings() {
    let source = bridge_source(&trait_with_defaulted_dto_methods());

    assert!(
        source.contains("func pageLayout() -> String"),
        "a defaulted method's enum return must be declared as a JSON String, got:\n{source}"
    );
    assert!(
        source.contains("func describe(layout: String) -> String"),
        "a defaulted method's enum parameter must be declared as a JSON String, got:\n{source}"
    );
    assert!(
        !source.contains("PageLayout"),
        "no DTO type name may appear in a file emitted into RustBridge, got:\n{source}"
    );
}

/// alef #1121: Rust-defaulted methods are optional on the Swift host protocol. Each gets a
/// protocol extension default whose body marks "not overridden" and returns a sentinel; the
/// Rust wrapper maps that sentinel to the trait's genuine Rust default body.
#[test]
fn defaulted_methods_get_protocol_extension_sentinel_defaults() {
    let source = bridge_source(&trait_with_defaulted_dto_methods());

    assert!(
        source.contains("public extension SwiftDocumentSinkBridge"),
        "defaulted methods need a protocol extension so conformers may omit them, got:\n{source}"
    );
    assert!(
        source.contains("func pageLayout() -> String {")
            && source.contains("alefMarkTraitDefault(\"pageLayout\", self as AnyObject)"),
        "a defaulted DTO method's extension must mark and return a sentinel, got:\n{source}"
    );
    assert!(
        source.contains("func describe(layout: String) -> String {")
            && source.contains("alefMarkTraitDefault(\"describe\", self as AnyObject)"),
        "a defaulted parameterized method's extension must mark and return a sentinel, got:\n{source}"
    );
    assert!(
        source.contains("func isReady() -> Bool {")
            && source.contains("alefMarkTraitDefault(\"isReady\", self as AnyObject)"),
        "a defaulted primitive method's extension must mark and return a sentinel, got:\n{source}"
    );
}

/// #1121 compatibility follow-up: a defaulted method whose shape Swift cannot forward
/// (`&mut self`, borrowed return) must stay required on the protocol, with no extension
/// default, so an existing Swift override keeps being dispatched.
#[test]
fn non_forwardable_defaulted_methods_stay_required_in_protocol() {
    let mut mutate = method("mutate", vec![], TypeRef::Unit, None);
    mutate.receiver = Some(crate::core::ir::ReceiverKind::RefMut);
    mutate.has_default_impl = true;
    let mut borrowed = method("borrowed_slice", vec![], TypeRef::String, None);
    borrowed.returns_ref = true;
    borrowed.has_default_impl = true;
    let mut forwardable = method("capabilities", vec![], TypeRef::String, None);
    forwardable.has_default_impl = true;

    let source = bridge_source(&make_trait("Renderer", vec![mutate, borrowed, forwardable]));

    assert!(
        source.contains("func mutate(") && !source.contains("alefMarkTraitDefault(\"mutate\""),
        "a defaulted &mut self method must stay required, got:\n{source}"
    );
    assert!(
        source.contains("func borrowedSlice() -> String") && !source.contains("alefMarkTraitDefault(\"borrowedSlice\""),
        "a borrowed-return defaulted method must stay required, got:\n{source}"
    );
    assert!(
        source.contains("func capabilities() -> String {")
            && source.contains("alefMarkTraitDefault(\"capabilities\", self as AnyObject)"),
        "a forwardable defaulted method still gets its optional extension, got:\n{source}"
    );
    let required_marker = "/// The Rust trait declares a default body for this method. Implementing it is optional:";
    // The note appears for the forwardable method only; the two required methods must not claim it.
    assert_eq!(
        source.matches(required_marker).count(),
        1,
        "only forwardable defaulted methods may be documented as optional, got:\n{source}"
    );
}

/// A conformer has to know the generated extension default is just a sentinel and that the
/// Rust default body runs when the method is omitted -- not that it must reproduce the value.
#[test]
fn defaulted_methods_are_annotated_as_optional_overrides() {
    let source = bridge_source(&trait_with_defaulted_dto_methods());

    assert!(
        source.contains("Implementing it is optional"),
        "defaulted protocol methods must explain they are optional overrides, got:\n{source}"
    );
}

/// The note is specific to defaulted methods; a method Rust requires must not claim to be
/// optional and must not get an extension default. Without this, the previous assertion
/// would also pass on a note emitted unconditionally.
#[test]
fn methods_without_a_rust_default_carry_no_default_note() {
    let source = bridge_source(&make_trait(
        "DocumentSink",
        vec![method(
            "accept",
            vec![param("chunk", TypeRef::String)],
            TypeRef::Unit,
            None,
        )],
    ));

    assert!(
        !source.contains("Implementing it is optional"),
        "a method with no Rust default must not be annotated as optional, got:\n{source}"
    );
    assert!(
        !source.contains("public extension SwiftDocumentSinkBridge"),
        "a trait with no defaulted methods must not get a default extension, got:\n{source}"
    );
}
