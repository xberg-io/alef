use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::core::ir::{ApiSurface, DocsOnly, TypeDef};
use anyhow::Result;
use syn;

use super::helpers::ReexportKind;
use super::helpers::extract_cfg_condition;

/// The source files one extraction run has walked, and the surface each workspace sibling crate
/// yielded.
///
/// The sibling surfaces are kept whole, before any `pub use` name filter, so a later re-export
/// of the same crate naming other items still finds them; the file list alone used to make the
/// first re-export's filter final for the whole run.
#[derive(Default)]
pub(crate) struct VisitedSources {
    files: Vec<PathBuf>,
    sibling_surfaces: ahash::AHashMap<PathBuf, ApiSurface>,
}

impl VisitedSources {
    /// Whether `path` (canonicalized by the caller) has already been walked.
    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.files.iter().any(|file| file == path)
    }

    /// Record `path` (canonicalized by the caller) as walked.
    pub(crate) fn push(&mut self, path: PathBuf) {
        self.files.push(path);
    }
}

/// Resolve a `pub use` tree, extracting re-exported items from workspace sibling crates.
pub(crate) fn resolve_use_tree(
    tree: &syn::UseTree,
    crate_name: &str,
    surface: &mut ApiSurface,
    workspace_root: Option<&Path>,
    visited: &mut VisitedSources,
    attrs: &[syn::Attribute],
) -> Result<()> {
    let cfg = extract_cfg_condition(attrs);
    match tree {
        syn::UseTree::Path(use_path) => {
            let root_ident = use_path.ident.to_string();

            if root_ident == "self" || root_ident == "super" || root_ident == "crate" {
                return Ok(());
            }

            resolve_external_use(
                &root_ident,
                &use_path.tree,
                crate_name,
                surface,
                workspace_root,
                visited,
                cfg,
            )
        }
        syn::UseTree::Group(group) => {
            for tree in &group.items {
                resolve_use_tree(tree, crate_name, surface, workspace_root, visited, attrs)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Resolve `pub use external_crate::...` by finding the crate source and extracting named items.
fn resolve_external_use(
    ext_crate_name: &str,
    subtree: &syn::UseTree,
    crate_name: &str,
    surface: &mut ApiSurface,
    workspace_root: Option<&Path>,
    visited: &mut VisitedSources,
    cfg: Option<String>,
) -> Result<()> {
    let Some(crate_source) = find_crate_source(ext_crate_name, workspace_root) else {
        return Ok(());
    };

    let canonical = std::fs::canonicalize(&crate_source).unwrap_or_else(|_| crate_source.clone());
    // A sibling reached again, possibly by a `pub use` naming different items than the one that
    // first extracted it: merge from the whole surface it yielded, never from the first filter. ~keep
    if let Some(ext_surface) = visited.sibling_surfaces.get(&canonical) {
        merge_by_use_filter(surface, ext_surface.clone(), subtree, cfg);
        return Ok(());
    }
    // Visited but not yet cached: the sibling is still being extracted further up the stack (a
    // re-export cycle), or the file is the host crate's own source. ~keep
    if visited.contains(&canonical) {
        return Ok(());
    }
    visited.push(canonical.clone());

    let content = match std::fs::read_to_string(&crate_source) {
        Ok(c) => c,
        Err(_) => return Ok(()),
    };
    let file = match syn::parse_file(&content) {
        Ok(f) => f,
        Err(_) => return Ok(()),
    };

    let mut ext_surface = ApiSurface {
        crate_name: crate_name.to_string(),
        ..ApiSurface::default()
    };
    // The sibling crate declares its own `Result` alias at its own crate root; resolving it
    // against the host crate's hints (or leaving it behind in them) would let one crate's error
    // type surface in the other's signatures. ~keep
    let _isolated_result_hints = crate::extract::type_resolver::IsolatedResultHintsGuard::enter();
    super::result_hints::collect_sources(&[canonical.as_path()], canonical.parent())?;
    let _const_index = super::defaults::install_const_index(&[canonical.as_path()], canonical.parent());
    let _result_source_context = super::helpers::ResultModuleContextGuard::enter(&file.items, "");
    let mut rwa = ahash::AHashSet::new();
    // Scoped to this one extraction of the sibling crate into `ext_surface`: nothing outside
    // this function needs to compare against the external crate's serde defaults. ~keep
    let mut pending_serde_defaults = super::SerdeDefaultsByType::default();
    // Scoped the same way: the sibling crate's own private-module bridging is independent of
    // the host crate's, and merging the two sets would let an unrelated module name collide. ~keep
    let mut ext_private_module_paths = ahash::AHashSet::new();
    super::extract_items(
        &file.items,
        &canonical,
        true,
        crate_name,
        "",
        &mut ext_surface,
        workspace_root,
        visited,
        &mut rwa,
        &mut pending_serde_defaults,
        &mut ext_private_module_paths,
    )?;
    super::paths::validate_no_private_path_leaks(&ext_surface, crate_name, &ext_private_module_paths)?;
    super::paths::settle_docs_only(&mut ext_surface);

    visited.sibling_surfaces.insert(canonical, ext_surface.clone());
    merge_by_use_filter(surface, ext_surface, subtree, cfg);

    Ok(())
}

/// Merge the items a `pub use` subtree names (all of them for a glob) from `ext_surface`.
fn merge_by_use_filter(surface: &mut ApiSurface, ext_surface: ApiSurface, subtree: &syn::UseTree, cfg: Option<String>) {
    match collect_use_names(subtree) {
        UseFilter::All => {
            let hidden = hidden_paths_behind_glob(&ext_surface, subtree);
            surface.docs_only.carried_hidden_paths.extend(hidden);
            merge_surface(surface, ext_surface, cfg);
        }
        UseFilter::Names(names) => merge_surface_filtered(surface, ext_surface, &names, cfg),
    }
}

/// What names does a use subtree import?
pub(crate) enum UseFilter {
    /// `use crate::*` — import everything
    All,
    /// `use crate::{A, B}` or `use crate::A` — import specific names
    Names(Vec<String>),
}

/// Collect the leaf names from a use subtree.
pub(crate) fn collect_use_names(tree: &syn::UseTree) -> UseFilter {
    match tree {
        syn::UseTree::Glob(_) => UseFilter::All,
        syn::UseTree::Name(name) => UseFilter::Names(vec![name.ident.to_string()]),
        syn::UseTree::Rename(rename) => UseFilter::Names(vec![rename.rename.to_string()]),
        syn::UseTree::Path(path) => collect_use_names(&path.tree),
        syn::UseTree::Group(group) => {
            let mut names = Vec::new();
            for item in &group.items {
                match collect_use_names(item) {
                    UseFilter::All => return UseFilter::All,
                    UseFilter::Names(n) => names.extend(n),
                }
            }
            UseFilter::Names(names)
        }
    }
}

/// AND-combine a propagated outer cfg (a re-exporting module's or `pub use`'s `#[cfg(...)]`)
/// with an item's own cfg, so an item must satisfy both gates rather than losing whichever one
/// isn't already present.
///
/// Delegates to [`crate::codegen::cfg::combine_gates`] rather than a bare `format!("all({outer},
/// {inner})")`: a sibling crate commonly re-exports an item under the exact feature it is itself
/// gated on (`#[cfg(feature = "x")] pub use other_crate::thing;` where `thing` is declared
/// `#[cfg(feature = "x")]`), and a naive wrap would grow that into `all(x, x)` — and, when the
/// item's own gate is already a conjunction containing `x` (e.g. `all(x, y)`), into the doubly
/// redundant `all(x, all(x, y))` — churning the gate line on every regen for no semantic change,
/// exactly the failure mode `combine_gates` exists to avoid for method-in-impl-block gates. Two
/// gates that name genuinely different features still combine to `all(outer, inner)`, unchanged
/// from before — this only elides the operand that is already implied. ~keep
pub(crate) fn combine_cfg(item_cfg: Option<String>, outer_cfg: &Option<String>) -> Option<String> {
    match (outer_cfg, item_cfg) {
        (Some(outer), Some(inner)) => Some(crate::codegen::cfg::combine_gates(outer, &inner)),
        (Some(outer), None) => Some(outer.clone()),
        (None, inner) => inner,
    }
}

/// Moves the docs-only methods of a merged type along with it.
fn carry_rust_methods(dst: &mut ApiSurface, src: &mut DocsOnly, owner_path: &str) {
    for method in src.rust_methods.remove(owner_path).unwrap_or_default() {
        dst.docs_only.add_rust_method(owner_path, method);
    }
}

/// Re-paths a type to the module that re-exports it, taking its docs-only methods along.
pub(super) fn move_type(docs_only: &mut DocsOnly, ty: &mut TypeDef, parent_prefix: &str) {
    let new_path = format!("{parent_prefix}::{}", ty.name);
    docs_only.move_owner(&ty.rust_path, &new_path);
    ty.rust_path = new_path;
}

/// Records what a `pub use` names, unless it sits in a hidden module itself.
pub(super) fn record_published(surface: &mut ApiSurface, crate_name: &str, module_path: &str, tree: &syn::UseTree) {
    let here = super::helpers::build_rust_path(crate_name, module_path, "");
    let docs_only = &mut surface.docs_only;
    if docs_only
        .hidden_module_prefixes
        .iter()
        .any(|prefix| here.starts_with(prefix.as_str()))
    {
        return;
    }
    collect_published(tree, None, docs_only);
}

fn collect_published(tree: &syn::UseTree, parent: Option<&syn::Ident>, docs_only: &mut DocsOnly) {
    match tree {
        syn::UseTree::Path(path) => collect_published(&path.tree, Some(&path.ident), docs_only),
        syn::UseTree::Name(name) => {
            docs_only.published_names.insert(name.ident.to_string());
        }
        syn::UseTree::Rename(rename) => {
            docs_only.published_names.insert(rename.ident.to_string());
        }
        syn::UseTree::Glob(_) => {
            docs_only.published_modules.extend(parent.map(ToString::to_string));
        }
        syn::UseTree::Group(group) => {
            for item in &group.items {
                collect_published(item, parent, docs_only);
            }
        }
    }
}

/// The paths among `src`'s hidden items that a glob re-export leaves hidden. A glob that itself goes
/// through the hidden module publishes what it takes from there. ~keep
fn hidden_paths_behind_glob(src: &ApiSurface, subtree: &syn::UseTree) -> Vec<String> {
    let mut published = DocsOnly::default();
    collect_published(subtree, None, &mut published);
    let hidden = &src.docs_only.hidden_names;
    (src.types.iter().map(|ty| (&ty.name, &ty.rust_path)))
        .chain(src.enums.iter().map(|en| (&en.name, &en.rust_path)))
        .chain(src.functions.iter().map(|func| (&func.name, &func.rust_path)))
        .filter(|(name, path)| {
            hidden.contains(*name)
                && !published
                    .published_modules
                    .iter()
                    .any(|module| path.contains(&format!("::{module}::")))
        })
        .map(|(_, path)| path.clone())
        .collect()
}

/// Merge all items from `src` into `dst`, skipping duplicates.
pub(crate) fn merge_surface(dst: &mut ApiSurface, mut src: ApiSurface, cfg: Option<String>) {
    for mut ty in src.types {
        if !dst.types.iter().any(|t| t.name == ty.name) {
            carry_rust_methods(dst, &mut src.docs_only, &ty.rust_path);
            ty.cfg = combine_cfg(ty.cfg, &cfg);
            dst.types.push(ty);
        }
    }
    for mut func in src.functions {
        if !dst.functions.iter().any(|f| f.name == func.name) {
            func.cfg = combine_cfg(func.cfg, &cfg);
            dst.functions.push(func);
        }
    }
    for mut en in src.enums {
        if !dst.enums.iter().any(|e| e.name == en.name) {
            en.cfg = combine_cfg(en.cfg, &cfg);
            dst.enums.push(en);
        }
    }
}

/// Merge only items whose name is in `names` from `src` into `dst`.
pub(crate) fn merge_surface_filtered(dst: &mut ApiSurface, mut src: ApiSurface, names: &[String], cfg: Option<String>) {
    for mut ty in src.types {
        if names.contains(&ty.name) && !dst.types.iter().any(|t| t.name == ty.name) {
            carry_rust_methods(dst, &mut src.docs_only, &ty.rust_path);
            ty.cfg = combine_cfg(ty.cfg, &cfg);
            dst.types.push(ty);
        }
    }
    for mut func in src.functions {
        if names.contains(&func.name) && !dst.functions.iter().any(|f| f.name == func.name) {
            func.cfg = combine_cfg(func.cfg, &cfg);
            dst.functions.push(func);
        }
    }
    for mut en in src.enums {
        if names.contains(&en.name) && !dst.enums.iter().any(|e| e.name == en.name) {
            en.cfg = combine_cfg(en.cfg, &cfg);
            dst.enums.push(en);
        }
    }
}

/// Find the `src/lib.rs` of a workspace sibling crate.
pub(crate) fn find_crate_source(dep_crate_name: &str, workspace_root: Option<&Path>) -> Option<PathBuf> {
    let root = workspace_root?;

    let cargo_toml = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let value: toml::Value = toml::from_str(&cargo_toml).ok()?;

    if let Some(deps) = value.get("dependencies").and_then(|d| d.as_table())
        && let Some(path) = resolve_dep_path(deps, dep_crate_name, root)
    {
        return Some(path);
    }

    if let Some(deps) = value
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table())
        && let Some(path) = resolve_dep_path(deps, dep_crate_name, root)
    {
        return Some(path);
    }

    let heuristic = root.join("crates").join(dep_crate_name).join("src/lib.rs");
    if heuristic.exists() {
        return Some(heuristic);
    }

    let alt_name = if dep_crate_name.contains('-') {
        dep_crate_name.replace('-', "_")
    } else {
        dep_crate_name.replace('_', "-")
    };
    let alt = root.join("crates").join(&alt_name).join("src/lib.rs");
    if alt.exists() {
        return Some(alt);
    }

    None
}

/// Try to resolve a dependency path from a TOML dependencies table.
fn resolve_dep_path(deps: &toml::map::Map<String, toml::Value>, dep_name: &str, root: &Path) -> Option<PathBuf> {
    let dep = deps.get(dep_name)?;
    let path = dep.get("path").and_then(|p| p.as_str())?;
    let crate_dir = root.join(path);
    let lib_rs = crate_dir.join("src/lib.rs");
    if lib_rs.exists() { Some(lib_rs) } else { None }
}

/// Where each item list of the surface stood before a module was walked.
struct SurfaceMarks {
    types: usize,
    enums: usize,
    errors: usize,
    functions: usize,
}

/// Re-path the items a `pub use module::{A, B}` re-export names to the re-exporting module and,
/// when the module itself is private, drop every other item the walk added.
fn apply_named_reexports(
    surface: &mut ApiSurface,
    names: &HashSet<String>,
    marks: &SurfaceMarks,
    parent_prefix: &str,
    module_is_pub: bool,
) {
    let SurfaceMarks {
        types: types_before,
        enums: enums_before,
        errors: errors_before,
        functions: fns_before,
    } = *marks;
    for ty in &mut surface.types[types_before..] {
        if names.contains(&ty.name) {
            move_type(&mut surface.docs_only, ty, parent_prefix);
        }
    }
    for en in &mut surface.enums[enums_before..] {
        if names.contains(&en.name) {
            en.rust_path = format!("{parent_prefix}::{}", en.name);
        }
    }
    for error in &mut surface.errors[errors_before..] {
        if names.contains(&error.name) {
            error.rust_path = format!("{parent_prefix}::{}", error.name);
        }
    }
    for func in &mut surface.functions[fns_before..] {
        if names.contains(&func.name) {
            super::paths::repath_function(func, parent_prefix);
        }
    }

    if !module_is_pub {
        let new_types: Vec<_> = surface.types.drain(types_before..).collect();
        surface
            .types
            .extend(new_types.into_iter().filter(|ty| names.contains(&ty.name)));
        let new_enums: Vec<_> = surface.enums.drain(enums_before..).collect();
        surface
            .enums
            .extend(new_enums.into_iter().filter(|en| names.contains(&en.name)));
        let new_errors: Vec<_> = surface.errors.drain(errors_before..).collect();
        surface
            .errors
            .extend(new_errors.into_iter().filter(|error| names.contains(&error.name)));
        let new_fns: Vec<_> = surface.functions.drain(fns_before..).collect();
        surface
            .functions
            .extend(new_fns.into_iter().filter(|f| names.contains(&f.name)));
    }
}

/// The globbed children and re-exported names of a private module under `pub use module::child::*`,
/// when the walk can keep them apart from the rest of the module: every glob names a `pub mod` the
/// module declares and does not re-export itself. ~keep
fn narrowable_child_globs<'a>(
    item_mod: &syn::ItemMod,
    kind: Option<&'a ReexportKind>,
    source_path: &Path,
    source_is_crate_root: bool,
) -> Option<(&'a HashSet<String>, &'a HashSet<String>)> {
    let Some(ReexportKind::NestedGlob { names, globs }) = kind else {
        return None;
    };
    if super::helpers::is_pub(&item_mod.vis) {
        return None;
    }
    let file_items;
    let items = if let Some((_, items)) = &item_mod.content {
        items
    } else {
        let name = item_mod.ident.to_string();
        let name = name.strip_prefix("r#").unwrap_or(&name);
        let dir = super::paths::module_children_dir(source_path, source_is_crate_root);
        let file = [dir.join(format!("{name}.rs")), dir.join(name).join("mod.rs")]
            .into_iter()
            .find(|candidate| candidate.exists())?;
        file_items = syn::parse_file(&std::fs::read_to_string(file).ok()?).ok()?.items;
        &file_items
    };
    let own_reexports = super::helpers::collect_reexport_map(items);
    let keeps_its_path = |child: &String| {
        !own_reexports.contains_key(child)
            && items.iter().any(
                |item| matches!(item, syn::Item::Mod(m) if m.ident == child.as_str() && super::helpers::is_pub(&m.vis)),
            )
    };
    globs.iter().all(keeps_its_path).then_some((globs, names))
}

/// Where a private module's globbed children and named items move to.
struct ChildGlob<'a> {
    module_prefix: String,
    prefixes: Vec<String>,
    parent_prefix: String,
    names: &'a HashSet<String>,
}

impl ChildGlob<'_> {
    /// The public path of an item the walk added, or `None` when nothing re-exports it. A path
    /// outside the module came from another crate and stays. ~keep
    fn public_path(&self, name: &str, path: &str) -> Option<String> {
        if let Some(rest) = self
            .prefixes
            .iter()
            .find_map(|prefix| path.strip_prefix(prefix.as_str()))
        {
            Some(format!("{}::{rest}", self.parent_prefix))
        } else if self.names.contains(name) {
            Some(format!("{}::{name}", self.parent_prefix))
        } else {
            (!path.starts_with(&self.module_prefix)).then(|| path.to_string())
        }
    }
}

