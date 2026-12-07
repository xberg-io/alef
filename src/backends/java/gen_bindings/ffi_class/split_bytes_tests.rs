use crate::core::config::{JavaBuilderMode, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};
use std::collections::{HashMap, HashSet};

use super::gen_main_class;

fn field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        optional,
        ..Default::default()
    }
}

fn split_input() -> TypeDef {
    let mut typ = TypeDef {
        name: "Input".into(),
        rust_path: "demo::Input".into(),
        has_serde: true,
        fields: vec![
            field("bytes", TypeRef::Bytes, true),
            field("uri", TypeRef::String, true),
            field("mime_type", TypeRef::String, true),
        ],
        ..Default::default()
    };
    typ.methods.push(MethodDef {
        name: "from_json_with_bytes".into(),
        is_static: true,
        return_type: TypeRef::Named("Input".into()),
        error_type: Some("Error".into()),
        params: vec![
            ParamDef {
                name: "bytes".into(),
                ty: TypeRef::Bytes,
                ..Default::default()
            },
            ParamDef {
                name: "metadata_json".into(),
                ty: TypeRef::String,
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    typ
}

fn api_with(typ: TypeDef) -> ApiSurface {
    ApiSurface {
        types: vec![typ],
        functions: vec![FunctionDef {
            name: "extract".into(),
            rust_path: "demo::extract".into(),
            return_type: TypeRef::String,
            error_type: Some("Error".into()),
            params: vec![ParamDef {
                name: "input".into(),
                ty: TypeRef::Named("Input".into()),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn main_class(api: &ApiSurface) -> String {
    gen_main_class(
        api,
        &ResolvedCrateConfig::default(),
        "dev.demo",
        "DemoRs",
        "demo",
        &HashSet::new(),
        &HashSet::new(),
        false,
        &HashMap::new(),
    )
}

#[test]
fn split_bytes_param_goes_through_the_byte_aware_entry_point() {
    let out = main_class(&api_with(split_input()));

    assert!(
        out.contains(
            "NativeLib.DEMO_INPUT_FROM_JSON_WITH_BYTES.invoke(cinputBytesSeg, (long) cinputBytes.length, cinputMetaSeg)"
        ),
        "got:\n{out}"
    );
    assert!(out.contains("input.withoutBytes()"), "got:\n{out}");
    assert!(
        out.contains("cinputBytes != null && input.uri() == null"),
        "a record carrying a uri must keep the JSON path; got:\n{out}"
    );
    assert!(
        out.contains("NativeLib.DEMO_INPUT_FROM_JSON.invoke(cinputJsonSeg)"),
        "uri inputs keep the JSON path; got:\n{out}"
    );
}

#[test]
fn record_without_the_split_method_keeps_json_marshalling() {
    let mut typ = split_input();
    typ.methods.clear();
    let out = main_class(&api_with(typ));

    assert!(!out.contains("FROM_JSON_WITH_BYTES"), "got:\n{out}");
    assert!(!out.contains("withoutBytes"), "got:\n{out}");
    assert!(
        out.contains("NativeLib.DEMO_INPUT_FROM_JSON.invoke(cinputJsonSeg)"),
        "got:\n{out}"
    );
}

#[test]
fn split_bytes_record_declares_without_bytes_and_native_lib_the_handle() {
    let typ = split_input();
    let record = crate::backends::java::gen_bindings::types::gen_record_type(
        "dev.demo",
        &typ,
        &AHashSet::default(),
        &AHashSet::default(),
        "SNAKE_CASE",
        &[],
        "DemoRs",
        JavaBuilderMode::Always,
        &AHashMap::default(),
        &AHashSet::default(),
        &HashSet::default(),
    )
    .expect("valid record");
    assert!(
        record.contains("Input withoutBytes() {\n        return new Input(null, uri, mimeType);"),
        "got:\n{record}"
    );

    let native = crate::backends::java::gen_bindings::native_lib::gen_native_lib(
        &api_with(typ),
        &ResolvedCrateConfig::default(),
        "dev.demo",
        "demo",
        false,
    );
    assert!(
        native.contains("FROM_JSON_WITH_BYTES = LINKER.downcallHandle(")
            && native.contains("demo_input_from_json_with_bytes")
            && native.contains("FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG, ValueLayout.ADDRESS)"),
        "got:\n{native}"
    );
}

fn api_with_batch(typ: TypeDef) -> ApiSurface {
    ApiSurface {
        types: vec![typ],
        functions: vec![FunctionDef {
            name: "extract_batch".into(),
            rust_path: "demo::extract_batch".into(),
            return_type: TypeRef::Named("Input".into()),
            error_type: Some("Error".into()),
            is_async: true,
            params: vec![ParamDef {
                name: "inputs".into(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("Input".into()))),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// #1039 batch half: a `Vec<T>` whose element opts into split-byte transport goes through the
/// byte-aware `_OWNED` batch entry point with one handle per element, not one JSON payload that
/// re-encodes every element's bytes as decimal numbers.
#[test]
fn split_bytes_batch_param_uses_the_owned_entry_point() {
    let api = api_with_batch(split_input());
    let out = main_class(&api);

    assert!(
        out.contains("MemorySegment cinputsHandles = MemorySegment.NULL;")
            && out.contains("cinputsHandles = arena.allocate(ValueLayout.ADDRESS, cinputsCount)"),
        "batch must build a native array of handles;\nactual:\n{out}"
    );
    assert!(
        out.contains("NativeLib.DEMO_INPUT_FROM_JSON_WITH_BYTES.invoke("),
        "each element must use the byte-aware constructor;\nactual:\n{out}"
    );
    assert!(
        out.contains("NativeLib.DEMO_EXTRACT_BATCH_OWNED.invoke(cinputsHandles, (long) cinputsCount)"),
        "the call must use the batch _OWNED entry point with the handle array;\nactual:\n{out}"
    );
    assert!(
        out.contains("nativeResources.transfer(cinputsBuilt.get(__alef_i))"),
        "consumed handles must be transferred out of the cleanup set;\nactual:\n{out}"
    );
}

/// The `_OWNED` downcall handle must declare the writable handle array plus its length in the
/// parameter position the FFI companion uses (`*mut AlefHandle, usize`).
#[test]
fn split_bytes_batch_native_handle_declares_handle_array_and_length() {
    let api = api_with_batch(split_input());
    let native = crate::backends::java::gen_bindings::native_lib::gen_native_lib(
        &api,
        &ResolvedCrateConfig::default(),
        "dev.demo",
        "demo",
        false,
    );

    assert!(
        native.contains("DEMO_EXTRACT_BATCH_OWNED = LINKER.downcallHandle("),
        "got:\n{native}"
    );
    assert!(native.contains("demo_extract_batch_owned"), "got:\n{native}");
    assert!(
        native.contains("FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG)"),
        "batch _OWNED must take ADDRESS (handle array) then JAVA_LONG (length);\nactual:\n{native}"
    );
}

/// A batch whose element has no split-byte constructor must keep the JSON path.
#[test]
fn batch_without_split_bytes_keeps_json_marshalling() {
    let mut typ = split_input();
    typ.methods.clear();
    let out = main_class(&api_with_batch(typ));

    assert!(
        !out.contains("_OWNED") && !out.contains("cinputsHandles"),
        "a non-split batch must not use the owned path;\nactual:\n{out}"
    );
}
