//! Service API parameters that are enums: the FFI crate must compile and read the discriminant, and
//! the Go wrapper must pass one.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
#[path = "service_api_native/support.rs"]
mod support;

use support::{Workspace, cargo, fixture_with_configurators, run, scaffold, standalone, write};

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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub max: u32,
}

fn expect(matches: bool) -> Result<(), RouteError> {
    if matches {
        Ok(())
    } else {
        Err(RouteError("unexpected value".to_owned()))
    }
}

impl App {
    pub fn policy(&mut self, policy: Policy) -> Result<(), RouteError> {
        match policy {
            Policy::Allow | Policy::Limit { max: 3 } => Ok(()),
            other => Err(RouteError(format!("{other:?} is not allowed"))),
        }
    }

    pub fn mode(&mut self, mode: Mode) -> Result<(), RouteError> {
        match mode {
            Mode::Safe => Ok(()),
            Mode::Fast => Err(RouteError("fast is not allowed".to_owned())),
        }
    }

    pub fn label(&mut self, label: String) -> Result<(), RouteError> {
        expect(label == "name")
    }

    pub fn limits(&mut self, limits: Limits) -> Result<(), RouteError> {
        expect(limits.max == 3)
    }

    pub fn maybe_label(&mut self, label: Option<String>, present: bool) -> Result<(), RouteError> {
        expect(label.as_deref() == present.then_some("name"))
    }

    pub fn maybe_mode(&mut self, mode: Option<Mode>, present: bool) -> Result<(), RouteError> {
        expect(matches!(mode, Some(Mode::Safe)) == present && mode.is_some() == present)
    }

    pub fn maybe_policy(&mut self, policy: Option<Policy>, present: bool) -> Result<(), RouteError> {
        expect(matches!(policy, Some(Policy::Allow)) == present && policy.is_some() == present)
    }

    pub fn maybe_limits(&mut self, limits: Option<Limits>, present: bool) -> Result<(), RouteError> {
        expect(limits.map(|limits| limits.max) == present.then_some(3))
    }

    pub fn guard(
        &mut self,
        path: String,
        limits: Limits,
        mode: Option<Mode>,
        handler: Arc<dyn Handler>,
    ) -> Result<(), RouteError> {
        expect(limits.max == 3 && matches!(mode, None | Some(Mode::Safe)))?;
        self.route(path, handler)
    }

    pub async fn serve(self, label: String, limits: Limits, mode: Option<Mode>) -> Result<(), RouteError> {
        expect(label == "name" && limits.max == 3 && mode.is_none())?;
        self.run().await
    }
}
"#;

const CONFIGURATORS: &[&str] = &[
    "mode",
    "policy",
    "label",
    "limits",
    "maybe_label",
    "maybe_mode",
    "maybe_policy",
    "maybe_limits",
];

const SURFACE: &str = r#"
[[crates.services.registrations]]
method = "guard"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.entrypoints]]
method = "serve"
kind = "run"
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

const GO_DRIVER: &str = r#"
import "testing"

func TestServicePassesEnums(t *testing.T) {
	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer app.Close()
	if err := app.Mode(ModeSafe); err != nil {
		t.Fatal("Safe", err)
	}
	if err := app.Mode(ModeFast); err == nil || err.Error() != "configurator failed" {
		t.Fatal("Fast", err)
	}
	if err := app.Policy(PolicyLimit{Max: 3}); err != nil {
		t.Fatal("Limit 3", err)
	}
	if err := app.Policy(PolicyLimit{Max: 4}); err == nil || err.Error() != "configurator failed" {
		t.Fatal("Limit 4", err)
	}
	if err := app.Policy(PolicyAllow{}); err != nil {
		t.Fatal("Allow", err)
	}
	if policy, err := UnmarshalPolicy([]byte(`"Allow"`)); err != nil || policy != (PolicyAllow{}) {
		t.Fatal("decode Allow", policy, err)
	}
}

