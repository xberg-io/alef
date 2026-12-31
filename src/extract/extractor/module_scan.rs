//! A second walk of the crate's module tree, for what the gate on an enclosing `mod` decides.
//!
//! An `impl` applies wherever its module sits, so a `#[cfg]` on any module above it gates it, and
//! one in a private module (which extraction does not walk) still counts.

use super::helpers::{extract_cfg_condition, is_pub, is_test_gated};
use super::paths::module_children_dir;
use super::reexports::combine_cfg;
use super::value_traits::{derived, derived_when, implemented};
use crate::core::ir::{ApiSurface, ValueTrait};
use ahash::{AHashMap, AHashSet};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Where an item was found: the module path from the crate root and the gates on the way.
#[derive(Clone, Default)]
struct Site {
    modules: Vec<String>,
    cfg: Option<String>,
    private: bool,
}

struct Declaration {
    modules: Vec<String>,
    public: bool,
    derived: Vec<ValueTrait>,
    derived_when: Vec<(ValueTrait, String)>,
}

struct Implementation {
    name: String,
    /// The type was written as a bare name, which a declaration beside the `impl` then owns.
    local: bool,
    site: Site,
}

#[derive(Default)]
struct Scan {
    declarations: AHashMap<String, Vec<Declaration>>,
    comparisons: Vec<(Implementation, ValueTrait)>,
    /// The `pub` method names of each inherent `impl`.
    methods: Vec<(Implementation, Vec<String>)>,
    visited: AHashSet<PathBuf>,
}

impl Scan {
    fn file(&mut self, path: &Path, is_crate_root: bool, site: &Site) {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.visited.insert(canonical) {
            return;
        }
        // Extraction has already failed loudly on any file it needs and cannot read. ~keep
        let Some(file) = std::fs::read_to_string(path)
            .ok()
            .and_then(|content| syn::parse_file(&content).ok())
        else {
            return;
        };
        let mut site = site.clone();
        site.cfg = combine_cfg(extract_cfg_condition(&file.attrs), &site.cfg);
        self.items(&file.items, path, is_crate_root, &site);
    }

    fn items(&mut self, items: &[syn::Item], path: &Path, is_crate_root: bool, site: &Site) {
        for item in items {
            match item {
                syn::Item::Mod(module) if !is_test_gated(&module.attrs) => {
                    self.module(module, path, is_crate_root, site);
                }
                syn::Item::Struct(item) => self.declare(&item.ident, &item.vis, &item.attrs, site),
                syn::Item::Enum(item) => self.declare(&item.ident, &item.vis, &item.attrs, site),
                syn::Item::Impl(item) if !is_test_gated(&item.attrs) => self.implementation(item, site),
                _ => {}
            }
        }
    }

    fn module(&mut self, module: &syn::ItemMod, path: &Path, is_crate_root: bool, parent: &Site) {
        let name = module.ident.to_string();
        let mut site = parent.clone();
        site.modules.push(name.clone());
        site.cfg = combine_cfg(extract_cfg_condition(&module.attrs), &site.cfg);
        site.private |= !is_pub(&module.vis);
        if let Some((_, items)) = &module.content {
            self.items(items, path, is_crate_root, &site);
            return;
        }
        let directory = module_children_dir(path, is_crate_root);
        let name = name.strip_prefix("r#").unwrap_or(&name);
        let candidates = [
            directory.join(format!("{name}.rs")),
            directory.join(name).join("mod.rs"),
        ];
        if let Some(child) = candidates.iter().find(|c| c.exists()) {
            self.file(child, false, &site);
        }
    }

    fn declare(&mut self, ident: &syn::Ident, vis: &syn::Visibility, attrs: &[syn::Attribute], site: &Site) {
        if is_test_gated(attrs) {
            return;
        }
        self.declarations
            .entry(ident.to_string())
            .or_default()
            .push(Declaration {
                modules: site.modules.clone(),
                public: is_pub(vis),
                derived: derived(attrs),
                derived_when: derived_when(attrs),
            });
    }

