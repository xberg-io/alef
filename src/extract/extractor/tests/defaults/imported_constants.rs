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

#[test]
fn cyclic_glob_reexports_resolve_and_miss_in_bounded_time() {
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let mut files: Vec<(String, String)> = names
        .iter()
        .map(|name| {
            let globs: String = names
                .iter()
                .filter(|other| *other != name)
                .map(|other| format!("pub use crate::{other}::*;\n"))
                .collect();
            (format!("{name}.rs"), globs)
        })
        .collect();
    files[7].1.push_str("pub const PRESENT: u32 = 7;\n");
    let mut lib: String = names.iter().map(|name| format!("mod {name};\n")).collect();
    lib.push_str("pub mod config;\n");
    files.push(("lib.rs".to_string(), lib));
    files.push((
        "config.rs".to_string(),
        r#"
            use crate::a::*;

            pub struct Config {
                pub present: u32,
                pub missing: u32,
            }

            impl Default for Config {
                fn default() -> Self {
                    Self { present: PRESENT, missing: MISSING }
                }
            }
        "#
        .to_string(),
    ));

    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let files: Vec<(&str, &str)> = files.iter().map(|(n, c)| (n.as_str(), c.as_str())).collect();
        let _ = sender.send(extract_files(&files));
    });
    let surface = receiver
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("extraction finishes");

    assert_eq!(default_of(&surface, "present"), DefaultValue::IntLiteral(7));
    assert!(matches!(default_of(&surface, "missing"), DefaultValue::Unresolved(_)));
}

#[test]
fn another_types_associated_constant_is_not_read() {
    let surface = extract_files(&[
        (
            "lib.rs",
            r#"
                mod other;
                mod server;
                pub use server::Window;

                pub struct Limits;
                impl Limits {
                    pub const MAX: u32 = 1;
                }

                pub struct Config {
                    pub foreign: u32,
                    pub sibling: u32,
                    pub reexported: u32,
                }

                impl Default for Config {
                    fn default() -> Self {
                        Self {
                            foreign: external::Limits::MAX,
                            sibling: crate::other::Limits::MAX,
                            reexported: crate::Window::SIZE,
                        }
                    }
                }
            "#,
        ),
        (
            "other.rs",
            r#"
                pub struct Limits;
                impl Limits {
                    pub const MAX: u32 = compute();
                }
            "#,
        ),
        (
            "server.rs",
            r#"
                pub struct Window;
                impl Window {
                    pub const SIZE: u32 = 5;
                }
            "#,
        ),
    ]);

    for field in ["foreign", "sibling"] {
        let default = default_of(&surface, field);
        assert!(matches!(default, DefaultValue::Unresolved(_)), "{field}: {default:?}");
    }
    assert_eq!(default_of(&surface, "reexported"), DefaultValue::IntLiteral(5));
}

#[test]
fn a_shift_that_loses_bits_stays_unresolved() {
    let surface = extract_files(&[(
        "lib.rs",
        r#"
            const FITS: i64 = 1 << 62;
            const OVERFLOWS: i64 = 4 << 62;

            pub struct Config {
                pub fits: i64,
                pub overflows: i64,
            }

            impl Default for Config {
                fn default() -> Self {
                    Self { fits: FITS, overflows: OVERFLOWS }
                }
            }
        "#,
    )]);

    assert_eq!(default_of(&surface, "fits"), DefaultValue::IntLiteral(1 << 62));
    assert!(matches!(default_of(&surface, "overflows"), DefaultValue::Unresolved(_)));
}

#[test]
fn a_cycle_met_on_the_way_does_not_make_a_later_read_unresolved() {
    for reexport in ["pub use crate::a::*;", "pub use crate::a::X;"] {
        let a = r#"
            pub use crate::b::*;
            pub use crate::c::*;

            const FORWARD: u32 = X + crate::b::X;
            const BACKWARD: u32 = crate::b::X + X;

            pub struct Config {
                pub forward: u32,
                pub backward: u32,
            }

            impl Default for Config {
                fn default() -> Self {
                    Self { forward: FORWARD, backward: BACKWARD }
                }
            }
        "#;
        let surface = extract_files(&[
            ("lib.rs", "pub mod a; mod b; mod c;"),
            ("a.rs", a),
            ("b.rs", reexport),
            ("c.rs", "pub const X: u32 = 1;"),
        ]);

        for field in ["forward", "backward"] {
            assert_eq!(
                default_of(&surface, field),
                DefaultValue::IntLiteral(2),
                "{field} with `{reexport}`"
            );
        }
    }
}
