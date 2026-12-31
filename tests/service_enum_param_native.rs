//! Service API parameters that are enums: the FFI crate must compile and read the discriminant, and
//! the Go wrapper must pass one.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[path = "service_api_native/support.rs"]
mod support;

use support::{
    CONFIGURATION, CORE, Workspace, cargo, fixture_from, fixture_with_configurators, go_package_test, scaffold,
    standalone, write,
};

const MODE: &str = r#"
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum TlsMode {
    Fast,
    Safe,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum HttpPolicy {
    Allow,
    Limit { max: u32 },
}

impl App {
    pub fn policy(&mut self, policy: HttpPolicy) -> Result<(), RouteError> {
        match policy {
            HttpPolicy::Limit { max: 3 } => Ok(()),
            other => Err(RouteError(format!("{other:?} is not allowed"))),
        }
    }

    pub fn mode(&mut self, mode: TlsMode) -> Result<(), RouteError> {
        match mode {
            TlsMode::Safe => Ok(()),
            TlsMode::Fast => Err(RouteError("fast is not allowed".to_owned())),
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
    let policy = unsafe { sample_http_policy_from_json(c"{\"Limit\":{\"max\":3}}".as_ptr()) };
    assert_ne!(policy, 0);
    assert_eq!(sample_app_policy(app, policy), app, "Limit");
    assert_eq!(sample_app_policy(app, 0), 0, "not a handle");
    unsafe { sample_http_policy_free(policy) };
    sample_app_free(app);
}
"#;

const GO_DRIVER: &str = r#"
import "testing"

func TestServicePassesEnums(t *testing.T) {
	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer app.Close()
	if err := app.Mode(TLSModeSafe); err != nil {
		t.Fatal("Safe", err)
	}
	if err := app.Mode(TLSModeFast); err == nil || err.Error() != "configurator failed" {
		t.Fatal("Fast", err)
	}
	if err := app.Policy(HTTPPolicyLimit{Max: 3}); err != nil {
		t.Fatal("Limit 3", err)
	}
	if err := app.Policy(HTTPPolicyLimit{Max: 4}); err == nil || err.Error() != "configurator failed" {
		t.Fatal("Limit 4", err)
	}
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

#[test]
fn go_service_passes_enum_parameters() {
    let workspace = Workspace::new("enum-param-go");
    let root = workspace.path();
    let (api, mut config) = fixture_with_configurators(root, MODE, &["mode", "policy"], "");
    let manifest = generate(root, &api, &mut config);
    cargo(root, &manifest, &["build", "--quiet"]);

    let target = std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    go_package_test(root, &api, &config, &target, GO_DRIVER);
}

const SERVER_CONFIG: &str = r#"
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HttpConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

fn default_host() -> String {
    "127.0.0.1".to_owned()
}

fn default_port() -> u16 {
    8000
}
"#;

const LISTEN_DRIVER: &str = r#"
import "testing"

func TestStartBackgroundPassesTheAddress(t *testing.T) {
	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	if err := app.Config(&HTTPConfig{}); err != nil {
		t.Fatal("defaults", err)
	}
	if _, err := app.StartBackground("", 1); err == nil || err.Error() != "configurator failed" {
		t.Fatal("an empty host must reach the core", err)
	}
	server, err := app.StartBackground("127.0.0.1", 1)
	if err != nil {
		t.Fatal(err)
	}
	if err := server.Stop(); err != nil {
		t.Fatal(err)
	}
}
"#;

#[test]
fn go_service_starts_in_the_background_with_a_defaulted_listen_record() {
    let workspace = Workspace::new("listen-record-go");
    let root = workspace.path();
    let start = CORE.find("    pub fn config(").expect("config method");
    let end = start + CORE[start..].find("    pub fn route(").expect("route method");
    let method = "    pub fn config(&mut self, config: HttpConfig) -> Result<(), RouteError> {\n        \
                  if config.host.is_empty() {\n            \
                  return Err(RouteError(\"host must not be empty\".to_owned()));\n        }\n        \
                  self.address = format!(\"{}:{}\", config.host, config.port);\n        Ok(())\n    }\n\n";
    let core = format!("{}{method}{}{SERVER_CONFIG}", &CORE[..start], &CORE[end..]);
    let (api, mut config) = fixture_from(root, &core, CONFIGURATION);
    let manifest = generate(root, &api, &mut config);
    cargo(root, &manifest, &["build", "--quiet"]);
    let target = std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    go_package_test(root, &api, &config, &target, LISTEN_DRIVER);
}
