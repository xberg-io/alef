use super::*;

pub(super) fn invalid_coordinate(
    resolved: &ResolvedCrateConfig,
    field: &str,
    value: &str,
    reason: String,
) -> ResolveError {
    ResolveError::InvalidConfig(format!(
        "crate `{}`: {field} value `{value}` is not a valid coordinate: {reason}",
        resolved.name
    ))
}

/// Reject out-of-grammar package coordinates before any generator can splice them into a
/// manifest.
///
/// ~keep This runs inside `resolve_one`, so every command that loads an `alef.toml` is covered by
/// construction. Validating at the point of *use* instead would leave each backend free to skip
/// the check, which is how these coordinates reached `pom.xml` and `.csproj` unvalidated: a
/// `package` of `dev"; System.exit(1); //` was emitted verbatim as a `<groupId>`, and a
/// `namespace` of `My.$(Evil)` became a live MSBuild property expansion in a generated project
/// file.
pub(super) fn validate_package_coordinates(resolved: &ResolvedCrateConfig) -> Result<(), ResolveError> {
    let languages = resolved.effective_languages();
    validate_jvm_coordinates(resolved, &languages)?;
    validate_kotlin_android_coordinates(resolved, &languages)?;
    validate_dotnet_coordinates(resolved, &languages)?;
    validate_swift_coordinates(resolved, &languages)?;
    validate_dart_coordinates(resolved, &languages)?;
    Ok(())
}

/// Reject two `[[crates]]` whose NuGet package IDs collide once case is folded the way NuGet.org
/// itself folds it.
///
/// [`crate::codegen::coordinates::validate_nuget_package_id`]'s own doc comment promises this:
/// "Callers must also check case-insensitive collisions across a workspace." `validate_dotnet_coordinates`
/// (run per crate, inside `resolve_one`) cannot see sibling crates, so this runs once over every
/// resolved crate, the same shape as the `OverlappingOutputPath` check directly above it in
/// [`NewAlefConfig::resolve`] -- two crates publishing `MyLib` and `mylib` would collide on the
/// real registry even though `resolve_one` validates each in isolation and sees no conflict.
pub(super) fn validate_no_nuget_package_id_collisions(resolved: &[ResolvedCrateConfig]) -> Result<(), ResolveError> {
    use crate::codegen::coordinates::nuget_ordinal_fold;

    let mut owners: HashMap<String, Vec<String>> = HashMap::new();
    for cfg in resolved {
        if !cfg.effective_languages().contains(&Language::Csharp) {
            continue;
        }
        let package_id = cfg.nuget_package_id();
        owners
            .entry(nuget_ordinal_fold(&package_id))
            .or_default()
            .push(cfg.name.clone());
    }
    for (fold, crates) in owners {
        if crates.len() > 1 {
            return Err(ResolveError::InvalidConfig(format!(
                "NuGet package ID collision (case-insensitive, fold key `{fold}`): crates {} would publish \
                 indistinguishable package IDs on nuget.org — give each crate a distinct `[crates.csharp] \
                 package_id`",
                crates.join(", ")
            )));
        }
    }
    Ok(())
}

/// `[crates.java].package` is consumed by more than the `java` backend: the plain `kotlin`
/// backend (target `jvm`/`multiplatform`, i.e. *not* `kotlin_android`) reads
/// `config.java_package()` too, and splices it verbatim into emitted `.kt` source --
/// `import {java_package}.{Type}` and `{java_package}.{ClassName}` fully-qualified names in
/// `backends::kotlin::gen_bindings::{emit_client_type_file, generate_jvm}`,
/// `backends::kotlin::gen_mpp::emit_jvm_actual`, and
/// `backends::kotlin::gen_bindings::service_api::generate`. A `languages = ["kotlin"]` crate
/// with no `java`/`kotlin_android` in `languages` reaches every one of those, so the package
/// must be validated even when neither of the other two JVM languages is selected. ~keep
pub(super) fn java_package_is_consumed(languages: &[Language]) -> bool {
    languages.contains(&Language::Java)
        || languages.contains(&Language::Kotlin)
        || languages.contains(&Language::KotlinAndroid)
}

pub(super) fn validate_jvm_coordinates(
    resolved: &ResolvedCrateConfig,
    languages: &[Language],
) -> Result<(), ResolveError> {
    use crate::codegen::coordinates::{validate_java_package, validate_kotlin_package, validate_maven_coordinate};

    let invalid = |field: &str, value: &str, reason: String| invalid_coordinate(resolved, field, value, reason);
    if java_package_is_consumed(languages) {
        let package = resolved.java_package();
        validate_java_package(&package).map_err(|error| invalid("[crates.java].package", &package, error))?;
        // The plain `kotlin` backend splices this same value into `.kt` source (see the
        // `java_package_is_consumed` doc comment), so it must also satisfy the stricter Kotlin
        // grammar whenever that backend is enabled -- Java accepts `dev.fun` (`fun` is not a
        // Java keyword) but Kotlin does not, and `dev.fun` reaching `import dev.fun.Type` in
        // generated Kotlin source fails to compile. ~keep
        if languages.contains(&Language::Kotlin) {
            validate_kotlin_package(&package).map_err(|error| invalid("[crates.java].package", &package, error))?;
        }
    }
    if languages.contains(&Language::Java) || languages.contains(&Language::KotlinAndroid) {
        let group = resolved.java_group_id();
        validate_maven_coordinate("groupId", &group)
            .map_err(|error| invalid("[crates.java].group_id", &group, error))?;
        let artifact = resolved.java_artifact_id();
        validate_maven_coordinate("artifactId", &artifact)
            .map_err(|error| invalid("[crates.java].artifact_id", &artifact, error))?;
    }
    if languages.contains(&Language::Kotlin) {
        let package = resolved.kotlin_package();
        validate_kotlin_package(&package).map_err(|error| invalid("[crates.kotlin].package", &package, error))?;
    }
    Ok(())
}

