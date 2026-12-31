//! `&mut` DTO parameters through the real backends.

use crate::backends::csharp::CsharpBackend;
use crate::backends::dart::DartBackend;
use crate::backends::extendr::ExtendrBackend;
use crate::backends::ffi::FfiBackend;
use crate::backends::go::GoBackend;
use crate::backends::java::JavaBackend;
use crate::backends::jni::JniBackend;
use crate::backends::kotlin::KotlinBackend;
use crate::backends::kotlin_android::KotlinAndroidBackend;
use crate::backends::magnus::MagnusBackend;
use crate::backends::napi::NapiBackend;
use crate::backends::php::PhpBackend;
use crate::backends::pyo3::Pyo3Backend;
use crate::backends::rustler::RustlerBackend;
use crate::backends::swift::SwiftBackend;
use crate::backends::wasm::WasmBackend;
use crate::backends::zig::ZigBackend;
use crate::core::backend::Backend;
use crate::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use crate::core::ir::{
    ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef,
};

fn config() -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"node\", \"python\", \"ruby\", \"wasm\", \"elixir\", \"r\", \"csharp\", \"zig\", \"jni\", \"kotlin_android\", \"kotlin\", \"php\", \"dart\", \"go\", \"java\", \"swift\", \"ffi\"]\n\n\
         [[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("configuration");
    raw.resolve().expect("resolved configuration").remove(0)
}

fn record(list: bool) -> ParamDef {
    let named = TypeRef::Named("Record".to_string());
    ParamDef {
        name: "record".to_string(),
        ty: if list { TypeRef::Vec(Box::new(named)) } else { named },
        is_ref: true,
        is_mut: true,
        ..Default::default()
    }
}

fn api(functions: Vec<FunctionDef>, methods: Vec<MethodDef>) -> ApiSurface {
    let dto = TypeDef {
        name: "Record".to_string(),
        rust_path: "test_lib::Record".to_string(),
        has_serde: true,
        ..Default::default()
    };
    let store = TypeDef {
        name: "Store".to_string(),
        rust_path: "test_lib::Store".to_string(),
        is_opaque: true,
        methods,
        ..Default::default()
    };
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![dto, store],
        functions,
        ..Default::default()
    }
}

fn method(param: ParamDef) -> ApiSurface {
    let touch = MethodDef {
        name: "touch".to_string(),
        params: vec![param],
        return_type: TypeRef::Unit,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    };
    api(Vec::new(), vec![touch])
}

fn list_function() -> ApiSurface {
    let touch_all = FunctionDef {
        name: "touch_all".to_string(),
        rust_path: "test_lib::touch_all".to_string(),
        params: vec![record(true)],
        return_type: TypeRef::Unit,
        ..Default::default()
    };
    api(vec![touch_all], Vec::new())
}

fn assert_rejected(backend: &dyn Backend, api: &ApiSurface, item: &str) {
    let error = backend
        .generate_bindings(api, &config())
        .expect_err("the writes through `&mut` would be lost");
    let message = error.to_string();
    assert!(message.contains(item) && message.contains("`record`"), "{message}");
}

#[test]
fn napi_rejects_a_method_taking_a_dto_by_mut_reference() {
    assert_rejected(&NapiBackend, &method(record(false)), "Store.touch");
}

#[test]
fn method_taking_a_dto_list_by_mut_reference_is_rejected() {
    assert_rejected(&NapiBackend, &method(record(true)), "Store.touch");
    assert_rejected(&Pyo3Backend, &method(record(true)), "Store.touch");
}

#[test]
fn free_function_taking_a_dto_list_by_mut_reference_is_rejected() {
    assert_rejected(&NapiBackend, &list_function(), "touch_all");
    assert_rejected(&Pyo3Backend, &list_function(), "touch_all");
}

#[test]
fn pyo3_rejects_a_method_taking_a_dto_by_mut_reference() {
    assert_rejected(&Pyo3Backend, &method(record(false)), "Store.touch");
}

fn bump_function() -> ApiSurface {
    let mut api = list_function();
    api.functions[0].name = "touch_one".to_string();
    api.functions[0].params = vec![record(false)];
    api
}

#[test]
fn backends_that_hand_nothing_back_reject_every_mut_dto() {
    let backends: [&dyn Backend; 7] = [
        &MagnusBackend,
        &WasmBackend,
        &RustlerBackend,
        &ExtendrBackend,
        &CsharpBackend,
        &ZigBackend,
        &JniBackend,
    ];
    for backend in backends {
        assert_rejected(backend, &bump_function(), "touch_one");
        assert_rejected(backend, &list_function(), "touch_all");
    }
    assert_rejected(&KotlinAndroidBackend, &bump_function(), "touch_one");
}

