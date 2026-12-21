use super::*;
use crate::backends::magnus::type_map::MagnusMapper;
use crate::core::ir::{FieldDef, PrimitiveType, TypeDef, TypeRef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn typedef(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        fields,
        ..Default::default()
    }
}

fn named(name: &str) -> TypeRef {
    TypeRef::Named(name.to_string())
}

fn generated_methods(typ: &TypeDef) -> String {
    crate::backends::magnus::gen_bindings::classes::gen_struct_methods(
        typ,
        &MagnusMapper,
        &AHashSet::default(),
        "test_lib",
        true,
        &[],
        &std::collections::HashSet::default(),
    )
}

#[test]
fn caches_only_fields_whose_conversion_contains_a_mirror() {
    let typ = typedef(
        "ExtractionResult",
        vec![
            field("content", TypeRef::String),
            field("count", TypeRef::Primitive(PrimitiveType::U64)),
            field("results", TypeRef::Vec(Box::new(named("Document")))),
            field(
                "embedding",
                TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32))))),
            ),
            field(
                "hash",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            ),
            field("labels", TypeRef::Vec(Box::new(TypeRef::String))),
            field("primary", named("Document")),
            field("optional_document", TypeRef::Optional(Box::new(named("Document")))),
        ],
    );
    let cached: Vec<(String, CacheKind)> = cached_fields(&typ, &AHashSet::default(), &[])
        .iter()
        .map(|cached| (cached.field.name.clone(), cached.kind))
        .collect();
    assert_eq!(
        cached,
        [
            ("results".to_string(), CacheKind::Container),
            ("primary".to_string(), CacheKind::Wrapper),
            ("optional_document".to_string(), CacheKind::Wrapper),
        ],
        "only a field that transitively contains a mirrored type is cached, and a container of \
         mirrors is copied per read while a bare mirror is shared"
    );
}

#[test]
fn scalar_shapes_keep_their_plain_getter_and_gain_no_cache_field() {
    let typ = typedef(
        "Document",
        vec![
            field("content", TypeRef::String),
            field("tags", TypeRef::Vec(Box::new(TypeRef::String))),
            field(
                "metadata",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            ),
        ],
    );
    let struct_code = crate::backends::magnus::gen_bindings::classes::gen_struct(
        &typ,
        &MagnusMapper,
        &AHashSet::default(),
        "TestLib",
        "test_lib",
        true,
        &[],
        false,
        &std::collections::HashMap::new(),
    );
    assert!(!struct_code.contains("AlefCachedValue"), "{struct_code}");
    assert!(!struct_code.contains("__alef_cached_"), "{struct_code}");
    assert!(
        struct_code.contains("#[magnus::wrap(class = \"TestLib::Document\")]"),
        "a struct with no mirrored field keeps the plain wrapper:\n{struct_code}"
    );

    let methods = generated_methods(&typ);
    assert!(
        methods.contains("fn content(&self) -> String") && methods.contains("self.content.clone()"),
        "a String field keeps its direct getter:\n{methods}"
    );
    assert!(
        methods.contains("fn tags(&self) -> Vec<String>") && methods.contains("self.tags.clone()"),
        "a Vec<String> field keeps its direct getter:\n{methods}"
    );
    assert!(!methods.contains("fetch_or_store"), "{methods}");
    assert!(!methods.contains("fetch_or_rebuild"), "{methods}");
}

#[test]
fn opaque_handles_keep_their_cheap_direct_getter() {
    let typ = typedef("Holder", vec![field("handle", named("Handle"))]);
    let mut opaque = AHashSet::default();
    opaque.insert("Handle".to_string());
    assert!(
        cached_fields(&typ, &opaque, &[]).is_empty(),
        "an Arc-backed handle clones cheaply and must not gain a cache slot"
    );
}

