//! Which public names the core sources do not provide on `wasm32`.
//!
//! Kept apart from the IR's `cfg`, which every backend reads: only the wasm backend asks this.
//! A name is unavailable only when every path that yields it is gated off, so an ungated copy or
//! a `target_arch = "wasm32"` counterpart clears it. Keyed by item name, as dedup is. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use syn::punctuated::Punctuated;

use crate::core::config::ResolvedCrateConfig;

use super::helpers::{ReexportKind, collect_reexport_map, is_pub, is_test_gated};
use super::paths::module_children_dir;
use super::reexports::{UseFilter, collect_use_names, find_crate_source};

/// Item name to whether at least one path provides it on `wasm32`.
type Availability = BTreeMap<String, bool>;

fn record(names: &mut Availability, name: String, available: bool) {
    *names.entry(name).or_default() |= available;
}

/// The names `config`'s sources define only behind gates that are false on `wasm32`.
/// Computed once per config: e2e rendering asks per fixture.
pub(crate) fn unavailable_names(config: &ResolvedCrateConfig) -> &BTreeSet<String> {
    config.wasm32_unavailable.get_or_init(|| collect(config))
}

fn collect(config: &ResolvedCrateConfig) -> BTreeSet<String> {
    let mut walker = Walker {
        workspace_root: config.workspace_root.as_deref(),
        open: Vec::new(),
        reached: BTreeSet::new(),
    };
    let walks: Vec<(PathBuf, Availability)> = source_files(config)
        .into_iter()
        .map(|source| (canonical(&source), walker.file(&source, false)))
        .collect();

    let mut names = Availability::new();
    for (source, walk) in walks {
        // A listed file that another file declares as a module carries that declaration's gate,
        // which walking it on its own would not see. ~keep
        if !walker.reached.contains(&source) {
            for (name, available) in walk {
                record(&mut names, name, available);
            }
        }
    }
    names
        .into_iter()
        .filter_map(|(name, available)| (!available).then_some(name))
        .collect()
}

fn source_files(config: &ResolvedCrateConfig) -> Vec<PathBuf> {
    let source_crates = config.resolved_source_crates().ok();
    let source_crates = source_crates.iter().flat_map(|crates| crates.iter());
    let mut files: Vec<PathBuf> = source_crates
        .clone()
        .flat_map(|krate| krate.sources.iter().cloned())
        .collect();
    if source_crates.clone().all(|krate| !krate.roots.is_empty()) {
        files.extend(config.sources.iter().cloned());
    }
    files
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

struct Walker<'a> {
    workspace_root: Option<&'a Path>,
    /// Files being walked, so a re-export cycle ends.
    open: Vec<PathBuf>,
    /// Files reached through a `mod` declaration.
    reached: BTreeSet<PathBuf>,
}

impl Walker<'_> {
    fn file(&mut self, path: &Path, is_module: bool) -> Availability {
        let mut names = Availability::new();
        let canonical = canonical(path);
        if is_module {
            self.reached.insert(canonical.clone());
        }
        if self.open.contains(&canonical) {
            return names;
        }
        let parsed = std::fs::read_to_string(path)
            .ok()
            .and_then(|content| syn::parse_file(&content).ok());
        if let Some(file) = parsed {
            let is_crate_root = !is_module && path.file_name().is_some_and(|n| n == "lib.rs" || n == "main.rs");
            self.open.push(canonical);
            self.items(&file.items, path, is_crate_root, false, &mut names);
            self.open.pop();
        }
        names
    }

    fn items(&mut self, items: &[syn::Item], path: &Path, is_root: bool, gated: bool, names: &mut Availability) {
        let reexports = collect_reexport_map(items);
        for item in items {
            match item {
                syn::Item::Struct(i) if is_pub(&i.vis) => define(names, &i.ident, &i.attrs, gated),
                syn::Item::Enum(i) if is_pub(&i.vis) => define(names, &i.ident, &i.attrs, gated),
                syn::Item::Trait(i) if is_pub(&i.vis) => define(names, &i.ident, &i.attrs, gated),
                syn::Item::Type(i) if is_pub(&i.vis) => define(names, &i.ident, &i.attrs, gated),
                syn::Item::Fn(i) if is_pub(&i.vis) => define(names, &i.sig.ident, &i.attrs, gated),
                syn::Item::Mod(i) if !is_test_gated(&i.attrs) => {
                    self.module(i, items, &reexports, path, is_root, gated, names);
                }
                syn::Item::Use(i) if is_pub(&i.vis) && !is_test_gated(&i.attrs) => {
                    self.sibling_use(&i.tree, items, gated || off_wasm32(&i.attrs), names);
                }
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn module(
        &mut self,
        item: &syn::ItemMod,
        items: &[syn::Item],
        reexports: &ahash::AHashMap<String, ReexportKind>,
        path: &Path,
        is_root: bool,
        gated: bool,
        names: &mut Availability,
    ) {
        let module = item.ident.to_string();
        if !is_pub(&item.vis) && !reexports.contains_key(&module) {
            return;
        }
        let gated = gated || off_wasm32(&item.attrs);
        let mut child = Availability::new();
        if let Some((_, content)) = &item.content {
            self.items(content, path, is_root, gated, &mut child);
        } else {
            let dir = module_children_dir(path, is_root);
            let file_name = module.strip_prefix("r#").unwrap_or(&module);
            let candidates = [dir.join(format!("{file_name}.rs")), dir.join(file_name).join("mod.rs")];
            if let Some(file) = candidates.iter().find(|candidate| candidate.exists()) {
                for (name, available) in self.file(file, true) {
                    record(&mut child, name, available && !gated);
                }
            }
        }
        for (name, available) in child {
            let available = available && !reexported_only_off_wasm32(items, &module, &name);
            record(names, name, available);
        }
    }

    /// Merge what a `pub use` of a workspace sibling crate brings in.
    fn sibling_use(&mut self, tree: &syn::UseTree, items: &[syn::Item], gated: bool, names: &mut Availability) {
        match tree {
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.sibling_use(tree, items, gated, names);
                }
            }
            syn::UseTree::Path(path) => {
                let root = path.ident.to_string();
                let local = ["self", "super", "crate"].contains(&root.as_str())
                    || items
                        .iter()
                        .any(|item| matches!(item, syn::Item::Mod(m) if m.ident == path.ident));
                if local {
                    return;
                }
                let Some(source) = find_crate_source(&root, self.workspace_root) else {
                    return;
                };
                let filter = collect_use_names(&path.tree);
                for (name, available) in self.file(&source, false) {
                    if matches!(&filter, UseFilter::Names(wanted) if !wanted.contains(&name)) {
                        continue;
                    }
                    record(names, name, available && !gated);
                }
            }
            _ => {}
        }
    }
}