/// R emits no method that takes a DTO by reference, so there is none to reject.
#[test]
fn backends_reject_the_methods_they_bind() {
    let backends: [&dyn Backend; 13] = [
        &MagnusBackend,
        &WasmBackend,
        &RustlerBackend,
        &PhpBackend,
        &DartBackend,
        &GoBackend,
        &JavaBackend,
        &CsharpBackend,
        &ZigBackend,
        &JniBackend,
        &KotlinAndroidBackend,
        &KotlinBackend,
        &SwiftBackend,
    ];
    for backend in backends {
        assert_rejected(backend, &method(record(false)), "Store.touch");
    }
    assert_generates(&ExtendrBackend, &method(record(false)), &config());
}

#[test]
fn backends_that_write_free_functions_back_still_reject_a_dto_list() {
    let backends: [&dyn Backend; 7] = [
        &PhpBackend,
        &DartBackend,
        &GoBackend,
        &JavaBackend,
        &KotlinBackend,
        &SwiftBackend,
        &FfiBackend,
    ];
    for backend in backends {
        assert_rejected(backend, &list_function(), "touch_all");
    }
}

/// A C caller holds the handle the core mutates, so it sees the writes.
#[test]
fn c_abi_keeps_a_single_dto_by_mut_reference() {
    assert_generates(&FfiBackend, &method(record(false)), &config());
    assert_generates(&FfiBackend, &bump_function(), &config());
}

fn assert_generates(backend: &dyn Backend, api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let files = backend.generate_bindings(api, config).expect("this shape built before");
    files.into_iter().map(|file| file.content).collect()
}

/// NAPI emits no wrapper for a method taking an opaque value, so there is nothing to reject.
#[test]
fn napi_ignores_a_method_it_does_not_bind() {
    let mut api = method(record(false));
    api.types[1].methods[0].params.push(ParamDef {
        name: "other".to_string(),
        ty: TypeRef::Named("Store".to_string()),
        ..Default::default()
    });
    assert_generates(&NapiBackend, &api, &config());
}

#[test]
fn napi_ignores_a_sanitized_function_it_does_not_bind() {
    let mut api = list_function();
    api.functions[0].sanitized = true;
    assert_generates(&NapiBackend, &api, &config());
}

#[test]
fn pyo3_keeps_an_async_method_that_raises_not_implemented() {
    let mut api = method(record(true));
    let touch = &mut api.types[1].methods[0];
    touch.is_async = true;
    touch.trait_source = Some("test_lib::Touch".to_string());
    let generated = assert_generates(&Pyo3Backend, &api, &config());
    assert!(generated.contains("Not implemented: Store.touch"), "{generated}");
}

#[test]
fn pyo3_keeps_an_async_function_that_raises_not_implemented() {
    let mut api = list_function();
    api.functions[0].is_async = true;
    api.functions[0].sanitized = true;
    let generated = assert_generates(&Pyo3Backend, &api, &config());
    assert!(generated.contains("not implemented: touch_all"), "{generated}");
}

/// Functions do not consult adapters for this shape, so the message must not offer one.
#[test]
fn function_diagnostic_offers_exclusion_and_no_adapter() {
    let backends: [&dyn Backend; 2] = [&NapiBackend, &Pyo3Backend];
    for backend in backends {
        let error = backend
            .generate_bindings(&list_function(), &config())
            .expect_err("rejected");
        let message = error.to_string();
        assert!(
            message.contains("exclude_functions") && !message.contains("adapter"),
            "{message}"
        );
    }
}

fn every_backend() -> [(&'static str, &'static dyn Backend); 17] {
    [
        ("python", &Pyo3Backend),
        ("node", &NapiBackend),
        ("ruby", &MagnusBackend),
        ("wasm", &WasmBackend),
        ("elixir", &RustlerBackend),
        ("r", &ExtendrBackend),
        ("php", &PhpBackend),
        ("dart", &DartBackend),
        ("go", &GoBackend),
        ("java", &JavaBackend),
        ("csharp", &CsharpBackend),
        ("zig", &ZigBackend),
        ("jni", &JniBackend),
        ("kotlin", &KotlinBackend),
        ("kotlin_android", &KotlinAndroidBackend),
        ("swift", &SwiftBackend),
        ("ffi", &FfiBackend),
    ]
}

