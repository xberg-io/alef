//! Tests of the generated `build.gradle.kts`.

use super::project::render_build_gradle;
use crate::core::config::ResolvedCrateConfig;
use crate::e2e::config::E2eConfig;

/// Registry mode joins the group (`kotlin_pkg_id`) and artifactId (`pkg_name`)
/// into a single `group:artifact:version` coordinate.
#[test]
fn registry_dep_uses_group_artifact_version_coordinate() {
    let out = render_build_gradle(
        "sample_router-kotlin",
        "dev.sample_router",
        "0.15.6-rc.3",
        crate::e2e::config::DependencyMode::Registry,
        false,
        false,
        "../../test_documents",
    );
    assert!(
        out.contains(r#"testImplementation("dev.sample_router:sample_router-kotlin:0.15.6-rc.3")"#),
        "expected single-group maven coordinate, got:\n{out}"
    );
}

/// Regression: a `pkg_name` that already embeds the group must NOT have the
/// group prepended a second time (previously produced the unresolvable
/// `dev.sample_project:dev.sample_project:sample_project:<version>` coordinate).
#[test]
fn registry_dep_does_not_double_the_group_prefix() {
    let out = render_build_gradle(
        "dev.sample_router:sample_router-kotlin",
        "dev.sample_router",
        "0.15.6-rc.3",
        crate::e2e::config::DependencyMode::Registry,
        false,
        false,
        "../../test_documents",
    );
    assert!(
        out.contains(r#"testImplementation("dev.sample_router:sample_router-kotlin:0.15.6-rc.3")"#),
        "group must not be doubled, got:\n{out}"
    );
    assert!(
        !out.contains("dev.sample_router:dev.sample_router"),
        "doubled group must never appear, got:\n{out}"
    );
}

/// Local mode resolves the built jar by its filesystem base name (the
/// kotlin binding's `rootProject.name`, passed as `pkg_name` in local mode),
/// independent of the published Maven artifactId.
#[test]
fn local_dep_references_built_jar_by_base_name() {
    let out = render_build_gradle(
        "sample_router",
        "dev.sample_router",
        "0.15.6-rc.3",
        crate::e2e::config::DependencyMode::Local,
        false,
        false,
        "../../test_documents",
    );
    assert!(
        out.contains("packages/kotlin/build/libs/sample_router-0.15.6-rc.3.jar"),
        "expected local jar reference, got:\n{out}"
    );
}

/// Regression: the test-documents directory name in the generated `workingDir` must
/// come from `E2eConfig::test_documents_dir` (via `test_documents_relative_from`), not
/// a hard-coded `"test_documents"` literal -- see CLAUDE.md's `project-agnostic-codegen`
/// rule. A consumer that configures a non-default `test_documents_dir` must see that
/// name reflected in the generated build.gradle.kts. Mirrors the kotlin_android
/// regression (`kotlin_android::project::build_gradle_local_mode_working_dir_uses_configured_test_documents_dir`).
#[test]
fn build_gradle_working_dir_uses_configured_test_documents_dir() {
    use crate::e2e::codegen::E2eCodegen;

    let config = ResolvedCrateConfig::default();
    let e2e_config = E2eConfig {
        test_documents_dir: "fixture_files".to_string(),
        ..E2eConfig::default()
    };

    let files = super::KotlinE2eCodegen
        .generate(&[], &e2e_config, &config, &[], &[], &[], &[])
        .expect("kotlin e2e generation succeeds on an empty fixture set");

    let build_gradle = files
        .iter()
        .find(|f| f.path.ends_with("build.gradle.kts"))
        .expect("build.gradle.kts must be generated");
    assert!(
        build_gradle.content.contains("../../fixture_files"),
        "workingDir must resolve the configured test_documents_dir, got:\n{}",
        build_gradle.content
    );
    assert!(
        !build_gradle.content.contains("../../test_documents"),
        "must not hard-code the literal `test_documents`, got:\n{}",
        build_gradle.content
    );
}

/// Regression: when HTTP fixtures are present the generated `MockServerListener`
/// implements `LauncherSessionListener`, referencing
/// `org.junit.platform.launcher.{LauncherSession, LauncherSessionListener}` as
/// compile-time symbols. Without `junit-platform-launcher` on the test
/// classpath, Kotlin compilation fails with "Unresolved reference 'launcher'".
#[test]
fn build_gradle_kotlin_declares_junit_platform_launcher_when_http_fixtures_present() {
    let out = render_build_gradle(
        "sample_project-kotlin",
        "dev.sample_project",
        "0.1.0",
        crate::e2e::config::DependencyMode::Local,
        false,
        true,
        "../../test_documents",
    );
    assert!(
        out.contains(r#"testImplementation("org.junit.platform:junit-platform-launcher:"#),
        "build.gradle.kts must declare junit-platform-launcher when HTTP fixtures are present, got:\n{out}"
    );
}

/// Regression: without HTTP fixtures, `MockServerListener` is never emitted, so
/// the launcher dependency is unnecessary weight and must be omitted.
#[test]
fn build_gradle_kotlin_omits_junit_platform_launcher_without_http_fixtures() {
    let out = render_build_gradle(
        "sample_project-kotlin",
        "dev.sample_project",
        "0.1.0",
        crate::e2e::config::DependencyMode::Local,
        false,
        false,
        "../../test_documents",
    );
    assert!(
        !out.contains("junit-platform-launcher"),
        "build.gradle.kts must not declare junit-platform-launcher without HTTP fixtures, got:\n{out}"
    );
}