/// `[crates.kotlin_android]` carries its own `package`/`namespace`/`group_id`/`artifact_id` --
/// distinct config fields from `[crates.java]` and `[crates.kotlin]`, each with its own default
/// (see `backends::kotlin_android::naming`) -- so validating those two tables does not cover
/// this one. All four are genuinely spliced into generated output: `naming::kotlin_package` and
/// `naming::namespace` reach the bundled Kotlin facade's `package` declarations
/// (`backends::kotlin_android::gen_bindings`, `gen_proguard`, `gen_seed_test`) and the AAR's
/// Gradle `namespace = "..."` line, while `naming::aar_group_id`/`naming::aar_artifact_id` reach
/// the Maven publish coordinates in `build.gradle.kts`
/// (`backends::kotlin_android::gen_build_gradle::emit`) and `settings.gradle.kts`
/// (`backends::kotlin_android::gen_settings_gradle`).
pub(super) fn validate_kotlin_android_coordinates(
    resolved: &ResolvedCrateConfig,
    languages: &[Language],
) -> Result<(), ResolveError> {
    use crate::backends::kotlin_android::naming::{aar_artifact_id, aar_group_id, kotlin_package, namespace};
    use crate::codegen::coordinates::{validate_kotlin_package, validate_maven_coordinate};

    if !languages.contains(&Language::KotlinAndroid) {
        return Ok(());
    }
    let invalid = |field: &str, value: &str, reason: String| invalid_coordinate(resolved, field, value, reason);

    let package = kotlin_package(resolved);
    validate_kotlin_package(&package).map_err(|error| invalid("[crates.kotlin_android].package", &package, error))?;

    let android_namespace = namespace(resolved);
    validate_kotlin_package(&android_namespace)
        .map_err(|error| invalid("[crates.kotlin_android].namespace", &android_namespace, error))?;

    let group = aar_group_id(resolved);
    validate_maven_coordinate("groupId", &group)
        .map_err(|error| invalid("[crates.kotlin_android].group_id", &group, error))?;

    let artifact = aar_artifact_id(resolved);
    validate_maven_coordinate("artifactId", &artifact)
        .map_err(|error| invalid("[crates.kotlin_android].artifact_id", &artifact, error))?;

    Ok(())
}

pub(super) fn validate_dotnet_coordinates(
    resolved: &ResolvedCrateConfig,
    languages: &[Language],
) -> Result<(), ResolveError> {
    use crate::codegen::coordinates::{validate_csharp_namespace, validate_nuget_package_id};

    if !languages.contains(&Language::Csharp) {
        return Ok(());
    }
    let invalid = |field: &str, value: &str, reason: String| invalid_coordinate(resolved, field, value, reason);
    let namespace = resolved.csharp_namespace();
    validate_csharp_namespace(&namespace).map_err(|error| invalid("[crates.csharp].namespace", &namespace, error))?;
    let package_id = resolved.nuget_package_id();
    validate_nuget_package_id(&package_id).map_err(|error| invalid("[crates.csharp].package_id", &package_id, error))
}

/// `Package.swift` is executable Swift, and its two coordinates have different grammars.
/// `module_name` becomes a compiled Swift identifier (`import <name>`); `package_name` is a
/// free-form manifest label that published packages routinely write in kebab-case, so it only
/// gets the narrower "cannot break out of the string literal" check.
pub(super) fn validate_swift_coordinates(
    resolved: &ResolvedCrateConfig,
    languages: &[Language],
) -> Result<(), ResolveError> {
    use crate::codegen::coordinates::{validate_swift_module_name, validate_swift_package_name};

    if !languages.contains(&Language::Swift) {
        return Ok(());
    }
    let invalid = |field: &str, value: &str, reason: String| invalid_coordinate(resolved, field, value, reason);
    let module_name = resolved.swift_module();
    validate_swift_module_name(&module_name)
        .map_err(|error| invalid("[crates.swift].module_name", &module_name, error))?;
    let package_name = resolved.swift_package_name();
    validate_swift_package_name(&package_name)
        .map_err(|error| invalid("[crates.swift].package_name", &package_name, error))
}

/// `[crates.dart].pubspec_name` and `[crates.dart].lib_name` are two different grammars:
/// `pubspec_name` is pub.dev's own *package* name, restricted to `lowercase_with_underscores`;
/// `lib_name` is a single Dart import-URI path segment / file basename
/// (`import 'package:{pubspec_name}/{lib_name}.dart'`) that `dart_bridge_class_name` already
/// documents as accepting hyphens (e.g. `"sample-widget"` -> `"SampleWidgetBridge"`), so it gets
/// the looser [`validate_dart_library_name`] rather than the package-name grammar. See that
/// function's doc comment for why reusing the stricter check here would be a backward-
/// incompatible regression, not a tightening.
pub(super) fn validate_dart_coordinates(
    resolved: &ResolvedCrateConfig,
    languages: &[Language],
) -> Result<(), ResolveError> {
    use crate::codegen::coordinates::{validate_dart_library_name, validate_dart_package_name};

    if !languages.contains(&Language::Dart) {
        return Ok(());
    }
    let invalid = |field: &str, value: &str, reason: String| invalid_coordinate(resolved, field, value, reason);
    let pubspec_name = resolved.dart_pubspec_name();
    validate_dart_package_name(&pubspec_name)
        .map_err(|error| invalid("[crates.dart].pubspec_name", &pubspec_name, error))?;
    let library_name = resolved.dart_library_name();
    validate_dart_library_name(&library_name).map_err(|error| invalid("[crates.dart].lib_name", &library_name, error))
}