func TestServicePassesStringsStructsAndOptions(t *testing.T) {
	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer app.Close()
	name, mode, limits := "name", ModeSafe, &Limits{Max: 3}
	var policy Policy = PolicyAllow{}
	for call, err := range map[string]error{
		"label":              app.Label(name),
		"limits":             app.Limits(limits),
		"label present":      app.MaybeLabel(&name, true),
		"label absent":       app.MaybeLabel(nil, false),
		"mode present":       app.MaybeMode(&mode, true),
		"mode absent":        app.MaybeMode(nil, false),
		"policy present":     app.MaybePolicy(&policy, true),
		"policy absent":      app.MaybePolicy(nil, false),
		"limits present":     app.MaybeLimits(limits, true),
		"limits absent":      app.MaybeLimits(nil, false),
	} {
		if err != nil {
			t.Error(call, err)
		}
	}
	handler := func([]byte) ([]byte, error) { return []byte(`{"body":"/a"}`), nil }
	if err := app.RegisterGuard(handler, "/a", limits, &mode); err != nil {
		t.Fatal("guard", err)
	}
	if err := app.Serve(name, *limits, nil); err != nil {
		t.Fatal("serve", err)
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
    let (api, mut config) = fixture_with_configurators(root, MODE, CONFIGURATORS, SURFACE);
    let manifest = generate(root, &api, &mut config);
    write(root, Path::new("crates/sample-core-ffi/tests/service.rs"), RUST_DRIVER);
    cargo(root, &manifest, &["test", "--quiet", "--test", "service"]);
}

#[test]
fn go_service_passes_enum_parameters() {
    let workspace = Workspace::new("enum-param-go");
    let root = workspace.path();
    let (api, mut config) = fixture_with_configurators(root, MODE, CONFIGURATORS, SURFACE);
    let manifest = generate(root, &api, &mut config);
    cargo(root, &manifest, &["build", "--quiet"]);

    scaffold(root, &api, &config, Language::Go, "packages/go");
    let mut files = GoBackend.generate_bindings(&api, &config).expect("Go bindings");
    files.extend(GoBackend.generate_service_api(&api, &config).expect("Go service API"));
    for file in &files {
        write(root, &file.path, &file.content);
    }
    let service = files
        .iter()
        .find(|file| file.path.ends_with("service.go"))
        .expect("service.go");
    let package_dir = root.join(service.path.parent().expect("Go package directory"));
    let header = std::fs::read_dir(root.join("crates/sample-core-ffi/include"))
        .expect("include directory")
        .map(|entry| entry.expect("entry").path())
        .find(|path| path.extension().is_some_and(|extension| extension == "h"))
        .expect("generated header");
    write(
        &package_dir,
        &Path::new("include").join(header.file_name().expect("header name")),
        &std::fs::read_to_string(&header).expect("header"),
    );
    let library = std::env::var_os("ALEF_SERVICE_API_TARGET_DIR")
        .map_or_else(|| root.join("target"), PathBuf::from)
        .join("debug");
    let package = std::fs::read_to_string(root.join(&service.path)).expect("service.go");
    let lines: Vec<&str> = package.lines().collect();
    // Every C string is named and that name is freed within the next few lines.
    let leaked: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains("C.CString(") && !line.contains("cResp"))
        .filter(|(index, line)| {
            let name = line.split('=').next().unwrap_or_default().trim_end_matches(':').trim();
            let free = format!("C.free(unsafe.Pointer({name}))");
            !lines.iter().skip(index + 1).take(4).any(|next| next.contains(&free))
        })
        .map(|(_, line)| *line)
        .collect();
    assert!(leaked.is_empty(), "C strings never freed: {leaked:?}");
    let clause = package
        .lines()
        .find(|line| line.starts_with("package "))
        .expect("package clause");
    write(
        &package_dir,
        Path::new("service_enum_test.go"),
        &format!("{clause}\n{GO_DRIVER}"),
    );
    run(Command::new("go")
        .args(["test", "-mod=mod", "-count=1", "."])
        .current_dir(&package_dir)
        .env("GOWORK", "off")
        .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library.display())));
}
