//! Stable digest of the DTO layout the Dart FRB bridge encodes on the wire.
//!
//! `flutter_rust_bridge` computes its init-time content hash from function names only
//! (`frb_codegen`'s `generate_content_hash`), so adding or changing a field on an exposed DTO
//! leaves the Dart and Rust sides reporting the same hash. An old Dart codec then initializes
//! against a newer native library and mis-decodes the struct.
//!
//! Alef emits [`SALT_CONST_NAME`] into the FRB facade from [`layout_digest`], and the
//! `SaltFrbContentHash` post-build step folds it into the hash on both generated sides. The
//! digest covers only what crosses the wire: binding-visible fields of mirrored structs, enum
//! variants and error variants, their effective names, mapped FRB types and optionality.
//! Opaque types are excluded (they cross as handles, not data), as are excluded and
//! binding-excluded items.
//!
//! Ordering rule: the order of top-level types is irrelevant because each mirror is emitted
//! independently, so the digest sorts types before hashing. Field order inside a struct and
//! variant order inside an enum are codec-relevant because FRB encodes and decodes them
//! positionally, so those orders are preserved.

use crate::codegen::cfg::is_host_owned_rust_path;
use crate::codegen::conversions::{VariantDeclaration, enum_variant_declaration};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, ErrorDef, FieldDef, TypeDef};
use std::collections::HashSet;

use super::conversions::frb_rust_type;

/// Name of the facade constant carrying the layout digest to the post-build step.
pub(crate) const SALT_CONST_NAME: &str = "ALEF_DART_SCHEMA_SALT";

/// Marker alef appends to a rewritten content-hash line, together with the original FRB value.
/// Its presence makes a rerun without `flutter_rust_bridge_codegen` idempotent: the step can
/// recover the pre-salt hash instead of XOR-ing the already-salted value a second time.
pub(crate) const SALT_MARKER: &str = "alef:dart-schema-salt";

const HASH_FIELD_SEPARATOR: &str = "\u{1f}";

const RUST_HASH_DELIMITER: &str = "FLUTTER_RUST_BRIDGE_CODEGEN_CONTENT_HASH: i32 = ";
const DART_HASH_DELIMITER: &str = "rustContentHash => ";

/// Compute the stable i32 digest of the codec-relevant DTO layout in `api`.
pub(crate) fn layout_digest(api: &ApiSurface, config: &ResolvedCrateConfig) -> i32 {
    let excluded_types: HashSet<&str> = config
        .dart
        .as_ref()
        .map(|dart| dart.exclude_types.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let source_crate_name = config.name.replace('-', "_");
    let configured_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Dart);
    let configured_features_set: HashSet<&str> = configured_features.iter().map(String::as_str).collect();

    let mut hasher = blake3::Hasher::new();
    hasher.update(b"alef-dart-frb-schema-salt-v1");
    hasher.update(HASH_FIELD_SEPARATOR.as_bytes());
    feed_structs(&mut hasher, api, &excluded_types);
    feed_enums(
        &mut hasher,
        api,
        &excluded_types,
        &source_crate_name,
        &configured_features_set,
    );
    feed_errors(&mut hasher, api);

    let digest = hasher.finalize();
    i32::from_le_bytes(
        digest.as_bytes()[..4]
            .try_into()
            .expect("blake3 output is always at least four bytes"),
    )
}

fn feed_structs(hasher: &mut blake3::Hasher, api: &ApiSurface, excluded: &HashSet<&str>) {
    let mut structs: Vec<&TypeDef> = api
        .types
        .iter()
        .filter(|ty| !excluded.contains(ty.name.as_str()) && !ty.is_trait && !ty.is_opaque && !ty.binding_excluded)
        .collect();
    structs.sort_by(|a, b| a.name.cmp(&b.name));
    for ty in structs {
        update_parts(hasher, &["struct", &ty.name]);
        for field in ty.fields.iter().filter(|field| !field.binding_excluded) {
            update_field(hasher, field.name.clone(), field);
        }
    }
}

fn feed_enums(
    hasher: &mut blake3::Hasher,
    api: &ApiSurface,
    excluded: &HashSet<&str>,
    source_crate_name: &str,
    configured_features: &HashSet<&str>,
) {
    let mut enums: Vec<&EnumDef> = api
        .enums
        .iter()
        .filter(|en| !excluded.contains(en.name.as_str()) && !en.binding_excluded)
        .collect();
    enums.sort_by(|a, b| a.name.cmp(&b.name));
    for en in enums {
        update_parts(hasher, &["enum", &en.name]);
        let is_host_enum = is_host_owned_rust_path(source_crate_name, &en.rust_path);
        for variant in &en.variants {
            if matches!(
                enum_variant_declaration(variant, is_host_enum, Some(configured_features)),
                VariantDeclaration::Drop
            ) {
                continue;
            }
            feed_enum_variant(hasher, variant);
        }
    }
}

fn feed_enum_variant(hasher: &mut blake3::Hasher, variant: &EnumVariant) {
    let visible: Vec<&FieldDef> = variant.fields.iter().filter(|field| !field.binding_excluded).collect();
    if visible.is_empty() {
        update_parts(hasher, &["variant", "unit", &variant.name]);
    } else {
        update_parts(hasher, &["variant", "data", &variant.name]);
        for (index, field) in visible.iter().enumerate() {
            update_field(hasher, effective_field_name(field, index), field);
        }
    }
}

