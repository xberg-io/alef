//! Defaults written as constants another module declares, computed integers and converted arrays.

use std::path::Path;

use crate::core::ir::{ApiSurface, DefaultValue};
use crate::extract::extractor::extract;

fn extract_files(files: &[(&str, &str)]) -> ApiSurface {
    let dir = tempfile::tempdir().expect("tempdir");
    for (name, content) in files {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create module directory");
        std::fs::write(path, content).expect("write source file");
    }
    let lib = dir.path().join("lib.rs");
    extract(&[lib.as_path() as &Path], "sample_crate", "0.0.0", None).expect("extract failed")
}

fn default_of(surface: &ApiSurface, field: &str) -> DefaultValue {
    surface
        .types
        .iter()
        .find(|ty| ty.name == "Config")
        .and_then(|ty| ty.fields.iter().find(|f| f.name == field))
        .and_then(|f| f.typed_default.clone())
        .unwrap_or_else(|| panic!("no default for `{field}`"))
}

fn text(value: &str) -> DefaultValue {
    DefaultValue::StringLiteral(value.to_string())
}

#[test]
fn imported_and_computed_constants_supply_defaults() {
    let surface = extract_files(&[
        (
            "lib.rs",
            r#"
                pub(crate) mod limits;
                pub mod config;
            "#,
        ),
        (
            "limits.rs",
            r#"
                pub(crate) const DEFAULT_MAX_CONNECTIONS: u32 = 10_000;
            "#,
        ),
        (
            "config.rs",
            r#"
                use crate::limits::DEFAULT_MAX_CONNECTIONS;

                const DEFAULT_MAX_FRAME_SIZE: u32 = 64 * 1024;

                pub struct Config {
                    pub max_connections: Option<u32>,
                    pub max_frame_size: Option<u32>,
                }

                impl Default for Config {
                    fn default() -> Self {
                        Self {
                            max_connections: Some(DEFAULT_MAX_CONNECTIONS),
                            max_frame_size: Some(DEFAULT_MAX_FRAME_SIZE),
                        }
                    }
                }
            "#,
        ),
    ]);

    assert_eq!(
        default_of(&surface, "max_connections"),
        DefaultValue::IntLiteral(10_000)
    );
    assert_eq!(default_of(&surface, "max_frame_size"), DefaultValue::IntLiteral(65_536));
}

#[test]
fn constants_are_followed_through_reexports_renames_globs_and_qualified_paths() {
    let surface = extract_files(&[
        (
            "lib.rs",
            r#"
                mod server;
                pub mod config;
            "#,
        ),
        (
            "server/mod.rs",
            r#"
                pub(crate) mod limits;
                pub(crate) use limits::BASE as REEXPORTED;
            "#,
        ),
        (
            "server/limits.rs",
            r#"
                pub(crate) const BASE: u32 = 8;
                pub(crate) const DOUBLE: u32 = BASE * 2;
                pub(crate) const GLOBBED: u32 = 1 << 4;
                pub(crate) struct Window;
                impl Window {
                    pub(crate) const SIZE: u32 = DOUBLE + BASE;
                }
            "#,
        ),
        (
            "config.rs",
            r#"
                use crate::server::{limits, limits::Window, REEXPORTED as RENAMED};
                use crate::server::limits::*;

                pub struct Config {
                    pub renamed: u32,
                    pub globbed: u32,
                    pub qualified: u32,
                    pub module_qualified: u32,
                    pub associated: u32,
                }

                impl Default for Config {
                    fn default() -> Self {
                        Self {
                            renamed: RENAMED,
                            globbed: GLOBBED,
                            qualified: crate::server::limits::DOUBLE,
                            module_qualified: limits::BASE,
                            associated: Window::SIZE,
                        }
                    }
                }
            "#,
        ),
    ]);

    assert_eq!(default_of(&surface, "renamed"), DefaultValue::IntLiteral(8));
    assert_eq!(default_of(&surface, "globbed"), DefaultValue::IntLiteral(16));
    assert_eq!(default_of(&surface, "qualified"), DefaultValue::IntLiteral(16));
    assert_eq!(default_of(&surface, "module_qualified"), DefaultValue::IntLiteral(8));
    assert_eq!(default_of(&surface, "associated"), DefaultValue::IntLiteral(24));
}

#[test]
fn a_converted_array_constant_supplies_a_string_list() {
    let surface = extract_files(&[(
        "lib.rs",
        r#"
            const NAMES: [&str; 2] = ["alpha", "beta"];
            const SLICE: &[&str] = &["gamma"];

            pub struct Config {
                pub mapped: Vec<String>,
                pub collected: Vec<String>,
                pub copied: Vec<String>,
            }

            impl Default for Config {
                fn default() -> Self {
                    Self {
                        mapped: NAMES.map(String::from).to_vec(),
                        collected: SLICE.iter().map(|name| name.to_string()).collect(),
                        copied: SLICE.to_vec().into(),
                    }
                }
            }
        "#,
    )]);

    let list = |values: &[&str]| DefaultValue::ListLiteral(values.iter().map(|v| text(v)).collect());
    assert_eq!(default_of(&surface, "mapped"), list(&["alpha", "beta"]));
    assert_eq!(default_of(&surface, "collected"), list(&["gamma"]));
    assert_eq!(default_of(&surface, "copied"), list(&["gamma"]));
}

#[test]
fn a_constant_without_one_readable_value_stays_unresolved() {
    let surface = extract_files(&[(
        "lib.rs",
        r#"
            #[cfg(unix)]
            const PER_PLATFORM: u32 = 1;
            #[cfg(not(unix))]
            const PER_PLATFORM: u32 = 2;
            const CALLED: u32 = compute();
            const CYCLE: u32 = OTHER + 1;
            const OTHER: u32 = CYCLE + 1;
            const NAMES: [&str; 1] = ["a"];
            use external::limits::FOREIGN;

            pub struct Config {
                pub per_platform: u32,
                pub called: u32,
                pub cycle: u32,
                pub foreign: u32,
                pub transformed: Vec<String>,
                pub joined: String,
            }

            impl Default for Config {
                fn default() -> Self {
                    Self {
                        per_platform: PER_PLATFORM,
                        called: CALLED,
                        cycle: CYCLE,
                        foreign: FOREIGN,
                        transformed: NAMES.map(shout).to_vec(),
                        joined: NAMES.into_iter().collect(),
                    }
                }
            }
        "#,
    )]);

    for field in ["per_platform", "called", "cycle", "foreign", "transformed", "joined"] {
        let default = default_of(&surface, field);
        assert!(matches!(default, DefaultValue::Unresolved(_)), "{field}: {default:?}");
    }
}
