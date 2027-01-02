//! `ffi_style = "jni"` Kotlin beside `kotlin_android`: both resolve to the Android source set, and
//! generation fails when two backends emit one path with different content.

use alef::backends::{kotlin::KotlinBackend, kotlin_android::KotlinAndroidBackend};
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, MethodDef, ParamDef, ReceiverKind, TypeDef,
    TypeRef,
};

fn config(languages: &str, extra: &str) -> ResolvedCrateConfig {
    let toml = format!(
        r#"
[workspace]
languages = [{languages}]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.kotlin]
package = "dev.sample"
ffi_style = "jni"
{extra}"#
    );
    toml::from_str::<NewAlefConfig>(&toml)
        .unwrap()
        .resolve()
        .unwrap()
        .remove(0)
}

/// A client whose method takes a data class and returns an enum, and a trait a config may bridge.
fn client_api() -> ApiSurface {
    let field = |name: &str, ty: TypeRef| FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    };
    let data = |name: &str, fields: Vec<FieldDef>| TypeDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        fields,
        has_serde: true,
        ..Default::default()
    };
    ApiSurface {
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            TypeDef {
                name: "Validator".into(),
                rust_path: "demo::Validator".into(),
                is_trait: true,
                is_opaque: true,
                methods: vec![MethodDef {
                    name: "validate".into(),
                    return_type: TypeRef::String,
                    receiver: Some(ReceiverKind::Ref),
                    ..Default::default()
                }],
                ..Default::default()
            },
            data(
                "Document",
                vec![
                    field("text", TypeRef::String),
                    field("secret", TypeRef::Named("Secret".into())),
                ],
            ),
            data("Secret", vec![field("value", TypeRef::String)]),
            TypeDef {
                name: "Client".into(),
                rust_path: "demo::Client".into(),
                is_opaque: true,
                methods: vec![MethodDef {
                    name: "classify".into(),
                    params: vec![ParamDef {
                        name: "document".into(),
                        ty: TypeRef::Named("Document".into()),
                        ..Default::default()
                    }],
                    return_type: TypeRef::Named("Mode".into()),
                    receiver: Some(ReceiverKind::Ref),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        enums: vec![EnumDef {
            name: "Mode".into(),
            rust_path: "demo::Mode".into(),
            variants: vec![EnumVariant {
                name: "Fast".into(),
                ..Default::default()
            }],
            has_serde: true,
            ..Default::default()
        }],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "DemoError".into(),
            rust_path: "demo::DemoError".into(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                name: "Rejected".into(),
                fields: vec![field("document", TypeRef::Named("Document".into()))],
                ..Default::default()
            }],
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        ..Default::default()
    }
}

#[test]
fn desktop_jni_mode_emits_the_typed_error_classes_the_native_layer_throws() {
    let files = generate(&KotlinBackend, &config(r#""kotlin""#, ""));
    let content = |name: &str| {
        files
            .iter()
            .find(|file| file.path.file_name().is_some_and(|file| file == name))
            .unwrap_or_else(|| panic!("{name} is not generated"))
            .content
            .clone()
    };
    let error = content("DemoError.kt");
    assert!(
        error.contains("sealed class DemoError(message: String) : DemoBridgeException(message)"),
        "{error}"
    );
    assert!(error.contains("fun demoErrorFromNative("), "{error}");
    let exception = content("DemoBridgeException.kt");
    assert!(
        exception.contains("\"DemoError\" -> demoErrorFromNative(kind, fields)"),
        "{exception}"
    );
    content("DemoBridgeJson.kt");
    content("Document.kt");
}

fn generate(backend: &dyn Backend, config: &ResolvedCrateConfig) -> Vec<GeneratedFile> {
    backend.generate_bindings(&client_api(), config).unwrap()
}

#[test]
fn jni_kotlin_and_kotlin_android_never_disagree_about_a_file() {
    let config = config(
        r#""kotlin", "kotlin_android", "jni""#,
        // `exclude_types` of `[crates.kotlin]` is one way the two backends see different surfaces.
        "exclude_types = [\"Secret\"]\n\
         [crates.kotlin_android]\npackage = \"dev.sample\"\n\
         [[crates.trait_bridges]]\ntrait_name = \"Validator\"\nsuper_trait = \"Plugin\"\n\
         register_fn = \"register_validator\"\n",
    );
    let android = generate(&KotlinAndroidBackend, &config);

    let conflicting: Vec<_> = generate(&KotlinBackend, &config)
        .into_iter()
        .filter(|file| {
            android
                .iter()
                .any(|other| other.path == file.path && other.content != file.content)
        })
        .map(|file| file.path)
        .collect();

    assert!(conflicting.is_empty(), "{conflicting:?}");
    assert!(
        android.iter().any(|file| file.path.ends_with("DefaultClient.kt")),
        "the Android backend owns the client"
    );
}

#[test]
fn jni_kotlin_alone_declares_the_types_its_client_names() {
    let files = generate(&KotlinBackend, &config(r#""kotlin", "ffi""#, ""));

    for name in ["DefaultClient.kt", "Document.kt", "Secret.kt", "Mode.kt"] {
        assert!(files.iter().any(|file| file.path.ends_with(name)), "{name} is missing");
    }
}
