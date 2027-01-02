use super::super::{DefaultValue, TypeRef};
use super::{EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef, TypeDef};

#[test]
fn newtype_wrapper_ir_fields_keep_their_legacy_string_wire_shape() {
    let field = FieldDef {
        newtype_wrapper: Some("sample::Index".to_string()),
        ..FieldDef::default()
    };
    let json = serde_json::to_value(&field).expect("field serializes");
    assert_eq!(json["newtype_wrapper"], "sample::Index");

    let decoded: FieldDef = serde_json::from_value(json).expect("legacy string field deserializes");
    assert_eq!(decoded.newtype_wrapper.as_deref(), Some("sample::Index"));
}

#[test]
fn bare_serde_enum_default_requires_a_non_optional_enum_variant_field() {
    let field = FieldDef {
        ty: TypeRef::Named("CaptionAltTextMode".to_string()),
        default: Some("/* serde(default) */".to_string()),
        typed_default: Some(DefaultValue::EnumVariant("Preserve".to_string())),
        ..Default::default()
    };
    assert!(field.has_bare_serde_enum_default());

    let empty_default = FieldDef {
        typed_default: Some(DefaultValue::Empty),
        ..field.clone()
    };
    assert!(!empty_default.has_bare_serde_enum_default());

    let optional_field = FieldDef {
        optional: true,
        ..field.clone()
    };
    assert!(!optional_field.has_bare_serde_enum_default());

    let optional_type = FieldDef {
        ty: TypeRef::Optional(Box::new(field.ty.clone())),
        ..field
    };
    assert!(!optional_type.has_bare_serde_enum_default());
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn type_def_field_coverage_witness(value: TypeDef) {
    let TypeDef {
        name: _,                       // identifier; every backend reads it directly
        rust_path: _,                  // import / qualified-path emission ~keep
        original_rust_path: _,         // From-impl target when core_import re-exports
        fields: _,                     // drives the whole struct-field codegen loop
        methods: _,                    // drives the whole method codegen loop
        is_opaque: _,                  // opaque-handle vs. value-type binding strategy ~keep
        is_clone: _,                   // gates `.clone()` emission ~keep
        is_copy: _,                    // gates Copy-vs-clone (avoids clippy::clone_on_copy)
        doc: _,                        // doc-comment emission
        cfg: _,                        // conditional `#[cfg]` propagation
        is_trait: _,                   // `dyn` keyword for opaque inner types
        has_default: _,                // NAPI-style all-fields-optional-with-defaults
        has_stripped_cfg_fields: _,    // `..Default::default()` in struct literals ~keep
        is_return_type: _,             // output DTO style (e.g. Python TypedDict)
        serde_rename_all: _,           // Go/Java/C# JSON tag casing
        has_serde: _,                  // gates FFI from_json/to_json generation
        serde_deserialization: _,      // source decoder strictness and unsupported field attributes ~keep
        serde_container_default: _,    // per-field wire-optionality (Go omitempty pointers) ~keep
        serde_container_conversion: _, // flags an unmirrorable wire shape for validation ~keep
        super_traits: _,               // trait bridge super-trait impl selection ~keep
        binding_excluded: _,           // excludes the type from generated surfaces
        binding_exclusion_reason: _,   // diagnostics only; deliberately not codegen input
        is_variant_wrapper: _,         // opts static `new` into host constructor emission
        has_lifetime_params: _,        // From<T<'_>> vs From<T> / opaque wrapper choice
        has_private_fields: _,         // non-literal construction strategy in conversions
        private_fields: _,             // accessor-backed binding fields in mirroring backends
        version: _,                    // since/deprecated annotation emission
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn field_def_field_coverage_witness(value: FieldDef) {
    let FieldDef {
        name: _,                       // identifier; every backend reads it directly
        ty: _,                         // determines the emitted binding type
        optional: _,                   // nullability across every backend
        default: _,                    // literal default expression
        doc: _,                        // doc-comment emission
        sanitized: _,                  // gates auto-generated From/Into conversions
        is_boxed: _,                   // FFI deref-before-clone on Box<T> fields
        type_rust_path: _,             // disambiguates same-named types across modules
        cfg: _,                        // conditional inclusion in struct literals
        typed_default: _,              // language-native default emission
        core_wrapper: _,               // Cow/Arc/Bytes/Box From/Into codegen
        vec_inner_core_wrapper: _,     // Vec<Wrapper<T>> element codegen
        is_set: _,                     // suppresses index accessors on set containers
        newtype_wrapper: _,            // wrap/unwrap newtype at the binding boundary
        serde_rename: _,               // wire-name parity with core serde
        serde_flatten: _,              // language-native flatten support (e.g. Jackson)
        serde_with: _,                 // suppresses derive-shape wire assumptions (e.g. Duration)
        serde_skip_serializing_if: _,  // wire-optional JSON key despite a required Rust field
        serde_skip: _,                 // gates getter emission for JSON-only-constructed types
        sensitive: _,                  // redacts representations without changing serialization
        binding_excluded: _,           // drops the field from the generated surface
        binding_exclusion_reason: _,   // diagnostics only; deliberately not codegen input
        original_type: _,              // reconstructs pre-sanitize (de)serialization
        core_field_wrapper_modeled: _, // gates core-typed carried skipped-field storage
        carried_core_eligible: _,      // gates core-typed carried skipped-field storage
        version: _,                    // since/deprecated annotation emission
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn method_def_field_coverage_witness(value: MethodDef) {
    let MethodDef {
        name: _,                     // identifier; every backend reads it directly
        params: _,                   // drives parameter-list codegen
        return_type: _,              // drives return-type codegen
        original_return_type: _,     // reconstructs pre-sanitize return type in Rust docs
        is_async: _,                 // selects sync vs. async call-site codegen
        is_static: _,                // selects associated-function vs. instance-method form
        error_type: _,               // fallible-call error-mapping codegen
        doc: _,                      // doc-comment emission
        receiver: _,                 // `&self` / `&mut self` / owned call-site codegen
        cfg: _,                      // `rust_cfg_attribute` re-emits it; `cfg_satisfied` drops it ~keep
        sanitized: _,                // methods with sanitized signatures can't auto-delegate
        trait_source: _,             // trait bridge impl selection ~keep
        returns_ref: _,              // inserts `.clone()` before type conversion ~keep
        returns_cow: _,              // inserts `.into_owned()` before type conversion ~keep
        return_newtype_wrapper: _,   // unwraps the returned newtype value
        has_default_impl: _,         // optional-impl opt-in in trait bridge codegen
        binding_excluded: _,         // excludes the method from generated surfaces
        binding_exclusion_reason: _, // diagnostics only; deliberately not codegen input
        version: _,                  // since/deprecated annotation emission
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn function_def_field_coverage_witness(value: FunctionDef) {
    let FunctionDef {
        name: _,                     // identifier; every backend reads it directly
        rust_path: _,                // qualified call-site path
        original_rust_path: _,       // From-impl target when core_import re-exports
        params: _,                   // drives parameter-list codegen
        return_type: _,              // drives return-type codegen
        original_return_type: _,     // reconstructs pre-sanitize return type in Rust docs
        is_async: _,                 // selects sync vs. async call-site codegen
        error_type: _,               // fallible-call error-mapping codegen
        doc: _,                      // doc-comment emission
        cfg: _,                      // conditional `#[cfg]` propagation
        sanitized: _,                // functions with sanitized signatures can't auto-delegate
        return_sanitized: _,         // widens the binding return type; forces JSON round-trip
        returns_ref: _,              // inserts `.clone()` before type conversion ~keep
        returns_cow: _,              // inserts `.into_owned()` before type conversion ~keep
        return_newtype_wrapper: _,   // unwraps the returned newtype value
        binding_excluded: _,         // excludes the function from generated surfaces
        binding_exclusion_reason: _, // diagnostics only; deliberately not codegen input
        version: _,                  // since/deprecated annotation emission
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn param_def_field_coverage_witness(value: ParamDef) {
    let ParamDef {
        name: _,             // identifier; every backend reads it directly
        ty: _,               // determines the emitted binding type
        optional: _,         // nullability across every backend
        default: _,          // literal default expression
        sanitized: _,        // allows reconstructing proper deserialization logic
        typed_default: _,    // language-native default emission
        is_ref: _,           // generates owned intermediates for `&T` params
        is_mut: _,           // generates `&mut` refs when calling core functions
        newtype_wrapper: _,  // wraps the raw value back into the newtype at the call site
        original_type: _,    // reconstructs pre-sanitize deserialization
        map_is_ahash: _,     // selects AHashMap vs. HashMap deserialization target
        map_key_is_cow: _,   // inserts `Cow::Owned(k)` when building the AHashMap
        vec_inner_is_ref: _, // inserts a `Vec<&T>` intermediate at the call site
        map_is_btree: _,     // converts binding HashMap into core BTreeMap at the call site
        core_wrapper: _,     // Cow/etc. conversion at the call site
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn enum_def_field_coverage_witness(value: EnumDef) {
    let EnumDef {
        is_non_exhaustive: _,
        name: _,                            // identifier; every backend reads it directly
        rust_path: _,                       // qualified path for From/Into codegen
        original_rust_path: _,              // From-impl target when core_import re-exports
        variants: _,                        // drives the whole variant codegen loop
        methods: _,                         // extraction bookkeeping only; no backend forwards this into codegen ~keep
        doc: _,                             // doc-comment emission
        cfg: _,                             // conditional `#[cfg]` propagation
        is_copy: _,                         // gates Copy-vs-clone (avoids clippy::clone_on_copy)
        is_clone: _,                        // gates Clone eligibility for core-typed carried fields
        serde_deny_unknown_fields: _,       // Swift decoders reject undeclared keys
        serde_variant_field_aliases: _,     // Swift decoders accept declared aliases
        serde_variant_write_only_fields: _, // output only: Swift decoders read what core wrote
        has_serde: _,                       // gates Codable/serde-bridge conformance emission
        has_default: _,                     // gates delegating `impl Default` emission
        serde_tag: _,                       // internally-tagged enum property name
        serde_content: _,                   // adjacently-tagged enum payload property name
        serde_untagged: _,                  // untagged-enum handling
        serde_rename_all: _,                // variant renaming strategy
        rename_all_fields: _,               // struct-variant field renaming strategy; independent of serde_rename_all
        binding_excluded: _,                // excludes the enum from generated surfaces
        binding_exclusion_reason: _,        // diagnostics only; deliberately not codegen input
        excluded_variants: _,               // retained so exhaustive Rust matches emit unreachable!()
        version: _,                         // since/deprecated annotation emission
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn enum_variant_field_coverage_witness(value: EnumVariant) {
    let EnumVariant {
        name: _,                       // identifier; every backend reads it directly
        fields: _,                     // drives struct/tuple-variant field codegen
        doc: _,                        // doc-comment emission
        is_default: _,                 // selects the `#[derive(Default)]` variant
        serde_rename: _,               // wire-name parity with core serde
        is_tuple: _,                   // selects struct- vs. tuple- vs. unit-pattern shape
        sensitive: _,                  // redacts the variant payload in representations
        binding_excluded: _,           // excludes the variant from generated surfaces
        binding_exclusion_reason: _,   // diagnostics only; deliberately not codegen input
        originally_had_data_fields: _, // selects wildcard vs. bare-unit pattern emission
        cfg: _,                        // matching `#[cfg]` attribute emission requirement
        serde_untagged: _,             // routes a data-carrying variant to string-union codegen
        version: _,                    // since/deprecated annotation emission
        is_non_exhaustive: _,          // bindings cannot construct such a variant; factories are omitted
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn error_def_field_coverage_witness(value: ErrorDef) {
    let ErrorDef {
        exception_base: _,           // generated exception hierarchy metadata ~keep
        name: _,                     // identifier; every backend reads it directly
        rust_path: _,                // qualified path for From/Into codegen
        original_rust_path: _,       // From-impl target when core_import re-exports
        variants: _,                 // drives the whole error-variant codegen loop
        doc: _,                      // doc-comment emission
        methods: _,                  // whitelisted introspection method codegen
        binding_excluded: _,         // excludes the error type from generated surfaces
        binding_exclusion_reason: _, // diagnostics only; deliberately not codegen input
        version: _,                  // since/deprecated annotation emission
    } = value;
}

// See the module-level comment above for the contract this pattern enforces.
#[allow(dead_code)]
fn error_variant_field_coverage_witness(value: ErrorVariant) {
    let ErrorVariant {
        name: _,             // identifier; every backend reads it directly
        error_code: _,       // explicit stable C ABI error taxonomy allocation
        message_template: _, // `#[error("...")]` message template emission
        fields: _,           // drives struct/tuple field codegen
        has_source: _,       // detects `#[source]`/`#[from]` for chained-error codegen
        has_from: _,         // gates auto `From` conversion emission
        is_transparent: _,   // selects the wrapped error's own text and source
        is_unit: _,          // selects the unit-variant pattern shape
        is_tuple: _,         // selects the tuple-variant wildcard pattern `(..)`
        doc: _,              // doc-comment emission
        doc_hidden: _,       // reference docs only; bindings still map a hidden variant
    } = value;
}

fn gated(cfg: Option<&str>) -> MethodDef {
    MethodDef {
        name: "stream".to_string(),
        cfg: cfg.map(str::to_string),
        ..MethodDef::default()
    }
}

#[test]
fn rust_cfg_attribute_is_empty_when_ungated() {
    assert_eq!(gated(None).rust_cfg_attribute(), "");
}

#[test]
fn rust_cfg_attribute_wraps_the_condition_with_a_trailing_newline() {
    assert_eq!(
        gated(Some("feature = \"streaming\"")).rust_cfg_attribute(),
        "#[cfg(feature = \"streaming\")]\n"
    );
}

#[test]
fn cfg_within_and_combines_owner_and_method_gates() {
    assert_eq!(
        gated(Some("feature = \"streaming\"")).cfg_within(Some("feature = \"client\"")),
        Some("all(feature = \"client\", feature = \"streaming\")".to_string())
    );
}

#[test]
fn cfg_within_collapses_an_owner_gate_the_method_already_inherited() {
    // A method in `#[cfg(feature = "x")] impl T` inherits that gate verbatim; if `T` carries
    // the same gate, emitting `all(X, X)` would be redundant churn in every generated file.
    assert_eq!(
        gated(Some("feature = \"client\"")).cfg_within(Some("feature = \"client\"")),
        Some("feature = \"client\"".to_string())
    );
}

#[test]
fn cfg_within_falls_back_to_whichever_gate_is_present() {
    assert_eq!(
        gated(None).cfg_within(Some("feature = \"client\"")),
        Some("feature = \"client\"".to_string())
    );
    assert_eq!(
        gated(Some("feature = \"streaming\"")).cfg_within(None),
        Some("feature = \"streaming\"".to_string())
    );
    assert_eq!(gated(None).cfg_within(None), None);
}

#[test]
fn cfg_satisfied_matches_the_shared_feature_evaluator() {
    let enabled: std::collections::HashSet<&str> = ["streaming"].into_iter().collect();
    assert!(gated(Some("feature = \"streaming\"")).cfg_satisfied(&enabled));
    assert!(!gated(Some("feature = \"tokenizer\"")).cfg_satisfied(&enabled));
    assert!(gated(None).cfg_satisfied(&enabled));
}

fn gated_field(cfg: Option<&str>) -> FieldDef {
    FieldDef {
        name: "sparse_embedding".to_string(),
        cfg: cfg.map(str::to_string),
        ..FieldDef::default()
    }
}

#[test]
fn field_cfg_within_combines_owner_and_field_gates() {
    assert_eq!(
        gated_field(Some("feature = \"embeddings\"")).cfg_within(Some("feature = \"quality\"")),
        Some("all(feature = \"quality\", feature = \"embeddings\")".to_string())
    );
}

#[test]
fn field_cfg_within_collapses_an_owner_gate_the_field_already_inherited() {
    assert_eq!(
        gated_field(Some("feature = \"quality\"")).cfg_within(Some("feature = \"quality\"")),
        Some("feature = \"quality\"".to_string())
    );
}

#[test]
fn field_cfg_within_falls_back_to_whichever_gate_is_present() {
    assert_eq!(
        gated_field(None).cfg_within(Some("feature = \"quality\"")),
        Some("feature = \"quality\"".to_string())
    );
    assert_eq!(
        gated_field(Some("feature = \"embeddings\"")).cfg_within(None),
        Some("feature = \"embeddings\"".to_string())
    );
    assert_eq!(gated_field(None).cfg_within(None), None);
}
