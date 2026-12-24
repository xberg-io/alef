use crate::core::config::ResolvedCrateConfig;
use anyhow::Context as _;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Fail generation when the on-disk C header and FFI source come from different
/// runs.
///
/// The header is produced by cbindgen inside the *consumer's* `build.rs`, so it
/// only refreshes on `cargo build` — never on `alef generate`. Alef nonetheless
/// reads it back during generation (the Zig backend vendors it into
/// `packages/zig/include/`, and consumer build scripts fan it out further), so a
/// bare `alef generate` can publish a header describing the previous run's ABI
/// while reporting success. Call this after writing bindings: a failing run must
/// leave the new Rust source on disk so the requested Cargo build can refresh the
/// header rather than rebuilding the old source forever. ~keep
pub(crate) fn check_ffi_header_freshness(config: &ResolvedCrateConfig, base_dir: &Path) -> anyhow::Result<()> {
    match ffi_header_freshness(config, base_dir)? {
        HeaderFreshness::Fresh => Ok(()),
        HeaderFreshness::Missing(header_path) => {
            tracing::warn!(
                "FFI header {} not found — skipping freshness check. Run a build so cbindgen emits it.",
                header_path.display()
            );
            Ok(())
        }
        HeaderFreshness::Stale(message) => Err(anyhow::anyhow!(message)),
    }
}

/// Refresh a missing or stale header before enforcing the freshness gate.
///
/// Full generation workflows use this after every FFI source-writing stage has
/// completed. The callback keeps command orchestration outside this module and
/// makes the refresh-before-validation ordering directly testable. ~keep
pub(crate) fn ensure_ffi_header_freshness(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    refresh: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    match ffi_header_freshness(config, base_dir)? {
        HeaderFreshness::Fresh => return Ok(()),
        HeaderFreshness::Missing(header_path) => {
            tracing::info!("Building FFI crate to create header {}", header_path.display());
        }
        HeaderFreshness::Stale(_) => {
            tracing::info!("Building FFI crate to refresh its cbindgen header");
        }
    }

    refresh().context("failed to refresh the generated FFI header")?;
    check_ffi_header_freshness(config, base_dir)
}

enum HeaderFreshness {
    Fresh,
    Missing(PathBuf),
    Stale(String),
}

/// Three independent dimensions are compared, because a header can drift from
/// its source along any of them without the others noticing:
///
/// 1. **Symbol names** — every `#[no_mangle] extern "C" fn` in the generated
///    source must have a matching declaration in the header, and vice versa.
/// 2. **cfg guard parity** — a source export carrying `#[cfg(feature = "x")]`
///    must be declared inside a header `#if defined(PREFIX_FEATURE_X)` guard;
///    an export with no cfg must be declared unconditionally. This is the
///    dimension the original defect lived in: a malformed cbindgen `[defines]`
///    key made every gated export's guard silently vanish while every name
///    still matched.
/// 3. **Typedef kind** — a type the source defines as a real `#[repr(...)]`
///    struct must be declared `typedef struct X X;` in the header, not a
///    scalar integer; and no header typedef name may flip kind between its
///    own conditional branches.
///
/// What this still cannot see, even with all three dimensions:
/// - Guard *polarity*. The macro-presence check only confirms the right
///   macro name is referenced inside an enclosing `#if`; it cannot tell
///   `#if defined(X)` from `#if !defined(X)`, so a source `not(feature = "x")`
///   predicate is not verified against the header's negation.
/// - Non-feature cfg predicates (`target_os`, `target_arch`,
///   `debug_assertions`, …). Macro names are only derivable for
///   `feature = "..."` predicates — the same limit cbindgen's own
///   `[defines]` table has for this codebase — so a symbol gated purely on
///   a non-feature predicate is not guard-checked at all.
/// - Struct field *layout* (order, size, padding) — only the struct-vs-scalar
///   *kind* is compared, never the fields inside a struct typedef.
/// - Opaque-handle types that never get a literal `pub type X = u64;` alias
///   in the generated source (the common case: they're boxed through the
///   shared `AlefHandle` registry and referenced inline, with no per-type
///   Rust alias to compare against). For those, only the header's own
///   internal kind-consistency is checked — there is no source-derived
///   expectation to check it against.
/// - Any type that has no header typedef at all is invisible to the typedef
///   check; only names present in *both* source and header are compared. ~keep
fn ffi_header_freshness(config: &ResolvedCrateConfig, base_dir: &Path) -> anyhow::Result<HeaderFreshness> {
    let source_root = ffi_source_root(config, base_dir);
    let (exported, type_hints) = scan_generated_ffi_source(&source_root)?;
    if exported.is_empty() && type_hints.is_empty() {
        return Ok(HeaderFreshness::Fresh);
    }

    let header_path = ffi_header_path(config, base_dir);
    let Ok(header) = std::fs::read_to_string(&header_path) else {
        return Ok(HeaderFreshness::Missing(header_path));
    };

    let prefix = config.ffi_prefix();
    let prefix_upper = prefix.to_uppercase();
    let code = strip_c_comments(&header);

    let declared_occurrences = header_declared_function_occurrences(&code, &prefix);
    let declared_names: BTreeSet<String> = declared_occurrences.iter().map(|(_, name)| name.clone()).collect();

    let missing: Vec<&String> = exported
        .keys()
        .filter(|name| !declared_names.contains(*name))
        // `cbindgen.toml` keeps the binding-internal factory take functions out of the header. ~keep
        .filter(|name| !name.ends_with("_alef_take_factory_bytes"))
        .collect();
    let removed: Vec<&String> = declared_names
        .iter()
        .filter(|name| !exported.contains_key(name.as_str()))
        .collect();

    let guard_problems = function_guard_drift(&exported, &declared_occurrences, &code, &prefix_upper);
    let typedef_problems = typedef_kind_problems(&type_hints, &code, &prefix_upper);

    if missing.is_empty() && removed.is_empty() && guard_problems.is_empty() && typedef_problems.is_empty() {
        return Ok(HeaderFreshness::Fresh);
    }

    Ok(HeaderFreshness::Stale(drift_message(
        &header_path,
        &missing,
        &removed,
        &guard_problems,
        &typedef_problems,
    )))
}