fn feed_errors(hasher: &mut blake3::Hasher, api: &ApiSurface) {
    let mut errors: Vec<&ErrorDef> = api.errors.iter().filter(|error| !error.binding_excluded).collect();
    errors.sort_by(|a, b| a.name.cmp(&b.name));
    for error in errors {
        update_parts(hasher, &["error", &error.name]);
        for variant in &error.variants {
            let visible: Vec<&FieldDef> = variant.fields.iter().filter(|field| !field.binding_excluded).collect();
            if variant.is_unit || visible.is_empty() && !(variant.is_tuple && !variant.fields.is_empty()) {
                update_parts(hasher, &["variant", "unit", &variant.name]);
            } else if visible.is_empty() {
                // `emit_mirror_error` represents a tuple variant whose fields were all stripped
                // with a synthetic `field0: String` so FRB still sees a data variant.
                update_parts(hasher, &["variant", "data", &variant.name]);
                update_parts(hasher, &["field", "field0", "String"]);
            } else {
                update_parts(hasher, &["variant", "data", &variant.name]);
                for (index, field) in visible.iter().enumerate() {
                    update_field(hasher, effective_field_name(field, index), field);
                }
            }
        }
    }
}

/// Emit the facade constant carrying `digest` to the post-build step.
pub(crate) fn emit_const(digest: i32) -> String {
    format!(
        "\n// {SALT_MARKER}: mixes the exposed DTO field layout into flutter_rust_bridge's\n\
         // function-name-only content hash; the SaltFrbContentHash post-build step folds it into\n\
         // the hash reported by both generated sides. ~keep\n\
         #[allow(dead_code, missing_docs)]\n\
         const {SALT_CONST_NAME}: i32 = {digest};\n"
    )
}

/// Read [`SALT_CONST_NAME`] back from an emitted facade.
pub(crate) fn extract_salt(lib_rs: &str) -> Option<i32> {
    let delimiter = format!("{SALT_CONST_NAME}: i32 = ");
    let line = lib_rs.lines().find(|line| line.contains(&delimiter))?;
    parse_literal_after(line, &delimiter)
}

/// Fold `salt` into the content hash in an FRB-generated `frb_generated.rs`.
pub(crate) fn salt_rust_content_hash(content: &str, salt: i32) -> anyhow::Result<String> {
    rewrite_hash_line(content, RUST_HASH_DELIMITER, salt, "frb_generated.rs")
}

/// Fold `salt` into the content hash in an FRB-generated `frb_generated.dart`.
pub(crate) fn salt_dart_content_hash(content: &str, salt: i32) -> anyhow::Result<String> {
    rewrite_hash_line(content, DART_HASH_DELIMITER, salt, "frb_generated.dart")
}

fn rewrite_hash_line(content: &str, delimiter: &str, salt: i32, target: &str) -> anyhow::Result<String> {
    let mut rewritten = String::with_capacity(content.len() + 80);
    let mut replaced = false;
    for line in content.split_inclusive('\n') {
        if !replaced && line.contains(delimiter) {
            let original = original_hash(line, delimiter).ok_or_else(|| {
                anyhow::anyhow!("{target}: could not parse the flutter_rust_bridge content hash from {line:?}")
            })?;
            let prefix_end = line.find(delimiter).expect("delimiter was just found") + delimiter.len();
            let newline = if line.ends_with('\n') { "\n" } else { "" };
            rewritten.push_str(&line[..prefix_end]);
            rewritten.push_str(&(original ^ salt).to_string());
            rewritten.push_str(&format!("; // {SALT_MARKER} original={original}{newline}"));
            replaced = true;
        } else {
            rewritten.push_str(line);
        }
    }
    anyhow::ensure!(replaced, "{target}: no flutter_rust_bridge content-hash line found");
    Ok(rewritten)
}

fn original_hash(line: &str, delimiter: &str) -> Option<i32> {
    if let Some(marker_start) = line.find(SALT_MARKER) {
        let tail = &line[marker_start + SALT_MARKER.len()..];
        return tail.split("original=").nth(1)?.split_whitespace().next()?.parse().ok();
    }
    parse_literal_after(line, delimiter)
}

fn parse_literal_after(line: &str, delimiter: &str) -> Option<i32> {
    let start = line.find(delimiter)? + delimiter.len();
    let end = start + line[start..].find(';')?;
    line[start..end].trim().parse().ok()
}

fn update_field(hasher: &mut blake3::Hasher, name: String, field: &FieldDef) {
    let wire_type = frb_rust_type(&field.ty, field.optional);
    update_parts(hasher, &["field", &name, &wire_type]);
}

fn effective_field_name(field: &FieldDef, index: usize) -> String {
    if field.name.is_empty() || field.name.starts_with('_') {
        format!("field{index}")
    } else {
        field.name.clone()
    }
}

fn update_parts(hasher: &mut blake3::Hasher, parts: &[&str]) {
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(HASH_FIELD_SEPARATOR.as_bytes());
    }
    hasher.update(b"\n");
}