fn define(names: &mut Availability, ident: &syn::Ident, attrs: &[syn::Attribute], gated: bool) {
    if !is_test_gated(attrs) {
        record(names, ident.to_string(), !gated && !off_wasm32(attrs));
    }
}

/// Whether the `#[cfg]`s are false on `wasm32` whatever features are on.
fn off_wasm32(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .filter_map(|attr| attr.parse_args::<syn::Meta>().ok())
        .any(|meta| on_wasm32(&meta) == Some(false))
}

/// Three-valued: `None` for anything but `target_arch` and what `all`/`any`/`not` decide from it.
fn on_wasm32(meta: &syn::Meta) -> Option<bool> {
    match meta {
        syn::Meta::NameValue(pair) if pair.path.is_ident("target_arch") => match &pair.value {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(arch),
                ..
            }) => Some(arch.value() == "wasm32"),
            _ => None,
        },
        syn::Meta::List(list) => {
            let arms = list
                .parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
                .ok()?;
            let values: Vec<Option<bool>> = arms.iter().map(on_wasm32).collect();
            if list.path.is_ident("not") {
                values.first().copied().flatten().map(|value| !value)
            } else if list.path.is_ident("all") {
                if values.contains(&Some(false)) {
                    Some(false)
                } else {
                    values.iter().all(|value| *value == Some(true)).then_some(true)
                }
            } else if list.path.is_ident("any") {
                if values.contains(&Some(true)) {
                    Some(true)
                } else {
                    values.iter().all(|value| *value == Some(false)).then_some(false)
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Whether every `pub use` in `items` that re-exports `name` from `module` is off on `wasm32`.
fn reexported_only_off_wasm32(items: &[syn::Item], module: &str, name: &str) -> bool {
    let mut gates = items.iter().filter_map(|item| match item {
        syn::Item::Use(item_use) if is_pub(&item_use.vis) && exports_from(&item_use.tree, module, name) => {
            Some(off_wasm32(&item_use.attrs))
        }
        _ => None,
    });
    gates.next().is_some_and(|first| first && gates.all(|off| off))
}

fn exports_from(tree: &syn::UseTree, module: &str, name: &str) -> bool {
    match tree {
        syn::UseTree::Path(path) if path.ident == "self" => exports_from(&path.tree, module, name),
        syn::UseTree::Path(path) => path.ident == module && names_item(&path.tree, name, true),
        syn::UseTree::Group(group) => group.items.iter().any(|tree| exports_from(tree, module, name)),
        _ => false,
    }
}

/// Whether the tail of a use path names `name`. A glob counts only directly under the module.
fn names_item(tree: &syn::UseTree, name: &str, direct: bool) -> bool {
    match tree {
        syn::UseTree::Name(leaf) => leaf.ident == name,
        syn::UseTree::Rename(leaf) => leaf.ident == name,
        syn::UseTree::Glob(_) => direct,
        syn::UseTree::Path(path) => names_item(&path.tree, name, false),
        syn::UseTree::Group(group) => group.items.iter().any(|tree| names_item(tree, name, direct)),
    }
}

#[cfg(test)]
mod tests;