fn drift_message(
    header_path: &Path,
    missing: &[&String],
    removed: &[&String],
    guard_problems: &[String],
    typedef_problems: &[String],
) -> String {
    let mut message = format!(
        "generated FFI exports and the C header at {} are from different runs.",
        header_path.display()
    );
    if !missing.is_empty() {
        message.push_str("\n  exported by the generated source but absent from the header:");
        for name in missing {
            message.push_str(&format!("\n    {name}"));
        }
    }
    if !removed.is_empty() {
        message.push_str("\n  declared by the header but no longer exported:");
        for name in removed {
            message.push_str(&format!("\n    {name}"));
        }
    }
    if !guard_problems.is_empty() {
        message.push_str("\n  cfg guard drift between the generated source and the header's #if guards:");
        for problem in guard_problems {
            message.push_str(&format!("\n    {problem}"));
        }
    }
    if !typedef_problems.is_empty() {
        message.push_str("\n  typedef representation drift (opaque struct vs. scalar handle):");
        for problem in typedef_problems {
            message.push_str(&format!("\n    {problem}"));
        }
    }
    let ffi_crate = header_path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .map_or_else(|| "<ffi-crate>".to_owned(), |name| name.to_string_lossy().into_owned());
    message.push_str(&format!(
        "\n  Run `ALEF_EXPORT_GENERATED_HEADERS=1 cargo build -p {ffi_crate}` so cbindgen regenerates the header \
         (a plain cargo build leaves it untouched), then re-run generation."
    ));
    message
}

/// Every on-disk copy of the cbindgen header: the canonical one in the FFI crate and, when Go is
/// targeted, the copy the generated `build.rs` vendors next to the Go sources. Both are written
/// by the header refresh and must go through the formatter, or a repo that formats `include/*.h`
/// sees a diff right after a clean generate. ~keep
pub(crate) fn ffi_header_copies(config: &ResolvedCrateConfig, base_dir: &Path) -> BTreeSet<PathBuf> {
    let mut copies = BTreeSet::from([ffi_header_path(config, base_dir)]);
    if config.targets(crate::core::config::Language::Go)
        && let Some(go_dir) = config.output_for("go")
    {
        copies.insert(base_dir.join(go_dir).join("include").join(config.ffi_header_name()));
    }
    copies
}

