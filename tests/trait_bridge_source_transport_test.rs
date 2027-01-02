use alef::backends::{jni::JniBackend, kotlin::KotlinBackend, kotlin_android::KotlinAndroidBackend};
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn validator_config(source: &str) -> ResolvedCrateConfig {
    resolve(&validator_toml(source))
}

fn resolve(toml: &str) -> ResolvedCrateConfig {
    toml::from_str::<NewAlefConfig>(toml)
        .unwrap()
        .resolve()
        .unwrap()
        .remove(0)
}

fn validator_toml(source: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["kotlin", "kotlin_android", "jni"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]
error_type = "ValidatorError"
error_constructor = "demo::ValidatorError::Callback {{ message: {{msg}}, source: {source} }}"

[crates.package_metadata]
repository = "https://github.com/example/demo"
license = "MIT"
authors = ["Example"]

[crates.kotlin]
package = "dev.sample"
ffi_style = "jni"

[crates.kotlin_android]
package = "dev.sample"
namespace = "dev.sample"

[[crates.trait_bridges]]
trait_name = "Validator"
super_trait = "Plugin"
registry_getter = "demo::validators"
register_fn = "register_validator"
"#
    )
}

/// `toml` without `kotlin_android`, whose source set the desktop Kotlin backend would leave to it.
fn desktop(toml: &str) -> ResolvedCrateConfig {
    resolve(
        &toml
            .replace(r#"["kotlin", "kotlin_android", "jni"]"#, r#"["kotlin", "ffi"]"#)
            .replace(
                "[crates.kotlin_android]\npackage = \"dev.sample\"\nnamespace = \"dev.sample\"\n",
                "",
            ),
    )
}

/// The config each Kotlin backend generates its sources from.
fn config_for(backend: &dyn Backend, source: &str) -> ResolvedCrateConfig {
    match backend.name() {
        "kotlin" => desktop(&validator_toml(source)),
        _ => validator_config(source),
    }
}

fn validator_api() -> ApiSurface {
    ApiSurface {
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "Validator".into(),
            rust_path: "demo::Validator".into(),
            is_trait: true,
            is_opaque: true,
            methods: vec![MethodDef {
                name: "validate".into(),
                return_type: TypeRef::String,
                receiver: Some(ReceiverKind::Ref),
                error_type: Some("ValidatorError".into()),
                is_async: true,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generated_file(backend: &dyn Backend, api: &ApiSurface, config: &ResolvedCrateConfig, name: &str) -> String {
    backend
        .generate_bindings(api, config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with(name))
        .unwrap_or_else(|| panic!("{backend} must generate {name}", backend = backend.name()))
        .content
}

#[test]
fn python_only_source_constructor_preserves_kotlin_and_jni_diagnostics() {
    let api = validator_api();
    let scoped = validator_config("{python_source}");
    let legacy = validator_config("None");

    for backend in [&KotlinBackend as &dyn Backend, &KotlinAndroidBackend] {
        let file = "ValidatorJniDispatcher.kt";
        let output = generated_file(backend, &api, &config_for(backend, "{python_source}"), file);
        assert_eq!(
            output,
            generated_file(backend, &api, &config_for(backend, "None"), file)
        );
        assert!(
            output.contains("mapper.writeValueAsString(mapOf(\"err\" to (t.message ?: t.toString())))"),
            "{} must serialize the original Throwable diagnostic",
            backend.name()
        );
    }

    let output = generated_file(&JniBackend, &api, &scoped, "lib.rs");
    assert!(output.contains("source: None"), "JNI must supply no Python source");
    assert!(
        !output.contains("JniHostException"),
        "JNI must keep the JSON error path"
    );
    assert_eq!(output, generated_file(&JniBackend, &api, &legacy, "lib.rs"));
}

#[test]
fn shared_source_constructor_preserves_jvm_exception_transport() {
    let api = validator_api();
    let config = validator_config("{source}");

    for backend in [&KotlinBackend as &dyn Backend, &KotlinAndroidBackend] {
        let output = generated_file(
            backend,
            &api,
            &config_for(backend, "{source}"),
            "ValidatorJniDispatcher.kt",
        );
        assert!(
            output.contains("runBlocking { runCatching { impl.validate("),
            "{} must let callback exceptions cross into JNI",
            backend.name()
        );
        assert!(!output.contains("catch (t: Throwable)"), "Throwable must reach JNI");
    }

    let output = generated_file(&JniBackend, &api, &config, "lib.rs");
    assert!(
        output.contains("e.into_host_source()"),
        "JNI must retain the captured Throwable"
    );
    assert!(
        output.contains("env.throw(&exception.0)"),
        "JNI must rethrow the captured Throwable"
    );
}

#[test]
fn kotlin_jni_mode_emits_the_interface_and_registration_object_the_dispatcher_needs() {
    let config = desktop(&validator_toml("err.into()"));
    let api = validator_api();

    let exception = generated_file(&KotlinBackend, &api, &config, "DemoBridgeException.kt");
    assert!(exception.contains("class DemoBridgeException"), "{exception}");
    let interface = generated_file(&KotlinBackend, &api, &config, "IValidator.kt");
    assert!(interface.contains("interface IValidator"), "{interface}");
    let bridge = generated_file(&KotlinBackend, &api, &config, "ValidatorBridge.kt");
    assert!(
        bridge.contains("nativeRegisterValidator(ValidatorJniDispatcher(impl))"),
        "{bridge}"
    );
}

#[test]
fn kotlin_jni_mode_leaves_out_a_bridge_it_declares_no_external_for() {
    let toml = validator_toml("err.into()") + "exclude_languages = [\"kotlin_android\"]\n";

    let files = KotlinBackend
        .generate_bindings(&validator_api(), &desktop(&toml))
        .unwrap();

    let orphans: Vec<_> = files
        .iter()
        .filter(|file| file.content.contains("IValidator"))
        .map(|file| &file.path)
        .collect();
    assert!(orphans.is_empty(), "{orphans:?}");
}

#[test]
fn kotlin_jni_mode_declares_the_types_a_trait_signature_names() {
    let mut api = validator_api();
    api.types[0].methods[0].params = vec![ParamDef {
        name: "document".into(),
        ty: TypeRef::Named("Document".into()),
        ..Default::default()
    }];
    api.types[0].methods[0].return_type = TypeRef::Named("Mode".into());
    api.types.push(TypeDef {
        name: "Document".into(),
        rust_path: "demo::Document".into(),
        fields: vec![FieldDef {
            name: "text".into(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        has_serde: true,
        ..Default::default()
    });
    api.enums.push(EnumDef {
        name: "Mode".into(),
        rust_path: "demo::Mode".into(),
        variants: vec![EnumVariant {
            name: "Fast".into(),
            ..Default::default()
        }],
        has_serde: true,
        ..Default::default()
    });
    let config = desktop(&validator_toml("err.into()"));

    let document = generated_file(&KotlinBackend, &api, &config, "Document.kt");
    assert!(document.contains("data class Document"), "{document}");
    let mode = generated_file(&KotlinBackend, &api, &config, "Mode.kt");
    assert!(mode.contains("enum class Mode"), "{mode}");
}
