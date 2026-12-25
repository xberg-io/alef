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
    extract_sources(&[("lib.rs", FIXTURE_SOURCE)], |_| {})
}

fn extract_sources(
    files: &[(&str, &str)],
    configure: impl FnOnce(&mut ResolvedCrateConfig),
) -> (tempfile::TempDir, ApiSurface, ResolvedCrateConfig) {
    let dir = tempfile::tempdir().expect("create fixture directory");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());
    let root = std::env::current_dir().expect("read fixture directory");
    let manifest = root.join("Cargo.toml");
    std::fs::write(&manifest, "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n").expect("write manifest");
    let sources = files
        .iter()
        .map(|(name, content)| {
            let source = root.join(name);
            std::fs::create_dir_all(source.parent().expect("source has a parent")).expect("create source directory");
            std::fs::write(&source, content).expect("write fixture source");
            source
        })
        .collect();
    let mut config = ResolvedCrateConfig {
        name: "sample".to_string(),
        sources,
        version_from: manifest.to_string_lossy().into_owned(),
        languages: vec![Language::Python, Language::Rust],
        ..Default::default()
    };
    configure(&mut config);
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

#[test]
fn an_item_named_by_any_pub_use_is_not_hidden_with_its_module() {
    let source = r#"
#[doc(hidden)]
pub mod internals {
    pub struct ThroughCrate;
    pub struct ThroughSelf;
    pub struct Renamed;
    pub struct StillHidden;

    pub mod api {
        pub struct InPublishedModule;
    }

    pub mod globbed_api {
        pub struct InGlobbedModule;
    }
}

#[doc(hidden)]
pub mod globbed {
    pub struct ThroughGlob;
}

pub use crate::internals::ThroughCrate;
pub use self::internals::ThroughSelf;
pub use internals::Renamed as PublicName;
pub use internals::api;
pub use internals::globbed_api::*;

pub mod prelude {
    pub use super::globbed::*;
}
"#;

    let (_dir, api, _config) = extract_sources(&[("lib.rs", source)], |_| {});

    let hidden: Vec<&str> = api.docs_only.hidden_names.iter().map(String::as_str).collect();
    assert_eq!(hidden, ["StillHidden"]);
    let still_hidden = api
        .types
        .iter()
        .find(|ty| ty.name == "StillHidden")
        .expect("StillHidden");
    assert_eq!(
        still_hidden.rust_path, "sample::internals::StillHidden",
        "a glob of a child module must not move the parent's own items to the crate root"
    );
}

#[test]
fn skipped_methods_follow_their_own_type_among_same_named_ones() {
    let source = r#"
pub mod first {
    pub struct Client;

    #[cfg_attr(alef, alef(skip))]
    impl Client {
        pub fn first_call(&self) {}
    }
}

pub mod second {
    pub struct Client;

    impl Client {
        #[cfg_attr(alef, alef(skip))]
        pub fn second_call(&self) {}
    }
}

mod shortened {
    pub struct Mover;

    #[cfg_attr(alef, alef(skip))]
    impl Mover {
        pub fn moved_call(&self) {}
    }
}

pub use shortened::Mover;
"#;

    let (_dir, api, _config) = extract_sources(&[("lib.rs", source)], |_| {});

    let recorded: Vec<(&str, Vec<&str>)> = api
        .docs_only
        .rust_methods
        .iter()
        .map(|(owner, methods)| (owner.as_str(), methods.iter().map(|m| m.name.as_str()).collect()))
        .collect();
    assert_eq!(
        recorded,
        [
            ("sample::Mover", vec!["moved_call"]),
            ("sample::first::Client", vec!["first_call"]),
            ("sample::second::Client", vec!["second_call"]),
        ]
    );
}

#[test]
fn a_name_hidden_in_one_source_crate_and_public_in_another_stays_listed() {
    let hiding = r#"
#[doc(hidden)]
pub mod internals {
    pub struct Shared;
    pub struct OnlyHidden;
}
"#;

    let (_dir, api, _config) = extract_sources(
        &[
            ("crates/hiding/src/lib.rs", hiding),
            ("crates/open/src/lib.rs", "pub struct Shared;\n"),
        ],
        |_| {},
    );

    let hidden: Vec<&str> = api.docs_only.hidden_names.iter().map(String::as_str).collect();
    assert_eq!(hidden, ["OnlyHidden"]);
}

#[test]
fn rust_page_hides_a_doc_hidden_field_that_exclude_fields_also_names() {
    let source = r#"
pub struct Options {
    pub shown_value: u64,
    #[doc(hidden)]
    pub concealed_value: u64,
}
"#;

    let (_dir, api, config) = extract_sources(&[("lib.rs", source)], |config| {
        config.exclude.fields = vec!["Options.concealed_value".to_string()];
    });
    let files = crate::docs::generate_docs(&api, &config, &[Language::Rust], "out").expect("render docs");

    for file in &files {
        assert!(!file.content.contains("concealed_value"), "got:\n{}", file.content);
    }
    assert!(files.iter().any(|file| file.content.contains("shown_value")));
}
