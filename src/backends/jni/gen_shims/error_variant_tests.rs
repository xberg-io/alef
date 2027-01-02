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

    /// The `lib.rs` for an error with one struct variant `Timeout` holding `field`.
    fn lib_with_field(field: crate::core::ir::FieldDef) -> String {
        let (mut api, config) = typed_error_api_and_config();
        api.errors[0].variants[1].fields = vec![field];
        emit_lib_rs(&api, &config)
    }

    fn field(name: &str, ty: TypeRef) -> crate::core::ir::FieldDef {
        crate::core::ir::FieldDef {
            name: name.to_string(),
            ty,
            ..Default::default()
        }
    }

    /// A method the exception constructor has no parameter for crosses beside the fields, also
    /// for a variant without any.
    #[test]
    fn a_method_outside_the_exception_header_crosses_with_every_variant() {
        let (mut api, config) = typed_error_api_and_config();
        api.errors[0].methods.push(crate::core::ir::MethodDef {
            name: "retry_budget".to_string(),
            return_type: TypeRef::Primitive(PrimitiveType::U32),
            ..Default::default()
        });
        let content = emit_lib_rs(&api, &config);
        assert!(
            content
                .contains("fields.insert(\"@retry_budget\".to_string(), serde_json::Value::from(e.retry_budget()));"),
            "{content}"
        );
    }

    #[test]
    fn an_optional_arc_field_is_read_through_the_option() {
        let content = lib_with_field(crate::core::ir::FieldDef {
            optional: true,
            core_wrapper: crate::core::ir::CoreWrapper::Arc,
            ..field("detail", TypeRef::String)
        });
        assert!(content.contains("serde_json::to_value(f0.as_deref())"), "{content}");
    }

    #[test]
    fn an_unsigned_wide_field_saturates_to_what_a_long_holds() {
        let content = lib_with_field(field("limit", TypeRef::Primitive(PrimitiveType::U64)));
        assert!(content.contains("jni_long_value(&f0)"), "{content}");
    }

    /// `#[error(transparent)]` forwards `source()` to the wrapped error, which often has none.
    #[test]
    fn a_transparent_source_field_carries_the_error_text() {
        let (mut api, config) = typed_error_api_and_config();
        let variant = &mut api.errors[0].variants[1];
        variant.is_transparent = true;
        variant.message_template = None;
        variant.fields = vec![crate::core::ir::FieldDef {
            sanitized: true,
            ..field("source", TypeRef::String)
        }];
        let content = emit_lib_rs(&api, &config);
        assert!(
            content.contains("fields.insert(\"source\".to_string(), serde_json::Value::from(e.to_string()));"),
            "{content}"
        );
    }

    #[test]
    fn unsigned_wide_values_inside_containers_saturate_too() {
        let wide = || Box::new(TypeRef::Primitive(PrimitiveType::U64));
        let listed = lib_with_field(field("ids", TypeRef::Vec(wide())));
        assert!(listed.contains("jni_long_value(&f0)"), "{listed}");
        assert!(listed.contains("fn jni_long_value<"), "{listed}");
        let keyed = lib_with_field(field("seen", TypeRef::Map(wide(), Box::new(TypeRef::String))));
        assert!(keyed.contains("jni_long_value(&f0)"), "{keyed}");
        let narrow = lib_with_field(field("name", TypeRef::String));
        assert!(!narrow.contains("jni_long_value"), "{narrow}");
    }

    /// The generated helper, compiled here as the JNI crate compiles it.
    mod long_value {
        include!("../templates/long_value.rs");

        #[derive(serde::Serialize, PartialEq, Eq, PartialOrd, Ord)]
        struct Id(u64);

        #[derive(serde::Serialize)]
        struct Report {
            by_id: std::collections::BTreeMap<Id, u64>,
            labels: std::collections::BTreeMap<String, String>,
            ratio: f64,
        }

        #[test]
        fn large_keys_of_a_named_struct_stay_apart_and_text_keys_stay_as_written() {
            let digits = u64::MAX.to_string();
            let report = Report {
                by_id: [(Id(u64::MAX), u64::MAX), (Id(u64::MAX - 1), 7)].into_iter().collect(),
                labels: [(digits.clone(), digits.clone())].into_iter().collect(),
                ratio: 0.5,
            };
            let value = jni_long_value(&report).expect("serializable");
            assert_eq!(
                value,
                serde_json::json!({
                    "by_id": {"-1": i64::MAX, "-2": 7},
                    "labels": {digits.clone(): digits},
                    "ratio": 0.5,
                })
            );
        }

        #[test]
        fn a_value_that_fits_is_written_as_it_is() {
            let value = jni_long_value(&[1_u64, i64::MAX as u64]).expect("serializable");
            assert_eq!(value, serde_json::json!([1, i64::MAX]));
        }
    }

    #[test]
    fn a_shared_optional_field_is_read_through_the_pointer() {
        let content = lib_with_field(crate::core::ir::FieldDef {
            core_wrapper: crate::core::ir::CoreWrapper::Arc,
            ..field(
                "limit",
                TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
            )
        });
        assert!(content.contains("jni_long_value(&**f0)"), "{content}");
    }

    #[test]
    fn a_list_of_shared_values_is_written_element_by_element() {
        let list = |optional| {
            lib_with_field(crate::core::ir::FieldDef {
                optional,
                vec_inner_core_wrapper: crate::core::ir::CoreWrapper::Arc,
                ..field("tags", TypeRef::Vec(Box::new(TypeRef::String)))
            })
        };
        let plain = list(false);
        assert!(
            plain.contains("serde_json::to_value(f0.iter().map(|v| &**v).collect::<Vec<_>>())"),
            "{plain}"
        );
        let optional = list(true);
        assert!(
            optional.contains("f0.as_ref().map(|l| l.iter().map(|v| &**v).collect::<Vec<_>>())"),
            "{optional}"
        );
    }

    /// A source under an enum-wide `#[error("..")]` has no template of its own, yet its text is
    /// not the error's.
    #[test]
    fn an_opaque_source_under_an_enum_wide_message_keeps_the_source_text() {
        let (mut api, config) = typed_error_api_and_config();
        let variant = &mut api.errors[0].variants[1];
        variant.has_source = true;
        variant.message_template = None;
        variant.fields = vec![crate::core::ir::FieldDef {
            sanitized: true,
            ..field("source", TypeRef::String)
        }];
        let content = emit_lib_rs(&api, &config);
        assert!(
            content.contains("std::error::Error::source(e).map(|s| s.to_string()).unwrap_or_else(|| e.to_string())"),
            "{content}"
        );
    }
}
