//! Emitter-shape and plan-selection tests for the C# native decoder.

use std::collections::HashSet;

use super::CsharpBackend;
use super::native_decode::*;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{ApiSurface, EnumDef, FieldDef, MethodDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

fn record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        fields,
        is_clone: true,
        has_serde: true,
        ..TypeDef::default()
    }
}

fn extraction_api() -> ApiSurface {
    let mut maybe_pages = field("pages", TypeRef::Vec(Box::new(TypeRef::Bytes)));
    maybe_pages.optional = true;
    ApiSurface {
        crate_name: "demo".to_string(),
        types: vec![
            record(
                "ExtractionResult",
                vec![
                    field("content", TypeRef::Bytes),
                    field("mime_type", TypeRef::String),
                    field("document", TypeRef::Named("ExtractedDocument".to_string())),
                    maybe_pages,
                    field("metadata", TypeRef::Named("Metadata".to_string())),
                ],
            ),
            record(
                "ExtractedDocument",
                vec![
                    field("content", TypeRef::Bytes),
                    field(
                        "images",
                        TypeRef::Vec(Box::new(TypeRef::Named("ExtractedImage".to_string()))),
                    ),
                ],
            ),
            record("ExtractedImage", vec![field("data", TypeRef::Bytes)]),
            record("Metadata", vec![field("title", TypeRef::String)]),
        ],
        enums: vec![EnumDef {
            name: "Kind".to_string(),
            has_serde: true,
            ..EnumDef::default()
        }],
        ..ApiSurface::default()
    }
}

#[test]
fn plan_selects_the_transitive_bytes_types_only() {
    let api = extraction_api();
    let plan = plan(&api);
    assert!(plan.types.contains("ExtractionResult"), "{:?}", plan.types);
    assert!(plan.types.contains("ExtractedDocument"), "{:?}", plan.types);
    assert!(plan.types.contains("ExtractedImage"), "{:?}", plan.types);
    assert!(!plan.types.contains("Metadata"), "no bytes anywhere: {:?}", plan.types);
}

#[test]
fn bytes_field_is_copied_through_the_out_param_accessor() {
    let api = extraction_api();
    let plan = plan(&api);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(code.contains("ExtractionResultFromHandle(ulong handle)"), "{code}");
    assert!(
        code.contains("NativeMethods.ExtractionResultFieldContent(handle, out UIntPtr len0)"),
        "{code}"
    );
    assert!(code.contains("field0 = CopyBytes(ptr0, len0);"), "{code}");
    assert!(
        code.contains("global::System.Runtime.InteropServices.Marshal.Copy(ptr, buffer, 0, (int)len)"),
        "{code}"
    );
}

#[test]
fn vec_bytes_uses_len_and_get_accessors() {
    let api = extraction_api();
    let plan = plan(&api);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(
        code.contains("NativeMethods.ExtractionResultFieldPagesLen(handle)"),
        "{code}"
    );
    assert!(
        code.contains("NativeMethods.ExtractionResultFieldPagesGet(handle, (UIntPtr)i3, out UIntPtr len3)"),
        "{code}"
    );
    assert!(
        code.contains("field3 = decoded;") || code.contains("field3 = decoded"),
        "the optional Vec<Bytes> must be assigned from the decoded list:\n{code}"
    );
}

#[test]
fn nested_planned_type_recurses_into_its_decoder_and_frees_the_handle() {
    let api = extraction_api();
    let plan = plan(&api);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(
        code.contains("field2 = ExtractedDocumentFromHandle(elemHandle2);"),
        "{code}"
    );
    assert!(
        code.contains("NativeMethods.ExtractedDocumentFree(elemHandle2);"),
        "{code}"
    );
    assert!(
        code.contains("decoded1.Add(ExtractedImageFromHandle(elemHandle1));"),
        "Vec<Named> elements must go through the planner:\n{code}"
    );
}

#[test]
fn non_planned_named_field_falls_back_to_the_per_field_json_accessor() {
    let api = extraction_api();
    let plan = plan(&api);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(code.contains("NativeMethods.MetadataToJson(elemHandle4)"), "{code}");
    assert!(
        code.contains("JsonSerializer.Deserialize<Metadata>(json4, JsonOptions)"),
        "{code}"
    );
}

#[test]
fn no_whole_result_to_json_call_for_a_planned_type() {
    let api = extraction_api();
    let plan = plan(&api);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(!code.contains("NativeMethods.ExtractionResultToJson("), "{code}");
    assert!(!code.contains("NativeMethods.ExtractedDocumentToJson("), "{code}");
    assert!(!code.contains("NativeMethods.ExtractedImageToJson("), "{code}");
}

