use super::*;

// Optional (`Option<&T>`) trait-callback arguments. `unwrap_optional` leaves the inner type in
// `ParamDef.ty`, so these shapes reach the same template branches as their required counterparts
// but with an `Option<&T>` signature. The async preamble must produce the owned `Option<T>` the
// `'static` `spawn_blocking` closure captures, and the call-site argument must stay the type the
// Python callback expects.

fn optional_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        optional: true,
        ..make_param_def(name, ty, true)
    }
}

fn struct_aware_generator(core_import: &str, struct_params: &[&str]) -> Pyo3BridgeGenerator {
    Pyo3BridgeGenerator {
        core_import: core_import.to_string(),
        type_paths: HashMap::new(),
        error_type: "Error".to_string(),
        struct_param_types: struct_params.iter().map(|s| s.to_string()).collect(),
        opaque_param_types: std::collections::HashSet::new(),
        struct_return_types: std::collections::HashSet::new(),
        wire_schema_return_types: std::collections::HashSet::new(),
        forwardable_defaulted: std::collections::HashSet::new(),
        options_dataclass_types: std::collections::HashSet::new(),
        unit_enum_return_types: std::collections::HashSet::new(),
        swap_writeback_types: Default::default(),
        host_param_helpers: Default::default(),
    }
}

fn plain_spec<'a>(trait_def: &'a TypeDef, bridge_cfg: &'a TraitBridgeConfig) -> TraitBridgeSpec<'a> {
    TraitBridgeSpec {
        trait_def,
        bridge_config: bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    }
}

/// `Option<&str>` reaches the generator as `TypeRef::String` + `is_ref` + `optional`, and its
/// generated signature is `Option<&str>`. `to_owned()` on it is an identity clone (the blanket
/// `ToOwned` impl for `Clone`), so the `'static` closure kept the borrow and failed with E0521.
#[test]
fn test_gen_async_method_body_owns_an_optional_borrowed_str_param() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = plain_spec(&trait_def, &bridge_cfg);
    let method = make_method_def(
        "label",
        vec![optional_param("value", TypeRef::String)],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let value = value.map(|v| v.to_owned());"),
        "an optional borrowed str must be mapped to an owned Option<String>, got:\n{body}"
    );
    assert!(
        !body.contains("let value = value.to_owned();"),
        "Option<&str>::to_owned() is an identity clone that keeps the borrow (E0521), got:\n{body}"
    );
    assert!(
        body.contains("call_method1(\"run\", (bound_method, value,)"),
        "the owned Option<String> is the argument the shim expects, got:\n{body}"
    );
}

/// `Option<&Path>` hits the borrowed-`Path` branch, which called `to_string_lossy()` on the
/// `Option` itself. It needs the owned `Option<String>` the call site already reads via
/// `as_deref()`.
#[test]
fn test_gen_async_method_body_owns_an_optional_borrowed_path_param() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = plain_spec(&trait_def, &bridge_cfg);
    let method = make_method_def(
        "read_file",
        vec![optional_param("path", TypeRef::Path)],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let path_str = path.map(|v| v.to_string_lossy().to_string());"),
        "an optional borrowed path must be mapped to an owned Option<String>, got:\n{body}"
    );
    assert!(
        !body.contains("let path_str = path.to_string_lossy()"),
        "`to_string_lossy` does not exist on Option<&Path>, got:\n{body}"
    );
    assert!(
        body.contains("call_method1(\"run\", (bound_method, path_str.as_deref(),)"),
        "the host receives None or the owned str, got:\n{body}"
    );
}

/// `Option<&[T]>` reaches the generic borrowed branch as `TypeRef::Vec` + `is_ref` + `optional`.
/// `to_owned()` on it is an identity clone, so the closure kept the borrow (E0521).
#[test]
fn test_gen_async_method_body_owns_an_optional_borrowed_slice_param() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = plain_spec(&trait_def, &bridge_cfg);
    let method = make_method_def(
        "label_all",
        vec![optional_param("values", TypeRef::Vec(Box::new(TypeRef::String)))],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let values = values.map(|v| v.to_owned());"),
        "an optional borrowed slice must be mapped to an owned Option<Vec<T>>, got:\n{body}"
    );
    assert!(
        !body.contains("let values = values.to_owned();"),
        "Option<&[T]>::to_owned() is an identity clone that keeps the borrow (E0521), got:\n{body}"
    );
    assert!(
        body.contains("call_method1(\"run\", (bound_method, values,)"),
        "the owned Option<Vec<T>> is the argument the shim expects, got:\n{body}"
    );
}

