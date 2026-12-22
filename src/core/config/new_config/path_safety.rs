use super::*;

/// Validate that a crate's own `name` cannot itself carry a path-traversal or absolute-path
/// takeover, called once per crate from [`NewAlefConfig::resolve`] before any per-crate,
/// per-language resolution runs.
///
/// `name` is the fallback value behind several language-specific defaults — `jni_crate_base()`
/// (used whenever `[crates.jni] crate_dir` is unset), the Dart pubspec-derived library name, and
/// `csharp_namespace()`'s pascal-case default — and every one of today's consuming call sites
/// happens to compose it safely (a fixed literal suffix, a `to_pascal_case()` transform that
/// strips non-alphanumeric characters entirely, or a literal prefix ahead of it). That safety is
/// an accident of the current call sites, not a guarantee, and relying on it silently drops
/// coverage the moment a language is absent from `OutputTemplate` (`jni` has no entry there) or
/// every configured language happens to carry an explicit `[crates.output]` override — either
/// way, `OutputTemplate::resolve`'s own crate-name check never runs for that crate. Checking
/// `name` here instead is unconditional: it runs for every crate regardless of which languages
/// or output overrides are configured, and it runs early enough (before
/// [`resolve_output_paths`](super::resolve_helpers::resolve_output_paths) can reach
/// `OutputTemplate::resolve`'s panicking equivalent) to surface a bad name as a graceful
/// [`ResolveError::InvalidConfig`] instead of a process panic. Reuses
/// [`validate_package_like_field`]'s combined segment-and-dot-replaced-path check — the stricter
/// of the two field-validation shapes — since a crate name should never legitimately contain a
/// path separator or start with `.` (unlike `node`/`wasm` `crate_dir`, which need the narrower
/// [`validate_relative_path_field`] because `/` is legitimate structure for those two fields). ~keep
pub(super) fn validate_crate_name_path_safety(crate_name: &str) -> Result<(), ResolveError> {
    validate_package_like_field(crate_name, Some(crate_name), "name")
}

/// Validate every explicit per-language config override that becomes part of a generated
/// output path, called once from `resolve_one` with the already-merged (crate-over-workspace)
/// value for each field.
///
/// `jni.crate_dir` and `dart.lib_name` are documented single flat names (`crates/<jni
/// crate_dir>-jni/`; the Dart `library` declaration), so any `/` in them is already invalid
/// input and [`validate_path_segment_field`] rejects it outright. `node.crate_dir` and
/// `wasm.crate_dir` are, by contrast, documented and tested (see
/// `package_dir_node_crate_dir_override_takes_precedence` in `resolved::lookups`) to hold a
/// full relative path such as `"crates/sample-markdown-node"` — rejecting `/` there would break
/// that legitimate, already-shipped shape, so they get the narrower
/// [`validate_relative_path_field`], which only rejects an absolute value or a `..` component.
/// The four dotted package/namespace fields go through [`validate_package_like_field`], which
/// accounts for the `.replace('.', "/")` every one of those backends applies before joining the
/// value onto an output directory. Module, app, gem, extension, and package names that become
/// generated filenames or directories use the flat-segment validator; even where a current
/// backend normalizes one of them, validating the merged source value keeps later sinks from
/// silently weakening containment. ~keep
pub(super) fn validate_language_specific_path_fields(
    crate_name: &str,
    fields: PathSafetyFields<'_>,
) -> Result<(), ResolveError> {
    validate_path_segment_field(crate_name, fields.jni_crate_dir, "jni.crate_dir")?;
    validate_relative_path_field(crate_name, fields.node_crate_dir, "node.crate_dir")?;
    validate_relative_path_field(crate_name, fields.wasm_crate_dir, "wasm.crate_dir")?;
    validate_path_segment_field(crate_name, fields.dart_lib_name, "dart.lib_name")?;
    validate_package_like_field(crate_name, fields.java_package, "java.package")?;
    validate_package_like_field(crate_name, fields.kotlin_package, "kotlin.package")?;
    validate_package_like_field(crate_name, fields.kotlin_android_package, "kotlin_android.package")?;
    validate_package_like_field(crate_name, fields.csharp_namespace, "csharp.namespace")?;
    validate_path_segment_field(crate_name, fields.python_module_name, "python.module_name")?;
    validate_path_segment_field(crate_name, fields.elixir_app_name, "elixir.app_name")?;
    validate_path_segment_field(crate_name, fields.gleam_app_name, "gleam.app_name")?;
    validate_path_segment_field(crate_name, fields.swift_module_name, "swift.module_name")?;
    validate_path_segment_field(crate_name, fields.zig_module_name, "zig.module_name")?;
    validate_path_segment_field(crate_name, fields.ruby_gem_name, "ruby.gem_name")?;
    validate_path_segment_field(crate_name, fields.php_extension_name, "php.extension_name")?;
    validate_path_segment_field(crate_name, fields.r_package_name, "r.package_name")?;
    validate_path_field(crate_name, fields.python_scaffold_output, "python.scaffold_output")?;
    validate_path_field(crate_name, fields.node_scaffold_output, "node.scaffold_output")?;
    validate_path_field(crate_name, fields.ruby_scaffold_output, "ruby.scaffold_output")?;
    validate_path_field(crate_name, fields.php_scaffold_output, "php.scaffold_output")?;
    validate_path_field(crate_name, fields.elixir_scaffold_output, "elixir.scaffold_output")?;
    Ok(())
}

