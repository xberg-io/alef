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

/// The `Path` and `Bytes` convenience overloads call the typed forwarder, so they have to declare
/// `throws` exactly when it does, including for a function without an error type that can reject a
/// trailing argument.
#[test]
fn convenience_overloads_declare_throws_when_the_forwarder_rejects_an_argument() {
    let function = |name: &str, first: TypeRef, trailing: TypeRef| FunctionDef {
        name: name.into(),
        rust_path: format!("fixture::{name}"),
        params: vec![
            ParamDef {
                name: "input".into(),
                ty: first,
                ..Default::default()
            },
            ParamDef {
                name: "extra".into(),
                ty: trailing,
                ..Default::default()
            },
        ],
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        ..Default::default()
    };
    let mode = || TypeRef::Named("Mode".into());
    let count = || TypeRef::Primitive(PrimitiveType::U32);
    let list = || TypeRef::Vec(Box::new(mode()));
    let map = || TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String));
    let api = ApiSurface {
        crate_name: "fixture".into(),
        functions: vec![
            function("load_sync", TypeRef::Path, mode()),
            function("index_sync", TypeRef::Path, list()),
            function("digest_sync", TypeRef::Bytes, mode()),
            function("tag_sync", TypeRef::Bytes, map()),
            function("open_sync", TypeRef::Path, count()),
            function("hash_sync", TypeRef::Bytes, count()),
        ],
        enums: vec![EnumDef {
            name: "Mode".into(),
            rust_path: "fixture::Mode".into(),
            has_serde: true,
            variants: vec![EnumVariant {
                name: "Fast".into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("config parses");
    let swift: String = SwiftBackend
        .generate_bindings(&api, &config.resolve().expect("config resolves").remove(0))
        .expect("swift bindings generate")
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "swift"))
        .map(|file| file.content)
        .collect();

    for (name, overloads, throws) in [
        ("load", 1, true),
        ("index", 1, true),
        ("digest", 2, true),
        ("tag", 2, true),
        ("open", 1, false),
        ("hash", 2, false),
    ] {
        let opening = format!("public func {name}(");
        let clauses: Vec<bool> = swift
            .split(&opening)
            .skip(1)
            .map(|rest| rest.split('{').next().expect("declaration").contains(") throws -> "))
            .collect();
        assert_eq!(clauses, vec![throws; overloads], "`{name}` overloads in:\n{swift}");
    }
}

/// A function returning a capsule type has a forwarder that returns the host type, optional
/// without a core error type, and the overloads have to declare the same.
#[test]
fn convenience_overloads_of_a_capsule_return_declare_the_host_type() {
    let function = |name: &str, first: TypeRef, error_type: Option<&str>| FunctionDef {
        name: name.into(),
        rust_path: format!("fixture::{name}"),
        params: vec![ParamDef {
            name: "input".into(),
            ty: first,
            ..Default::default()
        }],
        return_type: TypeRef::Named("Language".into()),
        error_type: error_type.map(str::to_string),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture".into(),
        functions: vec![
            function("load_sync", TypeRef::Path, None),
            function("open_sync", TypeRef::Path, Some("Error")),
            function("digest_sync", TypeRef::Bytes, None),
            function("parse_sync", TypeRef::Bytes, Some("Error")),
        ],
        types: vec![TypeDef {
            name: "Language".into(),
            rust_path: "fixture::Language".into(),
            is_opaque: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n\
         [crates.swift.capsule_types.Language]\nhost_type = \"Host.Language\"\nconstruct_expr = \"Host.Language({ptr})\"\n\
         pointer_ownership = \"borrowed_static\"\nabi_compatible = true\nhost_destructor = \"none\"\n",
    )
    .expect("config parses");
    let swift: String = SwiftBackend
        .generate_bindings(&api, &config.resolve().expect("config resolves").remove(0))
        .expect("swift bindings generate")
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "swift"))
        .map(|file| file.content)
        .collect();

    for (name, overloads, expected) in [
        ("load", 1, ") -> Host.Language? "),
        ("open", 1, ") throws -> Host.Language "),
        ("digest", 2, ") -> Host.Language? "),
        ("parse", 2, ") throws -> Host.Language "),
    ] {
        let opening = format!("public func {name}(");
        let declarations: Vec<&str> = swift
            .split(&opening)
            .skip(1)
            .map(|rest| rest.split('{').next().expect("declaration"))
            .collect();
        assert_eq!(declarations.len(), overloads, "`{name}` overloads in:\n{swift}");
        for declaration in declarations {
            assert!(
                declaration.contains(expected),
                "`{name}` lacks `{expected}` in:\n{swift}"
            );
        }
    }
}
