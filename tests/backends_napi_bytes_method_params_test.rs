use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::*;

fn method(name: &str, receiver: Option<ReceiverKind>, return_type: TypeRef, is_async: bool) -> MethodDef {
    MethodDef {
        name: name.into(),
        receiver,
        return_type,
        is_async,
        params: vec![ParamDef {
            name: "raw".into(),
            ty: TypeRef::Bytes,
            original_type: Some("impl Into<Bytes>".into()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generated_lib() -> String {
    let engine = TypeRef::Named("Engine".into());
    let doc = TypeRef::Named("Doc".into());
    let count = TypeRef::Primitive(PrimitiveType::U32);
    let api = ApiSurface {
        crate_name: "fixture".into(),
        types: vec![
            TypeDef {
                name: "Engine".into(),
                rust_path: "fixture::Engine".into(),
                is_opaque: true,
                methods: vec![
                    method("open", None, engine.clone(), false),
                    method("measure", Some(ReceiverKind::Ref), count.clone(), false),
                    method("measure_later", Some(ReceiverKind::Ref), count, true),
                ],
                ..Default::default()
            },
            TypeDef {
                name: "Doc".into(),
                rust_path: "fixture::Doc".into(),
                has_serde: true,
                is_clone: true,
                methods: vec![method("from_raw", None, doc, false)],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("config parses");
    let files = NapiBackend
        .generate_bindings(&api, &config.resolve().expect("config resolves").remove(0))
        .expect("napi bindings generate");
    files
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("lib.rs is generated")
        .content
}

/// A `Buffer` does not convert into `bytes::Bytes`, so every method shape has to copy it into a
/// `Vec<u8>` before the core call, as free functions do.
#[test]
fn methods_copy_a_buffer_param_into_a_vec_before_the_core_call() {
    let lib = generated_lib();
    for signature in ["fn open(", "fn measure(", "fn measure_later", "fn doc_from_raw("] {
        let start = lib
            .find(signature)
            .unwrap_or_else(|| panic!("missing `{signature}` in:\n{lib}"));
        let body = &lib[start..];
        // Up to the next exported item, so one method's copy cannot satisfy another's check.
        let body = &body[..body.find("#[napi").unwrap_or(body.len())];
        assert!(
            body.contains("let raw: Vec<u8> = raw.to_vec();"),
            "`{signature}` passes the Buffer straight through:\n{body}"
        );
    }
}

/// A borrowed `&Bytes` parameter has no `Buffer` conversion either: the synchronous call has to
/// copy the `Buffer` into a `Vec<u8>` before `.into()`, required or optional.
#[test]
fn a_borrowed_bytes_param_is_copied_out_of_the_buffer_before_converting() {
    for optional in [false, true] {
        let api = ApiSurface {
            crate_name: "fixture".into(),
            types: vec![TypeDef {
                name: "Engine".into(),
                rust_path: "fixture::Engine".into(),
                is_opaque: true,
                methods: vec![MethodDef {
                    name: "digest".into(),
                    receiver: Some(ReceiverKind::Ref),
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    params: vec![ParamDef {
                        name: "raw".into(),
                        ty: TypeRef::Bytes,
                        is_ref: true,
                        optional,
                        core_wrapper: CoreWrapper::Bytes,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let config: NewAlefConfig = toml::from_str(
            "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
        )
        .expect("config parses");
        let lib = NapiBackend
            .generate_bindings(&api, &config.resolve().expect("config resolves").remove(0))
            .expect("napi bindings generate")
            .into_iter()
            .find(|file| file.path.ends_with("lib.rs"))
            .expect("lib.rs is generated")
            .content;
        let start = lib.find("fn digest(").expect("digest is generated");
        let body = &lib[start..];
        let body = &body[..body.find("#[napi").unwrap_or(body.len())];
        assert!(
            body.contains("to_vec()"),
            "optional={optional}: the Buffer is not copied before the core call:\n{body}"
        );
    }
}
