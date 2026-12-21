use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::*;

fn bytes_field(name: &str, optional: bool, core_wrapper: CoreWrapper) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty: TypeRef::Bytes,
        optional,
        core_wrapper,
        ..Default::default()
    }
}

fn payload_type(name: &str, has_serde: bool) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("fixture::{name}"),
        has_default: true,
        has_serde,
        is_clone: true,
        fields: vec![
            bytes_field("data", false, CoreWrapper::Bytes),
            bytes_field("maybe_data", true, CoreWrapper::Bytes),
            bytes_field("shared", false, CoreWrapper::Arc),
            bytes_field("maybe_shared", true, CoreWrapper::Arc),
        ],
        ..Default::default()
    }
}

fn generated_rust(types: Vec<TypeDef>) -> String {
    let api = ApiSurface {
        crate_name: "fixture".into(),
        types,
        ..Default::default()
    };
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("config parses");
    SwiftBackend
        .generate_bindings(&api, &config.resolve().expect("config resolves").remove(0))
        .expect("swift bindings generate")
        .into_iter()
        .filter(|file| file.path.ends_with("lib.rs"))
        .map(|file| file.content)
        .collect()
}

/// Both constructor shapes (assignment onto `Default`, and the direct struct literal used without
/// serde) have to respect the field's `Option` and `Arc` layers.
#[test]
fn constructors_map_optional_and_shared_bytes_fields() {
    for (has_serde, separator, terminator) in [(true, " = ", ";"), (false, ": ", "")] {
        let lib = generated_rust(vec![payload_type("Payload", has_serde)]);
        for (field, value) in [
            ("data", "data.into()"),
            ("maybe_data", "maybe_data.map(Into::into)"),
            ("shared", "std::sync::Arc::new(shared.into())"),
            ("maybe_shared", "maybe_shared.map(|v| std::sync::Arc::new(v.into()))"),
        ] {
            let target = if has_serde { "__target." } else { "" };
            let expected = format!("{target}{field}{separator}{value}{terminator}");
            assert!(lib.contains(&expected), "missing `{expected}` in:\n{lib}");
        }
    }
}

/// The JSON-bridged method shim has to take the same `Vec<u8>` its `swift_bridge` declaration
/// promises, not a `String`.
#[test]
fn json_method_shim_takes_bytes_params_as_byte_vectors() {
    let mut typ = payload_type("Payload", true);
    typ.methods = vec![MethodDef {
        name: "with_raw".into(),
        receiver: Some(ReceiverKind::Ref),
        return_type: TypeRef::Named("Payload".into()),
        params: vec![ParamDef {
            name: "raw".into(),
            ty: TypeRef::Bytes,
            original_type: Some("impl Into<Bytes>".into()),
            ..Default::default()
        }],
        ..Default::default()
    }];
    let lib = generated_rust(vec![typ]);

    assert!(
        lib.contains("pub fn payload_with_raw_from_json(json: String, raw: Vec<u8>)"),
        "shim signature disagrees with its declaration:\n{lib}"
    );
}
