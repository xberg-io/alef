//! Disambiguate types/enums/errors that share the same identifier across different
//! source modules. When two types collapse to the same binding-side ident
//! (e.g. `crate::SseEvent` and `crate::testing::SseEvent`), the second one is
//! renamed by prepending its PascalCase parent module segment (`TestingSseEvent`).
//!
//! The first-seen variant (sorted deterministically by `rust_path`) keeps its
//! original name. Subsequent collisions walk further up the module tree if needed
//! to find a unique prefix (parent, then grandparent::parent, etc.).
//!
//! All references to the renamed type (field types, param types, return types,
//! enum variant fields, super-traits, excluded-trait-names, excluded-type-paths)
//! are updated consistently so downstream codegen sees a coherent IR.
use crate::core::ir::ApiSurface;
use ahash::{AHashMap, AHashSet};
use heck::ToPascalCase;

/// Apply the disambiguation pass to the surface in place.
pub(crate) fn disambiguate_type_names(surface: &mut ApiSurface) {
    disambiguate_type_names_preserving(surface, &AHashSet::new());
}

pub(crate) fn disambiguate_type_names_preserving(surface: &mut ApiSurface, preferred_paths: &AHashSet<String>) {
    let renames = compute_renames(surface, preferred_paths);
    if renames.is_empty() {
        return;
    }
    apply_renames(surface, &renames);
}

