use super::resolve_workspace_root;
use super::validate_intel_macos::validate_intel_macos_leftovers;
use crate::backends::php::layout::{php_package_psr4_target, php_psr4_target};
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::extras::Language;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Validate that all package manifests are ready for publishing.
///
/// Checks:
/// - All required package directories exist
/// - Key manifest files are present (pyproject.toml, package.json, gemspec, etc.)
/// - Cargo.toml version can be read
pub fn validate(config: &ResolvedCrateConfig, languages: &[Language]) -> Result<Vec<String>> {
    let mut issues = Vec::new();
    let workspace_root = resolve_workspace_root(config);
    let workspace_path = Path::new(&workspace_root);

    if config.resolved_version().is_none() {
        issues.push(format!("cannot read version from {}", config.version_from));
    }

    for &lang in languages {
        let pkg_dir = config.package_dir(lang);
        let pkg_path = workspace_path.join(&pkg_dir);

        if matches!(lang, Language::Rust | Language::Ffi | Language::Jni) {
            continue;
        }

        if !pkg_path.exists() {
            issues.push(format!("{lang}: package directory {pkg_dir} does not exist"));
            continue;
        }

        let expected_files: Vec<&str> = match lang {
            Language::Python => vec!["pyproject.toml"],
            Language::Node => vec!["package.json"],
            Language::Ruby => vec![],
            // ~keep PHP has NO package-local manifest to require. `scaffold_php` emits exactly one
            // `composer.json` per layout (c159e2dc0), and the layout a real consumer resolves is
            // always the co-located one: that branch keys off `output_paths.contains_key("php")`,
            // and `resolve_output_paths` inserts an entry for every ENABLED language, so the key is
            // present whenever php is enabled -- which `resolve_languages` requires before php can
            // be generated at all. Requiring `{pkg_dir}/composer.json` here therefore reported a
            // file the generator no longer writes: it failed every repository that had been
            // regenerated since c159e2dc0, and passed only where a pre-c159e2dc0 leftover happened
            // to survive. The manifest that does exist is the repository-root one, and
            // `validate_php_manifests` is what checks it.
            Language::Php => vec![],
            Language::Elixir => vec!["mix.exs"],
            Language::Go => vec!["go.mod"],
            Language::Java => vec!["pom.xml"],
            Language::Csharp => vec![],
            Language::Wasm => vec![],
            Language::R => vec!["DESCRIPTION"],
            Language::Kotlin => vec!["build.gradle.kts"],
            Language::Gleam => vec!["gleam.toml"],
            Language::Zig => vec!["build.zig"],
            Language::Dart => vec!["pubspec.yaml"],
            Language::Swift => vec!["Package.swift"],
            _ => vec![],
        };

        for file in expected_files {
            if !pkg_path.join(file).exists() {
                issues.push(format!("{lang}: missing {pkg_dir}/{file}"));
            }
        }

        if lang == Language::Ruby {
            validate_ruby_gemspecs(&pkg_path, &pkg_dir, &mut issues);
        }
        validate_language_manifest(config, lang, workspace_path, &pkg_dir, &pkg_path, &mut issues);
        validate_intel_macos_leftovers(lang, &pkg_dir, &pkg_path, &mut issues);
    }

    Ok(issues)
}

fn validate_language_manifest(
    config: &ResolvedCrateConfig,
    lang: Language,
    workspace_root: &Path,
    pkg_dir: &str,
    pkg_path: &Path,
    issues: &mut Vec<String>,
) {
    match lang {
        Language::Elixir => validate_elixir_manifest(config, pkg_dir, pkg_path, issues),
        Language::Php => validate_php_manifests(config, pkg_dir, pkg_path, workspace_root, issues),
        Language::Csharp => validate_csharp_project(config, workspace_root, pkg_dir, issues),
        Language::Go => validate_go_module(config, pkg_dir, pkg_path, issues),
        Language::Java => validate_java_manifest(config, pkg_dir, pkg_path, issues),
        Language::Dart => validate_dart_manifest(config, pkg_dir, pkg_path, issues),
        Language::Swift => validate_swift_manifest(pkg_dir, pkg_path, issues),
        Language::Zig => validate_zig_manifest(config, pkg_dir, pkg_path, issues),
        Language::Node => validate_node_workspace(pkg_dir, pkg_path, workspace_root, issues),
        _ => {}
    }
}

