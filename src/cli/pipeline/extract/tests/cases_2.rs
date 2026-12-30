use super::*;

/// A field listed in `[crates.exclude].fields` as `"TypeName.field_name"` must be marked
/// `binding_excluded` on the matching struct field — the same central IR flag that
/// `#[cfg_attr(alef, alef(skip))]` sets — so it disappears from every binding uniformly
/// without any backend-specific handling. Sibling fields on the same type must be
/// unaffected.
#[test]
fn apply_filters_marks_field_binding_excluded_when_listed_in_exclude_fields() {
    let mut foo = make_typedef("Foo");
    foo.fields = vec![
        crate::core::ir::FieldDef {
            name: "bar".to_string(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::I32),
            ..crate::core::ir::FieldDef::default()
        },
        crate::core::ir::FieldDef {
            name: "baz".to_string(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::I32),
            ..crate::core::ir::FieldDef::default()
        },
    ];
    let surface = surface_with(vec![foo], vec![]);

    let mut config = ResolvedCrateConfig::default();
    config.exclude.fields = vec!["Foo.bar".to_string()];

    let result = apply_filters(surface, &config).expect("filters must resolve every configured entry");

    let typ = result
        .types
        .iter()
        .find(|t| t.name == "Foo")
        .expect("Foo must survive filtering");
    let bar = typ
        .fields
        .iter()
        .find(|f| f.name == "bar")
        .expect("bar field must survive filtering");
    assert!(
        bar.binding_excluded,
        "Foo.bar listed in exclude.fields must be binding_excluded"
    );
    assert!(
        bar.binding_exclusion_reason.is_some(),
        "binding_excluded field must carry a diagnostic reason"
    );

    let baz = typ
        .fields
        .iter()
        .find(|f| f.name == "baz")
        .expect("baz field must survive filtering");
    assert!(
        !baz.binding_excluded,
        "Foo.baz not listed in exclude.fields must remain included"
    );
}

/// Bindings carry a `doc(hidden)` field by its reason, so `exclude.fields` must replace that reason
/// and record separately that the reference pages still hide the field. ~keep
#[test]
fn exclude_fields_stops_carrying_a_doc_hidden_field_and_remembers_it_is_hidden() {
    let hidden = crate::core::ir::FieldDef {
        name: "bar".to_string(),
        binding_excluded: true,
        binding_exclusion_reason: Some("doc(hidden)".to_string()),
        ..crate::core::ir::FieldDef::default()
    };
    let mut foo = make_typedef("Foo");
    foo.fields = vec![hidden.clone()];
    let mut surface = surface_with(vec![foo], vec![]);
    surface.enums = vec![crate::core::ir::EnumDef {
        name: "Mode".to_string(),
        rust_path: "test::Mode".to_string(),
        variants: vec![crate::core::ir::EnumVariant {
            name: "Custom".to_string(),
            fields: vec![hidden],
            ..Default::default()
        }],
        ..Default::default()
    }];

    let mut config = ResolvedCrateConfig::default();
    config.exclude.fields = vec!["Foo.bar".to_string(), "Mode.bar".to_string()];

    let result = apply_filters(surface, &config).expect("filters must resolve every configured entry");

    for field in [&result.types[0].fields[0], &result.enums[0].variants[0].fields[0]] {
        assert!(field.binding_excluded);
        assert_eq!(field.binding_exclusion_reason.as_deref(), Some("exclude.fields config"));
        assert!(!crate::codegen::skipped_fields::is_carried_skipped_field(field));
    }
    let hidden: Vec<&str> = result.docs_only.hidden_fields.iter().map(String::as_str).collect();
    assert_eq!(hidden, ["my_crate::Foo.bar", "test::Mode::Custom.bar"]);
}

/// A field whose named type is not part of the binding surface is sanitized to `String`, which
/// erases the only record of what the Rust source actually declared. `type_rust_path` does not
/// cover it: `extract_field_type_rust_path` returns `None` for a single-segment path, which is
/// exactly what an imported type looks like at the use site. `original_type` is the documented
/// carrier for the pre-sanitization type, so it must be populated here too -- otherwise the Rust
/// reference page has nothing left to render but the placeholder. ~keep
#[test]
fn sanitize_records_the_pre_sanitization_type_of_an_unknown_named_field() {
    let mut api = ApiSurface {
        crate_name: "sample".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "TextOptions".to_string(),
            rust_path: "sample::TextOptions".to_string(),
            fields: vec![
                crate::core::ir::FieldDef {
                    name: "pool".to_string(),
                    ty: TypeRef::Named("PoolSettings".to_string()),
                    optional: true,
                    ..crate::core::ir::FieldDef::default()
                },
                crate::core::ir::FieldDef {
                    name: "stages".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::Named("StageSpec".to_string()))),
                    ..crate::core::ir::FieldDef::default()
                },
            ],
            ..crate::core::ir::TypeDef::default()
        }],
        ..ApiSurface::default()
    };

    sanitize_unknown_types(&mut api);

    let pool = &api.types[0].fields[0];
    assert!(pool.sanitized);
    assert_eq!(pool.original_type.as_deref(), Some("PoolSettings"));
    let stages = &api.types[0].fields[1];
    assert!(stages.sanitized);
    assert_eq!(stages.original_type.as_deref(), Some("Vec<StageSpec>"));
}

#[test]
fn should_rewrite_newtype_wrapper_paths_with_path_mappings() {
    let wrapper = crate::core::ir::NewtypeWrapper::encode_explicit(&[
        crate::core::ir::NewtypeWrapperMetadata::transparent_string("core_impl::SecretString", "from", "into", vec![]),
    ]);
    let mut echo = make_funcdef("echo", TypeRef::String, vec![TypeRef::String]);
    echo.params[0].newtype_wrapper = Some(wrapper.clone());
    echo.return_newtype_wrapper = Some(wrapper);
    let mut api = surface_with(Vec::new(), vec![echo]);
    let raw: crate::core::config::NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.path_mappings]\ncore_impl = \"facade\"\n",
    )
    .expect("configuration");
    let config = raw.resolve().expect("resolves").remove(0);

    super::super::apply_path_mappings(&mut api, &config);

    let paths = |encoded: Option<&String>| {
        let decoded = crate::core::ir::NewtypeWrapper::decode(encoded.expect("metadata")).expect("decodes");
        decoded.explicit_paths()[0].rust_path.clone()
    };
    assert_eq!(
        paths(api.functions[0].params[0].newtype_wrapper.as_ref()),
        "facade::SecretString"
    );
    assert_eq!(
        paths(api.functions[0].return_newtype_wrapper.as_ref()),
        "facade::SecretString"
    );
}