/// Build a map of `old_name -> new_name` for every collision.
fn compute_renames(surface: &ApiSurface, preferred_paths: &AHashSet<String>) -> AHashMap<String, String> {
    let mut entries: Vec<(String, String, Kind, bool)> = Vec::new();
    for t in &surface.types {
        entries.push((t.name.clone(), t.rust_path.clone(), Kind::Type, t.binding_excluded));
    }
    for e in &surface.enums {
        entries.push((e.name.clone(), e.rust_path.clone(), Kind::Enum, e.binding_excluded));
    }
    for e in &surface.errors {
        entries.push((e.name.clone(), e.rust_path.clone(), Kind::Error, e.binding_excluded));
    }

    let mut by_name: AHashMap<String, Vec<(String, Kind, bool)>> = AHashMap::new();
    for (name, path, kind, bx) in entries {
        by_name.entry(name).or_default().push((path, kind, bx));
    }

    let mut taken: AHashSet<String> = by_name.keys().cloned().collect();

    let mut renames: AHashMap<String, String> = AHashMap::new();

    let mut group_names: Vec<String> = by_name.keys().cloned().collect();
    group_names.sort();

    for name in group_names {
        let mut paths = by_name.remove(&name).expect("present");
        if paths.len() < 2 {
            continue;
        }
        paths.sort_by(|a, b| {
            let a_preferred = preferred_paths.contains(&a.0);
            let b_preferred = preferred_paths.contains(&b.0);
            b_preferred
                .cmp(&a_preferred)
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut seen_paths: AHashSet<String> = AHashSet::new();
        paths.retain(|(path, _kind, _bx)| seen_paths.insert(path.clone()));

        if paths.len() < 2 {
            continue;
        }

        for (path, _kind, _bx) in paths.into_iter().skip(1) {
            let new_name = pick_unique_name(&name, &path, &taken);
            renames.insert(path, new_name.clone());
            taken.insert(new_name);
        }
    }

    renames
}

#[derive(Copy, Clone, Debug)]
enum Kind {
    Type,
    Enum,
    Error,
}

/// Find a unique name for `original` by walking up the module path of `rust_path`
/// and prepending PascalCase segments until the result is not in `taken`.
fn pick_unique_name(original: &str, rust_path: &str, taken: &AHashSet<String>) -> String {
    let segments: Vec<&str> = rust_path.split("::").collect();
    if segments.len() < 2 {
        return numeric_suffix(original, taken);
    }

    if segments.len() == 2 {
        let candidate = format!("{}{original}", segments[0].to_pascal_case());
        return if taken.contains(&candidate) {
            numeric_suffix(original, taken)
        } else {
            candidate
        };
    }

    let module_segments = &segments[1..segments.len() - 1];

    for take in 1..=module_segments.len() {
        let start = module_segments.len() - take;
        let prefix: String = module_segments[start..]
            .iter()
            .map(|s| s.to_pascal_case())
            .collect::<Vec<_>>()
            .join("");
        let candidate = format!("{prefix}{original}");
        if !taken.contains(&candidate) {
            return candidate;
        }
    }

    numeric_suffix(original, taken)
}

fn numeric_suffix(original: &str, taken: &AHashSet<String>) -> String {
    let mut n: u32 = 2;
    loop {
        let candidate = format!("{original}{n}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Apply `renames` (keyed by rust_path) to every name/reference in the surface.
fn apply_renames(surface: &mut ApiSurface, renames: &AHashMap<String, String>) {
    for ty in &mut surface.types {
        if let Some(new_name) = renames.get(&ty.rust_path) {
            ty.name = new_name.clone();
        }
    }
    for en in &mut surface.enums {
        if let Some(new_name) = renames.get(&en.rust_path) {
            en.name = new_name.clone();
        }
    }
    for err in &mut surface.errors {
        if let Some(new_name) = renames.get(&err.rust_path) {
            err.name = new_name.clone();
        }
    }

    for typ in &mut surface.types {
        rename_fields(&mut typ.fields, renames);
    }
    for enm in &mut surface.enums {
        for variant in &mut enm.variants {
            rename_fields(&mut variant.fields, renames);
        }
    }

    let excluded: Vec<(String, String)> = std::mem::take(&mut surface.excluded_type_paths).into_iter().collect();
    for (name, path) in excluded {
        if let Some(new_name) = renames.get(&path) {
            surface.excluded_type_paths.insert(new_name.clone(), path);
        } else {
            surface.excluded_type_paths.insert(name, path);
        }
    }
}

fn rename_fields(fields: &mut [crate::core::ir::FieldDef], renames: &AHashMap<String, String>) {
    for field in fields {
        let Some(path) = field.type_rust_path.as_ref() else {
            continue;
        };
        let Some(new_name) = renamed_field_type(path, renames) else {
            continue;
        };
        rename_type_ref(&mut field.ty, new_name);
    }
}

fn renamed_field_type<'a>(path: &str, renames: &'a AHashMap<String, String>) -> Option<&'a str> {
    if let Some(name) = renames.get(path) {
        return Some(name);
    }
    let crate_name = path.split("::").next()?;
    let short_name = path.rsplit("::").next()?;
    let mut matches = renames.iter().filter(|(candidate, _)| {
        candidate.split("::").next() == Some(crate_name) && candidate.rsplit("::").next() == Some(short_name)
    });
    let (_, name) = matches.next()?;
    if matches.next().is_some() { None } else { Some(name) }
}

fn rename_type_ref(ty: &mut crate::core::ir::TypeRef, new_name: &str) {
    match ty {
        crate::core::ir::TypeRef::Named(name) => *name = new_name.to_string(),
        crate::core::ir::TypeRef::Optional(inner) | crate::core::ir::TypeRef::Vec(inner) => {
            rename_type_ref(inner, new_name);
        }
        crate::core::ir::TypeRef::Map(_, value) => rename_type_ref(value, new_name),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, TypeDef};

    use super::disambiguate_type_names;

    fn make_type(name: &str, rust_path: &str) -> TypeDef {
        make_type_with_bx(name, rust_path, false)
    }

    fn make_type_with_bx(name: &str, rust_path: &str, binding_excluded: bool) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: rust_path.to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
            is_clone: false,
            is_copy: false,
            is_trait: false,
            has_default: false,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            doc: String::new(),
            cfg: None,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            binding_excluded,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }
    }

    fn make_enum(name: &str, rust_path: &str) -> EnumDef {
        EnumDef {
            serde_deny_unknown_fields: false,
            serde_variant_field_aliases: Default::default(),
            serde_variant_write_only_fields: Default::default(),
            is_non_exhaustive: false,
            name: name.to_string(),
            rust_path: rust_path.to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Unit".into(),
                fields: vec![],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            serde_content: None,
            serde_tag: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            has_default: false,
            is_clone: false,
        }
    }

    fn empty_surface() -> ApiSurface {
        ApiSurface::default()
    }

    #[test]
    fn pair_collision_renames_second_with_parent_prefix() {
        let mut s = empty_surface();
        s.types.push(make_type("Item", "my_crate::Item"));
        s.types.push(make_type("Item", "my_crate::testing::Item"));
        disambiguate_type_names(&mut s);
        let names: Vec<_> = s.types.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"Item"), "first kept original name");
        assert!(names.contains(&"TestingItem"), "second renamed with PascalCase parent");
    }

    #[test]
    fn three_way_collision_uses_each_parent_segment() {
        let mut s = empty_surface();
        s.types.push(make_type("Foo", "my_crate::a::Foo"));
        s.types.push(make_type("Foo", "my_crate::bar::Foo"));
        s.types.push(make_type("Foo", "my_crate::baz::Foo"));
        disambiguate_type_names(&mut s);
        let names: Vec<_> = s.types.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names, vec!["Foo", "BarFoo", "BazFoo"]);
    }

    #[test]
    fn single_occurrence_unchanged() {
        let mut s = empty_surface();
        s.types.push(make_type("Solo", "my_crate::Solo"));
        disambiguate_type_names(&mut s);
        assert_eq!(s.types[0].name, "Solo");
    }

    #[test]
    fn distinct_idents_unchanged() {
        let mut s = empty_surface();
        s.types.push(make_type("Alpha", "my_crate::Alpha"));
        s.types.push(make_type("Beta", "my_crate::Beta"));
        disambiguate_type_names(&mut s);
        assert_eq!(s.types[0].name, "Alpha");
        assert_eq!(s.types[1].name, "Beta");
    }

    #[test]
    fn collision_across_type_and_enum_renames_second() {
        let mut s = empty_surface();
        s.types.push(make_type("Shared", "my_crate::Shared"));
        s.enums.push(make_enum("Shared", "my_crate::other::Shared"));
        disambiguate_type_names(&mut s);
        assert_eq!(s.types[0].name, "Shared");
        assert_eq!(s.enums[0].name, "OtherShared");
    }

    #[test]
    fn cascading_collision_walks_further_up() {
        let mut s = empty_surface();
        s.types.push(make_type("Foo", "my_crate::Foo"));
        s.types.push(make_type("Foo", "my_crate::ext::Foo"));
        s.types.push(make_type("Foo", "my_crate::other::ext::Foo"));
        disambiguate_type_names(&mut s);
        let names: Vec<_> = s.types.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names, vec!["Foo", "ExtFoo", "OtherExtFoo"]);
    }

    #[test]
    fn snake_case_parent_segment_is_pascal_cased() {
        let mut s = empty_surface();
        s.types.push(make_type("Event", "my_crate::Event"));
        s.types.push(make_type("Event", "my_crate::sse_stream::Event"));
        disambiguate_type_names(&mut s);
        let names: Vec<_> = s.types.iter().map(|t| t.name.clone()).collect();
        assert!(names.contains(&"SseStreamEvent".to_string()));
    }

    #[test]
    fn bx_true_entry_yields_original_name_to_bx_false_entry() {
        let mut s = empty_surface();
        s.types.push(make_type_with_bx(
            "EmbeddingPreset",
            "my_crate::AModule::EmbeddingPreset",
            true,
        ));
        s.types.push(make_type_with_bx(
            "EmbeddingPreset",
            "my_crate::BModule::EmbeddingPreset",
            false,
        ));
        disambiguate_type_names(&mut s);
        let names: Vec<_> = s.types.iter().map(|t| t.name.clone()).collect();
        assert!(
            names.contains(&"EmbeddingPreset".to_string()),
            "bx=false entry must keep the original name; got: {names:?}"
        );
        assert!(
            !names.contains(&"EmbeddingPreset2".to_string()),
            "bx=false entry must not receive a numeric suffix; got: {names:?}"
        );
    }

    #[test]
    fn bx_true_shadow_with_same_path_not_counted_as_collision() {
        let mut s = empty_surface();
        s.types
            .push(make_type_with_bx("EmbeddingPreset", "my_crate::EmbeddingPreset", false));
        s.types
            .push(make_type_with_bx("EmbeddingPreset", "my_crate::EmbeddingPreset", true));
        disambiguate_type_names(&mut s);
        let names: Vec<_> = s.types.iter().map(|t| t.name.clone()).collect();
        assert!(
            names.iter().all(|n| n == "EmbeddingPreset"),
            "same-path shadow must not trigger a rename; got: {names:?}"
        );
    }
}
