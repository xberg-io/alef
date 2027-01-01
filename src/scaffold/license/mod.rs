//! Licence handling shared by scaffolding, publishing and `alef verify`: which licence a
//! project declares, which licence and notice files travel with every package, and where the
//! copies go.

mod manifest;
mod members;
mod text;
mod verify;
mod zig_zon;

#[cfg(test)]
mod tests;

pub(crate) use manifest::{add_to_array, to_r_license};
pub(crate) use verify::verify_license;
pub(crate) use zig_zon::migrate_zig_zon_license_paths;

use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use anyhow::Context as _;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The configured notice file names of each project root, so the writers, which only know the
/// root, recognise their copies whichever config file named them.
static NOTICE_NAMES: Mutex<BTreeMap<PathBuf, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

fn root_key(root: &Path) -> PathBuf {
    let root = if root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        root
    };
    std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf())
}

fn register_notice_names(config: &ResolvedCrateConfig) {
    let names = notice_paths(config)
        .iter()
        .filter_map(|path| Path::new(path).file_name()?.to_str().map(str::to_string));
    let mut registry = NOTICE_NAMES.lock().unwrap_or_else(|error| error.into_inner());
    registry.entry(root_key(&root_of(config))).or_default().extend(names);
}

/// Root file name prefixes that always travel with a package.
const LICENSE_PREFIXES: [&str; 2] = ["LICENSE", "LICENCE"];
const NOTICE_PREFIXES: [&str; 2] = ["NOTICE", "THIRD_PARTY_LICENSES"];
const ATTRIBUTIONS: &str = "ATTRIBUTIONS.md";

/// The licence the project declares: `[package_metadata] license`, else `[scaffold] license`.
/// The CLI fills the former from Cargo when `alef.toml` sets neither (see
/// [`apply_cargo_license_fallback`]).
pub(crate) fn declared_license(config: &ResolvedCrateConfig) -> Option<String> {
    crate::scaffold::scaffold_meta(config)
        .license
        .filter(|license| !license.trim().is_empty())
}

/// Fill an unconfigured licence from `[workspace.package] license` of the `Cargo.toml` in
/// `root`, else from the core crate's own `[package] license`.
pub(crate) fn apply_cargo_license_fallback(config: &mut ResolvedCrateConfig, root: &Path) {
    if declared_license(config).is_some() {
        return;
    }
    let core_manifest = root.join(config.core_crate_root()).join("Cargo.toml");
    let license = cargo_string(&root.join("Cargo.toml"), &["workspace", "package", "license"])
        .or_else(|| cargo_string(&core_manifest, &["package", "license"]));
    if let Some(license) = license {
        config.package_metadata.get_or_insert_default().license = Some(license);
    }
}

fn cargo_string(manifest: &Path, keys: &[&str]) -> Option<String> {
    let document: toml::Value = toml::from_str(&std::fs::read_to_string(manifest).ok()?).ok()?;
    let value = keys.iter().try_fold(&document, |value, key| value.get(key))?;
    value.as_str().map(str::to_string)
}

fn root_of(config: &ResolvedCrateConfig) -> PathBuf {
    config.workspace_root.clone().unwrap_or_else(|| PathBuf::from("."))
}

pub(crate) fn is_license_name(name: &str) -> bool {
    LICENSE_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

fn is_bundled_root_name(name: &str) -> bool {
    is_license_name(name) || NOTICE_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) || name == ATTRIBUTIONS
}

fn notice_paths(config: &ResolvedCrateConfig) -> &[String] {
    config
        .package_metadata
        .as_ref()
        .map_or(&[], |metadata| metadata.notice_files.as_slice())
}