    fn implementation(&mut self, item: &syn::ItemImpl, site: &Site) {
        let syn::Type::Path(self_ty) = &*item.self_ty else {
            return;
        };
        let Some(segment) = self_ty.path.segments.last() else {
            return;
        };
        let mut found = Implementation {
            name: segment.ident.to_string(),
            local: self_ty.path.segments.len() == 1,
            site: site.clone(),
        };
        if item.trait_.is_some() {
            if let Some((_, implemented_trait)) = implemented(item) {
                found.site.cfg = combine_cfg(extract_cfg_condition(&item.attrs), &found.site.cfg);
                self.comparisons.push((found, implemented_trait));
            }
            return;
        }
        let names = item
            .items
            .iter()
            .filter_map(|i| match i {
                syn::ImplItem::Fn(f) if is_pub(&f.vis) && !is_test_gated(&f.attrs) => Some(f.sig.ident.to_string()),
                _ => None,
            })
            .collect();
        self.methods.push((found, names));
    }

    /// The only public declaration of `name`, when there is exactly one.
    fn public_declaration(&self, name: &str) -> Option<&Declaration> {
        let mut public = self.declarations.get(name)?.iter().filter(|d| d.public);
        match (public.next(), public.next()) {
            (Some(declaration), None) => Some(declaration),
            _ => None,
        }
    }

    /// Whether `found` implements for `target` rather than for a namesake. `None` if unclear.
    fn belongs_to(&self, found: &Implementation, target: &Declaration) -> Option<bool> {
        let declarations = self.declarations.get(&found.name)?;
        if declarations.len() == 1 {
            return Some(true);
        }
        let beside = declarations.iter().find(|d| d.modules == found.site.modules);
        beside.filter(|_| found.local).map(|d| std::ptr::eq(d, target))
    }

    /// Replace what the first walk recorded for each type declared here with what every build has.
    fn settle_comparisons(&self, surface: &mut ApiSurface, crate_name: &str) {
        let prefix = format!("{crate_name}::");
        let short_name = |path: &str| path.rsplit("::").next().unwrap_or(path).to_string();
        let items: Vec<(String, String)> = surface
            .types
            .iter()
            .map(|t| (t.name.clone(), t.rust_path.clone()))
            .chain(surface.enums.iter().map(|e| (e.name.clone(), e.rust_path.clone())))
            .filter(|(_, path)| path.starts_with(&prefix))
            .collect();
        for (_, rust_path) in &items {
            let name = short_name(rust_path);
            let Some(target) = self.public_declaration(&name) else {
                continue;
            };
            let mut traits: BTreeSet<ValueTrait> = target.derived.iter().copied().collect();
            let mut gates: BTreeMap<ValueTrait, BTreeSet<String>> = BTreeMap::new();
            for (implemented_trait, gate) in &target.derived_when {
                gates.entry(*implemented_trait).or_default().insert(gate.clone());
            }
            for (found, implemented_trait) in self.comparisons.iter().filter(|(f, _)| f.name == name) {
                match self.belongs_to(found, target) {
                    Some(true) => match &found.site.cfg {
                        None => {
                            traits.insert(*implemented_trait);
                        }
                        Some(gate) => {
                            gates.entry(*implemented_trait).or_default().insert(gate.clone());
                        }
                    },
                    Some(false) => {}
                    None => tracing::warn!(
                        "{implemented_trait:?} of `{rust_path}` is not bound: several types share its name"
                    ),
                }
            }
            let recorded = &mut surface.docs_only.value_traits;
            recorded.retain(|path, _| !(path.starts_with(&prefix) && short_name(path) == name));
            let gated: BTreeMap<ValueTrait, String> = gates
                .into_iter()
                .filter(|(implemented_trait, _)| !traits.contains(implemented_trait))
                .map(|(implemented_trait, gates)| {
                    let gates: Vec<String> = gates.into_iter().collect();
                    let gate = match gates.as_slice() {
                        [only] => only.clone(),
                        several => format!("any ({})", several.join(", ")),
                    };
                    (implemented_trait, gate)
                })
                .collect();
            if !traits.is_empty() {
                recorded.insert(rust_path.clone(), traits);
            }
            if !gated.is_empty() {
                surface.docs_only.gated_value_traits.insert(rust_path.clone(), gated);
            }
        }
    }

