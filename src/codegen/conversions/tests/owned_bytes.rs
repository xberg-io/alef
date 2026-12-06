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
