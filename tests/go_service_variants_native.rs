//! The generated Go service compiles and runs registration variants and optional parameters.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::path::PathBuf;

#[allow(dead_code)]
#[path = "service_api_native/support.rs"]
mod support;

use support::{Workspace, cargo, fixture_from, go_package_test, scaffold, standalone, write};

const CORE: &str = r#"
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub body: String,
}

#[derive(Debug)]
pub struct RouteError(pub String);

impl std::fmt::Display for RouteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RouteError {}

pub trait Handler: Send + Sync {
    fn call(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, Box<dyn std::error::Error + Send + Sync>>> + Send + '_>>;
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Mode {
    Fast,
    Safe,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Policy {
    Open { label: String },
    Limited { max: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Limits {
    pub max: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteBuilder {
    method: Method,
    path: String,
}

impl RouteBuilder {
    pub fn new(method: Method, path: String) -> Self {
        Self { method, path }
    }
}

pub fn post_route() -> RouteBuilder {
    RouteBuilder::new(Method::Post, "/r".to_owned())
}

#[derive(Clone)]
pub struct Client {
    id: u32,
}

impl Client {
    pub fn id(&self) -> u32 {
        self.id
    }
}

pub fn open_client() -> Client {
    Client { id: 7 }
}

#[derive(Default)]
pub struct App {
    log: Vec<String>,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn prefer(&mut self, mode: Option<Mode>) -> Result<(), RouteError> {
        self.log.push(format!("prefer {mode:?}"));
        Ok(())
    }

    pub fn attach(&mut self, client: Option<Client>) -> Result<(), RouteError> {
        self.log.push(format!("attach {:?}", client.map(|client| client.id)));
        Ok(())
    }

    pub fn route(
        &mut self,
        builder: RouteBuilder,
        name: String,
        mode: Option<Mode>,
        handler: Arc<dyn Handler>,
    ) -> Result<(), RouteError> {
        let _ = handler;
        self.log
            .push(format!("route {:?} {} {name} {mode:?}", builder.method, builder.path));
        Ok(())
    }

    pub fn mount(&mut self, method: Method, path: String, handler: Arc<dyn Handler>) -> Result<(), RouteError> {
        let _ = handler;
        self.log.push(format!("mount {method:?} {path}"));
        Ok(())
    }

    pub fn serve(
        self,
        expected: String,
        mode: Option<Mode>,
        policy: Option<Policy>,
        limits: Option<Limits>,
    ) -> Result<(), RouteError> {
        let mut log = self.log;
        log.push(format!("serve {mode:?} {policy:?} {:?}", limits.map(|limits| limits.max)));
        let actual = log.join("; ");
        if actual == expected {
            Ok(())
        } else {
            Err(RouteError(actual))
        }
    }
}
"#;

const CONFIGURATION: &str = r#"
[workspace]
languages = ["ffi", "go"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
version_from = "crates/sample-core/Cargo.toml"

[crates.package_metadata]
authors = ["Sample Author"]
license = "MIT"

[crates.ffi]
prefix = "sample"
lib_name = "sample_core_ffi"

[[crates.services]]
owner_type = "App"
constructor = "new"
configurators = ["prefer", "attach"]
[[crates.services.registrations]]
method = "route"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.registrations.variants]]
name = "get"
fixed = { method = "Get" }
[[crates.services.registrations]]
method = "mount"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.registrations.variants]]
name = "mount_get"
fixed = { method = "Get" }
[[crates.services.entrypoints]]
method = "serve"
kind = "run"

[[crates.handler_contracts]]
trait_name = "Handler"
dispatch_method = "call"
wire_request_type = "Request"
wire_response_type = "Response"
"#;

const DRIVER: &str = r#"
import "testing"

func TestVariantsAndOptionalParameters(t *testing.T) {
	handler := func([]byte) ([]byte, error) { return nil, nil }
	client := OpenClient()
	defer client.Free()
	builder := PostRoute()
	defer builder.Free()
	fast, safe := ModeFast, ModeSafe
	configure := func() *App {
		app, err := NewApp()
		if err != nil {
			t.Fatal(err)
		}
		for _, err := range []error{
			app.Prefer(nil),
			app.Prefer(&fast),
			app.Attach(nil),
			app.Attach(client),
			app.RegisterRoute(handler, builder, "base", nil),
			app.Get(handler, "/a", "plain", nil),
			app.Get(handler, "/b", "moded", &safe),
			app.RegisterMount(handler, MethodPost, "/m"),
		} {
			if err != nil {
				t.Fatal(err)
			}
		}
		return app
	}
	log := "prefer None; prefer Some(Fast); attach None; attach Some(7); route Post /r base None; " +
		"route Get /a plain None; route Get /b moded Some(Safe); mount Post /m; serve "

	absent := configure()
	defer absent.Close()
	if err := absent.Serve(log+"None None None", nil, nil, nil); err != nil {
		t.Fatal(err)
	}
	mismatched := configure()
	defer mismatched.Close()
	if err := mismatched.Serve(log+"None None None", &safe, nil, nil); err == nil {
		t.Fatal("the core must see the mode")
	}
	present := configure()
	defer present.Close()
	var policy Policy = PolicyLimited{Max: 3}
	want := log + "Some(Fast) Some(Limited { max: 3 }) Some(9)"
	if err := present.Serve(want, &fast, policy, &Limits{Max: 9}); err != nil {
		t.Fatal(err)
	}
}
"#;

#[test]
fn go_service_variants_and_optional_parameters_compile_and_run() {
    let workspace = Workspace::new("variants-go");
    let root = workspace.path();
    let (api, mut config) = fixture_from(root, CORE, CONFIGURATION);
    config
        .output_paths
        .insert("ffi".into(), "crates/sample-core-ffi/src".into());
    scaffold(root, &api, &config, Language::Ffi, "crates/sample-core-ffi");
    let mut files = FfiBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(FfiBackend.generate_service_api(&api, &config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    let manifest = standalone(root, "crates/sample-core-ffi");
    cargo(root, &manifest, &["build", "--quiet"]);
    let target = std::env::var_os("ALEF_SERVICE_API_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    go_package_test(root, &api, &config, &target, DRIVER);
}
