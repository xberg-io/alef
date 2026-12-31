//! `&mut` DTO parameters through the real backends.

use crate::backends::napi::NapiBackend;
use crate::backends::pyo3::Pyo3Backend;
use crate::core::backend::Backend;
use crate::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn config() -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"node\", \"python\"]\n\n\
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

/// PyO3 has always built this shape, so rejecting it would break consumers.
#[test]
fn pyo3_still_generates_a_method_taking_one_dto_by_mut_reference() {
    Pyo3Backend
        .generate_bindings(&method(record(false)), &config())
        .expect("an existing shape");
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
