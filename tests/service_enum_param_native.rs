//! Service API parameters that are enums: the FFI crate must compile and read them.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[path = "service_api_native/support.rs"]
mod support;

use support::{Workspace, cargo, fixture_with_configurators, scaffold, standalone, write};

const MODE: &str = r#"
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Fast,
    Safe,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Policy {
    Allow,
    Limit { max: u32 },
}

impl App {
    pub fn policy(&mut self, policy: Policy) -> Result<(), RouteError> {
        match policy {
            Policy::Limit { max: 3 } => Ok(()),
            other => Err(RouteError(format!("{other:?} is not allowed"))),
        }
    }

    pub fn mode(&mut self, mode: Mode) -> Result<(), RouteError> {
        match mode {
            Mode::Safe => Ok(()),
            Mode::Fast => Err(RouteError("fast is not allowed".to_owned())),
        }
    }
}
"#;

const RUST_DRIVER: &str = r#"
use sample_core_ffi::service::*;
use sample_core_ffi::*;

#[test]
fn service_reads_enum_parameters() {
    let app = sample_app_new();
    assert_eq!(sample_app_mode(app, 1), app, "Safe");
    assert_eq!(sample_app_mode(app, 0), 0, "Fast");
    assert_eq!(sample_app_mode(app, 7), 0, "no such variant");
    // SAFETY: a null-terminated string, and the handle is freed once.
    let policy = unsafe { sample_policy_from_json(c"{\"Limit\":{\"max\":3}}".as_ptr()) };
    assert_ne!(policy, 0);
    assert_eq!(sample_app_policy(app, policy), app, "Limit");
    assert_eq!(sample_app_policy(app, 0), 0, "not a handle");
    unsafe { sample_policy_free(policy) };
    sample_app_free(app);
}
"#;

fn generate(root: &Path, api: &ApiSurface, config: &mut ResolvedCrateConfig) -> PathBuf {
    config
        .output_paths
        .insert("ffi".into(), root.join("crates/sample-core-ffi/src"));
    scaffold(root, api, config, Language::Ffi, "crates/sample-core-ffi");
    let mut files = FfiBackend.generate_bindings(api, config).expect("bindings");
    files.extend(FfiBackend.generate_service_api(api, config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    standalone(root, "crates/sample-core-ffi")
}

#[test]
fn ffi_service_takes_enum_parameters() {
    let workspace = Workspace::new("enum-param-ffi");
    let root = workspace.path();
    let (api, mut config) = fixture_with_configurators(root, MODE, &["mode", "policy"], "");
    let manifest = generate(root, &api, &mut config);
    write(root, Path::new("crates/sample-core-ffi/tests/service.rs"), RUST_DRIVER);
    cargo(root, &manifest, &["test", "--quiet", "--test", "service"]);
}