/// The already-merged (crate-over-workspace) values [`validate_language_specific_path_fields`]
/// checks, bundled into one struct so the call site takes two arguments instead of nine.
pub(super) struct PathSafetyFields<'a> {
    pub(super) jni_crate_dir: Option<&'a str>,
    pub(super) node_crate_dir: Option<&'a str>,
    pub(super) wasm_crate_dir: Option<&'a str>,
    pub(super) dart_lib_name: Option<&'a str>,
    pub(super) java_package: Option<&'a str>,
    pub(super) kotlin_package: Option<&'a str>,
    pub(super) kotlin_android_package: Option<&'a str>,
    pub(super) csharp_namespace: Option<&'a str>,
    pub(super) python_module_name: Option<&'a str>,
    pub(super) elixir_app_name: Option<&'a str>,
    pub(super) gleam_app_name: Option<&'a str>,
    pub(super) swift_module_name: Option<&'a str>,
    pub(super) zig_module_name: Option<&'a str>,
    pub(super) ruby_gem_name: Option<&'a str>,
    pub(super) php_extension_name: Option<&'a str>,
    pub(super) r_package_name: Option<&'a str>,
    pub(super) python_scaffold_output: Option<&'a Path>,
    pub(super) node_scaffold_output: Option<&'a Path>,
    pub(super) ruby_scaffold_output: Option<&'a Path>,
    pub(super) php_scaffold_output: Option<&'a Path>,
    pub(super) elixir_scaffold_output: Option<&'a Path>,
}

pub(super) fn validate_path_field(crate_name: &str, value: Option<&Path>, label: &str) -> Result<(), ResolveError> {
    let Some(value) = value else {
        return Ok(());
    };
    validate_output_path(value)
        .map_err(|detail| ResolveError::InvalidConfig(format!("crate `{crate_name}`: invalid {label}: {detail}")))
}

/// Validate an explicit config override documented as a single flat name (e.g. `[crates.jni]
/// crate_dir`, which becomes the `<crate_dir>` in `crates/<crate_dir>-jni/`; `[crates.dart]
/// lib_name`, the Dart `library` declaration) rather than a multi-segment path.
///
/// Rejects a NUL byte or path separator (`validate_output_segment`) — a legitimate value for
/// either field never contains `/` — and, once that passes, rejects the value resolving to a
/// bare `..` on its own (`validate_output_path`): `jni_output_path` and the Dart barrel-file
/// path both format the value in with a fixed literal suffix (`-jni`, `.dart`), which defeats a
/// bare `..` becoming a real `ParentDir` component there, but this check does not rely on that
/// incidental protection — a bare `..` is never a legitimate value for either field regardless.
/// A value of `None` (the field left unset) is not validated: for `jni.crate_dir` the default
/// (`config.name`) is covered unconditionally by [`validate_crate_name_path_safety`] instead, run
/// once per crate regardless of language configuration. `dart.lib_name`'s fallback additionally
/// goes through `dart_pubspec_name()`'s own hyphen-to-underscore transform before it reaches a
/// path, so `validation::validate_dart_library_name` checks that resolved, post-default value
/// separately rather than relying on the crate-name check alone.
pub(super) fn validate_path_segment_field(
    crate_name: &str,
    value: Option<&str>,
    label: &str,
) -> Result<(), ResolveError> {
    let Some(value) = value else {
        return Ok(());
    };
    validate_output_segment(value, label)
        .map_err(|detail| ResolveError::InvalidConfig(format!("crate `{crate_name}`: {detail}")))?;
    validate_output_path(Path::new(value))
        .map_err(|detail| ResolveError::InvalidConfig(format!("crate `{crate_name}`: invalid {label}: {detail}")))
}