fn validate_elixir_manifest(config: &ResolvedCrateConfig, pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let mix_path = pkg_path.join("mix.exs");
    let Ok(content) = std::fs::read_to_string(&mix_path) else {
        return;
    };
    let expected = elixir_nif_targets(config);
    if parse_mix_nif_targets(&content).as_deref() != Some(expected.as_slice()) {
        issues.push(format!(
            "elixir: {pkg_dir}/mix.exs rustler_crates targets must match configured nif_targets: {targets}",
            targets = expected.join(" ")
        ));
    }
}

/// Extract the `rustler_crates` NIF target list from a `mix.exs`.
///
/// The Elixir scaffold renders the list as a multi-line list of quoted strings
/// (`targets: [\n  "aarch64-apple-darwin",\n  ...\n]`), so a literal comparison against a
/// single-line `~w(...)` sigil never matches generated output. Both spellings are accepted
/// here: the sigil form still appears in hand-maintained manifests predating the scaffold.
fn parse_mix_nif_targets(content: &str) -> Option<Vec<String>> {
    let after_crates = content.split_once("rustler_crates")?.1;
    let after_targets = after_crates.split_once("targets:")?.1.trim_start();

    if let Some(sigil_body) = after_targets.strip_prefix("~w(") {
        let inner = sigil_body.split_once(')')?.0;
        return Some(inner.split_whitespace().map(str::to_string).collect());
    }

    let list_body = after_targets.strip_prefix('[')?;
    let inner = list_body.split_once(']')?.0;
    Some(
        inner
            .split(',')
            .map(|entry| entry.trim().trim_matches('"').to_string())
            .filter(|entry| !entry.is_empty())
            .collect(),
    )
}

/// Validate the `composer.json` a PHP layout actually has, plus any package-local manifest that
/// is still on disk.
///
/// ~keep The repository-root manifest is read FIRST and checked unconditionally. This function
/// used to bail out early when `{pkg_dir}/composer.json` could not be read, and since
/// `scaffold_php` stopped emitting that file for the co-located layout (c159e2dc0) -- the only
/// layout a real consumer resolves -- every check below that early `return` silently never ran:
/// the missing-root report, the root PSR-4 check, and the root/package metadata comparison alike.
/// The root manifest is the published package (Packagist reads the repository root), so it is the
/// one this must never skip.
///
/// The package-local block stays conditional on the file being present, and that is not the same
/// dead branch: the co-located layout genuinely has nothing there to check -- the classes live in
/// `pkg_dir` itself, the root manifest autoloads them directly, and `php_package_psr4_target`
/// returns `None` by design -- while a nested class directory (`[crates.php.stubs] output` under
/// `pkg_dir`) does have a package-local manifest worth validating.
fn validate_php_manifests(
    config: &ResolvedCrateConfig,
    pkg_dir: &str,
    pkg_path: &Path,
    workspace_root: &Path,
    issues: &mut Vec<String>,
) {
    let root_manifest = workspace_root.join("composer.json");
    let Ok(root_json) = read_json(&root_manifest) else {
        issues.push("php: missing root composer.json".to_string());
        return;
    };

    let expected_root_psr4 = php_psr4_target(config);
    if psr4_path(&root_json) != Some(expected_root_psr4.as_str()) {
        issues.push(format!(
            "php: root composer.json PSR-4 path must be {expected_root_psr4}"
        ));
    }

    let package_manifest = pkg_path.join("composer.json");
    let Ok(package_json) = read_json(&package_manifest) else {
        return;
    };

    if let Some(expected_package_psr4) = php_package_psr4_target(config, pkg_dir)
        && psr4_path(&package_json) != Some(expected_package_psr4.as_str())
    {
        issues.push(format!(
            "php: {pkg_dir}/composer.json PSR-4 path must be {expected_package_psr4}"
        ));
    }

    let mut package_without_autoload = package_json.clone();
    let mut root_without_autoload = root_json.clone();
    if let Some(obj) = package_without_autoload.as_object_mut() {
        obj.remove("autoload");
    }
    if let Some(obj) = root_without_autoload.as_object_mut() {
        obj.remove("autoload");
    }
    if package_without_autoload != root_without_autoload {
        issues.push(format!(
            "php: root composer.json metadata must stay in sync with {pkg_dir}/composer.json"
        ));
    }
}