/// Re-path what `pub use module::child::*` publishes from a private module and drop the rest.
fn apply_child_globs(surface: &mut ApiSurface, glob: &ChildGlob<'_>, marks: &SurfaceMarks) {
    for mut ty in surface.types.split_off(marks.types) {
        if let Some(path) = glob.public_path(&ty.name, &ty.rust_path) {
            surface.docs_only.move_owner(&ty.rust_path, &path);
            ty.rust_path = path;
            surface.types.push(ty);
        }
    }
    for mut en in surface.enums.split_off(marks.enums) {
        if let Some(path) = glob.public_path(&en.name, &en.rust_path) {
            en.rust_path = path;
            surface.enums.push(en);
        }
    }
    for mut error in surface.errors.split_off(marks.errors) {
        if let Some(path) = glob.public_path(&error.name, &error.rust_path) {
            error.rust_path = path;
            surface.errors.push(error);
        }
    }
    for mut func in surface.functions.split_off(marks.functions) {
        if let Some(path) = glob.public_path(&func.name, &func.rust_path) {
            if func.original_rust_path.is_empty() {
                func.original_rust_path = func.rust_path.clone();
            }
            func.rust_path = path;
            surface.functions.push(func);
        }
    }
    // Hidden modules below a globbed child move with it. The child and the module themselves are
    // published by the glob. ~keep
    let hidden = std::mem::take(&mut surface.docs_only.hidden_module_prefixes);
    surface.docs_only.hidden_module_prefixes = hidden
        .into_iter()
        .filter_map(|hidden| {
            if !hidden.starts_with(&glob.module_prefix) {
                return Some(hidden);
            }
            let rest = glob
                .prefixes
                .iter()
                .find_map(|prefix| hidden.strip_prefix(prefix.as_str()))?;
            (!rest.is_empty()).then(|| format!("{}::{rest}", glob.parent_prefix))
        })
        .collect();
}

