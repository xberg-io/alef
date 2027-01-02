use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef,
    PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};

fn resolved_one(toml: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_test_config(package: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "{package}"
"#
    ))
}

fn make_test_config_with_builder_always(package: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "{package}"

[crates.java.dto]
builder = "always"
"#
    ))
}

fn make_test_config_with_trait_bridge(package: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "{package}"

[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"
"#
    ))
}

fn make_newtype_field(ty: TypeRef) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: "0".to_string(),
        ty,
        optional: false,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: alef::core::ir::CoreWrapper::None,
        vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        ..Default::default()
    }
}

fn make_assistant_content_enum() -> alef::core::ir::EnumDef {
    alef::core::ir::EnumDef {
        is_non_exhaustive: false,
        name: "AssistantContent".to_string(),
        rust_path: "test_lib::AssistantContent".to_string(),
        original_rust_path: String::new(),
        methods: vec![],
        doc: "Multimodal assistant content.".to_string(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        has_default: false,
        serde_tag: None,
        serde_content: None,
        serde_untagged: true,
        serde_rename_all: None,
        rename_all_fields: None,
        variants: vec![
            alef::core::ir::EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Text".to_string(),
                doc: String::new(),
                fields: vec![make_newtype_field(TypeRef::String)],
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: true,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
            alef::core::ir::EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Parts".to_string(),
                doc: String::new(),
                fields: vec![make_newtype_field(TypeRef::Vec(Box::new(TypeRef::Named(
                    "ContentPart".to_string(),
                ))))],
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: true,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
        ],
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    }
}

fn resolved_with_text_types(text_types: &[&str]) -> ResolvedCrateConfig {
    let list = text_types
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ");
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]
untagged_union_text_types = [{list}]

[crates.ffi]
prefix = "test"

[crates.java]
package = "dev.test"
"#
    ))
}

fn make_plain_enum_variant(name: &str, serde_rename: Option<&str>) -> EnumVariant {
    EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: name.to_string(),
        fields: vec![],
        doc: String::new(),
        is_default: false,
        serde_rename: serde_rename.map(str::to_string),
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    }
}

fn generate_plain_enum_content(serde_rename_all: Option<&str>, serde_rename: Option<&str>) -> String {
    let backend = JavaBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "NodeContent".to_string(),
            rust_path: "test_lib::NodeContent".to_string(),
            original_rust_path: String::new(),
            variants: vec![make_plain_enum_variant("ListItem", serde_rename)],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: true,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: serde_rename_all.map(str::to_string),
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend
        .generate_bindings(&api, &make_test_config("dev.example"))
        .expect("generation should succeed");
    files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("NodeContent.java"))
        .expect("NodeContent.java should be generated")
        .content
        .clone()
}

/// Regression for the `super(message)` constructor mismatch: `error_gen/java_error_base.jinja`
/// generates `{{ base_name }}(final String message) { super(message); }` unconditionally, so the
/// root exception class `exception_class.jinja` emits (`{{ class_name }}Exception`, extended
/// directly by every error's base exception) must declare a matching single-`String` constructor.
/// It previously declared only `(int, String)` and `(String, Throwable)`, so every generated error
/// hierarchy failed `javac` with "no suitable constructor found" -- see GH error dispatch notes.
///
/// This asserts the RELATIONAL invariant rather than grepping for the new constructor's text: for
/// every generated class whose constructor body is exactly `super(<param>);` with a single String
/// parameter, the class it `extends` must itself declare a single-String constructor. A text grep
/// for `(final String message)` would pass even if the fix landed on the wrong class, or if a
/// future template introduced the same mismatch under a different class name. ~keep
#[test]
fn every_single_string_super_call_has_a_matching_parent_constructor() {
    let backend = JavaBackend;
    let config = make_test_config("dev.example");
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "load".to_string(),
            rust_path: "test_lib::load".to_string(),
            error_type: Some("XbergError".to_string()),
            ..Default::default()
        }],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "XbergError".to_string(),
            rust_path: "test_lib::XbergError".to_string(),
            variants: vec![ErrorVariant {
                doc_hidden: false,
                name: "LoadError".to_string(),
                error_code: None,
                message_template: Some("load failed".to_string()),
                fields: vec![],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: true,
                is_tuple: false,
                doc: "Load error.".to_string(),
            }],
            original_rust_path: String::new(),
            doc: "Xberg errors.".to_string(),
            methods: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        ..Default::default()
    };

    let files = backend
        .generate_bindings(&api, &config)
        .expect("error hierarchy generation should succeed");

    let class_re = regex::Regex::new(r"class (\w+)(?: extends (\w+))?").unwrap();
    let ctor_re = regex::Regex::new(r"(\w+)\(final String (\w+)\)\s*\{\s*super\((\w+)\);").unwrap();
    let ctor_decl_re = |class: &str| regex::Regex::new(&format!(r"{class}\(final String \w+\)")).unwrap();

    let mut extends: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    let mut content_by_class: std::collections::HashMap<String, String> = std::collections::HashMap::new();

    for file in &files {
        if let Some(caps) = class_re.captures(&file.content) {
            let class_name = caps[1].to_string();
            let parent = caps.get(2).map(|m| m.as_str().to_string());
            extends.insert(class_name.clone(), parent);
            content_by_class.insert(class_name, file.content.clone());
        }
    }

    let mut checked_single_string_super_calls = 0usize;
    for (class_name, content) in &content_by_class {
        for caps in ctor_re.captures_iter(content) {
            let ctor_owner = &caps[1];
            if ctor_owner != class_name {
                continue;
            }
            checked_single_string_super_calls += 1;

            let parent = extends.get(class_name).and_then(|p| p.as_ref()).unwrap_or_else(|| {
                panic!("{class_name} calls super(message) with one String arg but declares no parent class")
            });

            // A parent outside our generated set (e.g. `Exception` itself) is a JDK class whose
            // `(String)` constructor is a documented fact, not something this generator emits --
            // only generated parents are in scope for the relational check.
            let Some(parent_content) = content_by_class.get(parent) else {
                continue;
            };

            assert!(
                ctor_decl_re(parent).is_match(parent_content),
                "{class_name} calls a single-String super(...), but its parent {parent} declares no \
                 single-String constructor:\n{parent_content}"
            );
        }
    }

    assert!(
        checked_single_string_super_calls >= 2,
        "expected to find single-String super() calls in the generated error hierarchy (base \
         exception extending the root exception, and variant exception extending the base), \
         found {checked_single_string_super_calls}"
    );
}

#[path = "backends_java_gen_bindings_test/cases_1.rs"]
mod cases_1;

#[path = "backends_java_gen_bindings_test/cases_2.rs"]
mod cases_2;

#[path = "backends_java_gen_bindings_test/cases_3.rs"]
mod cases_3;

#[path = "backends_java_gen_bindings_test/cases_4.rs"]
mod cases_4;

#[path = "backends_java_gen_bindings_test/cases_5.rs"]
mod cases_5;

#[path = "backends_java_gen_bindings_test/cases_6.rs"]
mod cases_6;

#[path = "backends_java_gen_bindings_test/cases_7.rs"]
mod cases_7;

#[path = "backends_java_gen_bindings_test/cases_8.rs"]
mod cases_8;