/// Every file to bundle under `root`, keyed by the name its copy takes: the conventionally
/// named root files plus the configured `notice_files`.
pub(crate) fn license_files_in(config: &ResolvedCrateConfig, root: &Path) -> anyhow::Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => Some(entries),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("reading {}", root.display())),
    };
    for entry in entries.into_iter().flatten() {
        let entry = entry.with_context(|| format!("reading {}", root.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_bundled_root_name(&name) && entry.path().is_file() {
            files.insert(name, entry.path());
        }
    }
    for configured in notice_paths(config) {
        let source = root.join(configured);
        anyhow::ensure!(
            source.is_file(),
            "[package_metadata] notice_files entry `{configured}` does not exist (resolved to {})",
            source.display()
        );
        let name = source
            .file_name()
            .with_context(|| format!("notice_files entry `{configured}` has no file name"))?
            .to_string_lossy()
            .into_owned();
        if let Some(previous) = files.insert(name.clone(), source.clone()) {
            anyhow::ensure!(
                previous == source,
                "`{name}` names two different files to bundle: {} and {}",
                previous.display(),
                source.display()
            );
        }
    }
    Ok(files)
}

/// The names of the bundled files, for manifests that list what they publish.
pub(crate) fn license_file_names(config: &ResolvedCrateConfig) -> Vec<String> {
    license_files_in(config, &root_of(config))
        .map(|files| files.into_keys().collect())
        .unwrap_or_default()
}

/// What the licence handling reads from outside `alef.toml`, for the scaffold stage cache: the
/// declared licence, which may come from Cargo, every bundled file, and what decides which
/// directories outside the generated packages receive copies.
pub(crate) fn cache_inputs(config: &ResolvedCrateConfig) -> anyhow::Result<Vec<u8>> {
    let mut contents = BTreeMap::new();
    for (name, source) in license_files_in(config, &root_of(config))? {
        let content = std::fs::read(&source).with_context(|| format!("reading {}", source.display()))?;
        contents.insert(name, content);
    }
    Ok(serde_json::to_vec(&(
        declared_license(config),
        contents,
        publishable_members(config),
        publishes_node_package(config),
    ))?)
}

/// Fail unless a licence is declared and a root licence file exists to ship with it.
pub(crate) fn require(config: &ResolvedCrateConfig, root: &Path) -> anyhow::Result<BTreeMap<String, PathBuf>> {
    let Some(license) = declared_license(config) else {
        anyhow::bail!(
            "no licence can be determined for `{}`: set `[workspace.package_metadata] license` in alef.toml \
             or `[workspace.package] license` in Cargo.toml",
            config.name
        );
    };
    let files = license_files_in(config, root)?;
    anyhow::ensure!(
        files.keys().any(|name| is_license_name(name)),
        "`{}` declares the licence `{license}` but {} has no LICENSE file to ship with its packages; \
         add the licence text there (alef never writes one itself)",
        config.name,
        root.display()
    );
    Ok(files)
}

/// [`require`] against the configured workspace root.
pub(crate) fn enforce(config: &ResolvedCrateConfig, languages: &[Language]) -> anyhow::Result<()> {
    if languages.is_empty() {
        return Ok(());
    }
    require(config, &root_of(config)).map(drop)
}

/// Copy the bundled files into an artifact staging directory, returning their names. Fails when
/// a licence is declared and there is no licence file to ship.
pub(crate) fn stage(
    config: &ResolvedCrateConfig,
    workspace_root: &Path,
    directory: &Path,
) -> anyhow::Result<Vec<String>> {
    let files = if declared_license(config).is_some() {
        require(config, workspace_root)?
    } else {
        license_files_in(config, workspace_root)?
    };
    for (name, source) in &files {
        std::fs::copy(source, directory.join(name))
            .with_context(|| format!("copying {} into {}", source.display(), directory.display()))?;
    }
    Ok(files.into_keys().collect())
}

/// Every directory that receives copies: beside each package manifest in `files`, the package
/// directory of each language, the Rust crates the backends generate, and the core crate.
fn package_directories(
    config: &ResolvedCrateConfig,
    languages: &[Language],
    files: &[GeneratedFile],
) -> BTreeSet<PathBuf> {
    let mut directories: BTreeSet<PathBuf> = files
        .iter()
        .filter(|file| manifest::is_package_manifest(&file.path))
        .filter_map(|file| file.path.parent().map(Path::to_path_buf))
        .collect();
    for &language in languages {
        match language {
            Language::Rust | Language::C | Language::Ffi | Language::Jni => continue,
            Language::Dart => {
                directories.insert(PathBuf::from("packages/dart/rust"));
            }
            Language::Swift => {
                directories.insert(PathBuf::from("packages/swift/rust"));
            }
            _ => {}
        }
        let directory = PathBuf::from(config.package_dir(language));
        if language == Language::KotlinAndroid || files.iter().any(|file| file.path.starts_with(&directory)) {
            directories.insert(directory);
        }
    }
    if !languages.is_empty() {
        directories.insert(config.core_crate_root());
        if languages.contains(&Language::Node) && publishes_node_package(config) {
            directories.insert(PathBuf::from(NODE_PACKAGE));
        }
        directories.extend(publishable_members(config));
    }
    // A core crate beside or above the workspace root keeps its own copies: alef writes nothing there.
    directories.retain(|directory| {
        !directory.as_os_str().is_empty()
            && directory != Path::new(".")
            && directory
                .components()
                .all(|part| part != std::path::Component::ParentDir)
    });
    directories
}

/// The hand-written npm package some projects keep beside the generated Node crate.
const NODE_PACKAGE: &str = "packages/node";

/// Whether [`NODE_PACKAGE`] is published: its `package.json` is named and not private, and the
/// name is not the generated Node crate's, which publishes under it from its own directory.
fn publishes_node_package(config: &ResolvedCrateConfig) -> bool {
    std::fs::read_to_string(root_of(config).join(NODE_PACKAGE).join("package.json"))
        .ok()
        .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
        .is_some_and(|package| {
            package["private"] != true
                && package["name"]
                    .as_str()
                    .is_some_and(|name| name != config.node_package_name())
        })
}

fn publishable_members(config: &ResolvedCrateConfig) -> BTreeSet<PathBuf> {
    members::publishable(&root_of(config), declared_license(config).as_deref())
}

/// The verbatim copies of the licence and notice files for every package directory.
pub(crate) fn mirror_files(
    config: &ResolvedCrateConfig,
    languages: &[Language],
    files: &[GeneratedFile],
) -> anyhow::Result<Vec<GeneratedFile>> {
    let root = root_of(config);
    register_notice_names(config);
    let sources = license_files_in(config, &root)?;
    let mut paths = BTreeMap::new();
    for directory in package_directories(config, languages, files) {
        for (name, source) in &sources {
            paths.insert(directory.join(name), source);
        }
    }
    for (directory, source_set) in jvm_projects(languages, files, config) {
        for (name, source) in &sources {
            paths.insert(directory.join(jvm_resource_path(config, source_set, name)), source);
        }
    }
    paths
        .into_iter()
        .filter(|(path, _)| !files.iter().any(|file| &file.path == path))
        .map(|(path, source)| {
            Ok(GeneratedFile {
                path,
                content: std::fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?,
                generated_header: false,
            })
        })
        .collect()
}

/// The `include` / `exclude` lines of a binding crate a backend renders, with the bundled files
/// kept in an `include` list.
pub(crate) fn cargo_file_filters(config: &ResolvedCrateConfig) -> String {
    let filters =
        crate::scaffold::render_cargo_package_file_filters(crate::scaffold::cargo_package_file_filters(config));
    manifest::add_to_array(&filters, "include = [", "/", &license_file_names(config))
}

/// The NuGet licence property: an SPDX expression nuget.org accepts, else the packed file.
pub(crate) fn nuget_license_property(config: &ResolvedCrateConfig) -> String {
    const NUGET_IDS: [&str; 9] = [
        "0BSD",
        "Apache-2.0",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "BSL-1.0",
        "ISC",
        "MIT",
        "MPL-2.0",
        "Zlib",
    ];
    if let Some(license) = declared_license(config) {
        let terms = manifest::alternatives(&license);
        if !terms.is_empty() && terms.iter().all(|term| NUGET_IDS.contains(&term.as_str())) {
            return format!(
                "<PackageLicenseExpression>{}</PackageLicenseExpression>",
                license.trim()
            );
        }
    }
    let file = license_file_names(config)
        .into_iter()
        .find(|name| is_license_name(name))
        .unwrap_or_else(|| "LICENSE".to_string());
    format!("<PackageLicenseFile>{file}</PackageLicenseFile>")
}

/// The `<None Include>` items packing the bundled files into a NuGet package, each from where
/// it lives in the repository (a configured notice file may be nested).
pub(crate) fn nuget_license_items(config: &ResolvedCrateConfig) -> String {
    let root = root_of(config);
    let mut paths: Vec<String> = license_files_in(config, &root)
        .unwrap_or_default()
        .into_values()
        .map(|source| {
            let relative = source.strip_prefix(&root).unwrap_or(&source);
            relative.to_string_lossy().replace('\\', "/")
        })
        .collect();
    if paths.is_empty() {
        paths.push("LICENSE".to_string());
    }
    paths
        .iter()
        .map(|path| format!("    <None Include=\"../../../{path}\" Pack=\"true\" PackagePath=\"/\" />"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The resource directory, relative to a JVM project root, whose content lands in the JAR, the
/// sources JAR and the AAR: `META-INF` for licences and notices, a crate-named folder below it
/// for other files so two libraries never ship the same path.
fn jvm_resource_path(config: &ResolvedCrateConfig, source_set: &str, name: &str) -> PathBuf {
    let meta_inf = PathBuf::from(source_set).join("META-INF");
    if is_license_name(name) || name.starts_with("NOTICE") {
        meta_inf.join(name)
    } else {
        meta_inf.join(&config.name).join(name)
    }
}

/// The JVM project roots that need resource copies, with their source set.
fn jvm_projects(
    languages: &[Language],
    files: &[GeneratedFile],
    config: &ResolvedCrateConfig,
) -> BTreeSet<(PathBuf, &'static str)> {
    let mut projects = BTreeSet::new();
    for file in files {
        let name = file.path.file_name().and_then(|name| name.to_str());
        let source_set = match name {
            Some("pom.xml") => "src/main/resources",
            Some("build.gradle.kts") if file.path.starts_with("packages/kotlin-mpp") => "src/jvmMain/resources",
            Some("build.gradle.kts") => "src/main/resources",
            _ => continue,
        };
        if let Some(directory) = file.path.parent() {
            projects.insert((directory.to_path_buf(), source_set));
        }
    }
    if languages.contains(&Language::KotlinAndroid) {
        projects.insert((
            PathBuf::from(config.package_dir(Language::KotlinAndroid)),
            "src/main/resources",
        ));
    }
    projects
}

/// Add the bundled file names to the `include` / `files` allow-lists of freshly rendered
/// Cargo and npm manifests.
pub(crate) fn list_in_manifests(files: &mut [GeneratedFile], names: &[String]) {
    let notices: Vec<String> = names.iter().filter(|name| !is_license_name(name)).cloned().collect();
    for file in files {
        match file.path.file_name().and_then(|name| name.to_str()) {
            Some("Cargo.toml") => file.content = manifest::add_to_array(&file.content, "include = [", "/", names),
            // npm packs LICENSE files whatever `files` lists. ~keep
            Some("package.json") => file.content = manifest::add_to_array(&file.content, "\"files\": [", "", &notices),
            _ => {}
        }
    }
}

/// Recognises the copies among generated files at write time, when only the project root is
/// known: they are kept in sync with the root file, unlike other create-once seeds.
pub(crate) struct Mirrors(BTreeSet<String>);

impl Mirrors {
    pub(crate) fn of(base_dir: &Path) -> Self {
        let registry = NOTICE_NAMES.lock().unwrap_or_else(|error| error.into_inner());
        Self(registry.get(&root_key(base_dir)).cloned().unwrap_or_default())
    }

    pub(crate) fn contains(&self, file: &GeneratedFile) -> bool {
        !file.generated_header && self.names_copy(&file.path)
    }

    /// Whether the project-relative `path` is where a copy goes.
    pub(crate) fn names_copy(&self, path: &Path) -> bool {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        // The root files are the sources; only a file inside a package directory copies one. ~keep
        let nested = path.parent().is_some_and(|parent| !parent.as_os_str().is_empty());
        nested && (is_bundled_root_name(name) || self.0.contains(name))
    }
}

/// The generation record's key for the copy at the project-relative `path`.
pub(crate) fn copy_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// What the generation record holds about a copy. Formatters reflow Markdown notices, so only
/// the non-whitespace content counts.
pub(crate) fn copy_digest(content: &str) -> String {
    let words: Vec<&str> = content.split_whitespace().collect();
    crate::core::hash::hash_content(&words.join(" "))
}