fn validate_csharp_project(
    config: &ResolvedCrateConfig,
    workspace_root: &Path,
    pkg_dir: &str,
    issues: &mut Vec<String>,
) {
    let namespace = config.csharp_namespace();
    let configured_project_file = config
        .project_file_for_language(Language::Csharp)
        .map(PathBuf::from)
        .filter(|path| path.extension().is_some_and(|ext| ext == "csproj"));
    let nested = PathBuf::from(pkg_dir)
        .join(&namespace)
        .join(format!("{namespace}.csproj"));
    let root = PathBuf::from(pkg_dir).join(format!("{namespace}.csproj"));
    let nested_path = workspace_root.join(&nested);
    let root_path = workspace_root.join(&root);
    let project_file = configured_project_file.unwrap_or_else(|| {
        if nested_path.exists() {
            nested.clone()
        } else {
            root.clone()
        }
    });
    let project_path = if project_file.is_absolute() {
        project_file.clone()
    } else {
        workspace_root.join(&project_file)
    };

    if root_path.exists() && nested_path.exists() {
        issues.push(format!(
            "csharp: stale root project {pkg_dir}/{namespace}.csproj exists; keep only {pkg_dir}/{namespace}/{namespace}.csproj"
        ));
    }
    let Ok(content) = std::fs::read_to_string(&project_path) else {
        issues.push(format!("csharp: missing {}", project_file.display()));
        return;
    };
    // The meta csproj is deliberately THIN: it packs the managed assembly plus `runtime.json`
    // (NuGet's RID-fallback graph) and no native payload. Packing `runtimes/**` here pushes the
    // package past NuGet's size limit and the upload fails with HTTP 413; the native closures
    // ship in the per-RID `<PackageId>.runtime.<rid>` packages instead. Keep this list in sync
    // with `scaffold::render_csharp_csproj`, which is what actually renders the file. ~keep
    for required in [
        r#"<None Include="../../../LICENSE" Pack="true" PackagePath="/" />"#,
        r#"<None Include="runtime.json" Pack="true" PackagePath="/" Condition="Exists('runtime.json')" />"#,
        r#"<Compile Include="../src/**/*.cs" />"#,
    ] {
        if !content.contains(required) {
            issues.push(format!("csharp: {namespace}.csproj missing expected item: {required}"));
        }
    }
    if content.contains(r#"Include="runtimes/**""#) {
        issues.push(format!(
            "csharp: {namespace}.csproj must not pack the runtimes/** native payload; \
             the meta-package exceeds NuGet's size limit (HTTP 413) with it. \
             Natives ship in the per-RID runtime packages."
        ));
    }
}

fn validate_go_module(config: &ResolvedCrateConfig, pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let go_mod = pkg_path.join("go.mod");
    let Ok(content) = std::fs::read_to_string(&go_mod) else {
        return;
    };
    let module = content
        .lines()
        .find_map(|line| line.strip_prefix("module ").map(str::trim));
    let expected = config.go_module();
    if module != Some(expected.as_str()) {
        issues.push(format!("go: {pkg_dir}/go.mod module must be {expected}"));
        return;
    }
    // Go permits the `/vN` module-path suffix to be omitted from the package directory
    // (https://go.dev/ref/mod#module-path), and `go_tag::run` already tags both layouts, so a
    // bare `packages/go` directory is valid for a `/vN` module. Only a directory that carries a
    // *different* `vM` suffix is an actual layout mismatch. ~keep
    if let Some(expected_major) = go_major_suffix(&expected)
        && let Some(dir_major) = go_dir_major_suffix(pkg_dir)
        && dir_major != expected_major
    {
        let base_dir = pkg_dir.strip_suffix(&format!("/{dir_major}")).unwrap_or(pkg_dir);
        let expected_dir = format!("{base_dir}/{expected_major}");
        issues.push(format!(
            "go: module path {expected} requires package directory {base_dir} or {expected_dir}, but found {pkg_dir}"
        ));
    }
}

/// Extract a `vN` (N >= 2) major-version suffix from the final path segment of a package
/// directory, if present.
fn go_dir_major_suffix(pkg_dir: &str) -> Option<&str> {
    let suffix = pkg_dir.rsplit('/').next()?;
    let digits = suffix.strip_prefix('v')?;
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && digits.parse::<u32>().ok()? >= 2)
        .then_some(suffix)
}