/// Shapes whose host value is copied into the core's, so no write can come back.
fn copied_shapes() -> Vec<ParamDef> {
    let list = TypeRef::Vec(Box::new(TypeRef::String));
    let map = |value: TypeRef| TypeRef::Map(Box::new(TypeRef::String), Box::new(value));
    let shape = |ty: TypeRef| ParamDef { ty, ..record(false) };
    vec![
        shape(list),
        shape(map(TypeRef::String)),
        shape(map(TypeRef::Named("Record".to_string()))),
        shape(TypeRef::String),
        shape(TypeRef::Json),
        ParamDef {
            optional: true,
            ..shape(map(TypeRef::String))
        },
    ]
}

fn function(params: Vec<ParamDef>) -> ApiSurface {
    let mut api = bump_function();
    api.functions[0].params = params;
    api
}

#[test]
fn every_backend_rejects_a_list_map_or_string_by_mut_reference() {
    let mut accepted = Vec::new();
    for (language, backend) in every_backend() {
        for param in copied_shapes() {
            let shape = format!("{:?} optional={}", param.ty, param.optional);
            if backend
                .generate_bindings(&function(vec![param.clone()]), &config())
                .is_ok()
            {
                accepted.push(format!("{language} function {shape}"));
            }
            // R emits no method that borrows.
            if language != "r" && backend.generate_bindings(&method(param), &config()).is_ok() {
                accepted.push(format!("{language} method {shape}"));
            }
        }
    }
    assert!(accepted.is_empty(), "writes silently lost:\n{}", accepted.join("\n"));
}

/// A handle declared in `[crates.opaque_types]` or by a trait bridge is not in the API's types.
#[test]
fn a_configured_handle_by_mut_reference_is_not_a_dto() {
    let mut config = config();
    config
        .opaque_types
        .insert("Handle".to_string(), "test_lib::Handle".to_string());
    let handle = ParamDef {
        name: "handle".to_string(),
        ty: TypeRef::Named("Handle".to_string()),
        ..record(false)
    };
    let mut refused = Vec::new();
    // Python and Node refuse a `&mut` handle for their own reason: they share handles immutably.
    for (language, backend) in every_backend().into_iter().skip(2) {
        if let Err(error) = backend.generate_bindings(&function(vec![handle.clone()]), &config) {
            refused.push(format!("{language} alone: {error}"));
        }
        // Swift writes the DTO back, so the handle beside it must not count as a second one. PHP,
        // Dart, Go, Java and Kotlin have their own, older check that reads only the API's types. ~keep
        if language == "swift"
            && let Err(error) = backend.generate_bindings(&function(vec![record(false), handle.clone()]), &config)
        {
            refused.push(format!("{language} beside a DTO: {error}"));
        }
    }
    assert!(refused.is_empty(), "over-rejected:\n{}", refused.join("\n"));
}

/// A list by `&mut`, beside `other`.
fn list_beside(other: TypeRef) -> Vec<ParamDef> {
    let list = ParamDef {
        ty: TypeRef::Vec(Box::new(TypeRef::String)),
        ..record(false)
    };
    let other = ParamDef {
        name: "other".to_string(),
        ty: other,
        ..Default::default()
    };
    vec![list, other]
}

/// A type with a lifetime cannot cross the C boundary, so nothing taking one is wrapped.
fn with_borrowed_view(mut api: ApiSurface) -> ApiSurface {
    api.types.push(TypeDef {
        name: "View".to_string(),
        rust_path: "test_lib::View".to_string(),
        is_opaque: true,
        has_lifetime_params: true,
        ..Default::default()
    });
    api
}

#[test]
fn ffi_ignores_what_it_emits_no_wrapper_for() {
    let borrowed = TypeRef::Named("View".to_string());

    let mut boundary_method = with_borrowed_view(method(record(false)));
    boundary_method.types[1].methods[0].params = list_beside(borrowed.clone());
    assert_generates(&FfiBackend, &boundary_method, &config());

    let boundary_function = with_borrowed_view(function(list_beside(borrowed)));
    assert_generates(&FfiBackend, &boundary_function, &config());

    let mut unnamed = method(record(false));
    unnamed.types[1].methods[0].params = list_beside(TypeRef::Named("Unknown".to_string()));
    assert_generates(&FfiBackend, &unnamed, &config());

    // A field's getter already holds the method's symbol.
    let mut shadowed = method(copied_shapes().remove(0));
    shadowed.types[1].fields.push(FieldDef {
        name: "touch".to_string(),
        ty: TypeRef::String,
        ..Default::default()
    });
    assert_generates(&FfiBackend, &shadowed, &config());
}