/// Validate an explicit config override documented and tested to hold a full relative path
/// rather than a single flat segment — `[crates.node] crate_dir` and `[crates.wasm]
/// crate_dir`, which may legitimately be e.g. `"crates/sample-markdown-node"` (see
/// `package_dir_node_crate_dir_override_takes_precedence` in `resolved::lookups`).
///
/// Unlike [`validate_path_segment_field`], this does not reject `/` — that is expected,
/// legitimate structure here. It only rejects the value resolving to an absolute path or
/// containing a `..` component (`validate_output_path`), which is what would let it escape the
/// output tree once `ResolvedCrateConfig::package_dir`'s Node/Wasm arms return it verbatim and a
/// caller (`cli::pipeline::format::poly_paths`, `cli::pipeline::generate::orphans`) does
/// `base_dir.join(package_dir)`. A value of `None` is not validated; see
/// [`validate_path_segment_field`] for why the unset case is safe by construction.
pub(super) fn validate_relative_path_field(
    crate_name: &str,
    value: Option<&str>,
    label: &str,
) -> Result<(), ResolveError> {
    let Some(value) = value else {
        return Ok(());
    };
    validate_output_path(Path::new(value))
        .map_err(|detail| ResolveError::InvalidConfig(format!("crate `{crate_name}`: invalid {label}: {detail}")))
}

/// Validate an explicit dotted package/namespace override (`[java] package`, `[kotlin]
/// package`, `[kotlin_android] package`, `[csharp] namespace`) that every one of those
/// backends turns into nested path segments via `value.replace('.', "/")` before joining it
/// onto an output directory.
///
/// The raw value itself must not contain a path separator or NUL
/// (`validate_output_segment`); separately, the slash-converted form must not collapse to an
/// absolute path or a `..` component (`validate_output_path`) — a value that *starts* with a
/// `.` (e.g. `".foo"`) turns into a leading `/` after the replace, which `PathBuf::join`
/// treats as a full override of whatever output directory it's joined onto, discarding it
/// entirely. A value of `None` is not validated: the derived default for each of these fields
/// (repo-URL reverse-DNS derivation, or a literal placeholder) can never contain a `.`-led
/// component or a raw separator, so it is safe by construction.
pub(super) fn validate_package_like_field(
    crate_name: &str,
    value: Option<&str>,
    label: &str,
) -> Result<(), ResolveError> {
    let Some(value) = value else {
        return Ok(());
    };
    validate_output_segment(value, label)
        .map_err(|detail| ResolveError::InvalidConfig(format!("crate `{crate_name}`: {detail}")))?;
    validate_output_path(Path::new(&value.replace('.', "/")))
        .map_err(|detail| ResolveError::InvalidConfig(format!("crate `{crate_name}`: invalid {label}: {detail}")))
}

/// Validate a single `crate_attributes` entry.
///
/// Entries are raw Rust attribute *bodies* (the content between `#![` and `]`), not
/// full attribute syntax — e.g. `recursion_limit = "256"`, not
/// `#![recursion_limit = "256"]`. This mirrors `extra_clippy_allows`, which likewise
/// takes bare lint names rather than a full `#![allow(...)]` attribute.
///
/// This performs a shallow syntactic check (non-empty, single line, not already
/// wrapped in `#![...]`, and a valid leading attribute path) — not a full Rust
/// attribute-grammar parse. Malformed entries are rejected here, at config-resolve
/// time, rather than being spliced into generated output where they would only fail
/// much later at `rustc`/`clippy`.
pub(super) fn validate_crate_attribute(crate_name: &str, raw: &str) -> Result<String, ResolveError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: crate_attributes entry is empty or whitespace-only"
        )));
    }
    if trimmed.contains('\n') {
        return Err(ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: crate_attributes entry `{trimmed}` must not contain a \
             newline; each entry is a single inner attribute body, e.g. `recursion_limit = \"256\"`"
        )));
    }
    if trimmed.starts_with('#') || trimmed.starts_with('[') {
        return Err(ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: crate_attributes entry `{trimmed}` must not include the \
             `#![...]` wrapper — pass only the attribute body, e.g. `recursion_limit = \"256\"` \
             not `#![recursion_limit = \"256\"]`"
        )));
    }

    let path_len = trimmed
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':')
        .unwrap_or(trimmed.len());
    let path = &trimmed[..path_len];
    let valid_path = !path.is_empty()
        && path.split("::").all(|segment| {
            let mut chars = segment.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    if !valid_path {
        return Err(ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: crate_attributes entry `{trimmed}` must start with a valid \
             attribute path (an identifier such as `recursion_limit`)"
        )));
    }

    let rest = trimmed[path_len..].trim_start();
    let well_formed_rest = rest.is_empty() || rest.starts_with('=') || rest.starts_with('(');
    if !well_formed_rest {
        return Err(ResolveError::InvalidConfig(format!(
            "crate `{crate_name}`: crate_attributes entry `{trimmed}` is malformed — expected \
             `path`, `path = value`, or `path(...)`"
        )));
    }

    Ok(trimmed.to_string())
}
