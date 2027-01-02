#[cfg(test)]
mod error_variant_tests {
    use super::error_shim_tests::typed_error_api_and_config;
    use super::*;

    /// The host error class of the variant is thrown, built from the fields that can be written.
    #[test]
    fn a_core_error_is_thrown_as_the_variant_class_with_its_fields() {
        let (mut api, config) = typed_error_api_and_config();
        api.errors[0].variants[1].fields[0].ty = TypeRef::Duration;
        let content = emit_lib_rs(&api, &config);
        assert!(content.contains("\"fromNative\""), "{content}");
        assert!(
            content.contains("sample::SampleError::Timeout { after: f0, .. } =>"),
            "{content}"
        );
        assert!(
            content.contains("u64::try_from(d.as_millis()).unwrap_or(u64::MAX)"),
            "a duration crosses as whole milliseconds: {content}"
        );
    }
}