#[test]
fn copy_vec_element_keeps_the_whole_vec_json_fallback() {
    // The FFI backend excludes `is_copy` elements from its `_len`/`_get` companions, so a
    // Vec<CopyItem> field must stay on the whole-collection JSON accessor even though CopyItem
    // carries bytes and gets a decoder of its own.
    let mut item = record("CopyItem", vec![field("data", TypeRef::Bytes)]);
    item.is_copy = true;
    let api = ApiSurface {
        crate_name: "demo".to_string(),
        types: vec![
            record(
                "Holder",
                vec![field(
                    "items",
                    TypeRef::Vec(Box::new(TypeRef::Named("CopyItem".to_string()))),
                )],
            ),
            item,
        ],
        ..ApiSurface::default()
    };
    let plan = plan(&api);
    assert!(plan.types.contains("Holder"), "{:?}", plan.types);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(
        code.contains("JsonSerializer.Deserialize<List<CopyItem>>"),
        "the Vec<CopyItem> field must use the JSON fallback:\n{code}"
    );
    assert!(
        !code.contains("HolderFieldItemsGet(handle"),
        "no _get call may be emitted for an is_copy element:\n{code}"
    );
}

#[test]
fn optional_scalars_read_the_presence_companion_before_the_getter() {
    let mut kept = field("keep", TypeRef::Primitive(PrimitiveType::Bool));
    kept.optional = true;
    let api = ApiSurface {
        crate_name: "demo".to_string(),
        types: vec![record("SampleSource", vec![field("data", TypeRef::Bytes), kept])],
        ..ApiSurface::default()
    };
    let plan = plan(&api);
    let code = gen_decoder_file(&api, &plan, "smp", "Sample");
    assert!(
        code.contains("if (NativeMethods.SampleSourceFieldKeepHas(handle) > 0)"),
        "{code}"
    );
}

#[test]
fn native_methods_declare_every_accessor_the_decoder_calls() {
    let api = extraction_api();
    let plan = plan(&api);
    let mut out = String::new();
    let mut emitted = HashSet::new();
    append_native_methods(&mut out, &mut emitted, &api, &plan, "smp");
    assert!(
        out.contains("internal static extern IntPtr ExtractionResultFieldContent(ulong handle, out UIntPtr len);"),
        "{out}"
    );
    assert!(
        out.contains("internal static extern UIntPtr ExtractionResultFieldPagesLen(ulong handle);"),
        "{out}"
    );
    assert!(
        out.contains(
            "internal static extern IntPtr ExtractionResultFieldPagesGet(ulong handle, UIntPtr index, out UIntPtr len);"
        ),
        "{out}"
    );
    assert!(
        out.contains("internal static extern void MetadataFree(ulong ptr);"),
        "the JSON fallback frees its element handle:\n{out}"
    );
    assert!(
        out.contains("internal static extern IntPtr MetadataToJson(ulong ptr);"),
        "the JSON fallback needs the per-type ToJson companion:\n{out}"
    );
}

/// Decoding can throw, so every method returning a decoded record frees the native handle in a
/// `finally`; a plain call after the decode would leak it on the throwing path.
#[test]
fn a_record_returned_by_handle_is_freed_even_when_decoding_throws() {
    let mut api = extraction_api();
    let image = api
        .types
        .iter_mut()
        .find(|typ| typ.name == "ExtractedImage")
        .expect("fixture record");
    let returns_self = |name: &str| MethodDef {
        name: name.to_string(),
        return_type: TypeRef::Named("ExtractedImage".to_string()),
        ..MethodDef::default()
    };
    image.methods = vec![
        MethodDef {
            is_static: true,
            ..returns_self("blank")
        },
        MethodDef {
            receiver: Some(ReceiverKind::Ref),
            error_type: Some("Error".to_string()),
            ..returns_self("normalized")
        },
    ];
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ffi\", \"csharp\"]\n[[crates]]\nname = \"demo\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("fixture config");
    let config = config.resolve().expect("fixture config resolves").remove(0);
    let files = CsharpBackend
        .generate_bindings(&api, &config)
        .expect("C# bindings generate");
    let record_file = files
        .iter()
        .find(|file| file.path.ends_with("ExtractedImage.cs"))
        .expect("record file");

    let guarded_return = |indent: &str| {
        [
            "try",
            "{",
            "    return NativeDecoders.ExtractedImageFromHandle(nativeResult);",
            "}",
            "finally",
            "{",
            "    NativeMethods.ExtractedImageFree(nativeResult);",
            "}",
        ]
        .map(|line| format!("{indent}{line}\n"))
        .concat()
    };
    let code = &record_file.content;
    // Infallible static method, then the instance method nested in its receiver-handle `try`.
    assert_eq!(code.matches(&guarded_return("        ")).count(), 1, "{code}");
    assert_eq!(code.matches(&guarded_return("            ")).count(), 1, "{code}");
    assert_eq!(
        code.matches("ExtractedImageFromHandle(nativeResult)").count(),
        2,
        "{code}"
    );
    assert_eq!(code.matches("ExtractedImageFree(nativeResult)").count(), 2, "{code}");
}
