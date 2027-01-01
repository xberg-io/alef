use std::path::{Path, PathBuf};

use crate::core::ir::{ApiSurface, FunctionDef};

use super::reexports::move_type;

use super::helpers::{ReexportKind, collect_reexport_map, is_pub};
use super::reexports::{UseFilter, collect_use_names};

pub(super) struct SurfaceOffsets {
    types: usize,
    enums: usize,
    errors: usize,
    functions: usize,
}

impl SurfaceOffsets {
    pub(super) fn from_surface(surface: &ApiSurface) -> Self {
        Self {
            types: surface.types.len(),
            enums: surface.enums.len(),
            errors: surface.errors.len(),
            functions: surface.functions.len(),
        }
    }
}

/// Resolves what one extraction recorded for the docs, once every re-export has moved its items to
/// their public paths.
pub(super) fn settle_docs_only(surface: &mut ApiSurface) {
    resolve_method_owners(surface);
    resolve_value_trait_owners(surface);
    record_hidden_names(surface);
}

/// Methods are recorded under the path their `impl` block sits at. Moves those of a type declared
/// elsewhere to it, when exactly one type has that name. ~keep
fn resolve_method_owners(surface: &mut ApiSurface) {
    let short_name = |path: &str| path.rsplit("::").next().unwrap_or(path).to_string();
    let orphans: Vec<String> = surface
        .docs_only
        .rust_methods
        .keys()
        .filter(|path| !surface.types.iter().any(|ty| &ty.rust_path == *path))
        .cloned()
        .collect();
    for orphan in orphans {
        let name = short_name(&orphan);
        let mut owners = surface.types.iter().filter(|ty| short_name(&ty.rust_path) == name);
        if let (Some(owner), None) = (owners.next(), owners.next()) {
            let owner_path = owner.rust_path.clone();
            surface.docs_only.move_owner(&orphan, &owner_path);
        }
    }
}

/// As [`resolve_method_owners`], for comparison traits. A path that matches no item and whose
/// short name is shared stays unresolved, so no binding compares a type that may not allow it. ~keep
fn resolve_value_trait_owners(surface: &mut ApiSurface) {
    let paths: ahash::AHashSet<String> = surface
        .types
        .iter()
        .map(|ty| ty.rust_path.clone())
        .chain(surface.enums.iter().map(|e| e.rust_path.clone()))
        .collect();
    reown(&mut surface.docs_only.value_traits, &paths);
    reown(&mut surface.docs_only.gated_value_traits, &paths);
}

/// Move entries recorded under a path no item has to the only item of that name.
fn reown<V>(traits: &mut std::collections::BTreeMap<String, V>, paths: &ahash::AHashSet<String>)
where
    V: Default + Extend<V::Item> + IntoIterator,
{
    let short_name = |path: &str| path.rsplit("::").next().unwrap_or(path).to_string();
    let orphans: Vec<String> = traits.keys().filter(|path| !paths.contains(*path)).cloned().collect();
    for orphan in orphans {
        let name = short_name(&orphan);
        let mut owners = paths.iter().filter(|path| short_name(path) == name);
        if let (Some(owner), None) = (owners.next(), owners.next())
            && let Some(found) = traits.remove(&orphan)
        {
            traits.entry(owner.clone()).or_default().extend(found);
        }
    }
}

/// Names the items whose public path runs through a `#[doc(hidden)]` module. A name that is also
/// public elsewhere, or that a `pub use` names, stays visible. The items themselves are left as they
/// are, so bindings keep them. ~keep
fn record_hidden_names(surface: &mut ApiSurface) {
    let docs_only = &mut surface.docs_only;
    let mut prefixes = std::mem::take(&mut docs_only.hidden_module_prefixes);
    let carried = std::mem::take(&mut docs_only.carried_hidden_paths);
    prefixes.retain(|prefix| {
        let module = prefix.trim_end_matches("::").rsplit("::").next();
        !module.is_some_and(|module| docs_only.published_modules.contains(module))
    });
    if prefixes.is_empty() && carried.is_empty() {
        return;
    }
    let items = (surface.types.iter().map(|ty| (&ty.name, &ty.rust_path)))
        .chain(surface.enums.iter().map(|en| (&en.name, &en.rust_path)))
        .chain(surface.errors.iter().map(|error| (&error.name, &error.rust_path)))
        .chain(surface.functions.iter().map(|func| (&func.name, &func.rust_path)));
    // A module re-exported out of a hidden one publishes what it holds. The hidden module's own
    // name is part of the prefix, so it never counts. ~keep
    let is_published =
        |module: &str| docs_only.published_names.contains(module) || docs_only.published_modules.contains(module);
    let is_hidden_by = |prefix: &String, path: &str| {
        // The last segment is the item itself. ~keep
        path.strip_prefix(prefix.as_str())
            .is_some_and(|rest| !rest.rsplit("::").skip(1).any(is_published))
    };
    let (hidden, visible): (Vec<_>, Vec<_>) = items
        .partition(|(_, path)| carried.contains(*path) || prefixes.iter().any(|prefix| is_hidden_by(prefix, path)));
    let visible: std::collections::HashSet<&String> = visible.into_iter().map(|(name, _)| name).collect();
    let names: Vec<String> = hidden
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| !visible.contains(name) && !surface.docs_only.published_names.contains(*name))
        .cloned()
        .collect();
    surface.docs_only.hidden_names.extend(names);
}

