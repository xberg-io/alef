//! The Java decoder's accessor-handle declarations, tested apart from `native_decode.rs` so
//! the file stays under its size baseline. Split out rather than appended for that reason. ~keep

use super::native_decode::{gen_accessor_handles, plan};
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

/// #1090: the FFI accessor for an `Option<Vec<u8>>` field is
/// `(handle, out_len: *mut usize) -> *mut u8`, the same two-parameter shape a bare `Bytes`
/// field has. Matching only the bare `Bytes` arm left the descriptor one `ADDRESS` short, so
/// `invoke(handle, len)` threw `WrongMethodTypeException` before the call left Java.
#[test]
fn optional_bytes_field_accessor_declares_the_out_len_parameter() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "SampleAttachment".to_string(),
            rust_path: "demo::SampleAttachment".to_string(),
            fields: vec![FieldDef {
                name: "data".to_string(),
                ty: TypeRef::Bytes,
                optional: true,
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };
    let plan = plan(&api);
    let handles = gen_accessor_handles(&api, &plan, "smp");
    let (_, code) = handles
        .iter()
        .find(|(name, _)| name == "SMP_SAMPLE_ATTACHMENT_DATA")
        .expect("bytes accessor handle");
    assert!(
        code.contains("FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS)"),
        "an optional bytes accessor takes the handle plus out_len, so the descriptor must \
         declare both parameters, got:\n{code}"
    );
}

/// The control for the test above: an optional *string* field still takes only the handle,
/// so the widened predicate must not add a phantom parameter to every optional accessor.
#[test]
fn optional_string_field_accessor_declares_only_the_handle() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "SampleAttachment".to_string(),
            rust_path: "demo::SampleAttachment".to_string(),
            fields: vec![
                // The type must carry a bytes field to be field-decoded at all, so the
                // control pairs the optional string with one.
                FieldDef {
                    name: "data".to_string(),
                    ty: TypeRef::Bytes,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "name".to_string(),
                    ty: TypeRef::String,
                    optional: true,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };
    let plan = plan(&api);
    let handles = gen_accessor_handles(&api, &plan, "smp");
    let (_, code) = handles
        .iter()
        .find(|(name, _)| name == "SMP_SAMPLE_ATTACHMENT_NAME")
        .expect("string accessor handle");
    assert!(
        code.contains("FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS)"),
        "an optional string accessor takes only the handle, got:\n{code}"
    );
}
