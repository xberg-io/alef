use super::*;

#[test]
fn test_render_csharp_csproj_rid_comment_matches_thin_meta_package_reality() {
    let config = test_config();
    let content = render_csharp_csproj(&config, "1.2.3");

    assert!(
        !content.contains("Native asset resolution at consumer build time is driven by the\n         `runtimes/<rid>/native/` payload baked into the NuGet package"),
        "the RID comment must not claim this package embeds runtimes/<rid>/native/ payload — \
         the surrounding csproj is explicitly a thin meta-package that carries none: {content}"
    );
    assert!(
        content.contains("RID-fallback graph"),
        "the RID comment must describe NuGet's RID-fallback graph as the real resolution mechanism: {content}"
    );
}

#[test]
fn test_render_csharp_csproj_is_thin_meta_package() {
    let config = test_config();
    let content = render_csharp_csproj(&config, "1.2.3");
    assert!(
        !content.contains(r#"Include="runtimes/**""#),
        "meta csproj must NOT pack the fat runtimes/** payload (413 regression): {content}"
    );
    assert!(
        content.contains(r#"Include="runtime.json" Pack="true" PackagePath="/" Condition="Exists('runtime.json')""#),
        "meta csproj must pack the thin runtime.json RID-fallback graph: {content}"
    );
    assert!(
        content.contains(r#"<Target Name="RequireRuntimeJson" BeforeTargets="Pack">"#),
        "meta csproj must hard-error if runtime.json is missing before pack: {content}"
    );
    // so ../../../LICENSE correctly reaches the workspace root.
    assert!(
        content.contains(r#"Include="../../../LICENSE""#),
        "LICENSE path must be ../../../LICENSE to reach workspace root: {content}"
    );
    assert!(
        content.contains("<Version>1.2.3</Version>"),
        "version must be substituted: {content}"
    );
}

#[test]
fn test_render_csharp_csproj_stamps_assembly_version_properties() {
    let config = test_config();
    let content = render_csharp_csproj(&config, "1.9.0-rc.48");

    assert!(
        content.contains("<Version>1.9.0-rc.48</Version>"),
        "Version must carry the full SemVer including prerelease: {content}"
    );
    assert!(
        content.contains("<InformationalVersion>1.9.0-rc.48</InformationalVersion>"),
        "InformationalVersion must carry the full SemVer for diagnostics: {content}"
    );

    assert!(
        content.contains("<AssemblyVersion>1.9.0.0</AssemblyVersion>"),
        "AssemblyVersion must be a 4-component numeric (prerelease stripped): {content}"
    );
    assert!(
        content.contains("<FileVersion>1.9.0.0</FileVersion>"),
        "FileVersion must be a 4-component numeric (prerelease stripped): {content}"
    );

    assert!(
        !content.contains("0.0.0.0"),
        "no version property may be 0.0.0.0: {content}"
    );
}

#[test]
fn test_render_csharp_csproj_advertises_all_published_runtime_identifiers() {
    let config = test_config();
    let content = render_csharp_csproj(&config, "1.9.0-rc.48");

    for rid in ["win-x64", "win-arm64", "linux-x64", "linux-arm64", "osx-arm64"] {
        assert!(
            content.contains(rid),
            "RuntimeIdentifiers must include {rid}: {content}"
        );
    }
    assert!(
        !content.contains("osx-x64"),
        "Intel macOS must not be in the default RuntimeIdentifiers: {content}"
    );
    assert!(
        content.contains("<RuntimeIdentifiers>"),
        "csproj must declare <RuntimeIdentifiers> (plural) for multi-RID packaging: {content}"
    );
    assert!(
        content.contains("<PlatformTarget>AnyCPU</PlatformTarget>"),
        "managed assembly must be AnyCPU so PE Machine header stays processor-neutral: {content}"
    );
    assert!(
        !content.contains("<RuntimeIdentifier Condition="),
        "package csproj must NOT use conditional singular <RuntimeIdentifier> (forces runtime-specific build): {content}"
    );
}

#[test]
fn test_scaffold_csharp_emits_runtime_json_template() {
    let config = test_config();
    let api = test_api();
    let all_files = scaffold(&api, &config, &[Language::Csharp]).unwrap();
    let files = language_files(&all_files);
    let template = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("runtime.json.template"))
        .expect("C# scaffold must emit runtime.json.template so CI can render runtime.json before pack");

    assert_eq!(
        template.path,
        PathBuf::from("packages/csharp/MyLib/runtime.json.template"),
        "runtime.json.template must sit beside the csproj so the RequireRuntimeJson target finds it"
    );
    assert!(
        !template.generated_header,
        "runtime.json.template must be scaffold-once (no DO NOT EDIT header — it is JSON)"
    );
    assert!(
        template.content.contains("{{VERSION}}"),
        "template must keep the literal version placeholder for CI substitution: {}",
        template.content
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&template.content).expect("runtime.json.template must be valid JSON");
    let runtimes = parsed["runtimes"]
        .as_object()
        .expect("runtime.json must have a runtimes object");

    // Each enabled glibc/windows/macos RID pulls in its per-RID native package pinned
    // to the placeholder. Assert against the actual package id so the test tracks config.
    for rid in ["win-x64", "win-arm64", "linux-x64", "linux-arm64", "osx-arm64"] {
        let rid_entry = runtimes[rid]
            .as_object()
            .unwrap_or_else(|| panic!("RID {rid} entry must be an object"));
        assert_eq!(
            rid_entry.len(),
            1,
            "RID {rid} must map exactly one package id: {}",
            template.content
        );
        let (package_id, dependencies) = rid_entry.iter().next().unwrap();
        let expected_dependency = format!("{package_id}.runtime.{rid}");
        assert_eq!(
            dependencies.get(&expected_dependency).and_then(|value| value.as_str()),
            Some("{{VERSION}}"),
            "RID {rid} must depend on {expected_dependency} pinned to the version placeholder: {}",
            template.content
        );
    }

    // musl RIDs ship no native package of their own; they fall back to the glibc asset.
    assert_eq!(
        runtimes["linux-musl-x64"]["#import"][0].as_str(),
        Some("linux-x64"),
        "linux-musl-x64 must #import linux-x64: {}",
        template.content
    );
    assert_eq!(
        runtimes["linux-musl-arm64"]["#import"][0].as_str(),
        Some("linux-arm64"),
        "linux-musl-arm64 must #import linux-arm64: {}",
        template.content
    );
}

#[test]
fn test_scaffold_csharp_emits_runtime_project_for_meta_split() {
    let config = test_config();
    let api = test_api();
    let all_files = scaffold(&api, &config, &[Language::Csharp]).unwrap();
    let files = language_files(&all_files);
    let runtime = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".Runtime.csproj"))
        .expect("C# scaffold must emit the native-only .Runtime project (native half of the meta+runtime split)");

    assert_eq!(
        runtime.path,
        PathBuf::from("packages/csharp/MyLib.Runtime/MyLib.Runtime.csproj"),
        "runtime project must be the sibling ../<Namespace>.Runtime the meta csproj references"
    );
    assert!(
        !runtime.generated_header,
        "runtime csproj must be scaffold-once (generated_header = false)"
    );
}

#[test]
fn test_render_csharp_runtime_csproj_is_native_only_per_rid_package() {
    let config = test_config();
    let content = render_csharp_runtime_csproj(&config, "1.9.0-rc.48");

    // PackageId is parameterized per RID so one project packs every enabled RID.
    assert!(
        content.contains("<PackageId>MyLib.runtime.$(PublishedRID)</PackageId>"),
        "runtime package id must be <PackageId>.runtime.$(PublishedRID): {content}"
    );
    assert!(
        content.contains("<PublishedRID Condition=\"'$(PublishedRID)' == ''\">"),
        "runtime csproj must default PublishedRID so a bare pack still evaluates: {content}"
    );
    // Native payload comes from the meta package's staged runtimes/ dir.
    assert!(
        content.contains(
            r#"Include="../MyLib/runtimes/$(PublishedRID)/native/**" Pack="true" PackagePath="runtimes/$(PublishedRID)/native/""#
        ),
        "runtime csproj must pack the meta package's staged native payload under runtimes/<rid>/native/: {content}"
    );
    // Native-only: no managed assembly, deps suppressed, NU5128 tolerated.
    assert!(
        content.contains("<IncludeBuildOutput>false</IncludeBuildOutput>"),
        "runtime package must not ship a managed assembly: {content}"
    );
    assert!(
        content.contains("NU5128"),
        "runtime csproj must suppress the native-only NU5128 warning: {content}"
    );
    // Hard-error guard so an empty native payload fails the pack loudly.
    assert!(
        content.contains(r#"<Target Name="RequireRuntimeAssets" BeforeTargets="Pack">"#),
        "runtime csproj must guard against packing without staged natives: {content}"
    );
    assert!(
        content.contains("<Version>1.9.0-rc.48</Version>"),
        "runtime version must be substituted: {content}"
    );
    assert!(
        content.contains(r#"Include="../../../LICENSE""#),
        "runtime project sits at the same depth as the meta package, so LICENSE is ../../../LICENSE: {content}"
    );
}

#[test]
fn test_ruby_cargo_machete_rb_sys_only() {
    use crate::core::ir::*;

    let config = test_config_from_toml(
        r#"
[crates.ruby]
gem_name = "test_lib"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        crate_name: "test-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
        unresolved_modules: Vec::new(),
    };

    let result = crate::scaffold::languages::scaffold_ruby_cargo(&api, &config);
    assert!(result.is_ok(), "scaffold_ruby_cargo should succeed");

    let files = result.unwrap();
    let cargo_toml_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("Cargo.toml"))
        .expect("Should generate Cargo.toml");

    let content = &cargo_toml_file.content;

    assert!(
        content.contains("[package.metadata.cargo-machete]"),
        "Should contain [package.metadata.cargo-machete] section; got:\n{}",
        content
    );

    assert!(
        content.contains("ignored = [\"rb-sys\"]"),
        "Should ignore only rb-sys (pinned for mingw sysroot bug but used transitively through Magnus); got:\n{}",
        content
    );

    let ignored_section = content
        .split("[package.metadata.cargo-machete]")
        .nth(1)
        .and_then(|s| s.split("[lib]").next())
        .unwrap_or("");

    assert!(
        !ignored_section.contains("\"tokio\""),
        "tokio should not be in ignored list (now directly used by NIF code); got:\n{}",
        ignored_section
    );
    assert!(
        !ignored_section.contains("\"async-trait\""),
        "async-trait should not be in ignored list (now directly used by NIF code); got:\n{}",
        ignored_section
    );
    assert!(
        !ignored_section.contains("\"futures\""),
        "futures should not be in ignored list (now directly used by NIF code); got:\n{}",
        ignored_section
    );
    assert!(
        !ignored_section.contains("\"ahash\""),
        "ahash should not be in ignored list (now directly used by NIF code); got:\n{}",
        ignored_section
    );
}
