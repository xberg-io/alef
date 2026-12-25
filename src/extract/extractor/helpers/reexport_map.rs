use std::collections::HashSet;

use ahash::AHashMap;

use super::attributes::is_pub;

/// Represents what a `pub use` re-exports from a specific module.
#[derive(Debug)]
pub(crate) enum ReexportKind {
    /// `pub use module::*` — re-export everything
    Glob,
    /// `pub use module::{A, B}` — re-export specific names
    Names(HashSet<String>),
    /// `pub use module::child::*` — a glob below the module. `globs` holds the globbed paths below
    /// `module`, `names` the items also re-exported by name from it.
    NestedGlob {
        names: HashSet<String>,
        globs: HashSet<String>,
    },
}

/// Collect pub use re-exports at the current module level, grouped by source module.
///
/// Returns a map from module name to the kind of re-export (glob or named).
/// Only tracks `pub use <ident>::...` where `<ident>` is not `self`/`super`/`crate`
/// (those are internal references handled elsewhere).
pub(crate) fn collect_reexport_map(items: &[syn::Item]) -> AHashMap<String, ReexportKind> {
    let mut map: AHashMap<String, ReexportKind> = AHashMap::new();
    for item in items {
        if let syn::Item::Use(item_use) = item
            && is_pub(&item_use.vis)
        {
            collect_reexport_from_tree(&item_use.tree, &mut map);
        }
    }
    map
}

/// Walk a use tree and populate the reexport map.
fn collect_reexport_from_tree(tree: &syn::UseTree, map: &mut AHashMap<String, ReexportKind>) {
    if let syn::UseTree::Path(use_path) = tree {
        let root_ident = use_path.ident.to_string();
        if root_ident == "self" {
            collect_reexport_from_tree(&use_path.tree, map);
            return;
        }
        if root_ident == "super" || root_ident == "crate" {
            return;
        }
        collect_reexport_leaves(&root_ident, &use_path.tree, "", map);
    } else if let syn::UseTree::Group(group) = tree {
        for item in &group.items {
            collect_reexport_from_tree(item, map);
        }
    }
}

/// Collect leaves from a use subtree rooted at a known module name.
fn collect_reexport_leaves(module: &str, tree: &syn::UseTree, below: &str, map: &mut AHashMap<String, ReexportKind>) {
    match tree {
        syn::UseTree::Glob(_) => {
            if below.is_empty() {
                map.insert(module.to_string(), ReexportKind::Glob);
                return;
            }
            let kind = map
                .entry(module.to_string())
                .or_insert_with(|| ReexportKind::Names(HashSet::new()));
            if let ReexportKind::Names(names) = kind {
                *kind = ReexportKind::NestedGlob {
                    names: std::mem::take(names),
                    globs: HashSet::new(),
                };
            }
            if let ReexportKind::NestedGlob { globs, .. } = kind {
                globs.insert(below.to_string());
            }
        }
        syn::UseTree::Name(use_name) => add_name(module, use_name.ident.to_string(), map),
        syn::UseTree::Rename(use_rename) => add_name(module, use_rename.rename.to_string(), map),
        syn::UseTree::Path(use_path) => {
            let ident = use_path.ident.to_string();
            let below = if below.is_empty() {
                ident
            } else {
                format!("{below}::{ident}")
            };
            collect_reexport_leaves(module, &use_path.tree, &below, map);
        }
        syn::UseTree::Group(group) => {
            for item in &group.items {
                collect_reexport_leaves(module, item, below, map);
            }
        }
    }
}

fn add_name(module: &str, name: String, map: &mut AHashMap<String, ReexportKind>) {
    match map
        .entry(module.to_string())
        .or_insert_with(|| ReexportKind::Names(HashSet::new()))
    {
        ReexportKind::Glob => {}
        ReexportKind::Names(names) | ReexportKind::NestedGlob { names, .. } => {
            names.insert(name);
        }
    }
}
