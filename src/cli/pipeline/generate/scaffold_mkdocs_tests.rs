//! `poly.toml` for a project whose Markdown uses MkDocs-style indented blocks.

use super::*;
use crate::core::config::NewAlefConfig;

fn poly_toml(page: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let config_path = dir.path().join("alef.toml");
    std::fs::write(&config_path, "").expect("write config");
    std::fs::write(dir.path().join("guide.md"), page).expect("write page");
    std::fs::write(dir.path().join("LICENSE"), "MIT License\n").expect("write licence");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\"]\n[[crates]]\nname = \"demo\"\nsources = [\"src/lib.rs\"]\n\
         [crates.package_metadata]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    // Without it the licence is looked up in the process working directory, which other tests change. ~keep
    config.workspace_root = Some(dir.path().to_path_buf());
    scaffold(&ApiSurface::default(), &config, &[Language::Python], &config_path)
        .expect("scaffold")
        .into_iter()
        .find(|file| file.path == Path::new("poly.toml"))
        .expect("poly.toml")
        .content
}

#[test]
fn should_select_the_indentation_preserving_formatter_only_for_mkdocs_pages() {
    let with_blocks: toml::Value = toml::from_str(&poly_toml("!!! note\n    Body.\n")).expect("valid TOML");
    let disable = with_blocks["engines"]["rumdl"]["lang"]["markdown"]["format"]["disable"]
        .as_array()
        .expect("disable list");
    assert!(disable.iter().any(|rule| rule.as_str() == Some("MD025")));

    let plain = poly_toml("# Title\n\nWow!!! Really.\n");
    assert!(!plain.contains("[engines.rumdl.lang.markdown.format]"), "{plain}");
}