fn ffi_source_root(config: &ResolvedCrateConfig, base_dir: &Path) -> PathBuf {
    ffi_crate_root(config, base_dir).join("src")
}

/// Resolve the header the same way the Zig backend does, so there is one
/// resolution rule rather than two. `ffi_header_name` already carries the
/// `.h` suffix. ~keep
fn ffi_header_path(config: &ResolvedCrateConfig, base_dir: &Path) -> PathBuf {
    ffi_crate_root(config, base_dir)
        .join("include")
        .join(config.ffi_header_name())
}

fn ffi_crate_root(config: &ResolvedCrateConfig, base_dir: &Path) -> PathBuf {
    let crate_path = config.ffi_crate_path();
    let crate_root = crate_path.strip_prefix("../../").unwrap_or(&crate_path);
    base_dir.join(crate_root)
}

fn rust_source_files(source_root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut source_paths = walkdir::WalkDir::new(source_root)
        .follow_links(false)
        .into_iter()
        .filter_map(|entry| match entry {
            Ok(entry) if entry.file_type().is_file() && entry.path().extension().is_some_and(|ext| ext == "rs") => {
                Some(Ok(entry.into_path()))
            }
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<Result<Vec<_>, _>>()?;
    source_paths.sort();
    Ok(source_paths)
}

/// Walk every generated `.rs` file once, collecting both the exported-symbol
/// map (name -> its source `#[cfg(...)]`, if any) and the typedef-kind hints
/// (Rust type name -> struct or scalar) in the same pass. ~keep
type FfiSourceScan = (BTreeMap<String, Option<String>>, BTreeMap<String, TypedefKind>);

fn scan_generated_ffi_source(source_root: &Path) -> anyhow::Result<FfiSourceScan> {
    let reachable = reachable_rust_sources(source_root)?;
    warn_about_unreachable_sources(source_root, &reachable)?;

    let mut exports = BTreeMap::new();
    let mut type_hints = BTreeMap::new();
    for source_path in reachable {
        let source = std::fs::read_to_string(&source_path)
            .with_context(|| format!("failed to read generated FFI source at {}", source_path.display()))?;
        exports.extend(scan_exported_symbols(&source));
        type_hints.extend(rust_type_kind_hints(&source));
    }
    Ok((exports, type_hints))
}

/// The `.rs` files that are actually part of the compiled crate, walked from `lib.rs`
/// through `mod` and `include!` declarations.
///
/// Scanning the whole `src/` directory instead was wrong in a way no `cargo build` could
/// ever fix. A `.rs` file that no `mod` or `include!` reaches is not compiled, so its
/// `#[unsafe(no_mangle)]` functions are not in the library, and cbindgen -- which expands
/// the same module graph -- correctly never declares them. Counting them as "exported by
/// the generated source" reported a header drift whose only suggested remedy (run a cargo
/// build so cbindgen refreshes the header) could not converge, because the header was
/// already right. The consumer that surfaced this had two hand-written FFI files whose
/// `include!` lines a regen had dropped months earlier; the gate blamed the header for
/// every run since. ~keep
///
/// Falls back to the directory walk when there is no `lib.rs` to walk from -- an empty
/// export set would silently pass the gate rather than fail it, which is the one outcome
/// a freshness check must never produce.
fn reachable_rust_sources(source_root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let crate_root = source_root.join("lib.rs");
    if !crate_root.is_file() {
        return rust_source_files(source_root);
    }

    let mut queue = vec![crate_root];
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let mut reachable = Vec::new();
    while let Some(path) = queue.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        queue.extend(module_children(&path, &source));
        reachable.push(path);
    }
    reachable.sort();
    Ok(reachable)
}

/// Report `.rs` files under the FFI crate's `src/` that nothing declares.
///
/// Reported rather than failed: an unreferenced file is dead weight, not drift between
/// the header and the source, and this gate exists for the latter. Warning keeps the
/// discovery loud -- the alternative to the old (wrong) hard failure is not silence. ~keep
fn warn_about_unreachable_sources(source_root: &Path, reachable: &[PathBuf]) -> anyhow::Result<()> {
    let reachable: BTreeSet<&Path> = reachable.iter().map(PathBuf::as_path).collect();
    for path in rust_source_files(source_root)? {
        if !reachable.contains(path.as_path()) {
            tracing::warn!(
                "{} is not reachable from lib.rs through any `mod` or `include!` declaration, so it is \
                 not compiled into the crate and its exports are absent from the C header -- declare it \
                 or delete it",
                path.display()
            );
        }
    }
    Ok(())
}

/// The files a single source file pulls into the module graph.
///
/// Handles the three shapes that name another file: `mod name;` (in any visibility),
/// `#[path = "..."] mod name;`, and `include!("...")`. An inline `mod name { ... }` names
/// no file and is skipped by the trailing-`;` requirement. Non-existent candidates are
/// dropped rather than reported: a `mod` whose file is missing is a compile error the
/// Rust toolchain states far better than this walk could. ~keep
fn module_children(path: &Path, source: &str) -> Vec<PathBuf> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
    // ~keep `lib.rs`, `main.rs` and `mod.rs` are the module's own directory; every other
    // file owns a subdirectory named after it (the 2018-edition layout).
    let module_dir = if matches!(stem, "lib" | "main" | "mod") {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    };

    let mut children = Vec::new();
    let mut path_attribute: Option<String> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(target) = path_attribute_target(trimmed) {
            path_attribute = Some(target.to_string());
            continue;
        }
        if let Some(target) = include_target(trimmed) {
            children.push(parent.join(target));
            continue;
        }
        if let Some(name) = module_declaration_name(trimmed) {
            match path_attribute.take() {
                Some(relative) => children.push(module_dir.join(relative)),
                None => {
                    children.push(module_dir.join(format!("{name}.rs")));
                    children.push(module_dir.join(name).join("mod.rs"));
                }
            }
            continue;
        }
        if !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with("#[") {
            path_attribute = None;
        }
    }
    children.retain(|candidate| candidate.is_file());
    children
}

