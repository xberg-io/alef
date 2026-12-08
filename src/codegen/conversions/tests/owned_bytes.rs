use super::*;

#[test]
fn owned_vec_bytes_move_into_core_without_a_copy() {
    let cfg = ConversionConfig {
        bytes_fields_are_owned_vec: true,
        ..Default::default()
    };
    assert_eq!(
        field_conversion_to_core_cfg("bytes", &TypeRef::Bytes, false, &cfg),
        "bytes: val.bytes.into()"
    );
    assert_eq!(
        field_conversion_to_core_cfg("bytes", &TypeRef::Bytes, true, &cfg),
        "bytes: val.bytes.map(Into::into)"
    );
}

#[test]
fn bytes_keep_the_copying_conversion_by_default() {
    let cfg = ConversionConfig::default();
    assert_eq!(
        field_conversion_to_core_cfg("bytes", &TypeRef::Bytes, true, &cfg),
        "bytes: val.bytes.map(|v| v.to_vec().into())"
    );
}

/// A DTO field typed `Option<bytes>` reaches the conversion as `TypeRef::Optional(Bytes)`, not as
/// a bare `Bytes` with the optional flag. The base conversion used to pass `val.bytes` straight
/// through, which only type-checks while the binding stores `Option<Vec<u8>>`; a borrowed byte
/// wrapper needs the same per-value conversion as the non-optional field. ~keep
#[test]
fn optional_bytes_fields_convert_through_the_byte_type() {
    let owned = ConversionConfig {
        bytes_fields_are_owned_vec: true,
        ..Default::default()
    };
    let ty = TypeRef::Optional(Box::new(TypeRef::Bytes));
    assert_eq!(
        field_conversion_to_core_cfg("bytes", &ty, false, &owned),
        "bytes: val.bytes.map(Into::into)",
        "an owned binding payload moves instead of copying"
    );
    assert_eq!(
        field_conversion_to_core_cfg("bytes", &ty, false, &ConversionConfig::default()),
        "bytes: val.bytes.map(|v| v.to_vec().into())"
    );
}

/// `Vec<bytes>` is the same shape one container deeper: each element crosses the boundary, so each
/// element needs the byte conversion rather than a plain `collect()`. ~keep
#[test]
fn vec_of_bytes_fields_convert_each_element() {
    let owned = ConversionConfig {
        bytes_fields_are_owned_vec: true,
        ..Default::default()
    };
    let ty = TypeRef::Vec(Box::new(TypeRef::Bytes));
    assert_eq!(
        field_conversion_to_core_cfg("blobs", &ty, false, &owned),
        "blobs: val.blobs.into_iter().map(Into::into).collect()"
    );
    assert_eq!(
        field_conversion_to_core_cfg("blobs", &ty, false, &ConversionConfig::default()),
        "blobs: val.blobs.into_iter().map(|v| v.to_vec().into()).collect()"
    );
    let optional = TypeRef::Optional(Box::new(ty));
    assert_eq!(
        field_conversion_to_core_cfg("blobs", &optional, false, &owned),
        "blobs: val.blobs.map(|v| v.into_iter().map(Into::into).collect())"
    );
}

/// A map of byte blobs (Tesseract `traineddata` per language, attachments per name) is the shape
/// that carries the bulk payload, and the binding already owns each `Vec<u8>`, so each value must
/// move into its core `Bytes` instead of being copied again. ~keep
#[test]
fn owned_vec_bytes_move_out_of_a_map_without_copying_each_value() {
    let cfg = ConversionConfig {
        bytes_fields_are_owned_vec: true,
        ..Default::default()
    };
    let ty = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes));
    assert_eq!(
        field_conversion_to_core_cfg("blobs", &ty, false, &cfg),
        "blobs: val.blobs.into_iter().map(|(k, v)| (k, v.into())).collect()"
    );
    assert_eq!(
        field_conversion_to_core_cfg("blobs", &ty, true, &cfg),
        "blobs: val.blobs.map(|m| m.into_iter().map(|(k, v)| (k, v.into())).collect())"
    );
    assert_eq!(
        field_conversion_to_core_cfg("blobs", &ty, false, &ConversionConfig::default()),
        "blobs: val.blobs.into_iter().map(|(k, v)| (k, v.to_vec().into())).collect()",
        "backends whose binding stores `Buffer`/`Uint8Array` keep their converting form"
    );
}

/// A `bytes::Bytes` core field needs the `Vec<u8>` step even when the binding value is owned:
/// `Vec::<u8>::from` moves `JsBytes`/`Vec<u8>`, then `Bytes::from(Vec)` is free. ~keep
#[test]
fn owned_vec_bytes_still_reach_a_bytes_core_field_without_copying() {
    use crate::codegen::conversions::apply_core_wrapper_to_core;
    use crate::core::ir::CoreWrapper;

    let cfg = ConversionConfig {
        bytes_fields_are_owned_vec: true,
        ..Default::default()
    };
    let moved = field_conversion_to_core_cfg("data", &TypeRef::Bytes, false, &cfg);
    assert_eq!(
        apply_core_wrapper_to_core(&moved, "data", &CoreWrapper::Bytes, &CoreWrapper::None, false),
        "data: Vec::<u8>::from(val.data).into()"
    );
    let moved_optional = field_conversion_to_core_cfg("data", &TypeRef::Bytes, true, &cfg);
    assert_eq!(
        apply_core_wrapper_to_core(&moved_optional, "data", &CoreWrapper::Bytes, &CoreWrapper::None, true),
        "data: val.data.map(|v| Vec::<u8>::from(v).into())"
    );

    let copied = field_conversion_to_core_cfg("data", &TypeRef::Bytes, false, &ConversionConfig::default());
    assert_eq!(
        apply_core_wrapper_to_core(&copied, "data", &CoreWrapper::Bytes, &CoreWrapper::None, false),
        "data: val.data.to_vec().into()",
        "the default converting path is unchanged"
    );
}