#[test]
fn struct_declaration_adds_a_marked_cache_field_for_every_mirrored_field() {
    let typ = typedef(
        "ExtractionResult",
        vec![
            field("results", TypeRef::Vec(Box::new(named("Document")))),
            field("content", TypeRef::String),
            field("count", TypeRef::Primitive(PrimitiveType::U64)),
        ],
    );
    let code = crate::backends::magnus::gen_bindings::classes::gen_struct(
        &typ,
        &MagnusMapper,
        &AHashSet::default(),
        "TestLib",
        "test_lib",
        true,
        &[],
        false,
        &std::collections::HashMap::new(),
    );
    assert!(
        code.contains("#[derive(magnus::TypedData)]\n#[magnus(class = \"TestLib::ExtractionResult\", mark)]"),
        "a struct holding a Ruby object must enable DataTypeFunctions::mark:\n{code}"
    );
    assert!(code.contains("__alef_cached_results: AlefCachedValue"), "{code}");
    assert!(
        code.contains("impl magnus::typed_data::DataTypeFunctions for ExtractionResult"),
        "{code}"
    );
    assert!(code.contains("self.__alef_cached_results.mark(marker);"), "{code}");
    assert!(
        !code.contains("__alef_cached_content"),
        "a String getter copies a scalar and must not be cached:\n{code}"
    );
    assert!(
        !code.contains("__alef_cached_count"),
        "a u64 getter is cheap and must not be cached:\n{code}"
    );
    assert!(
        code.contains("#[serde(skip)]\n    __alef_cached_results"),
        "the cache must not enter the serde wire shape:\n{code}"
    );
    syn::parse_file(&code).unwrap_or_else(|error| panic!("generated struct must parse: {error}\n{code}"));
}

#[test]
fn mirrored_wrapper_accessor_hands_back_the_cached_object() {
    let typ = typedef("ExtractionResult", vec![field("primary", named("Document"))]);
    let code = generated_methods(&typ);
    let primary = code
        .split("fn primary(")
        .nth(1)
        .unwrap_or_else(|| panic!("expected a `primary` getter:\n{code}"));
    assert!(
        primary.contains("&self) -> magnus::Value"),
        "a cached wrapper getter hands back the converted object:\n{code}"
    );
    assert!(
        primary.contains(
            "self.__alef_cached_primary.fetch_or_store(|ruby| magnus::IntoValue::into_value_with(self.primary.clone(), ruby))"
        ),
        "a bare mirror is shared directly:\n{code}"
    );
    assert!(
        !primary.contains("fetch_or_rebuild"),
        "a wrapper has no mutable container to copy:\n{code}"
    );
    assert!(
        code.contains("__alef_cached_primary: Default::default(),"),
        "the generated kwargs constructor must initialise the cache:\n{code}"
    );
    syn::parse_file(&code).unwrap_or_else(|error| panic!("generated getters must parse: {error}\n{code}"));
}

#[test]
fn container_accessor_copies_the_cached_array_on_every_read() {
    let typ = typedef(
        "ExtractionResult",
        vec![
            field("results", TypeRef::Vec(Box::new(named("Document")))),
            field("count", TypeRef::Primitive(PrimitiveType::U64)),
        ],
    );
    let code = generated_methods(&typ);
    let results = code
        .split("fn results(")
        .nth(1)
        .unwrap_or_else(|| panic!("expected a `results` getter:\n{code}"));
    let results = results.split("fn count(").next().unwrap();
    assert!(
        results.contains("&self) -> magnus::Value"),
        "a cached getter hands back the converted object:\n{code}"
    );
    assert!(
        results.contains(
            "self.__alef_cached_results.fetch_or_rebuild(|ruby| magnus::IntoValue::into_value_with(self.results.clone(), ruby))"
        ),
        "the getter must cache the conversion and rebuild the container per read:\n{code}"
    );
    assert_eq!(
        results.matches("self.results.clone()").count(),
        1,
        "the whole result may be cloned once, for the first conversion, and never per read:\n{code}"
    );
    assert!(
        code.contains("fn count(&self) -> u64 {") && code.contains("self.count\n"),
        "a scalar keeps its direct getter:\n{code}"
    );
    assert!(
        code.contains("__alef_cached_results: Default::default(),"),
        "the generated kwargs constructor must initialise the cache:\n{code}"
    );
    syn::parse_file(&code).unwrap_or_else(|error| panic!("generated getters must parse: {error}\n{code}"));
}

#[test]
fn to_s_returns_a_plain_string() {
    let typ = typedef("Document", vec![field("content", TypeRef::String)]);
    let code = generated_methods(&typ);
    let to_s = code.split("fn to_s(").nth(1).expect("expected to_s");
    assert!(
        to_s.contains("&self) -> String"),
        "content is a String, so to_s keeps its String return:\n{code}"
    );
    assert!(to_s.contains("self.content.clone()"), "{code}");
    assert!(
        !to_s.contains("fetch_or_store"),
        "a String conversion must not be cached:\n{code}"
    );
}