/// `#[path = "relative/file.rs"]` -- the override that decouples a module from its name.
fn path_attribute_target(line: &str) -> Option<&str> {
    line.strip_prefix("#[path = \"")?.split('"').next()
}

/// `include!("relative/file.rs")` -- resolved against the *including file's* directory,
/// which is what rustc does, and not against the module directory. ~keep
fn include_target(line: &str) -> Option<&str> {
    line.strip_prefix("include!(\"")?.split('"').next()
}

/// The module name in a file-backed `mod` declaration, in any visibility.
///
/// The trailing `;` is what separates a file-backed declaration from an inline
/// `mod name { ... }`, which names no file at all. ~keep
fn module_declaration_name(line: &str) -> Option<&str> {
    let declaration = line.strip_suffix(';')?.trim_end();
    let after_visibility = declaration
        .strip_prefix("pub(crate) ")
        .or_else(|| declaration.strip_prefix("pub(super) "))
        .or_else(|| declaration.strip_prefix("pub "))
        .unwrap_or(declaration);
    let name = after_visibility.strip_prefix("mod ")?.trim();
    (!name.is_empty()
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_'))
    .then_some(name)
}

/// Test-only convenience wrapper: production code needs the cfg-carrying map
/// from `scan_generated_ffi_source`, not a bare name set. ~keep
#[cfg(test)]
fn exported_symbols_in_dir(source_root: &Path) -> anyhow::Result<BTreeSet<String>> {
    Ok(scan_generated_ffi_source(source_root)?.0.into_keys().collect())
}

/// Collect the `#[no_mangle] extern "C"` function names the generated source
/// exports, paired with the source `#[cfg(...)]` predicate (if any) that
/// gates each one. cfg is always the attribute immediately above
/// `#[unsafe(no_mangle)]` in every alef FFI template — see
/// `backends/ffi/templates/free_function_header.jinja` and the sibling
/// `_len` companion in `backends/ffi/gen_bindings/functions/signatures.rs`.
///
/// An attribute is accumulated across lines until its delimiters balance
/// before being interpreted, because rustfmt wraps a long predicate
/// (`any(all(...), all(...))`) over several lines and only the first of those
/// lines starts with `#[`. Reading each line in isolation dropped the
/// predicate *and* let the continuation lines fall through to the state reset
/// below, recording a gated export as if it carried no cfg at all — which
/// then reported the correctly-guarded header as drifted.
///
/// A hand-written `[crates.custom_modules] ffi` file that instead wraps a
/// whole `mod`/`impl` block in `#[cfg(...)]` is invisible to this per-fn
/// scan — same blind spot the original name-only scanner already had. ~keep
fn scan_exported_symbols(source: &str) -> BTreeMap<String, Option<String>> {
    let mut exports = BTreeMap::new();
    let mut no_mangle_seen = false;
    let mut pending_cfg: Option<String> = None;
    let mut open_attribute: Option<String> = None;

    for line in source.lines() {
        let trimmed = line.trim();
        match accumulate_attribute(trimmed, &mut open_attribute) {
            AttributeLine::Pending => continue,
            AttributeLine::Complete(attribute) => {
                apply_attribute(&attribute, &mut no_mangle_seen, &mut pending_cfg);
                continue;
            }
            AttributeLine::Other => {}
        }
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if let Some(name) = extern_c_fn_name(trimmed) {
            if no_mangle_seen {
                exports.insert(name, pending_cfg.take());
            }
            no_mangle_seen = false;
            pending_cfg = None;
            continue;
        }
        no_mangle_seen = false;
        pending_cfg = None;
    }

    exports
}

fn apply_attribute(attribute: &str, no_mangle_seen: &mut bool, pending_cfg: &mut Option<String>) {
    if attribute.contains("no_mangle") {
        *no_mangle_seen = true;
    }
    match extract_cfg_attribute(attribute) {
        CfgAttribute::NotCfg => {}
        CfgAttribute::Predicate(predicate) => *pending_cfg = Some(predicate),
        CfgAttribute::Unparsed(raw) => {
            tracing::warn!(
                attribute = %attribute,
                "could not delimit a #[cfg(...)] predicate in the generated FFI source; \
                 guard parity for the export below it is checked against the raw text"
            );
            *pending_cfg = Some(raw);
        }
    }
}

/// The three outcomes of reading one whole attribute. `Unparsed` exists so a
/// cfg this scanner cannot delimit never collapses into the same `None` that
/// means "this export is genuinely unconditional" — that conflation is what
/// turned a wrapped predicate into a spurious guard-drift report, and it would
/// do so again for any future attribute shape the parser does not anticipate.
/// Its raw text still feeds `required_feature_macros`, whose `feature = "..."`
/// scan is substring-based and so degrades gracefully. ~keep
enum CfgAttribute {
    NotCfg,
    Predicate(String),
    Unparsed(String),
}

fn extract_cfg_attribute(attribute: &str) -> CfgAttribute {
    let Some(rest) = attribute.strip_prefix("#[cfg(") else {
        return CfgAttribute::NotCfg;
    };
    match rest.strip_suffix(")]") {
        Some(predicate) => CfgAttribute::Predicate(normalize_cfg_predicate(predicate)),
        None => CfgAttribute::Unparsed(normalize_cfg_predicate(rest)),
    }
}

/// What one trimmed source line contributed to the attribute accumulator.
enum AttributeLine {
    /// Attribute text whose delimiters have not balanced yet — there is nothing
    /// to interpret and the caller must not run its own line handling, or the
    /// continuation lines of a wrapped attribute fall through to a state reset.
    Pending,
    /// A whole attribute, collapsed onto one line.
    Complete(String),
    /// Not attribute text; the caller's own line handling applies.
    Other,
}

/// Feed one trimmed source line to the attribute accumulator.
///
/// Both source scanners in this module read line-by-line, and both must treat a
/// rustfmt-wrapped attribute as one unit: only the first line of a wrapped
/// `#[cfg(any(all(...), all(...)))]` or `#[derive(...)]` starts with `#[`, and
/// the continuation lines look like ordinary code. `scan_exported_symbols` read
/// them in isolation and recorded a cfg-gated export as unconditional, which
/// reported a correctly-guarded header as drifted; `rust_type_kind_hints` reads
/// them and drops a `#[repr(...)]` hint recorded on an earlier line. Sharing one
/// accumulator is what stops the two from disagreeing about where an attribute
/// ends. ~keep
fn accumulate_attribute(trimmed: &str, open_attribute: &mut Option<String>) -> AttributeLine {
    if let Some(mut attribute) = open_attribute.take() {
        attribute.push(' ');
        attribute.push_str(trimmed);
        if delimiter_balance(&attribute) > 0 {
            *open_attribute = Some(attribute);
            return AttributeLine::Pending;
        }
        return AttributeLine::Complete(attribute);
    }
    if trimmed.starts_with("#[") {
        if delimiter_balance(trimmed) > 0 {
            *open_attribute = Some(trimmed.to_owned());
            return AttributeLine::Pending;
        }
        return AttributeLine::Complete(trimmed.to_owned());
    }
    AttributeLine::Other
}

/// Net nesting depth contributed by one chunk of attribute text. Delimiters
/// inside a string literal are ignored so a feature value that happens to
/// contain a bracket cannot unbalance the count. ~keep
fn delimiter_balance(text: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;

    for character in text.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        match character {
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }

    depth
}

/// Collapse the line breaks and indentation rustfmt introduces when it wraps a
/// long predicate, so a wrapped `#[cfg(...)]` yields byte-for-byte the same
/// string as its single-line equivalent. The result is both the key the guard
/// comparison reasons over and the text quoted back in the failure message, so
/// it must not carry newlines. Whitespace inside string literals is preserved
/// verbatim — only the predicate's own layout is normalised. ~keep
fn normalize_cfg_predicate(predicate: &str) -> String {
    let mut normalized = String::with_capacity(predicate.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut pending_space = false;

    for character in predicate.chars() {
        if in_string {
            normalized.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        if character.is_whitespace() {
            pending_space = !normalized.is_empty();
            continue;
        }
        let closes_group = matches!(character, ')' | ']' | '}' | ',');
        let opens_group = normalized.ends_with(['(', '[', '{']);
        if pending_space && !closes_group && !opens_group {
            normalized.push(' ');
        }
        pending_space = false;
        if character == '"' {
            in_string = true;
        }
        normalized.push(character);
    }

    normalized
}

/// Test-only convenience wrapper around `scan_exported_symbols` for tests
/// that only care about names, not cfg predicates. ~keep
#[cfg(test)]
fn exported_symbols(source: &str) -> BTreeSet<String> {
    scan_exported_symbols(source).into_keys().collect()
}

fn extern_c_fn_name(line: &str) -> Option<String> {
    const MARKER: &str = "extern \"C\" fn ";
    let start = line.find(MARKER)? + MARKER.len();
    let rest = &line[start..];
    let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

/// Collect prefixed snake_case function-name occurrences declared by the
/// header, with the byte offset (into the comment-stripped `code` passed in)
/// where each occurrence starts — the offset is what lets the guard-parity
/// check find which `#if` frames enclose a given declaration.
///
/// cbindgen emits function names in snake_case and type names in PascalCase,
/// so the case of the character after the prefix discriminates the two.
/// Whitespace before `(` is accepted because C formatters may split a long
/// declaration after its function name. ~keep
fn header_declared_function_occurrences(code: &str, prefix: &str) -> Vec<(usize, String)> {
    let mut declared = Vec::new();
    let needle = format!("{prefix}_");

    for (offset, _) in code.match_indices(&needle) {
        if offset > 0 && is_identifier_char(code.as_bytes()[offset - 1]) {
            continue;
        }
        let candidate: String = code[offset..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let suffix = &code[offset + candidate.len()..];
        let is_declaration = suffix.trim_start().starts_with('(');
        if is_declaration && !candidate.chars().any(|c| c.is_uppercase()) {
            declared.push((offset, candidate));
        }
    }

    declared
}

/// Test-only convenience wrapper: production code needs byte offsets (to
/// resolve guard membership), so it calls `header_declared_function_occurrences`
/// directly on an already comment-stripped `code` string. ~keep
#[cfg(test)]
fn header_declared_functions(header: &str, prefix: &str) -> BTreeSet<String> {
    let code = strip_c_comments(header);
    header_declared_function_occurrences(&code, prefix)
        .into_iter()
        .map(|(_, name)| name)
        .collect()
}

fn strip_c_comments(source: &str) -> String {
    let mut code = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut in_block_comment = false;

    while let Some(character) = chars.next() {
        if in_block_comment {
            if character == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_block_comment = false;
            }
            continue;
        }
        if character == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_block_comment = true;
            continue;
        }
        if character == '/' && chars.peek() == Some(&'/') {
            chars.next();
            for comment_character in chars.by_ref() {
                if comment_character == '\n' {
                    code.push('\n');
                    break;
                }
            }
            continue;
        }
        code.push(character);
    }

    code
}

fn is_identifier_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

// --- cfg guard parity -------------------------------------------------------

/// What an enclosing `#if`/`#elif`/`#ifdef` contributes to a declaration's
/// guard: either a known set of `defined(MACRO)` names, or `Opaque` for a
/// condition this scanner can't attribute to specific macros (`#ifndef`, or
/// any `#if` whose condition has no literal `defined(...)`, such as a C23
/// `__STDC_VERSION__` check). `Opaque` still counts as "some guard is
/// active" — it just contributes no macro names to the prefix-scoped
/// membership test, so it can never falsely satisfy or falsely violate a
/// feature-macro check. ~keep
#[derive(Clone)]
enum GuardFrame {
    Defined(BTreeSet<String>),
    Opaque,
}

fn parse_guard_condition(condition: &str) -> GuardFrame {
    let mut macros = BTreeSet::new();
    let mut remainder = condition;
    while let Some(start) = remainder.find("defined(") {
        let after = &remainder[start + "defined(".len()..];
        let Some(end) = after.find(')') else { break };
        let name = after[..end].trim();
        if !name.is_empty() {
            macros.insert(name.to_string());
        }
        remainder = &after[end + 1..];
    }
    if macros.is_empty() {
        GuardFrame::Opaque
    } else {
        GuardFrame::Defined(macros)
    }
}

/// Active `#if`/`#ifdef`/`#else` nesting at each line of a comment-stripped
/// header, as the byte offset where the line begins paired with the guard
/// stack in effect for that line. Backslash-newline continuations are removed
/// before parsing directives, while offsets retain the original physical lines.
///
/// This is a line-oriented approximation, not a real preprocessor: `#elif`
/// forgets that prior branches were false (it just replaces the top frame),
/// and `#ifndef`/`#else` collapse to `GuardFrame::Opaque`. Both
/// simplifications are safe for this checker's purpose — they can only make
/// a guard look less specific than it is, never invent a macro membership
/// that isn't literally written in an `#if` condition. ~keep
fn guard_stack_by_line(code: &str) -> Vec<(usize, Vec<GuardFrame>)> {
    let mut stack: Vec<GuardFrame> = Vec::new();
    let mut lines = Vec::new();
    let mut offset = 0usize;
    let mut logical_line = String::new();
    let mut physical_offsets = Vec::new();
    let mut physical_lines = code.split_inclusive('\n').peekable();

    while let Some(line) = physical_lines.next() {
        physical_offsets.push(offset);
        offset += line.len();
        let continued = line.strip_suffix("\\\r\n").or_else(|| line.strip_suffix("\\\n"));
        logical_line.push_str(continued.unwrap_or(line));
        if continued.is_some() && physical_lines.peek().is_some() {
            continue;
        }
        update_guard_stack(&mut stack, logical_line.trim());
        lines.extend(physical_offsets.drain(..).map(|offset| (offset, stack.clone())));
        logical_line.clear();
    }

    lines
}

fn update_guard_stack(stack: &mut Vec<GuardFrame>, directive: &str) {
    if let Some(condition) = directive.strip_prefix("#if ") {
        stack.push(parse_guard_condition(condition));
    } else if let Some(condition) = directive.strip_prefix("#elif ") {
        stack.pop();
        stack.push(parse_guard_condition(condition));
    } else if let Some(macro_name) = directive.strip_prefix("#ifdef ") {
        stack.push(GuardFrame::Defined(BTreeSet::from([macro_name.trim().to_string()])));
    } else if directive.starts_with("#ifndef") {
        stack.push(GuardFrame::Opaque);
    } else if directive.starts_with("#else") {
        stack.pop();
        stack.push(GuardFrame::Opaque);
    } else if directive.starts_with("#endif") {
        stack.pop();
    }
}

fn active_prefix_macros(
    stack_by_line: &[(usize, Vec<GuardFrame>)],
    byte_offset: usize,
    prefix_upper: &str,
) -> BTreeSet<String> {
    let feature_prefix = format!("{prefix_upper}_FEATURE_");
    let stack = stack_by_line
        .iter()
        .rev()
        .find(|(line_start, _)| *line_start <= byte_offset)
        .map(|(_, stack)| stack.as_slice())
        .unwrap_or(&[]);

    stack
        .iter()
        .filter_map(|frame| match frame {
            GuardFrame::Defined(names) => Some(names.iter().cloned()),
            GuardFrame::Opaque => None,
        })
        .flatten()
        .filter(|name| name.starts_with(&feature_prefix))
        .collect()
}

/// Mirrors the feature-macro derivation in
/// `backends/ffi/gen_bindings/helpers.rs::cbindgen_feature_defines` /
/// `collect_cfg_feature_names`, which this module cannot import (that module
/// owns FFI generation, not the freshness gate — see the ownership split in
/// this crate's generation pipeline). Every `feature = "x"` substring inside
/// a source `#[cfg(...)]` predicate — regardless of whether it sits under
/// `all(...)`, `any(...)`, or `not(...)` — becomes the macro
/// `{PREFIX_UPPER}_FEATURE_{X_UPPER_SNAKE}` that cbindgen's `[defines]` table
/// maps into the header's `#if defined(...)` guard. If that naming rule ever
/// changes in gen_bindings, it must change here too — the two are
/// intentionally duplicated rather than shared, because a freshness *gate*
/// re-deriving its expectation from the generator it's checking would no
/// longer catch a bug in that derivation itself. ~keep
fn required_feature_macros(cfg: &str, prefix_upper: &str) -> BTreeSet<String> {
    const FEATURE_PREFIX: &str = "feature = \"";
    let mut macros = BTreeSet::new();
    let mut remainder = cfg;
    while let Some(start) = remainder.find(FEATURE_PREFIX) {
        let value = &remainder[start + FEATURE_PREFIX.len()..];
        let Some(end) = value.find('"') else { break };
        if end > 0 {
            let feature = &value[..end];
            let macro_suffix: String = feature
                .chars()
                .map(|character| {
                    if character.is_ascii_alphanumeric() {
                        character.to_ascii_uppercase()
                    } else {
                        '_'
                    }
                })
                .collect();
            macros.insert(format!("{prefix_upper}_FEATURE_{macro_suffix}"));
        }
        remainder = &value[end + 1..];
    }
    macros
}

fn format_defined_guard<'a>(macro_names: impl Iterator<Item = &'a String>) -> String {
    macro_names
        .map(|macro_name| format!("defined({macro_name})"))
        .collect::<Vec<_>>()
        .join(" && ")
}

/// For every header-declared function that alef also generated, confirm the
/// header's `#if` guard (if any) matches the source `#[cfg(...)]` (if any).
/// A function with cfg but no matching guard is exactly the original defect
/// — malformed `[defines]` keys silently dropping the guard while every
/// symbol name still lined up. A function with a guard but no source cfg is
/// the symmetric drift: the header is gating something the source no longer
/// restricts. ~keep
fn function_guard_drift(
    exported: &BTreeMap<String, Option<String>>,
    declared_occurrences: &[(usize, String)],
    code: &str,
    prefix_upper: &str,
) -> Vec<String> {
    let stack_by_line = guard_stack_by_line(code);
    let mut problems = Vec::new();

    for (offset, name) in declared_occurrences {
        let Some(cfg) = exported.get(name) else { continue };
        let active = active_prefix_macros(&stack_by_line, *offset, prefix_upper);

        match cfg {
            Some(cfg_text) => {
                let required = required_feature_macros(cfg_text, prefix_upper);
                if required.is_empty() {
                    continue;
                }
                let missing: Vec<&String> = required
                    .iter()
                    .filter(|macro_name| !active.contains(*macro_name))
                    .collect();
                if !missing.is_empty() {
                    let macro_list = format_defined_guard(missing.iter().copied());
                    problems.push(format!(
                        "{name} is exported under #[cfg({cfg_text})] but the header declares it without the \
                         matching #if {macro_list} guard"
                    ));
                }
            }
            None => {
                if !active.is_empty() {
                    let macro_list = format_defined_guard(active.iter());
                    problems.push(format!(
                        "{name} has no #[cfg(...)] in the generated source but the header declares it inside a \
                         #if {macro_list} guard"
                    ));
                }
            }
        }
    }

    problems
}

mod typedefs;
use typedefs::{TypedefKind, rust_type_kind_hints, typedef_kind_problems};

#[cfg(test)]
#[path = "header_freshness_multiline/tests.rs"]
mod multiline_tests;

#[cfg(test)]
mod tests;
