//! `bytes::Bytes` parameters, `Vec<Bytes>` fields and the Dart conversions that cannot transmute
//! (alef#1178, alef#1179).

use alef::backends::dart::DartBackend;
use alef::backends::extendr::ExtendrBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::jni::JniBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::rustler::RustlerBackend;
use alef::backends::swift::SwiftBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::*;

fn bytes_param(name: &str, optional: bool, is_ref: bool) -> ParamDef {
    ParamDef {
        name: name.into(),
        ty: TypeRef::Bytes,
        optional,
        is_ref,
        core_wrapper: CoreWrapper::Bytes,
        ..Default::default()
    }
}

fn function(name: &str, param: ParamDef) -> FunctionDef {
    FunctionDef {
        name: name.into(),
        rust_path: format!("fixture::{name}"),
        params: vec![param],
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    ApiSurface {
        crate_name: "fixture".into(),
        functions: vec![
            function("take", bytes_param("data", false, false)),
            function("maybe", bytes_param("data", true, false)),
            function("borrow", bytes_param("data", false, true)),
        ],
        ..Default::default()
    }
}

fn emit<B: Backend>(backend: B, lang: &str, api: &ApiSurface) -> String {
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{lang}\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n"
    ))
    .unwrap();
    let files = backend
        .generate_bindings(api, &config.resolve().unwrap().remove(0))
        .unwrap();
    let source = files.iter().map(|file| file.content.as_str()).collect::<Vec<_>>();
    source.join("\n").split_whitespace().collect::<Vec<_>>().join("")
}

fn outputs(api: &ApiSurface) -> Vec<(&'static str, String)> {
    vec![
        ("ffi", emit(FfiBackend, "ffi", api)),
        ("jni", emit(JniBackend, "jni\", \"kotlin_android", api)),
        ("pyo3", emit(Pyo3Backend, "python", api)),
        ("napi", emit(NapiBackend, "node", api)),
        ("wasm", emit(WasmBackend, "wasm", api)),
        ("php", emit(PhpBackend, "php", api)),
        ("magnus", emit(MagnusBackend, "ruby", api)),
        ("rustler", emit(RustlerBackend, "elixir", api)),
        ("extendr", emit(ExtendrBackend, "r", api)),
        ("swift", emit(SwiftBackend, "swift", api)),
        ("dart", emit(DartBackend, "dart", api)),
    ]
}

/// The binding holds a `Vec<u8>` or a slice, so every call into the core has to convert.
#[test]
fn every_backend_converts_bytes_parameters_for_the_core_call() {
    for (lang, source) in outputs(&api()) {
        for (name, converted) in [("take", ".into()"), ("maybe", "Into::into"), ("borrow", ".into()")] {
            let call = source
                .split(&format!("::{name}("))
                .nth(1)
                .unwrap_or_else(|| panic!("{lang}: no call of `{name}`"));
            let argument = &call[..call.len().min(80)];
            assert!(argument.contains(converted), "{lang}: `{name}` passes `{argument}`");
        }
    }
}

fn value_type(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("fixture::{name}"),
        has_serde: true,
        has_default: true,
        is_clone: true,
        fields,
        ..Default::default()
    }
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn holding(holder: TypeDef) -> ApiSurface {
    let param = ParamDef {
        name: "value".into(),
        ty: TypeRef::Named(holder.name.clone()),
        ..Default::default()
    };
    ApiSurface {
        crate_name: "fixture".into(),
        types: vec![value_type("Table", vec![field("title", TypeRef::String)]), holder],
        functions: vec![function("process", param)],
        ..Default::default()
    }
}

#[test]
fn dart_converts_every_struct_whose_mirror_layout_differs() {
    let arc = FieldDef {
        core_wrapper: CoreWrapper::Arc,
        ..field("value", TypeRef::Named("Table".into()))
    };
    let bytes = FieldDef {
        core_wrapper: CoreWrapper::Bytes,
        ..field("value", TypeRef::Bytes)
    };
    let shared_blobs = FieldDef {
        vec_inner_core_wrapper: CoreWrapper::Arc,
        ..field("value", TypeRef::Vec(Box::new(TypeRef::Bytes)))
    };
    let letter = field("value", TypeRef::Char);
    for (case, shape) in [
        ("arc", arc),
        ("bytes", bytes),
        ("vec arc bytes", shared_blobs),
        ("char", letter),
    ] {
        let source = emit(DartBackend, "dart", &holding(value_type("Holder", vec![shape])));
        assert!(!source.contains("transmute::<Holder"), "{case}: {source}");
        assert!(source.contains("fixture::Holder::from(value)"), "{case}: {source}");
    }
}

#[test]
fn dart_wraps_each_shared_byte_element_in_an_arc() {
    let blobs = FieldDef {
        vec_inner_core_wrapper: CoreWrapper::Arc,
        ..field("blobs", TypeRef::Vec(Box::new(TypeRef::Bytes)))
    };
    let source = emit(DartBackend, "dart", &holding(value_type("Holder", vec![blobs])));
    assert!(source.contains("std::sync::Arc::new(x.into())"), "{source}");
}