/// Whether the module's items take the re-exporting module's path. `pub use module::child::*`
/// publishes `child`, not `module`: a public `module` keeps its path, and a private one is flattened
/// only when its globbed children cannot be told apart from the rest. ~keep
fn flattens_module(item_mod: &syn::ItemMod, kind: Option<&ReexportKind>, narrowed: bool) -> bool {
    match kind {
        Some(ReexportKind::Glob) => true,
        Some(ReexportKind::NestedGlob { .. }) => !super::helpers::is_pub(&item_mod.vis) && !narrowed,
        _ => false,
    }
}

fn is_doc_hidden(attrs: &[syn::Attribute]) -> bool {
    super::helpers::extract_binding_exclusion_reason(attrs).as_deref() == Some("doc(hidden)")
}

fn record_hidden_module(surface: &mut ApiSurface, crate_name: &str, module_path: &str) {
    let prefix = super::helpers::build_rust_path(crate_name, module_path, "");
    surface.docs_only.hidden_module_prefixes.insert(prefix);
}

/// Extract a `mod` declaration and recursively process its contents.
#[allow(clippy::too_many_arguments)]
pub(crate) fn extract_module(
    item_mod: &syn::ItemMod,
    source_path: &Path,
    source_is_crate_root: bool,
    crate_name: &str,
    module_path: &str,
    reexport_map: &ahash::AHashMap<String, ReexportKind>,
    surface: &mut ApiSurface,
    workspace_root: Option<&Path>,
    visited: &mut VisitedSources,
    pending_serde_defaults: &mut super::SerdeDefaultsByType,
    private_module_paths: &mut ahash::AHashSet<String>,
) -> Result<()> {
    let mod_name = item_mod.ident.to_string();

    let reexport_kind = reexport_map.get(&mod_name);
    let child_globs = narrowable_child_globs(item_mod, reexport_kind, source_path, source_is_crate_root);
    let has_glob_reexport = flattens_module(item_mod, reexport_kind, child_globs.is_some());

    let new_module_path = if has_glob_reexport {
        module_path.to_string()
    } else if module_path.is_empty() {
        mod_name.clone()
    } else {
        format!("{module_path}::{mod_name}")
    };

    // Recorded regardless of reexport kind: this module is only walked at all because *some*
    // ancestor bridges it (see the `is_pub(&item_mod.vis) || is_reexported` gate in
    // `extract_items`), but the bridge does not make the module itself public. Anything left
    // pointing through this segment after extraction finishes is an unreachable path -- see
    // `paths::validate_no_private_path_leaks`. A flattened module adds no segment, and recording
    // its parent's path here would call a public parent private. ~keep
    if !has_glob_reexport && !super::helpers::is_pub(&item_mod.vis) {
        private_module_paths.insert(new_module_path.clone());
    }

    let named_reexports = match reexport_kind {
        Some(ReexportKind::Names(names)) => Some(names),
        Some(ReexportKind::NestedGlob { names, .. }) if super::helpers::is_pub(&item_mod.vis) => Some(names),
        _ => None,
    };
    let (types_before, enums_before, errors_before, fns_before) = if named_reexports.is_some() || child_globs.is_some()
    {
        (
            surface.types.len(),
            surface.enums.len(),
            surface.errors.len(),
            surface.functions.len(),
        )
    } else {
        (0, 0, 0, 0)
    };

    // A glob re-export flattens the module into its parent, which publishes everything in it. ~keep
    if !has_glob_reexport && is_doc_hidden(&item_mod.attrs) {
        record_hidden_module(surface, crate_name, &new_module_path);
    }

    let flattened_from = surface.functions.len();
    let mut rwa = ahash::AHashSet::new();
    if let Some((_, items)) = &item_mod.content {
        let _result_context = super::helpers::ResultModuleContextGuard::enter_child(items, &mod_name);
        super::extract_items(
            items,
            source_path,
            source_is_crate_root,
            crate_name,
            &new_module_path,
            surface,
            workspace_root,
            visited,
            &mut rwa,
            pending_serde_defaults,
            private_module_paths,
        )?;
    } else {
        // The base directory for this module's own children -- NOT simply `source_path`'s
        // parent directory. A 2018-edition "sibling" module file (`ssrf.rs`, `config.rs`, ...)
        // owns a same-named subdirectory beside it, and a nested `mod x;` inside it resolves
        // against THAT subdirectory, not against the sibling file's own parent. Using the plain
        // parent directory here silently searched one level too shallow, so any `mod` declared
        // inside a sibling-style file was never found at all (issue #466). ~keep
        let parent_dir = super::paths::module_children_dir(source_path, source_is_crate_root);

        let file_name = mod_name.strip_prefix("r#").unwrap_or(&mod_name);

        let candidates = [
            parent_dir.join(format!("{file_name}.rs")),
            parent_dir.join(file_name).join("mod.rs"),
        ];

        let mut found = false;
        for candidate in &candidates {
            if candidate.exists() {
                let canonical_candidate = std::fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
                if visited.contains(&canonical_candidate) {
                    found = true;
                    break;
                }
                visited.push(canonical_candidate);

                let content = std::fs::read_to_string(candidate)
                    .with_context(|| format!("Failed to read module file: {}", candidate.display()))?;
                let file = syn::parse_file(&content)
                    .with_context(|| format!("Failed to parse module file: {}", candidate.display()))?;
                if !has_glob_reexport && is_doc_hidden(&file.attrs) {
                    record_hidden_module(surface, crate_name, &new_module_path);
                }
                let mut rwa2 = ahash::AHashSet::new();
                let _result_context = super::helpers::ResultModuleContextGuard::enter_child(&file.items, &mod_name);
                super::extract_items(
                    &file.items,
                    candidate,
                    false,
                    crate_name,
                    &new_module_path,
                    surface,
                    workspace_root,
                    visited,
                    &mut rwa2,
                    pending_serde_defaults,
                    private_module_paths,
                )?;
                found = true;
                break;
            }
        }

        if !found {
            record_unresolved_module(item_mod, surface, &new_module_path, source_path, &candidates);
            return Ok(());
        }
    }

    let parent_prefix = if module_path.is_empty() {
        crate_name.to_string()
    } else {
        format!("{crate_name}::{module_path}")
    };
    if has_glob_reexport {
        for func in &mut surface.functions[flattened_from..] {
            super::paths::record_flattened_module(func, &parent_prefix, &mod_name);
        }
    }
    let marks = SurfaceMarks {
        types: types_before,
        enums: enums_before,
        errors: errors_before,
        functions: fns_before,
    };
    if let Some((globs, names)) = child_globs {
        let module_prefix = format!("{parent_prefix}::{mod_name}::");
        let glob = ChildGlob {
            prefixes: globs.iter().map(|child| format!("{module_prefix}{child}::")).collect(),
            module_prefix,
            parent_prefix,
            names,
        };
        apply_child_globs(surface, &glob, &marks);
    } else if let Some(names) = named_reexports {
        apply_named_reexports(
            surface,
            names,
            &marks,
            &parent_prefix,
            super::helpers::is_pub(&item_mod.vis),
        );
    }

    Ok(())
}

/// Record a `mod x;` declaration that resolved to neither candidate file.
///
/// A `#[path = "..."]` module resolves against the file the attribute names, which this search
/// never looks at -- recording it here would name a file the crate never intended as a
/// "missing" candidate. See `has_path_attribute`. `declared_sources` is left empty; it is
/// filled in later by `cli::pipeline::extract::raw`, the only place that knows which `sources`
/// entries backed this extraction group. ~keep
fn record_unresolved_module(
    item_mod: &syn::ItemMod,
    surface: &mut ApiSurface,
    module_path: &str,
    source_path: &Path,
    candidates: &[PathBuf],
) {
    if super::helpers::has_path_attribute(&item_mod.attrs) {
        return;
    }
    surface
        .unresolved_modules
        .push(crate::core::ir::UnresolvedModuleDeclaration {
            module_path: module_path.to_string(),
            declared_in: source_path.to_path_buf(),
            candidates: candidates.to_vec(),
            declared_sources: Vec::new(),
        });
}

use anyhow::Context;
