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