    /// Gate the enum methods whose every `impl` sits in a gated module, and report those in a
    /// private module, which were never extracted.
    fn settle_enum_methods(&self, surface: &mut ApiSurface, crate_name: &str) {
        let prefix = format!("{crate_name}::");
        for enum_def in surface.enums.iter_mut().filter(|e| e.rust_path.starts_with(&prefix)) {
            let Some(target) = self.public_declaration(&enum_def.name) else {
                continue;
            };
            let mut sites: AHashMap<&str, Vec<&Site>> = AHashMap::new();
            for (found, names) in &self.methods {
                if found.name == enum_def.name && self.belongs_to(found, target) == Some(true) {
                    for name in names {
                        sites.entry(name).or_default().push(&found.site);
                    }
                }
            }
            for method in &mut enum_def.methods {
                let Some(found) = sites.remove(method.name.as_str()) else {
                    continue;
                };
                let Some(gates) = found.iter().map(|s| s.cfg.clone()).collect::<Option<Vec<_>>>() else {
                    continue;
                };
                let gate = match gates.as_slice() {
                    [only] => only.clone(),
                    several => format!("any ({})", several.join(", ")),
                };
                method.cfg = combine_cfg(method.cfg.take(), &Some(gate));
            }
            for (name, found) in sites {
                if found.iter().all(|s| s.private) {
                    tracing::warn!(
                        "method `{}::{name}` is not bound: it is implemented in a private module",
                        enum_def.rust_path
                    );
                }
            }
        }
    }
}

/// Correct the comparison traits and enum method gates of `surface` for the modules around them.
pub(super) fn settle(sources: &[&Path], crate_name: &str, surface: &mut ApiSurface) {
    let mut scan = Scan::default();
    let source_root = sources.first().and_then(|s| s.parent());
    // Crate roots first, so that a listed module file is reached through the `mod` that gates it. ~keep
    let (roots, others): (Vec<&&Path>, Vec<&&Path>) = sources
        .iter()
        .partition(|s| s.file_name().is_some_and(|n| n == "lib.rs"));
    for source in roots.into_iter().chain(others) {
        let module_path = super::paths::derive_module_path(source, source_root);
        let site = Site {
            modules: module_path
                .split("::")
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            ..Site::default()
        };
        scan.file(source, module_path.is_empty(), &site);
    }
    scan.settle_comparisons(surface, crate_name);
    scan.settle_enum_methods(surface, crate_name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::TypeDef;

    #[test]
    fn an_impl_counts_only_for_the_type_it_names_and_only_when_every_build_has_it() {
        let directory = tempfile::tempdir().expect("temporary crate");
        let lib = directory.path().join("lib.rs");
        std::fs::write(
            &lib,
            "pub struct A; pub struct B; pub struct C; \
             mod shadow { struct A; impl PartialEq for A {} } \
             mod hidden { impl PartialEq for super::B {} impl PartialEq for crate::C {} } \
             #[cfg(feature = \"x\")] mod gated { impl PartialOrd for super::B {} }",
        )
        .expect("crate root");
        let mut surface = ApiSurface::default();
        for name in ["A", "B", "C"] {
            surface.types.push(TypeDef {
                name: name.to_string(),
                rust_path: format!("lib::{name}"),
                ..TypeDef::default()
            });
        }
        surface
            .docs_only
            .value_traits
            .insert("lib::A".to_string(), [ValueTrait::PartialEq].into());

        settle(&[lib.as_path()], "lib", &mut surface);

        let recorded: Vec<_> = surface.docs_only.value_traits.into_iter().collect();
        assert_eq!(
            recorded,
            [
                ("lib::B".to_string(), [ValueTrait::PartialEq].into()),
                ("lib::C".to_string(), [ValueTrait::PartialEq].into()),
            ]
        );
    }
}
