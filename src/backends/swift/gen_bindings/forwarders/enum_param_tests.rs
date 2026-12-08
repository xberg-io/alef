//! Enum-valued forwarder parameters: a serde enum crosses the bridge as a string, never as the
//! opaque `RustBridge.{Enum}` handle. Split from `tests.rs` to keep that file under the size cap.

use super::*;
use crate::core::ir::{FunctionDef, ParamDef};

/// `interact(url: String, actions: Vec<PageAction>)` — the reported shape.
fn interact_fn() -> FunctionDef {
    FunctionDef {
        name: "interact".to_string(),
        rust_path: "sample::interact".to_string(),
        params: vec![
            ParamDef {
                name: "url".to_string(),
                ty: TypeRef::String,
                ..ParamDef::default()
            },
            ParamDef {
                name: "actions".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("PageAction".to_string()))),
                ..ParamDef::default()
            },
        ],
        return_type: TypeRef::Named("InteractionResult".to_string()),
        is_async: true,
        error_type: Some("BridgeError".to_string()),
        ..FunctionDef::default()
    }
}

/// Regression: a `Vec<serde enum>` parameter was converted to
/// `RustVec<RustBridge.PageAction>` — the opaque `from_json` class — while the generated Rust shim
/// declared it as `Vec<String>`. The wrapper then handed the bridge a `RustVec<PageAction>` where
/// its single shared `GenericIntoRustString` (already inferred as `RustString` from a sibling
/// `url: String`) demanded `RustVec<RustString>`, so Swift rejected the call with
/// "'PageAction' does not conform to 'IntoRustString'". A data-carrying enum crosses as its JSON
/// string; the public Swift signature stays `[PageAction]`.
#[test]
fn vec_of_tagged_enum_param_crosses_as_rust_string_vector() {
    let enum_names: HashSet<String> = HashSet::from(["PageAction".to_string()]);
    let unit_enum_names: HashSet<String> = HashSet::new();
    let known: HashSet<String> = enum_names.clone();
    let owned: HashSet<String> = HashSet::new();
    let param = ParamDef {
        name: "actions".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named("PageAction".to_string()))),
        ..ParamDef::default()
    };
    let (signature, argument) = prepared_param_signature(
        &param,
        "actions",
        ForwarderParamTypes {
            known_dto_names: &known,
            owned_vector_types: &owned,
            enums: EnumParamTypes {
                all: &enum_names,
                unit: &unit_enum_names,
            },
        },
    );

    assert_eq!(
        signature, "[PageAction]",
        "the public argument stays the Swift enum array"
    );
    let setup = argument.setup_line.expect("a Vec<Enum> parameter needs a conversion");
    assert!(
        setup.contains("RustVec<RustString>"),
        "the bridge declares `Vec<String>`, so it takes a RustVec<RustString>: {setup}"
    );
    assert!(
        setup.contains("JSONEncoder().encode(item)"),
        "a data-carrying enum crosses as its JSON string: {setup}"
    );
    assert!(
        !setup.contains("RustBridge.PageAction"),
        "the opaque from_json class is not the bridge's parameter type: {setup}"
    );
}

/// A fieldless serde enum is a `String`-backed `RawRepresentable` in Swift and the Rust shim
/// matches its bare wire name, so the vector element conversion must be `rawValue`, not JSON.
#[test]
fn vec_of_unit_enum_param_crosses_as_raw_wire_names() {
    let enum_names: HashSet<String> = HashSet::from(["FeedType".to_string()]);
    let unit_enum_names: HashSet<String> = enum_names.clone();
    let known: HashSet<String> = enum_names.clone();
    let owned: HashSet<String> = HashSet::new();
    let param = ParamDef {
        name: "feeds".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named("FeedType".to_string()))),
        ..ParamDef::default()
    };
    let (signature, argument) = prepared_param_signature(
        &param,
        "feeds",
        ForwarderParamTypes {
            known_dto_names: &known,
            owned_vector_types: &owned,
            enums: EnumParamTypes {
                all: &enum_names,
                unit: &unit_enum_names,
            },
        },
    );

    assert_eq!(signature, "[FeedType]");
    let setup = argument.setup_line.expect("a Vec<Enum> parameter needs a conversion");
    assert!(
        setup.contains("RustVec<RustString>") && setup.contains("item.rawValue"),
        "a unit enum crosses as its serde wire name: {setup}"
    );
    assert!(
        !setup.contains("JSONEncoder"),
        "a unit enum has no associated data: {setup}"
    );
}

/// End-to-end shape for the reported defect: `interact(url: String, actions: [PageAction])` used
/// to build `RustVec<RustBridge.PageAction>`, which cannot satisfy the bridge's single
/// `GenericIntoRustString` generic at `RustVec<G>`. Both arguments now reach the bridge as
/// `RustString` / `RustVec<RustString>`, so the genuinely shared generic resolves to `RustString`.
#[test]
fn async_forwarder_with_string_and_enum_vector_params_emits_rust_string_shapes() {
    let mut enum_names: HashSet<String> = HashSet::new();
    enum_names.insert("PageAction".to_string());
    let unit_enum_names: HashSet<String> = HashSet::new();
    let known: HashSet<String> = enum_names.clone();
    let client_class_names: HashSet<String> = HashSet::new();
    let owned: HashSet<String> = HashSet::new();

    let func = interact_fn();
    let mut out = String::new();
    emit_async_free_function_forwarder(
        &func,
        "interact",
        &known,
        EnumParamTypes {
            all: &enum_names,
            unit: &unit_enum_names,
        },
        FreeFunctionForwarderContext {
            handle_returned_types: &HashSet::from(["InteractionResult".to_string()]),
            error_type_name: "BridgeError",
            client_class_names: &client_class_names,
            owned_vector_types: &owned,
        },
        &mut out,
    );

    assert!(out.contains("url: String"), "url stays a Swift String: {out}");
    assert!(
        out.contains("actions: [PageAction]"),
        "the enum vector stays native: {out}"
    );
    assert!(
        out.contains("let _rb_url = RustString(url)"),
        "the String param crosses as RustString: {out}"
    );
    assert!(
        out.contains("let _rb_actions: RustVec<RustString> = try {"),
        "the enum vector crosses as RustVec<RustString>, the same concrete type as the shared \
         generic: {out}"
    );
    assert!(
        !out.contains("RustBridge.PageAction"),
        "the opaque from_json class must not reach the bridge: {out}"
    );
}