#[test]
fn dart_converts_durations_inside_map_values_and_enum_payloads() {
    let waits = field(
        "waits",
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Duration)),
    );
    let mut api = holding(value_type(
        "Holder",
        vec![waits, field("mode", TypeRef::Named("Mode".into()))],
    ));
    api.enums = vec![EnumDef {
        name: "Mode".into(),
        rust_path: "fixture::Mode".into(),
        has_serde: true,
        is_clone: true,
        variants: vec![EnumVariant {
            name: "Timed".into(),
            fields: vec![field("wait", TypeRef::Duration)],
            ..Default::default()
        }],
        ..Default::default()
    }];
    let source = emit(DartBackend, "dart", &api);
    for expected in [
        "v.as_millis().try_into().unwrap_or(i64::MAX)",
        "std::time::Duration::from_millis(u64::try_from(v).unwrap_or_else(",
        "wait.as_millis().try_into().unwrap_or(i64::MAX)",
        "std::time::Duration::from_millis(u64::try_from(wait).unwrap_or_else(",
    ] {
        assert!(source.contains(expected), "missing `{expected}`: {source}");
    }
}

#[test]
fn a_skipped_vec_of_structs_is_modeled_but_a_vec_of_nested_newtypes_is_not() {
    let source = r#"
        #[derive(Clone, Default)]
        pub struct Item { pub label: String, pub size: u32 }
        #[derive(Clone, Default)]
        pub struct Id(pub u32);
        #[derive(Clone, Default)]
        pub struct Holder {
            #[cfg_attr(alef, alef(skip))]
            pub items: Vec<Item>,
            #[cfg_attr(alef, alef(skip))]
            pub ids: Vec<Vec<Id>>,
        }
    "#;
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("lib.rs");
    std::fs::write(&file, source).unwrap();
    let api = alef::extract::extractor::extract(&[file.as_path()], "fixture", "0.0.0", None).unwrap();
    let holder = api.types.iter().find(|ty| ty.name == "Holder").unwrap();
    let modeled: Vec<bool> = holder
        .fields
        .iter()
        .map(|field| field.core_field_wrapper_modeled)
        .collect();
    assert_eq!(modeled, [true, false]);
}

/// A method with several parameters decodes each one from a request map, so an optional `Bytes`
/// arrives as a plain `Vec<u8>` and must be wrapped, not mapped.
#[test]
fn jni_wraps_a_decoded_optional_bytes_parameter_of_a_multi_parameter_method() {
    for is_ref in [false, true] {
        let api = ApiSurface {
            crate_name: "fixture".into(),
            types: vec![TypeDef {
                name: "Client".into(),
                rust_path: "fixture::Client".into(),
                is_opaque: true,
                methods: vec![MethodDef {
                    name: "send".into(),
                    receiver: Some(ReceiverKind::Ref),
                    params: vec![
                        bytes_param("data", true, is_ref),
                        ParamDef {
                            name: "mode".into(),
                            ty: TypeRef::Primitive(PrimitiveType::U32),
                            ..Default::default()
                        },
                    ],
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let source = emit(JniBackend, "jni\", \"kotlin_android", &api);
        let call = source.split("client.send(").nth(1).expect("the send call is generated");
        let argument = &call[..call.len().min(60)];
        let expected = if is_ref {
            "Some(&data.into())"
        } else {
            "Some(data.into())"
        };
        assert!(argument.starts_with(expected), "is_ref={is_ref}: `{argument}`");
    }
}

/// A core field of `Option<Option<Vec<Bytes>>>` flattens to one optional list before the
/// elements are converted, so `None` and `Some(None)` both read as `None`.
#[test]
fn a_double_optional_byte_list_is_flattened_before_its_elements_convert() {
    let mut blobs = field(
        "blobs",
        TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Bytes)))),
    );
    blobs.optional = true;
    let api = holding(value_type("Holder", vec![blobs]));
    for (lang, source) in [
        ("pyo3", emit(Pyo3Backend, "python", &api)),
        ("wasm", emit(WasmBackend, "wasm", &api)),
    ] {
        let from_core = source
            .split("val.blobs")
            .skip(1)
            .map(|rest| &rest[..rest.len().min(24)])
            .collect::<Vec<_>>();
        assert!(
            from_core
                .iter()
                .any(|rest| rest.starts_with(".flatten()") || rest.starts_with(".as_ref().and_then")),
            "{lang}: no flattened read of `val.blobs`: {from_core:?}"
        );
    }
}

/// A byte list the host cannot decode throws instead of reading as an empty or absent list.
#[test]
fn wasm_throws_when_a_byte_list_cannot_be_decoded() {
    let mut optional = field("maybe", TypeRef::Vec(Box::new(TypeRef::Bytes)));
    optional.optional = true;
    let api = holding(value_type(
        "Holder",
        vec![field("blobs", TypeRef::Vec(Box::new(TypeRef::Bytes))), optional],
    ));
    let source = emit(WasmBackend, "wasm", &api);
    let decodes = source.split("from_value::<Vec<Vec<u8>>>").skip(1).collect::<Vec<_>>();
    assert_eq!(decodes.len(), 2, "one decode per byte-list field");
    for decode in decodes {
        let decode = &decode[..decode.len().min(160)];
        assert!(decode.contains("throw_val"), "`{decode}`");
        assert!(
            !decode.contains("unwrap_or_default") && !decode.contains(".ok()"),
            "`{decode}`"
        );
    }
}