fn validate_java_manifest(config: &ResolvedCrateConfig, pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let pom = pkg_path.join("pom.xml");
    let Ok(content) = std::fs::read_to_string(&pom) else {
        return;
    };
    let group_id = config.java_group_id();
    let artifact_id = config.java_artifact_id();
    if !content.contains(&format!("<groupId>{group_id}</groupId>")) {
        issues.push(format!("java: {pkg_dir}/pom.xml groupId must be {group_id}"));
    }
    if !content.contains(&format!("<artifactId>{artifact_id}</artifactId>")) {
        issues.push(format!("java: {pkg_dir}/pom.xml artifactId must be {artifact_id}"));
    }
}

fn validate_dart_manifest(config: &ResolvedCrateConfig, pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let pubspec = pkg_path.join("pubspec.yaml");
    let Ok(content) = std::fs::read_to_string(&pubspec) else {
        return;
    };
    let Ok(yaml) = serde_saphyr::from_str::<serde_json::Value>(&content) else {
        issues.push(format!("dart: {pkg_dir}/pubspec.yaml is not valid YAML"));
        return;
    };
    let name = yaml.get("name").and_then(|v| v.as_str());
    let expected = config.dart_pubspec_name();
    if name != Some(expected.as_str()) {
        issues.push(format!("dart: {pkg_dir}/pubspec.yaml name must be {expected}"));
    }
    for required in ["version", "description", "repository"] {
        if yaml.get(required).is_none() {
            issues.push(format!("dart: {pkg_dir}/pubspec.yaml missing {required}"));
        }
    }
}

fn validate_swift_manifest(pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let pkg_manifest = pkg_path.join("Package.swift");
    if let Ok(content) = std::fs::read_to_string(&pkg_manifest)
        && !content.contains("Sources/RustBridge")
    {
        issues.push(format!(
            "swift: {pkg_dir}/Package.swift must include RustBridge source targets"
        ));
    }
}

fn validate_zig_manifest(config: &ResolvedCrateConfig, pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let zon = pkg_path.join("build.zig.zon");
    let Ok(content) = std::fs::read_to_string(&zon) else {
        issues.push(format!("zig: missing {pkg_dir}/build.zig.zon"));
        return;
    };
    let expected_name = format!(".name = .{}", config.zig_module_name());
    if !content.contains(&expected_name) {
        issues.push(format!(
            "zig: {pkg_dir}/build.zig.zon name must be {}",
            config.zig_module_name()
        ));
    }
    for path in ["\"build.zig\"", "\"build.zig.zon\"", "\"src\""] {
        if !content.contains(path) {
            issues.push(format!("zig: {pkg_dir}/build.zig.zon paths must include {path}"));
        }
    }
}

/// Validate that a root `pnpm-workspace.yaml` links the generated native platform packages
/// (`{pkg_dir}/npm/<platform>/package.json`, emitted by `scaffold_node`) into the pnpm
/// workspace.
///
/// Those platform packages are declared as exact-version `optionalDependencies` on the main
/// node package before they are ever published, so a frozen (`--frozen-lockfile`) pnpm install
/// run ahead of a release resolves them from the registry unless pnpm can link them locally
/// instead -- and the not-yet-published version does not exist there yet. Workspace membership
/// is what makes the local link possible, so this only checks it; fixing it is left to whoever
/// owns `pnpm-workspace.yaml`, since that file is user-owned and alef must not rewrite it (#358).
///
/// No `pnpm-workspace.yaml` at the workspace root means pnpm workspaces are not in use here, so
/// there is nothing to check. Likewise, a node crate with no generated `npm/<platform>` directory
/// (every platform excluded) has no local package for pnpm to link, so there is nothing to cover.
fn validate_node_workspace(pkg_dir: &str, pkg_path: &Path, workspace_root: &Path, issues: &mut Vec<String>) {
    let workspace_yaml = workspace_root.join("pnpm-workspace.yaml");
    let Ok(content) = std::fs::read_to_string(&workspace_yaml) else {
        return;
    };

    let active_platforms = node_active_platforms(pkg_path);
    if active_platforms.is_empty() {
        return;
    }

    let Some(packages) = parse_pnpm_workspace_packages(&content) else {
        return;
    };

    let expected_glob = format!("{pkg_dir}/npm/*");
    // Any workspace entry that globs to every platform directory counts -- the exact
    // `{pkg_dir}/npm/*`, a broader `crates/*/npm/*`, or one entry per platform.
    let patterns: Vec<glob::Pattern> = packages
        .iter()
        .filter_map(|entry| glob::Pattern::new(entry).ok())
        .collect();
    let every_platform_covered = active_platforms.iter().all(|platform| {
        let platform_dir = format!("{pkg_dir}/npm/{platform}");
        patterns.iter().any(|pattern| pattern.matches(&platform_dir))
    });

    if !every_platform_covered {
        issues.push(format!(
            "node: pnpm-workspace.yaml packages must include \"{expected_glob}\" (or list each \
             platform directory under it) so a frozen install can link the generated native \
             platform packages locally instead of resolving their unpublished version from the \
             registry"
        ));
    }
}

