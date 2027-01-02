//! Tests of the generated Python wrappers (`[crates.python] wrapper_tests`).

use std::collections::HashMap;
use std::path::Path;

use crate::backends::pyo3::gen_bindings::constructors::resolve_param_ident;
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::ApiSurface;

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("test_alef_wrappers.py.template");

/// The suite and the native-module declaration it fakes, in `tests/` beside the package.
pub(super) fn generate(
    package_dir: &Path,
    module_name: &str,
    stub: String,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Vec<GeneratedFile> {
    let package = package_dir.file_name().unwrap_or_default().to_string_lossy();
    let tests = package_dir.parent().unwrap_or(Path::new("")).join("tests");
    let suite = SUITE
        .replace("@PACKAGE@", &package)
        .replace("@MODULE@", module_name)
        .replace("@RENAMES@", &renames(api, config));
    [("test_alef_wrappers.py", suite), ("alef_native_surface.pyi", stub)]
        .into_iter()
        .map(|(name, body)| GeneratedFile {
            path: tests.join(name),
            content: format!("{}{body}", hash::header(CommentStyle::Hash)),
            generated_header: true,
        })
        .collect()
}

/// `RENAMES` of the suite: the native constructor takes a serde rename where the attribute keeps
/// the field's own name.
fn renames(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let mut types = Vec::new();
    for typ in &api.types {
        let fields: Vec<String> = typ
            .fields
            .iter()
            .filter_map(|field| {
                let renamed = config.resolve_field_name(Language::Python, &typ.name, &field.name);
                let renames: HashMap<String, String> =
                    renamed.iter().map(|to| (field.name.clone(), to.clone())).collect();
                let parameter = resolve_param_ident(&field.name, field.serde_rename.as_ref(), Some(&renames));
                let parameter = parameter.strip_prefix("r#").unwrap_or(&parameter);
                let attribute = renamed.as_deref().unwrap_or(&field.name);
                (parameter != attribute).then(|| format!("{parameter:?}: {attribute:?}"))
            })
            .collect();
        if !fields.is_empty() {
            types.push(format!("{:?}: {{{}}}", typ.name, fields.join(", ")));
        }
    }
    format!("{{{}}}", types.join(", "))
}
