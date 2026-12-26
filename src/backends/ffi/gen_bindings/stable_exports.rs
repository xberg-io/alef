//! `[crates.ffi] stable_exports`: every generated export outside the list is declared with the
//! `{PREFIX}_INTERNAL` macro in the C header.

use crate::codegen::c_consumer;
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use std::collections::BTreeSet;

/// The header macro that marks an export outside the stable subset.
pub(super) fn internal_macro(prefix: &str) -> String {
    format!("{}_INTERNAL", c_consumer::export_type_prefix(prefix))
}

/// The function a source line declares as a C export.
fn export_name(line: &str) -> Option<&str> {
    let line = line.trim_start().strip_prefix("pub ")?;
    let line = line.strip_prefix("unsafe ").unwrap_or(line);
    let name = line.strip_prefix("extern \"C\" fn ")?;
    name.split(['(', '<']).next().map(str::trim)
}

fn exports(source: &str) -> impl Iterator<Item = &str> {
    source.lines().filter_map(export_name)
}

/// Annotate every export of `source` that `stable` does not list. cbindgen reads the annotation
/// from the doc comment and writes the macro in place of the function's prefix.
fn mark(source: &str, stable: &BTreeSet<&str>, macro_name: &str) -> String {
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    // Back to front, so an insertion does not move the lines still to be visited. ~keep
    for index in (0..lines.len()).rev() {
        let Some(name) = export_name(&lines[index]) else {
            continue;
        };
        if stable.contains(name) {
            continue;
        }
        let attribute = (0..index)
            .rev()
            .take_while(|&above| {
                let line = lines[above].trim_start();
                line.starts_with("#[") || line.starts_with("//")
            })
            .find(|&above| lines[above].contains("no_mangle"));
        let Some(attribute) = attribute else {
            continue;
        };
        let indent = lines[attribute].len() - lines[attribute].trim_start().len();
        let annotation = format!("{}/// cbindgen:prefix={macro_name}", " ".repeat(indent));
        lines.insert(attribute, annotation);
    }
    let mut marked = lines.join("\n");
    if source.ends_with('\n') {
        marked.push('\n');
    }
    marked
}

/// Mark the exports of the generated Rust `files`. A no-op without `stable_exports`.
pub(super) fn apply(files: &mut [GeneratedFile], config: &ResolvedCrateConfig) {
    let Some(stable) = config.ffi_stable_exports() else {
        return;
    };
    let stable: BTreeSet<&str> = stable.iter().map(String::as_str).collect();
    let macro_name = internal_macro(&config.ffi_prefix());
    for file in files
        .iter_mut()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "rs"))
    {
        file.content = mark(&file.content, &stable, &macro_name);
    }
}

/// Fail when `stable_exports` names a function that no source in `sources` exports.
pub(super) fn ensure_listed_exports_exist<'a>(
    config: &ResolvedCrateConfig,
    sources: impl IntoIterator<Item = &'a str>,
) -> anyhow::Result<()> {
    let Some(stable) = config.ffi_stable_exports() else {
        return Ok(());
    };
    let exported: BTreeSet<&str> = sources.into_iter().flat_map(exports).collect();
    let unknown: Vec<&str> = stable
        .iter()
        .map(String::as_str)
        .filter(|name| !exported.contains(name))
        .collect();
    if !unknown.is_empty() {
        anyhow::bail!(
            "crate `{}`: `[crates.ffi] stable_exports` names functions the FFI crate does not export: {}",
            config.name,
            unknown.join(", ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "/// Kept.\n#[unsafe(no_mangle)]\npub extern \"C\" fn demo_kept() {}\n\n\
                          /// Hidden.\n#[unsafe(no_mangle)]\n#[allow(unused)]\npub unsafe extern \"C\" fn demo_hidden(a: u8) {}\n\
                          type Callback = unsafe extern \"C\" fn(u8);\n";

    #[test]
    fn only_an_unlisted_export_is_annotated() {
        let marked = mark(SOURCE, &BTreeSet::from(["demo_kept"]), "DEMO_INTERNAL");

        assert_eq!(
            marked,
            SOURCE.replace("/// Hidden.\n", "/// Hidden.\n/// cbindgen:prefix=DEMO_INTERNAL\n")
        );
    }

    #[test]
    fn exported_names_are_read_from_both_spellings() {
        assert_eq!(exports(SOURCE).collect::<Vec<_>>(), ["demo_kept", "demo_hidden"]);
    }
}
