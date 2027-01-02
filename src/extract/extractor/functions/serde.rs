use super::super::helpers::{has_derive, is_test_gated};
use super::super::paths::module_children_dir;
use super::super::reexports::find_crate_source;
use crate::core::ir::ApiSurface;
use ahash::{AHashMap, AHashSet};
use std::path::{Path, PathBuf};

fn record_derived_serde_traits(
    items: &[syn::Item],
    has_serialize: &mut AHashSet<String>,
    has_deserialize: &mut AHashSet<String>,
) {
    for item in items {
        let (name, attrs) = match item {
            syn::Item::Struct(item) => (&item.ident, item.attrs.as_slice()),
            syn::Item::Enum(item) => (&item.ident, item.attrs.as_slice()),
            _ => continue,
        };
        // `serde_with` derives a whole direction through `Display` / `FromStr`. Enums only:
        // struct bindings read more into `has_serde` than the wire form. ~keep
        let is_enum = matches!(item, syn::Item::Enum(_));
        if has_derive(attrs, "Serialize") || (is_enum && has_derive(attrs, "SerializeDisplay")) {
            has_serialize.insert(name.to_string());
        }
        if has_derive(attrs, "Deserialize") || (is_enum && has_derive(attrs, "DeserializeFromStr")) {
            has_deserialize.insert(name.to_string());
        }
    }
}

fn record_manual_serde_traits(
    items: &[syn::Item],
    has_serialize: &mut AHashSet<String>,
    has_deserialize: &mut AHashSet<String>,
) {
    for item in items {
        let syn::Item::Impl(item_impl) = item else {
            continue;
        };
        if is_test_gated(&item_impl.attrs) {
            continue;
        }
        let Some((trait_path, _)) = &item_impl.trait_ else {
            continue;
        };
        let syn::Type::Path(type_path) = &*item_impl.self_ty else {
            continue;
        };
        let Some(type_name) = type_path.path.segments.last().map(|segment| segment.ident.to_string()) else {
            continue;
        };
        match trait_path
            .segments
            .last()
            .map(|segment| segment.ident.to_string())
            .as_deref()
        {
            Some("Serialize") => {
                has_serialize.insert(type_name);
            }
            Some("Deserialize") => {
                has_deserialize.insert(type_name);
            }
            _ => {}
        }
    }
}

/// Return types that implement `Deserialize` through a derive or a manual impl.
pub(crate) fn collect_deserialize_type_names(items: &[syn::Item]) -> AHashSet<String> {
    let mut has_serialize = AHashSet::new();
    let mut has_deserialize = AHashSet::new();
    record_derived_serde_traits(items, &mut has_serialize, &mut has_deserialize);
    record_manual_serde_traits(items, &mut has_serialize, &mut has_deserialize);
    has_deserialize
}

/// Return types that implement both serde directions through derives, manual impls,
/// or one of each.
pub(crate) fn collect_complete_serde_type_names(items: &[syn::Item]) -> AHashSet<String> {
    let mut has_serialize = AHashSet::new();
    let mut has_deserialize = AHashSet::new();
    record_derived_serde_traits(items, &mut has_serialize, &mut has_deserialize);
    record_manual_serde_traits(items, &mut has_serialize, &mut has_deserialize);
    has_serialize
        .into_iter()
        .filter(|name| has_deserialize.contains(name))
        .collect()
}

/// serde evidence gathered over every module of one crate, private ones included.
#[derive(Default)]
struct CrateEvidence {
    serialize: AHashSet<String>,
    deserialize: AHashSet<String>,
    /// How many structs and enums are declared under each name.
    declarations: AHashMap<String, usize>,
    visited: AHashSet<PathBuf>,
}

impl CrateEvidence {
    fn scan_file(&mut self, source: &Path, is_crate_root: bool) {
        let canonical = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        if !self.visited.insert(canonical) {
            return;
        }
        // The extraction pass reports unreadable sources; evidence is only ever additive. ~keep
        let Some(file) = std::fs::read_to_string(source)
            .ok()
            .and_then(|content| syn::parse_file(&content).ok())
        else {
            return;
        };
        self.scan_items(&file.items, source, is_crate_root);
    }

    fn scan_items(&mut self, items: &[syn::Item], source: &Path, is_crate_root: bool) {
        record_derived_serde_traits(items, &mut self.serialize, &mut self.deserialize);
        record_manual_serde_traits(items, &mut self.serialize, &mut self.deserialize);
        for item in items {
            match item {
                syn::Item::Struct(item) if !is_test_gated(&item.attrs) => {
                    *self.declarations.entry(item.ident.to_string()).or_default() += 1;
                }
                syn::Item::Enum(item) if !is_test_gated(&item.attrs) => {
                    *self.declarations.entry(item.ident.to_string()).or_default() += 1;
                }
                syn::Item::Mod(module) if !is_test_gated(&module.attrs) => {
                    self.scan_module(module, source, is_crate_root);
                }
                _ => {}
            }
        }
    }

    fn scan_module(&mut self, module: &syn::ItemMod, source: &Path, is_crate_root: bool) {
        if let Some((_, items)) = &module.content {
            self.scan_items(items, source, is_crate_root);
            return;
        }
        let parent = module_children_dir(source, is_crate_root);
        let name = module.ident.to_string();
        let file_name = name.strip_prefix("r#").unwrap_or(&name);
        let candidates = [
            parent.join(format!("{file_name}.rs")),
            parent.join(file_name).join("mod.rs"),
        ];
        if let Some(candidate) = candidates.iter().find(|path| path.exists()) {
            self.scan_file(candidate, false);
        }
    }

    /// Whether both directions exist for a name only one type in the crate can mean.
    fn proves_serde(&self, name: &str) -> bool {
        self.declarations.get(name) == Some(&1) && self.serialize.contains(name) && self.deserialize.contains(name)
    }
}

/// Set `has_serde` on enums whose serde impls live in another module than their definition.
///
/// The per-module pass misses those, and backends drop or refuse the JSON surface of an enum
/// without `has_serde`. Impls are matched by type name, so a name declared twice proves nothing. ~keep
pub(crate) fn mark_enums_with_distant_serde_impls(
    surface: &mut ApiSurface,
    sources: &[&Path],
    crate_name: &str,
    workspace_root: Option<&Path>,
) {
    let mut crates: AHashMap<String, CrateEvidence> = AHashMap::new();
    let own_crate = crate_name.replace('-', "_");
    for enum_def in surface.enums.iter_mut().filter(|enum_def| !enum_def.has_serde) {
        let owner = enum_def
            .rust_path
            .split("::")
            .next()
            .unwrap_or_default()
            .replace('-', "_");
        let evidence = crates.entry(owner).or_insert_with_key(|owner| {
            let mut evidence = CrateEvidence::default();
            if *owner == own_crate {
                for source in sources {
                    let is_crate_root = matches!(
                        source.file_name().and_then(|name| name.to_str()),
                        Some("lib.rs" | "main.rs")
                    );
                    evidence.scan_file(source, is_crate_root);
                }
            } else if let Some(root) = find_crate_source(owner, workspace_root) {
                evidence.scan_file(&root, true);
            }
            evidence
        });
        enum_def.has_serde = evidence.proves_serde(&enum_def.name);
    }
}
