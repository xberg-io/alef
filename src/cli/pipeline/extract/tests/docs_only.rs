//! What the reference docs show of a real extraction, which hand-built surfaces cannot prove:
//! `alef(skip)` methods and `#[doc(hidden)]` modules are settled inside [`super::super::extract`].
//! ~keep

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;

const FIXTURE_SOURCE: &str = r#"
pub struct Engine {
    handle: u64,
}

impl Engine {
    pub fn bound_call(&self) {}

    #[cfg_attr(alef, alef(skip))]
    pub fn skipped_call(&self) {}

    #[doc(hidden)]
    pub fn hidden_call(&self) {}
}

#[cfg_attr(alef, alef(skip))]
impl Engine {
    pub fn skipped_block_call(&self) {}
}

#[cfg_attr(alef, alef(skip))]
pub struct RustOnlyEngine {
    handle: u64,
}

impl RustOnlyEngine {
    pub fn rust_only_call(&self) {}
}

#[doc(hidden)]
pub mod internals {
    pub struct ConcealedSwitches {
        pub value: u64,
    }

    pub enum ConcealedMode {
        On,
    }

    pub fn concealed_function() {}

    pub struct Republished {
        pub value: u64,
    }
}

pub use internals::Republished;
"#;

fn extract_fixture() -> (tempfile::TempDir, ApiSurface, ResolvedCrateConfig) {
    let dir = tempfile::tempdir().expect("create fixture directory");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());
    let root = std::env::current_dir().expect("read fixture directory");
    let manifest = root.join("Cargo.toml");
    let source = root.join("lib.rs");
    std::fs::write(&manifest, "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n").expect("write manifest");
    std::fs::write(&source, FIXTURE_SOURCE).expect("write fixture source");
    let config = ResolvedCrateConfig {
        name: "sample".to_string(),
        sources: vec![source],
        version_from: manifest.to_string_lossy().into_owned(),
        languages: vec![Language::Python, Language::Rust],
        ..Default::default()
    };
    let api = super::super::extract(&config, &root.join("alef.toml"), true).expect("extract fixture surface");
    (dir, api, config)
}

#[test]
fn alef_skip_methods_stay_out_of_the_binding_surface() {
    let (_dir, api, _config) = extract_fixture();

    let methods: Vec<&str> = api
        .types
        .iter()
        .flat_map(|ty| ty.methods.iter().map(|method| method.name.as_str()))
        .collect();

    assert_eq!(methods, ["bound_call"]);
    assert!(
        api.types
            .iter()
            .any(|ty| ty.name == "ConcealedSwitches" && !ty.binding_excluded),
        "a doc(hidden) module must not take its items out of the bindings"
    );
}

#[test]
fn rust_page_of_a_real_extraction_lists_skipped_methods_and_no_hidden_module_items() {
    let (_dir, api, config) = extract_fixture();

    let files =
        crate::docs::generate_docs(&api, &config, &[Language::Python, Language::Rust], "out").expect("render docs");

    let page = |name: &str| {
        &files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} must be generated"))
            .content
    };
    let rust = page("api-rust.md");
    for listed in [
        "bound_call",
        "skipped_call",
        "skipped_block_call",
        "rust_only_call",
        "Republished",
    ] {
        assert!(
            rust.contains(listed),
            "rust page must document `{listed}`; got:\n{rust}"
        );
    }
    for skipped in ["skipped_call", "skipped_block_call", "rust_only_call"] {
        assert!(
            !page("api-python.md").contains(skipped),
            "python must not document `{skipped}`"
        );
    }
    for file in &files {
        for hidden in [
            "hidden_call",
            "ConcealedSwitches",
            "ConcealedMode",
            "concealed_function",
        ] {
            assert!(
                !file.content.contains(hidden),
                "{} must not document `{hidden}`; got:\n{}",
                file.path.display(),
                file.content
            );
        }
    }
}
