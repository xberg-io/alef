//! Tests of the generated Elixir wrappers (`[crates.elixir] wrapper_tests`).

use std::path::Path;

use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::EnumDef;

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("wrappers_test.exs.template");

/// The test script, in `alef_wrappers/` beside `lib_dir`: it replaces the native module, so it
/// must stay out of `test/`, where `mix test` would run it beside the tests that need the NIF.
pub(super) fn generate(lib_dir: &Path, app_name: &str, app_module: &str, enums: &[EnumDef]) -> GeneratedFile {
    let untagged: Vec<String> = enums
        .iter()
        .filter(|definition| definition.serde_untagged)
        .map(|definition| format!("{app_module}.{}", definition.name))
        .collect();
    let suite = SUITE
        .replace("@APP@", app_module)
        .replace("@PATH@", app_name)
        .replace("@UNTAGGED@", &untagged.join(", "));
    GeneratedFile {
        path: lib_dir
            .parent()
            .unwrap_or(Path::new(""))
            .join("alef_wrappers/wrappers_test.exs"),
        content: format!("{}{suite}", hash::header(CommentStyle::Hash)),
        generated_header: true,
    }
}