/// The platform directory names already scaffolded under `{pkg_path}/npm/`, e.g.
/// `linux-x64-gnu`. Mirrors what [`crate::scaffold::languages::node::scaffold_node`] writes
/// there, read back from disk rather than recomputed, since this runs at publish time against
/// whatever was actually generated.
fn node_active_platforms(pkg_path: &Path) -> Vec<String> {
    let npm_dir = pkg_path.join("npm");
    let Ok(entries) = std::fs::read_dir(&npm_dir) else {
        return Vec::new();
    };
    let mut platforms: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    platforms.sort();
    platforms
}

/// Parse the `packages:` list out of a `pnpm-workspace.yaml`, using the same `serde-saphyr` YAML
/// parser [`validate_dart_manifest`] already relies on elsewhere in this file (there is no
/// `serde_yaml`/`yaml-rust` dependency in this crate). Returns `None` when the file is not valid
/// YAML or has no `packages` array, in which case the caller has nothing to compare against and
/// skips silently rather than guessing.
fn parse_pnpm_workspace_packages(content: &str) -> Option<Vec<String>> {
    let yaml = serde_saphyr::from_str::<serde_json::Value>(content).ok()?;
    let packages = yaml.get("packages")?.as_array()?;
    Some(
        packages
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_string))
            .collect(),
    )
}

fn read_json(path: &Path) -> Result<serde_json::Value> {
    let content = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&content).with_context(|| format!("parsing {}", path.display()))
}

fn psr4_path(json: &serde_json::Value) -> Option<&str> {
    json.get("autoload")?
        .get("psr-4")?
        .as_object()?
        .values()
        .next()?
        .as_str()
}

fn go_major_suffix(module: &str) -> Option<String> {
    let suffix = module.rsplit('/').next()?;
    let major = suffix.strip_prefix('v')?;
    if !major.is_empty() && major.chars().all(|c| c.is_ascii_digit()) && major.parse::<u32>().ok()? >= 2 {
        Some(suffix.to_string())
    } else {
        None
    }
}

fn elixir_nif_targets(config: &ResolvedCrateConfig) -> Vec<String> {
    config
        .elixir
        .as_ref()
        .filter(|elixir| !elixir.nif_targets.is_empty())
        .map(|elixir| elixir.nif_targets.clone())
        .unwrap_or_else(|| {
            crate::core::config::languages::DEFAULT_NIF_TARGETS
                .into_iter()
                .map(str::to_string)
                .collect()
        })
}

fn validate_ruby_gemspecs(pkg_path: &Path, pkg_dir: &str, issues: &mut Vec<String>) {
    let mut root_gemspecs = Vec::new();
    let mut nested_gemspecs = Vec::new();
    collect_gemspecs(pkg_path, pkg_path, &mut root_gemspecs, &mut nested_gemspecs);

    if root_gemspecs.is_empty() {
        issues.push(format!("ruby: missing {pkg_dir}/*.gemspec"));
    }
    for nested in nested_gemspecs {
        issues.push(format!(
            "ruby: stale nested gemspec {} (only {pkg_dir}/*.gemspec should remain)",
            nested.display()
        ));
    }
}

fn collect_gemspecs(root: &Path, dir: &Path, root_gemspecs: &mut Vec<PathBuf>, nested_gemspecs: &mut Vec<PathBuf>) {
    if dir
        .strip_prefix(root)
        .ok()
        .is_some_and(|rel| rel.components().any(|component| component.as_os_str() == "vendor"))
    {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_gemspecs(root, &path, root_gemspecs, nested_gemspecs);
            continue;
        }
        if !file_type.is_file() || path.extension().is_none_or(|ext| ext != "gemspec") {
            continue;
        }
        if path.parent() == Some(root) {
            root_gemspecs.push(path);
        } else {
            nested_gemspecs.push(path);
        }
    }
}
