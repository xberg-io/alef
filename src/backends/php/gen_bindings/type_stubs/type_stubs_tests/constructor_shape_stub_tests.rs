//! Static-delegation support and constructor-shape stub tests.
//!
//! Split out of `type_stubs_tests` to keep that file under the line cap.

use super::*;

fn param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

/// Regression: `gen_static_method` (`functions/methods.rs`) falls back to `String::new()` — no
/// `#[php_impl]` method at all — for a static method whose params `has_unsupported_static_params`
/// flags. The PHPStan stub calls this exact function to decide whether to declare the method
/// (`type_stubs.rs`'s `non_excluded_methods` filter), so it must agree with the binding on every
/// param shape the binding can't cross, not just restate a copy of the same logic that can drift.
#[test]
fn map_param_is_unsupported_for_static_delegation() {
    let params = vec![param(
        "index",
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
    )];
    assert!(
        has_unsupported_static_params(&params, &AHashSet::new(), &AHashSet::new()),
        "a Map param is never delegatable — gen_static_method unconditionally bails on it"
    );
}

#[test]
fn non_opaque_non_enum_named_param_is_unsupported_for_static_delegation() {
    let params = vec![param("options", TypeRef::Named("ConversionOptions".to_string()))];
    assert!(
        has_unsupported_static_params(&params, &AHashSet::new(), &AHashSet::new()),
        "a Named param that is neither an opaque type nor a string enum can't cross the FFI \
         boundary gen_static_method builds"
    );
}

#[test]
fn opaque_or_string_enum_named_params_are_supported_for_static_delegation() {
    let opaque_types: AHashSet<String> = ["Client".to_string()].into_iter().collect();
    let string_enum_names: AHashSet<String> = ["Mode".to_string()].into_iter().collect();
    let params = vec![
        param("client", TypeRef::Named("Client".to_string())),
        param("mode", TypeRef::Named("Mode".to_string())),
    ];
    assert!(
        !has_unsupported_static_params(&params, &opaque_types, &string_enum_names),
        "opaque and string-enum Named params are exactly what gen_static_method can delegate"
    );
}

/// Regression: the PHPStan stub unconditionally emitted a full field-derived
/// `#[php(constructor)]` parameter list, even for the shapes where the real extension emits
/// something else entirely -- a field needing a named/complex param, with the type not
/// qualifying for `from_json`, gets a real, zero-param constructor that always throws
/// (`structs.rs`'s `has_named_params && !use_from_json` branch), not the field list.
///
/// "Without serde" here means the BINDING CRATE has none — the signal the runtime's `use_from_json`
/// actually reads. The fixture deliberately sets `has_serde: true` on the type: a core type that
/// derives `Serialize`/`Deserialize` still gets no `from_json` in a crate that cannot derive them on
/// the mirror struct, so the per-type flag must not rescue it out of this shape. ~keep
#[test]
fn stub_constructor_shape_is_throws_no_params_when_field_needs_named_param_without_serde() {
    let typ = TypeDef {
        name: "Wrapper".to_string(),
        has_serde: true,
        fields: vec![field("inner", TypeRef::Named("Nested".to_string()), false)],
        ..Default::default()
    };

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), false),
        StubConstructorShape::ThrowsNoParams
    );
}

/// The inverse direction, and the reason this mismatch was worth fixing properly: a crate WITH
/// serde holding a type that derives none. The runtime's `use_from_json` is true (crate serde plus
/// `has_default`), every field is optional so no positional `#[php(constructor)]` is emitted, and
/// `from_json` is the extension's only constructor — `FromJsonOnly`. Keying on `TypeDef::has_serde`
/// instead produced `Kwargs`: a full list of nullable positional parameters for a `__construct` the
/// extension never defines. The wrong signal did not drop a method, it invented a constructor.
#[test]
fn stub_constructor_shape_is_from_json_only_when_only_the_crate_has_serde() {
    let typ = TypeDef {
        name: "Config".to_string(),
        has_serde: false,
        has_default: true,
        fields: vec![field("timeout", TypeRef::Primitive(PrimitiveType::U32), true)],
        ..Default::default()
    };

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), true),
        StubConstructorShape::FromJsonOnly
    );
}

/// Companion regression: `use_from_json` true (via `has_default`) with every field optional
/// means no field is a representable *required* one, so `structs.rs`'s
/// `has_representable_required` gate suppresses the positional `#[php(constructor)]`
/// entirely -- `from_json` is the extension's only constructor, and the stub must not
/// declare a positional one that doesn't exist.
#[test]
fn stub_constructor_shape_is_from_json_only_when_no_representable_required_field() {
    let typ = TypeDef {
        name: "Config".to_string(),
        has_serde: true,
        has_default: true,
        fields: vec![field("timeout", TypeRef::Primitive(PrimitiveType::U32), true)],
        ..Default::default()
    };

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), true),
        StubConstructorShape::FromJsonOnly
    );
}