/// `Option<&Named>` is a JSON-marshalled callback argument. Serializing the `Option` produced the
/// string `"null"` instead of Python `None`, while the shim declares `Option<&T>`; serialize the
/// inner value per branch on both the async and the sync path.
#[test]
fn test_gen_async_method_body_preserves_none_for_an_optional_borrowed_named_param() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = plain_spec(&trait_def, &bridge_cfg);
    let method = make_method_def(
        "attach",
        vec![optional_param("value", TypeRef::Named("Doc".to_string()))],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let value_json = value.map(|v| serde_json::to_string(v).unwrap_or_default());"),
        "an optional borrowed struct must serialize per branch, got:\n{body}"
    );
    assert!(
        !body.contains("serde_json::to_string(value)"),
        "serializing the Option sends the string \"null\" instead of None, got:\n{body}"
    );
    assert!(
        body.contains("call_method1(\"run\", (bound_method, value_json.as_deref(),)"),
        "the host receives None or the JSON string, got:\n{body}"
    );

    let sync_body = generator.gen_sync_method_body(&method, &spec);
    assert!(
        sync_body.contains("value.map(|v| serde_json::to_string(v).unwrap_or_default())"),
        "the sync path must preserve None the same way, got:\n{sync_body}"
    );
}

/// An optional borrowed native-struct argument (`Option<&Doc>` on the allowlist) reached
/// `value.clone()` + `Doc::from(value_owned)`: the clone kept the borrow (E0521) and `Doc::from`
/// cannot take an `Option`. Clone the inner value and map the conversion instead.
#[test]
fn test_gen_async_method_body_marshals_an_optional_borrowed_native_struct_param() {
    let generator = struct_aware_generator("my_lib", &["Doc"]);
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = plain_spec(&trait_def, &bridge_cfg);
    let method = make_method_def(
        "attach",
        vec![optional_param("value", TypeRef::Named("Doc".to_string()))],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let value_owned = value.cloned();"),
        "an optional borrowed native struct must own its inner value, got:\n{body}"
    );
    assert!(
        !body.contains("let value_owned = value.clone();"),
        "cloning Option<&Doc> keeps the borrow (E0521), got:\n{body}"
    );
    assert!(
        body.contains("Doc::from") && body.contains("value_owned.map(Doc::from)"),
        "the native object is built per branch so None stays None, got:\n{body}"
    );

    let sync_body = generator.gen_sync_method_body(&method, &spec);
    assert!(
        sync_body.contains("value.cloned().map(Doc::from)"),
        "the sync path must not deref an Option, got:\n{sync_body}"
    );
}

/// An optional OWNED native struct (`Option<Doc>`) needs the same per-branch conversion: a
/// `Doc::from` call cannot take an `Option` even though no borrow is involved.
#[test]
fn test_gen_async_method_body_marshals_an_optional_owned_native_struct_param() {
    let generator = struct_aware_generator("my_lib", &["Doc"]);
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = plain_spec(&trait_def, &bridge_cfg);
    let param = ParamDef {
        optional: true,
        ..make_param_def("value", TypeRef::Named("Doc".to_string()), false)
    };
    let method = make_method_def("attach", vec![param], TypeRef::Unit, true, false, false);
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("value_owned.map(Doc::from)"),
        "an optional owned native struct must convert per branch, got:\n{body}"
    );

    let sync_body = generator.gen_sync_method_body(&method, &spec);
    assert!(
        sync_body.contains("value.map(Doc::from)"),
        "the sync path must convert an optional owned native struct per branch, got:\n{sync_body}"
    );
}
