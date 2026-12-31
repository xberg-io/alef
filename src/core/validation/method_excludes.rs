use crate::core::config::{Language, ResolvedCrateConfig};

macro_rules! excludes {
    ($section:expr, $field:ident, $name:expr) => {
        $section
            .as_ref()
            .is_some_and(|section| section.$field.iter().any(|excluded| excluded == $name))
    };
}

/// Whether the binding crate of `language` leaves out the method, through the excludes its backend
/// reads. Only Elixir and the JNI-based targets apply `exclude_functions` to methods.
pub(super) fn omits_method(
    config: &ResolvedCrateConfig,
    language: Language,
    type_name: &str,
    method_name: &str,
) -> bool {
    match language {
        Language::Python => excludes!(config.python, exclude_types, type_name),
        Language::Node => excludes!(config.node, exclude_types, type_name),
        Language::Ruby => excludes!(config.ruby, exclude_types, type_name),
        Language::Php => excludes!(config.php, exclude_types, type_name),
        Language::Wasm => excludes!(config.wasm, exclude_types, type_name),
        Language::Dart => excludes!(config.dart, exclude_types, type_name),
        Language::Swift => excludes!(config.swift, exclude_types, type_name),
        Language::Elixir => {
            excludes!(config.elixir, exclude_types, type_name)
                || excludes!(config.elixir, exclude_functions, method_name)
        }
        // These wrap the C library, so only its excludes change what gets compiled. ~keep
        Language::Ffi | Language::C | Language::Go | Language::Java | Language::Csharp | Language::Zig => {
            excludes!(config.ffi, exclude_types, type_name)
        }
        Language::Jni | Language::Kotlin | Language::KotlinAndroid => {
            excludes!(config.ffi, exclude_types, type_name)
                || excludes!(config.kotlin_android, exclude_types, type_name)
                || excludes!(config.jni, exclude_functions, method_name)
                || excludes!(config.kotlin, exclude_functions, method_name)
                || excludes!(config.kotlin_android, exclude_functions, method_name)
        }
        Language::R | Language::Rust | Language::Gleam => false,
    }
}