/// Same `use_from_json` gate as above, but with a representable required field present --
/// `structs.rs` emits both `from_json` AND the positional constructor, so the stub must
/// still declare the field-derived parameter list.
#[test]
fn stub_constructor_shape_is_positional_when_a_required_field_is_representable() {
    let typ = TypeDef {
        name: "Config".to_string(),
        has_serde: true,
        has_default: true,
        fields: vec![
            field("name", TypeRef::String, false),
            field("timeout", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        ..Default::default()
    };

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), true),
        StubConstructorShape::Positional
    );
}

/// Positive control: the common case (crate serde and the type's own derives both present, no
/// named-param field, no `Default` impl) must stay `Positional` -- the shape most structs actually
/// use, and the one `gen_struct_constructor_stub_params`'s own tests already cover in detail.
#[test]
fn stub_constructor_shape_is_positional_for_the_plain_scalar_case() {
    let typ = TypeDef {
        name: "Point".to_string(),
        has_serde: true,
        fields: vec![
            field("x", TypeRef::Primitive(PrimitiveType::F64), false),
            field("y", TypeRef::Primitive(PrimitiveType::F64), false),
        ],
        ..Default::default()
    };

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), true),
        StubConstructorShape::Positional
    );
}

/// A `Default` type whose binding CRATE has no serde takes `structs.rs`'s final `else` branch and
/// is built by `config_gen::gen_php_kwargs_constructor` -- neither the positional
/// `#[php(constructor)]` nor `from_json`. The fixture's own `has_serde: true` must not divert it.
#[test]
fn stub_constructor_shape_is_kwargs_for_default_impl_without_serde() {
    let typ = kwargs_config_type();

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), false),
        StubConstructorShape::Kwargs
    );
}