/// #1047: the `From<core>` impl consumes the core value, so an owned `String` field moves. Only a
/// borrowed `Cow` keeps `to_string()`. The optional shape is the one the shared conversion still
/// copied for Ruby; `Vec<String>` already collected by move.
#[test]
fn core_to_binding_moves_owned_strings_including_the_optional_shape() {
    use crate::core::ir::CoreWrapper;
    let mut note = field("note", TypeRef::String);
    note.core_wrapper = CoreWrapper::Cow;
    let mut subtitle = field("subtitle", TypeRef::String);
    subtitle.optional = true;
    let typ = typedef(
        "Document",
        vec![
            field("content", TypeRef::String),
            subtitle,
            field("nested", TypeRef::Optional(Box::new(TypeRef::String))),
            field("tags", TypeRef::Vec(Box::new(TypeRef::String))),
            note,
        ],
    );
    let code = crate::backends::magnus::gen_bindings::classes::gen_from_core_to_binding_filtered(
        &typ,
        "test_lib",
        &AHashSet::default(),
        &[],
    );
    assert!(
        code.contains("content: val.content,"),
        "an owned String must move:\n{code}"
    );
    assert!(
        code.contains("subtitle: val.subtitle,"),
        "an owned Option<String> must move:\n{code}"
    );
    assert!(
        code.contains("nested: val.nested,"),
        "the nested-option shape is already an identity conversion:\n{code}"
    );
    assert!(
        !code.contains("subtitle: val.subtitle.map(|v| v.to_string())"),
        "the optional shape must not copy:\n{code}"
    );
    assert!(
        code.contains("tags: val.tags.into_iter().collect()"),
        "a Vec<String> must move its elements:\n{code}"
    );
    assert!(
        code.contains("note: val.note.to_string()"),
        "a borrowed Cow still needs the string conversion:\n{code}"
    );
    syn::parse_file(&code).unwrap_or_else(|error| panic!("generated impl must parse: {error}\n{code}"));
}

/// The nested mirror owns its own `From<core>` and moves its strings there, so a parent DTO's
/// `::into()` call is not a copy-per-node.
#[test]
fn a_nested_mirror_moves_its_own_string_fields() {
    let inner = typedef("Chunk", vec![field("content", TypeRef::String)]);
    let code = crate::backends::magnus::gen_bindings::classes::gen_from_core_to_binding_filtered(
        &inner,
        "test_lib",
        &AHashSet::default(),
        &[],
    );
    assert!(code.contains("content: val.content,"), "{code}");
    assert!(!code.contains("val.content.to_string()"), "{code}");
}

#[test]
fn from_core_initialises_every_cache_companion() {
    let typ = typedef(
        "ExtractionResult",
        vec![
            field("results", TypeRef::Vec(Box::new(named("Document")))),
            field("count", TypeRef::Primitive(PrimitiveType::U64)),
        ],
    );
    let code = crate::backends::magnus::gen_bindings::classes::gen_from_core_to_binding_filtered(
        &typ,
        "test_lib",
        &AHashSet::default(),
        &[],
    );
    assert!(
        code.contains("__alef_cached_results: Default::default(),"),
        "the From impl must initialise the cache field:\n{code}"
    );
    syn::parse_file(&code).unwrap_or_else(|error| panic!("generated impl must parse: {error}\n{code}"));
}

/// A cloned mirrored field must not copy cached Ruby handles: the clone's mark only visits its
/// own cache, so the copied handle would be collected. `Clone` therefore returns an empty cache.
#[test]
fn cached_value_clone_starts_empty_instead_of_copying_handles() {
    let rendered = crate::backends::magnus::template_env::render("cached_value.rs.jinja", crate::alef_context! {});
    assert!(
        rendered.contains("impl Clone for AlefCachedValue"),
        "the cached value must implement Clone manually:\n{rendered}"
    );
    assert!(
        rendered.contains("Self::default()"),
        "a cloned cache must start empty and rebuild on demand:\n{rendered}"
    );
    assert!(
        !rendered.contains("#[derive(Clone, Default)]"),
        "deriving Clone would copy unmarked Ruby handles:\n{rendered}"
    );
}
