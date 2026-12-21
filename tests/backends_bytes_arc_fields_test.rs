use alef::backends::dart::DartBackend;
use alef::backends::extendr::ExtendrBackend;
use alef::backends::ffi::FfiBackend;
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

fn api() -> ApiSurface {
    let field = |name: &str, ty: TypeRef, optional: bool, wrapper: CoreWrapper, inner: CoreWrapper| FieldDef {
        name: name.into(),
        ty,
        optional,
        core_wrapper: wrapper,
        vec_inner_core_wrapper: inner,
        ..Default::default()
    };
    ApiSurface {
        crate_name: "fixture".into(),
        types: vec![
            TypeDef {
                name: "Table".into(),
                rust_path: "fixture::Table".into(),
                has_serde: true,
                is_clone: true,
                fields: vec![field(
                    "title",
                    TypeRef::String,
                    false,
                    CoreWrapper::None,
                    CoreWrapper::None,
                )],
                ..Default::default()
            },
            TypeDef {
                name: "Doc".into(),
                rust_path: "fixture::Doc".into(),
                has_serde: true,
                is_clone: true,
                fields: vec![
                    field("data", TypeRef::Bytes, false, CoreWrapper::Bytes, CoreWrapper::None),
                    field("maybe", TypeRef::Bytes, true, CoreWrapper::Bytes, CoreWrapper::None),
                    field(
                        "one",
                        TypeRef::Named("Table".into()),
                        false,
                        CoreWrapper::Arc,
                        CoreWrapper::None,
                    ),
                    field(
                        "tables",
                        TypeRef::Vec(Box::new(TypeRef::Named("Table".into()))),
                        false,
                        CoreWrapper::None,
                        CoreWrapper::Arc,
                    ),
                ],
                ..Default::default()
            },
        ],
        functions: vec![FunctionDef {
            name: "process".into(),
            rust_path: "fixture::process".into(),
            params: vec![ParamDef {
                name: "doc".into(),
                ty: TypeRef::Named("Doc".into()),
                ..Default::default()
            }],
            return_type: TypeRef::Named("Doc".into()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn emit<B: Backend>(b: B, lang: &str) -> String {
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{lang}\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n"
    ))
    .unwrap();
    let files = b
        .generate_bindings(&api(), &config.resolve().unwrap().remove(0))
        .unwrap();
    files
        .iter()
        .map(|f| format!("//// {}\n{}", f.path.display(), f.content))
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalized(src: &str) -> String {
    src.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_has(lang: &str, src: &str, needles: &[&str]) {
    let flat = normalized(src);
    for needle in needles {
        assert!(flat.contains(needle), "{lang}: missing `{needle}` in generated output");
    }
}

/// `bytes::Bytes` fields (bare and optional) and `Arc<T>` / `Vec<Arc<T>>` fields convert in both
/// directions: `Bytes` through `Vec<u8>`, `Arc` by dereferencing out and `Arc::new` back in.
#[test]
fn bytes_and_arc_fields_convert_in_every_rust_backend() {
    let arc_from_binding = [
        "one: std::sync::Arc::new(val.one.into())",
        "tables: val.tables.into_iter().map(|v| std::sync::Arc::new(v.into())).collect()",
    ];
    let arc_to_binding = [
        "one: (*val.one).clone().into()",
        "tables: val.tables.into_iter().map(|v| (*v).clone().into()).collect()",
    ];
    let from_binding_bytes_owned = [
        "data: Vec::<u8>::from(val.data).into()",
        "maybe: val.maybe.map(|v| Vec::<u8>::from(v).into())",
    ];
    let from_binding_bytes_copied = [
        "data: val.data.to_vec().into()",
        "maybe: val.maybe.map(|v| v.to_vec().into())",
    ];
    let to_binding_bytes = [
        "data: val.data.to_vec().into()",
        "maybe: val.maybe.map(|v| v.to_vec().into())",
    ];

    let owned = [
        ("pyo3", emit(Pyo3Backend, "python")),
        ("napi", emit(NapiBackend, "node")),
        ("wasm", emit(WasmBackend, "wasm")),
    ];
    for (lang, src) in &owned {
        assert_has(lang, src, &arc_from_binding);
        assert_has(lang, src, &from_binding_bytes_owned);
    }
    let copied = [
        ("magnus", emit(MagnusBackend, "ruby")),
        ("rustler", emit(RustlerBackend, "elixir")),
        ("php", emit(PhpBackend, "php")),
        ("extendr", emit(ExtendrBackend, "r")),
    ];
    for (lang, src) in &copied {
        assert_has(lang, src, &arc_from_binding);
        assert_has(lang, src, &from_binding_bytes_copied);
    }
    for (lang, src) in owned.iter().chain(copied.iter()) {
        assert_has(lang, src, &arc_to_binding);
        if *lang != "pyo3" {
            assert_has(lang, src, &to_binding_bytes);
        }
    }
    assert_has(
        "pyo3",
        &owned[0].1,
        &[
            "data: Vec::<u8>::from(val.data).into()",
            "maybe: val.maybe.map(|v| Vec::<u8>::from(v).into())",
        ],
    );
}

/// FFI exposes `Bytes` as a borrowed pointer and length, and `Vec<Arc<T>>` elements as owned
/// handles unwrapped from the `Arc`.
#[test]
fn ffi_exposes_bytes_and_arc_vec_fields() {
    let src = emit(FfiBackend, "ffi");
    assert_has(
        "ffi",
        &src,
        &[
            "data.as_ptr() as *mut u8",
            "Some(val) => {",
            "insert_handle((*obj.one).clone())",
            "obj.tables.get(index).cloned()",
            "insert_handle::<fixture::Table>(std::sync::Arc::unwrap_or_clone(value))",
        ],
    );
}

/// Swift and Dart mirrors read `Bytes` as `Vec<u8>` and dereference each `Arc` element.
#[test]
fn swift_and_dart_mirror_bytes_and_arc_fields() {
    let swift = emit(SwiftBackend, "swift");
    assert_has(
        "swift",
        &swift,
        &[
            "self.0.maybe.as_ref().map(|b| b.to_vec())",
            "self.0.tables.iter().map(|elem| Table((**elem).clone())).collect()",
        ],
    );
    let dart = emit(DartBackend, "dart");
    assert_has(
        "dart",
        &dart,
        &[
            "data: v.data.into()",
            "maybe: v.maybe.map(|b| b.into())",
            "one: Table::from((*v.one).clone())",
            "tables: v.tables.into_iter().map(|a| Table::from((*a).clone())).collect::<Vec<_>>()",
        ],
    );
}

/// The Dart mirror owns plain `String`/`Vec`, so an `Arc` around either is cloned out of first.
#[test]
fn dart_clones_string_and_vec_payloads_out_of_an_arc() {
    let field = |name: &str, ty: TypeRef, optional: bool| FieldDef {
        name: name.into(),
        ty,
        optional,
        core_wrapper: CoreWrapper::Arc,
        ..Default::default()
    };
    let mut surface = api();
    surface.types[1].fields = vec![
        field("title", TypeRef::String, false),
        field("subtitle", TypeRef::String, true),
        field("names", TypeRef::Vec(Box::new(TypeRef::String)), false),
        FieldDef {
            name: "tags".into(),
            ty: TypeRef::Vec(Box::new(TypeRef::String)),
            vec_inner_core_wrapper: CoreWrapper::Arc,
            ..Default::default()
        },
    ];
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    let dart: String = DartBackend
        .generate_bindings(&surface, &config.resolve().unwrap().remove(0))
        .unwrap()
        .into_iter()
        .map(|file| file.content)
        .collect();

    assert_has(
        "dart",
        &dart,
        &[
            "title: (*v.title).clone().into()",
            "subtitle: v.subtitle.as_deref().cloned().map(|s| s.into())",
            "names: (*v.names).clone().into_iter().map(|s| s.into()).collect::<Vec<_>>()",
            "tags: v.tags.into_iter().map(|s| (*s).clone()).collect::<Vec<_>>()",
        ],
    );
}