/// A type with a hand-written static `new` gets NO generated constructor at all: `structs.rs`
/// gates its whole constructor block on `!has_explicit_static_new`. What PHP still sees is
/// ext-php-rs's own zero-arg `__construct`, which throws -- so the stub must declare the
/// zero-param throwing shape, not a field-derived parameter list for a `new(...)` that the
/// extension never defines.
#[test]
fn stub_constructor_shape_is_throws_no_params_when_type_has_explicit_static_new() {
    let typ = TypeDef {
        name: "Custom".to_string(),
        has_serde: true,
        has_default: true,
        fields: vec![
            field("name", TypeRef::String, false),
            field("timeout", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        methods: vec![MethodDef {
            name: "new".to_string(),
            is_static: true,
            ..Default::default()
        }],
        ..Default::default()
    };

    assert_eq!(
        stub_constructor_shape(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), true),
        StubConstructorShape::ThrowsNoParams
    );
}

/// `RetryConfig`-shaped fixture for the `Kwargs` branch: a `#[derive(Default)]` type whose binding
/// crate has no serde (the shape's precondition, passed explicitly as `serde_available: false`).
/// `has_serde: true` on the type itself is deliberate — the per-type flag is not the signal, and a
/// fixture that set it to `false` would agree with the crate probe by accident and stop testing
/// anything. Deliberately mixes an optional field declared FIRST (so a required-before-optional
/// sort would move it), a required multi-word field (so a `to_php_name` rename would be visible),
/// and a `cfg`-gated field (which the positional shape filters out but
/// `gen_php_kwargs_constructor` keeps).
pub(super) fn kwargs_config_type() -> TypeDef {
    TypeDef {
        name: "RetryConfig".to_string(),
        has_serde: true,
        has_default: true,
        fields: vec![
            field("jitter", TypeRef::Primitive(PrimitiveType::Bool), true),
            field("max_retries", TypeRef::Primitive(PrimitiveType::U32), false),
            FieldDef {
                cfg: Some("feature = \"metrics\"".to_string()),
                ..field("metrics_label", TypeRef::String, false)
            },
        ],
        ..Default::default()
    }
}

/// The runtime constructor is `pub fn __construct(jitter: Option<bool>, max_retries: Option<u32>,
/// metrics_label: Option<String>) -> Self`, and ext-php-rs makes every `Option<T>` arg nullable
/// and omittable. The stub must reproduce that signature exactly: declaration order (NOT
/// required-first), the `cfg`-gated field included, every param `?T = null`, and the raw
/// snake_case parameter names ext-php-rs registers verbatim.
#[test]
fn kwargs_constructor_stub_matches_the_runtime_signature_exactly() {
    let params = gen_kwargs_constructor_stub_params(&kwargs_config_type(), &AHashSet::new());

    assert_eq!(
        params,
        vec![
            "        ?bool $jitter = null".to_string(),
            "        ?int $max_retries = null".to_string(),
            "        ?string $metrics_label = null".to_string(),
        ]
    );
}

/// A tuple struct's field is positional: the IR names it `_0`, and `to_php_name` renders that as
/// the bare index `0`, which is not a PHP variable name. The stub must use the same generated
/// name as the extension's `#[php(constructor)]` or PHP named arguments and positional slots
/// disagree (#1082).
#[test]
fn positional_field_stub_uses_the_generated_constructor_parameter_name() {
    let typ = TypeDef {
        name: "Wrapper".to_string(),
        fields: vec![field("_0", TypeRef::Named("Child".to_string()), false)],
        ..Default::default()
    };

    let joined =
        gen_struct_constructor_stub_params(&typ, &AHashSet::new(), &AHashSet::new(), &AHashSet::new(), true).join("\n");

    assert!(
        joined.contains("$value"),
        "the positional parameter needs a real name: {joined}"
    );
    assert!(
        !joined.contains("$0"),
        "a positional index must never become a PHP variable: {joined}"
    );
}

// ---------------------------------------------------------------------------
// alef#1086: positional (tuple-struct) property names.
//
// The extractor names a tuple struct's field `_0`, an index rather than a name. `to_php_name`
// lower-camel-cases it and drops the underscore, leaving the bare `0`, so the stub used to declare
// `public readonly T $0;` — not a legal PHP property. The extension registers the getter-backed
// property under the mirror's raw `_0`, which IS legal, so the stub must declare that name. ~keep
// ---------------------------------------------------------------------------

/// End-to-end through `generate_type_stubs`: a structural newtype whose positional field is not
/// prop-scalar (so its property is getter-backed) declares the raw mirror name, never `$0`.
#[test]
fn positional_field_stub_declares_the_raw_property_name() {
    use crate::core::config::resolved::ResolvedCrateConfig;
    use crate::core::ir::ApiSurface;

    let wrapper = TypeDef {
        name: "Wrapper".to_string(),
        rust_path: "test_lib::Wrapper".to_string(),
        has_serde: true,
        is_clone: true,
        fields: vec![field("_0", TypeRef::Named("Child".to_string()), false)],
        ..Default::default()
    };
    let child = TypeDef {
        name: "Child".to_string(),
        rust_path: "test_lib::Child".to_string(),
        has_serde: true,
        is_clone: true,
        fields: vec![field("name", TypeRef::String, false)],
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![wrapper, child],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "test-lib".to_string(),
        ..ResolvedCrateConfig::default()
    };

    let files = super::super::generate_type_stubs(&api, &config).unwrap();
    let stub = &files[0].content;

    assert!(
        stub.contains("public readonly Child $_0;"),
        "a positional field's property must use the mirror's raw `_0`:\n{stub}"
    );
    assert!(
        !stub.contains("$0"),
        "a positional index must never become a PHP property name:\n{stub}"
    );
}

/// Control: a named field keeps the exact camelCase property name the stub has always emitted.
#[test]
fn named_field_stub_property_name_stays_camel_cased() {
    use crate::core::config::resolved::ResolvedCrateConfig;
    use crate::core::ir::ApiSurface;

    let holder = TypeDef {
        name: "Holder".to_string(),
        rust_path: "test_lib::Holder".to_string(),
        has_serde: true,
        is_clone: true,
        fields: vec![field("child_config", TypeRef::Named("Child".to_string()), false)],
        ..Default::default()
    };
    let child = TypeDef {
        name: "Child".to_string(),
        rust_path: "test_lib::Child".to_string(),
        has_serde: true,
        is_clone: true,
        fields: vec![field("name", TypeRef::String, false)],
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![holder, child],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "test-lib".to_string(),
        ..ResolvedCrateConfig::default()
    };

    let files = super::super::generate_type_stubs(&api, &config).unwrap();
    let stub = &files[0].content;

    assert!(
        stub.contains("public readonly Child $childConfig;"),
        "a named field keeps its camelCase property spelling:\n{stub}"
    );
}

/// The `Kwargs` shape declares its prop-scalar properties separately; a prop-scalar positional
/// field must get the raw mirror name there too.
#[test]
fn kwargs_positional_property_uses_the_raw_mirror_name() {
    let typ = TypeDef {
        name: "Names".to_string(),
        has_default: true,
        fields: vec![field("_0", TypeRef::Vec(Box::new(TypeRef::String)), false)],
        ..Default::default()
    };

    let joined = gen_kwargs_property_declarations(&typ, &AHashSet::new(), false).join("");

    assert!(joined.contains("public array $_0;"), "{joined}");
    assert!(
        !joined.contains("$0"),
        "a positional index is not a PHP property: {joined}"
    );
}
