use std::path::{Path, PathBuf};

use super::unavailable_names;
use crate::backends::wasm::WasmBackend;
use crate::cli::cache::with_wasm32_names;
use crate::core::backend::Backend;
use crate::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::docs::language_pages::excludes::language_excludes;

/// A facade `host` re-exporting all of a sibling `http` crate, both listed as sources, with one of
/// `http`'s module files listed too, as a real multi-crate `alef.toml` does.
fn workspace(root: &Path) -> (ApiSurface, ResolvedCrateConfig) {
    let http_lib = r#"
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
#[cfg(all(feature = "net", not(target_arch = "wasm32")))]
mod socket {
    pub struct Socket;
}
pub use socket::*;
mod server {
    pub struct Server;
}
#[cfg(not(target_arch = "wasm32"))]
pub use server::*;
#[cfg(not(target_arch = "wasm32"))]
mod native {
    pub struct Clock;
}
#[cfg(target_arch = "wasm32")]
mod web {
    pub struct Clock;
}
pub use native::*;
pub use web::*;
pub mod other {
    pub mod testing {
        pub struct Helper;
    }
}
"#;
    let files = [
        (
            "Cargo.toml",
            "[workspace]\nmembers = []\n\n[workspace.dependencies]\nhttp = { path = \"crates/http\" }\n",
        ),
        ("crates/host/src/lib.rs", "pub use http::*;\n"),
        ("crates/http/src/lib.rs", http_lib),
        (
            "crates/http/src/testing.rs",
            "pub struct TestClient;\npub fn spawn_server() {}\n",
        ),
    ];
    let _ = std::fs::remove_dir_all(root);
    for (path, content) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let sources: Vec<PathBuf> = files[1..].iter().map(|(path, _)| root.join(path)).collect();
    let toml = format!(
        "[workspace]\nlanguages = [\"wasm\"]\n\n[[crates]]\nname = \"host\"\nworkspace_root = {root:?}\nsources = {sources:?}\n"
    );
    let config: NewAlefConfig = toml::from_str(&toml).unwrap();
    let config = config.resolve().unwrap().remove(0);
    let surface = super::super::extract(&[sources[0].as_path()], "host", "0.1.0", Some(root)).unwrap();
    (surface, config)
}

#[test]
fn only_names_with_no_wasm32_path_are_unavailable() {
    let root = std::env::temp_dir().join("alef_test_wasm32_names");
    let (_, config) = workspace(&root);

    let names: Vec<&String> = unavailable_names(&config).iter().collect();

    assert_eq!(names, ["Server", "Socket", "TestClient", "spawn_server"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn wasm_drops_unavailable_names_and_the_ir_other_backends_read_is_untouched() {
    let root = std::env::temp_dir().join("alef_test_wasm32_bindings");
    let (surface, config) = workspace(&root);

    for ty in &surface.types {
        assert_eq!(ty.cfg, None, "{}", ty.name);
    }
    for func in &surface.functions {
        assert_eq!(func.cfg, None, "{}", func.name);
    }
    let files = WasmBackend.generate_bindings(&surface, &config).unwrap();
    let lib = &files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap().content;
    for name in ["WasmClock", "WasmHelper"] {
        assert!(lib.contains(name), "`{name}` must be emitted:\n{lib}");
    }
    for name in ["TestClient", "WasmSocket", "WasmServer", "spawn_server"] {
        assert!(!lib.contains(name), "`{name}` must not be emitted:\n{lib}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_gate_the_ir_does_not_carry_changes_the_cache_input() {
    let root = std::env::temp_dir().join("alef_test_wasm32_cache_input");
    let (_, config) = workspace(&root);
    let gated = with_wasm32_names("config", &config);

    std::fs::write(root.join("crates/http/src/lib.rs"), "pub mod testing;\n").unwrap();
    let ungated_config = ResolvedCrateConfig {
        wasm32_unavailable: Default::default(),
        ..config.clone()
    };

    assert!(gated.contains("# off wasm32: TestClient"), "{gated}");
    assert_eq!(with_wasm32_names("config", &ungated_config), "config");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_wasm_docs_exclude_the_unavailable_names() {
    let root = std::env::temp_dir().join("alef_test_wasm32_docs_excludes");
    let (_, config) = workspace(&root);

    let (functions, types) = language_excludes(&config, Language::Wasm);
    let (node_functions, node_types) = language_excludes(&config, Language::Node);

    assert!(functions.contains("spawn_server"), "{functions:?}");
    assert!(types.contains("TestClient"), "{types:?}");
    assert!(node_functions.is_empty() && node_types.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