#[test]
fn ffi_rejects_a_static_constructor_it_wraps() {
    let mut api = method(copied_shapes().remove(0));
    let open = &mut api.types[1].methods[0];
    open.name = "open".to_string();
    open.is_static = true;
    open.receiver = None;
    open.return_type = TypeRef::Named("Store".to_string());
    assert_rejected(&FfiBackend, &api, "Store.open");
}

#[test]
fn dart_ignores_what_stub_methods_names() {
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n\n\
         [crates.dart]\nstub_methods = [\"touch\", \"touch_one\"]\n",
    )
    .expect("configuration");
    let config = raw.resolve().expect("resolved configuration").remove(0);

    for param in copied_shapes() {
        assert_generates(&DartBackend, &method(param.clone()), &config);
        assert_generates(&DartBackend, &function(vec![param]), &config);
    }
    let optional = ParamDef {
        optional: true,
        ..record(false)
    };
    assert_generates(&DartBackend, &function(vec![optional]), &config);
}

fn config_with(extra: &str) -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"ffi\", \"csharp\"]\n\n[[crates]]\nname = \"test-lib\"\n\
         sources = [\"src/lib.rs\"]\n\n{extra}"
    ))
    .expect("configuration");
    raw.resolve().expect("resolved configuration").remove(0)
}

#[track_caller]
fn assert_rejected_with(backend: &dyn Backend, api: &ApiSurface, config: &ResolvedCrateConfig, item: &str) {
    let error = backend
        .generate_bindings(api, config)
        .expect_err("the writes through `&mut` would be lost");
    assert!(error.to_string().contains(item), "{error}");
}

/// Only a streaming method has its body replaced by the adapter's in these bindings.
#[test]
fn an_adapter_that_replaces_no_body_does_not_hide_a_dropped_write() {
    let list = copied_shapes().remove(0);
    let on_function = config_with(
        "[[crates.adapters]]\nname = \"touch_one\"\npattern = \"sync_function\"\ncore_path = \"test_lib::touch_one\"\n",
    );
    let on_method = config_with(
        "[[crates.adapters]]\nname = \"touch\"\nowner_type = \"Store\"\npattern = \"async_method\"\n\
         core_path = \"test_lib::Store::touch\"\n",
    );
    for backend in [&FfiBackend as &dyn Backend, &CsharpBackend] {
        assert_rejected_with(backend, &function(vec![list.clone()]), &on_function, "touch_one");
        assert_rejected_with(backend, &method(list.clone()), &on_method, "Store.touch");
    }
}

#[test]
fn ffi_rejects_a_wrapper_that_also_names_an_excluded_type() {
    let config = config_with("[crates.ffi]\nexclude_types = [\"Record\"]\n");
    assert_rejected_with(&FfiBackend, &list_function(), &config, "touch_all");
    let beside = list_beside(TypeRef::Named("Record".to_string()));
    assert_rejected_with(&FfiBackend, &function(beside.clone()), &config, "touch_one");
    let mut api = method(record(false));
    api.types[1].methods[0].params = beside;
    assert_rejected_with(&FfiBackend, &api, &config, "Store.touch");
}

/// A fieldless enum crosses the C ABI as its discriminant, not as a handle.
#[test]
fn ffi_rejects_a_fieldless_enum_by_mut_reference() {
    for optional in [false, true] {
        let mode = ParamDef {
            ty: TypeRef::Named("Mode".to_string()),
            optional,
            ..record(false)
        };
        for (mut api, item) in [
            (function(vec![mode.clone()]), "touch_one"),
            (method(mode.clone()), "Store.touch"),
        ] {
            api.enums.push(EnumDef {
                name: "Mode".to_string(),
                rust_path: "test_lib::Mode".to_string(),
                variants: vec![EnumVariant {
                    name: "Fast".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            });
            assert_rejected_with(&FfiBackend, &api, &config_with(""), item);
        }
    }
}

#[test]
fn ffi_emits_no_static_constructor_the_config_excludes() {
    let mut api = method(copied_shapes().remove(0));
    let open = &mut api.types[1].methods[0];
    open.name = "open".to_string();
    open.is_static = true;
    open.receiver = None;
    open.return_type = TypeRef::Named("Store".to_string());
    let config = config_with("[crates.exclude]\nmethods = [\"Store.open\"]\n");
    let generated = assert_generates(&FfiBackend, &api, &config);
    assert!(!generated.contains("_store_open("), "{generated}");
}