/// Resolve the directory that owns a module file's *children* -- the files backing any
/// `mod x;` declarations with no inline body found inside it.
///
/// For `mod.rs` and actual crate-entry `lib.rs`/`main.rs` files, children live beside the file.
/// Nested modules named `lib.rs` or `main.rs` own same-named directories like any other sibling
/// module. For any other file -- a 2018-edition "sibling" module file such as `ssrf.rs` or
/// `config.rs` -- children live in a same-named subdirectory beside it (`ssrf/`, `config/`).
/// Every caller that resolves a `mod x;` declaration's file must go through this function:
/// using `source.parent()` directly is only correct for `mod.rs` or a crate entry, and silently
/// searches the wrong directory (one level too shallow) for a sibling-style file, missing the
/// module entirely. ~keep
pub(super) fn module_children_dir(source: &Path, source_is_crate_root: bool) -> PathBuf {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    match source.file_name().and_then(|n| n.to_str()) {
        Some("mod.rs") => parent.to_path_buf(),
        Some("lib.rs") | Some("main.rs") if source_is_crate_root => parent.to_path_buf(),
        _ => match source.file_stem().and_then(|s| s.to_str()) {
            Some(stem) if !stem.is_empty() => parent.join(stem),
            _ => parent.to_path_buf(),
        },
    }
}

/// Resolve the file that declares (and may carry a `pub use` re-exporting) the module whose own
/// files live in `module_dir` -- the inverse of [`module_children_dir`].
///
/// The declaring file is either `<module_dir>/mod.rs` (`lib.rs`/`main.rs` at the crate root), or
/// the 2018-edition sibling file `<module_dir's parent>/<module_dir's name>.rs` beside it.
fn find_module_declaring_file(module_dir: &Path) -> Option<PathBuf> {
    for candidate_name in ["mod.rs", "lib.rs", "main.rs"] {
        let candidate = module_dir.join(candidate_name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    let name = module_dir.file_name()?.to_str()?;
    let sibling = module_dir.parent()?.join(format!("{name}.rs"));
    if sibling.exists() { Some(sibling) } else { None }
}

/// Publish `func` from `parent_prefix`, keeping the path it is declared at: a
/// `#[serde(default = "…")]` may name either. ~keep
pub(super) fn repath_function(func: &mut FunctionDef, parent_prefix: &str) {
    if func.original_rust_path.is_empty() {
        func.original_rust_path = func.rust_path.clone();
    }
    func.rust_path = format!("{parent_prefix}::{}", func.name);
}

/// Put a flattened module back into the declared path of `func`, whose `rust_path` omits it.
pub(super) fn record_flattened_module(func: &mut FunctionDef, parent_prefix: &str, mod_name: &str) {
    let declared = if func.original_rust_path.is_empty() {
        &func.rust_path
    } else {
        &func.original_rust_path
    };
    if let Some(below) = declared.strip_prefix(&format!("{parent_prefix}::")) {
        func.original_rust_path = format!("{parent_prefix}::{mod_name}::{below}");
    }
}

/// Apply named re-export shortening from the parent module file.
///
/// When a source file like `cache/core.rs` produces items with paths like
/// `sample_core::cache::core::GenericCache`, and the parent `cache/mod.rs` has
/// `pub use core::{GenericCache, ...}`, this shortens the path to
/// `sample_core::cache::GenericCache`.
///
/// Finds the parent's declaring file via [`find_module_declaring_file`], so a parent module
/// written in 2018-edition sibling-file style (`types/config.rs` owning `types/config/`) is
/// found exactly like a `mod.rs`-style parent -- not just the `<parent_dir>/mod.rs` and
/// `<parent_dir>/lib.rs` cases this function originally special-cased. ~keep
pub(super) fn apply_parent_reexport_shortening(
    source: &Path,
    crate_name: &str,
    module_path: &str,
    surface: &mut ApiSurface,
    offsets: SurfaceOffsets,
) {
    let parent_dir = match source.parent() {
        Some(p) => p,
        None => return,
    };

    let parent_content = match find_module_declaring_file(parent_dir) {
        Some(declaring_file) if declaring_file != source => std::fs::read_to_string(&declaring_file).ok(),
        _ => None,
    };

    let Some(content) = parent_content else {
        return;
    };

    let Ok(parent_file) = syn::parse_file(&content) else {
        return;
    };

    let mod_name = source.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if mod_name.is_empty() || mod_name == "mod" {
        return;
    }

    let reexport_map = collect_reexport_map(&parent_file.items);
    // `pub use module::child::*` publishes `child`, not `module`: a public `module` keeps its path. ~keep
    let keeps_path = matches!(reexport_map.get(mod_name), Some(ReexportKind::NestedGlob { .. }))
        && parent_file
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Mod(m) if m.ident == mod_name && is_pub(&m.vis)));

    let mut reexported_names = std::collections::HashSet::new();
    for item in &parent_file.items {
        if !keeps_path
            && let syn::Item::Use(item_use) = item
            && is_pub(&item_use.vis)
            && let syn::UseTree::Path(use_path) = &item_use.tree
            && use_path.ident == mod_name
        {
            match collect_use_names(&use_path.tree) {
                UseFilter::All => {
                    let parent_module_path = module_path.rsplit_once("::").map(|(p, _)| p).unwrap_or("");
                    let parent_prefix = if parent_module_path.is_empty() {
                        crate_name.to_string()
                    } else {
                        format!("{crate_name}::{parent_module_path}")
                    };
                    for ty in &mut surface.types[offsets.types..] {
                        move_type(&mut surface.docs_only, ty, &parent_prefix);
                    }
                    for en in &mut surface.enums[offsets.enums..] {
                        en.rust_path = format!("{parent_prefix}::{}", en.name);
                    }
                    for error in &mut surface.errors[offsets.errors..] {
                        error.rust_path = format!("{parent_prefix}::{}", error.name);
                    }
                    for func in &mut surface.functions[offsets.functions..] {
                        repath_function(func, &parent_prefix);
                    }
                    return;
                }
                UseFilter::Names(names) => {
                    reexported_names.extend(names);
                }
            }
        }
    }

    let flattens = match reexport_map.get(mod_name) {
        Some(ReexportKind::Glob) => true,
        Some(ReexportKind::NestedGlob { .. }) => !keeps_path,
        _ => false,
    };
    if let Some(ReexportKind::Names(names)) = reexport_map.get(mod_name) {
        reexported_names.extend(names.iter().cloned());
    } else if let Some(ReexportKind::NestedGlob { names, .. }) = reexport_map.get(mod_name)
        && keeps_path
    {
        reexported_names.extend(names.iter().cloned());
    } else if flattens {
        let parent_module_path = module_path.rsplit_once("::").map(|(p, _)| p).unwrap_or("");
        let parent_prefix = if parent_module_path.is_empty() {
            crate_name.to_string()
        } else {
            format!("{crate_name}::{parent_module_path}")
        };
        for ty in &mut surface.types[offsets.types..] {
            move_type(&mut surface.docs_only, ty, &parent_prefix);
        }
        for en in &mut surface.enums[offsets.enums..] {
            en.rust_path = format!("{parent_prefix}::{}", en.name);
        }
        for error in &mut surface.errors[offsets.errors..] {
            error.rust_path = format!("{parent_prefix}::{}", error.name);
        }
        for func in &mut surface.functions[offsets.functions..] {
            repath_function(func, &parent_prefix);
        }
        return;
    }

    if reexported_names.is_empty() {
        return;
    }

    let parent_module_path = module_path.rsplit_once("::").map(|(p, _)| p).unwrap_or("");
    let parent_prefix = if parent_module_path.is_empty() {
        crate_name.to_string()
    } else {
        format!("{crate_name}::{parent_module_path}")
    };

    for ty in &mut surface.types[offsets.types..] {
        if reexported_names.contains(&ty.name) {
            move_type(&mut surface.docs_only, ty, &parent_prefix);
        }
    }
    for en in &mut surface.enums[offsets.enums..] {
        if reexported_names.contains(&en.name) {
            en.rust_path = format!("{parent_prefix}::{}", en.name);
        }
    }
    for error in &mut surface.errors[offsets.errors..] {
        if reexported_names.contains(&error.name) {
            error.rust_path = format!("{parent_prefix}::{}", error.name);
        }
    }
    for func in &mut surface.functions[offsets.functions..] {
        if reexported_names.contains(&func.name) {
            repath_function(func, &parent_prefix);
        }
    }
}

/// Derive the module path from a source file's location relative to the crate source root.
///
/// For `lib.rs` (the root), returns `""`.
/// For `src/cache/core.rs` relative to `src/`, returns `"cache::core"`.
/// For `src/types/mod.rs` relative to `src/`, returns `"types"`.
/// Nested `lib.rs`/`main.rs` files retain their module names.
/// Falls back to `""` if the path can't be derived (e.g. file is outside the crate tree).
pub(super) fn derive_module_path(source: &Path, crate_src_dir: Option<&Path>) -> String {
    let Some(root) = crate_src_dir else {
        return String::new();
    };

    let root_canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let source_canonical = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());

    let Ok(relative) = source_canonical.strip_prefix(&root_canonical) else {
        return String::new();
    };

    if relative.components().count() == 1 && matches!(relative.to_str(), Some("lib.rs" | "main.rs")) {
        return String::new();
    }
    let mut segments = Vec::new();
    for component in relative.iter() {
        let s = component.to_string_lossy();
        if s == "mod.rs" {
            continue;
        } else if let Some(stem) = s.strip_suffix(".rs") {
            segments.push(stem.to_string());
        } else {
            segments.push(s.to_string());
        }
    }

    segments.join("::")
}

/// Reject any extracted item whose final `rust_path` still runs through a module the crate
/// itself declared without `pub` (issue #466: alef must never hand a backend an unreachable
/// path such as `crate::config::primitives::Thing` when `config` is a private module -- the
/// generated FFI call site cannot name it and the consumer's build fails with `E0433`).
///
/// `private_module_paths` is the full set of `crate`-relative module paths (e.g.
/// `"types::config"`) that were walked only because *some* ancestor's `pub use` bridged them --
/// every module in this set is still private in its own right. The named-reexport shortening in
/// [`super::reexports::extract_module`] is expected to rewrite every bridged item's `rust_path`
/// past every such segment before extraction finishes; this is the safety net for the case where
/// it could not -- e.g. a multi-hop `pub use a::b::c::Thing;` whose intermediate segment `b`
/// carries no re-export of its own, so no rewrite ever fires and the item's `rust_path` still
/// contains the private prefix. Fails loudly with every offending path named, rather than
/// silently shipping a path nothing outside the crate can spell. ~keep
pub(super) fn validate_no_private_path_leaks(
    surface: &ApiSurface,
    crate_name: &str,
    private_module_paths: &ahash::AHashSet<String>,
) -> anyhow::Result<()> {
    if private_module_paths.is_empty() {
        return Ok(());
    }

    let mut offenders: Vec<String> = Vec::new();
    let crate_prefix = format!("{crate_name}::");

    let mut check = |rust_path: &str| {
        let Some(rest) = rust_path.strip_prefix(&crate_prefix) else {
            return;
        };
        let segments: Vec<&str> = rest.split("::").collect();
        // The last segment is the item's own name, never a module -- only proper prefixes of
        // the module path can match a recorded private module. ~keep
        for end in 1..segments.len() {
            let prefix = segments[..end].join("::");
            if private_module_paths.contains(&prefix) {
                offenders.push(format!("{rust_path} (via private module `{crate_name}::{prefix}`)"));
                return;
            }
        }
    };

    for ty in &surface.types {
        check(&ty.rust_path);
    }
    for en in &surface.enums {
        check(&en.rust_path);
    }
    for error in &surface.errors {
        check(&error.rust_path);
    }
    for func in &surface.functions {
        check(&func.rust_path);
    }

    if offenders.is_empty() {
        return Ok(());
    }

    offenders.sort();
    anyhow::bail!(
        "alef: unreachable private-module path(s) in extracted API surface -- these items are \
         only reachable through a module the crate declared without `pub`, and no bridging \
         `pub use` could be resolved all the way to a public path. Emitting them would produce \
         a generated binding that cannot compile (rustc E0433). Re-export the item directly from \
         every module on its path, or exclude it explicitly:\n  {}",
        offenders.join("\n  ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_only_omit_entry_basenames_at_the_crate_source_root() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("src");
        std::fs::create_dir_all(root.join("nested")).unwrap();
        for basename in ["main", "lib"] {
            let entry = root.join(format!("{basename}.rs"));
            let nested = root.join(format!("nested/{basename}.rs"));
            std::fs::write(&entry, "").unwrap();
            std::fs::write(&nested, "").unwrap();
            assert_eq!(derive_module_path(&entry, Some(&root)), "");
            assert_eq!(derive_module_path(&nested, Some(&root)), format!("nested::{basename}"));
        }
    }
}
