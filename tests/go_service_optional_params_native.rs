//! Optional string and primitive service parameters compile, and a Go `nil` reaches core as `None`.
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteBuilder {
    method: Method,
    summary: Option<String>,
    priority: Option<u8>,
}

impl RouteBuilder {
    pub fn new(method: Method, summary: Option<String>, priority: Option<u8>) -> Self {
        Self { method, summary, priority }
    }
}

pub fn describe(narrow: Option<f32>, wide: Option<f64>) -> String {
    format!("{narrow:?} {wide:?}")
}

#[derive(Default)]
pub struct App {
    log: Vec<String>,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn name(&mut self, name: Option<String>) -> Result<(), RouteError> {
        self.log.push(format!("name {name:?}"));
        Ok(())
    }

    pub fn alias(&mut self, alias: Option<&str>) -> Result<(), RouteError> {
        self.log.push(format!("alias {alias:?}"));
        Ok(())
    }

    pub fn limit(&mut self, limit: Option<u32>) -> Result<(), RouteError> {
        self.log.push(format!("limit {limit:?}"));
        Ok(())
    }

    pub fn strict(&mut self, strict: Option<bool>) -> Result<(), RouteError> {
        self.log.push(format!("strict {strict:?}"));
        Ok(())
    }

    pub fn ratio(&mut self, narrow: Option<f32>, wide: Option<f64>) -> Result<(), RouteError> {
        self.log.push(format!("ratio {narrow:?} {wide:?}"));
        Ok(())
    }

    pub fn route(
        &mut self,
        builder: RouteBuilder,
        tag: Option<String>,
        weight: Option<i64>,
        handler: Arc<dyn Handler>,
    ) -> Result<(), RouteError> {
        let _ = handler;
        self.log.push(format!(
            "route {:?} {:?} {:?} {tag:?} {weight:?}",
            builder.method, builder.summary, builder.priority
        ));
        Ok(())
    }

    pub fn serve(
        self,
        expected: String,
        label: Option<String>,
        workers: Option<usize>,
        offset: Option<isize>,
        backlog: Option<u64>,
    ) -> Result<(), RouteError> {
        let mut log = self.log;
        log.push(format!("serve {label:?} {workers:?} {offset:?} {backlog:?}"));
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
configurators = ["name", "alias", "limit", "strict", "ratio"]
[[crates.services.registrations]]
method = "route"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.registrations.variants]]
name = "get"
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

func TestOptionalStringsAndPrimitives(t *testing.T) {
	handler := func([]byte) ([]byte, error) { return nil, nil }
	check := func(app *App, errs ...error) {
		for _, err := range errs {
			if err != nil {
				t.Fatal(err)
			}
		}
	}

	if got := Describe(nil, nil); got != "None None" {
		t.Fatal(got)
	}

	absent, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer absent.Close()
	check(absent,
		absent.Name(nil),
		absent.Alias(nil),
		absent.Limit(nil),
		absent.Strict(nil),
		absent.Ratio(nil, nil),
		absent.Get(handler, nil, nil, nil, nil),
	)
	want := "name None; alias None; limit None; strict None; ratio None None; " +
		"route Get None None None None; serve None None None None"
	if err := absent.Serve(want, nil, nil, nil, nil); err != nil {
		t.Fatal(err)
	}

	empty, zero, off := "", uint32(0), false
	narrow, wide := float32(0), float64(0)
	priority, weight := uint8(0), int64(-1)
	workers, offset, backlog := uintptr(0), int(-1), uint64(0)
	present, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer present.Close()
	check(present,
		present.Name(&empty),
		present.Alias(&empty),
		present.Limit(&zero),
		present.Strict(&off),
		present.Ratio(&narrow, &wide),
		present.Get(handler, &empty, &priority, &empty, &weight),
	)
	want = `name Some(""); alias Some(""); limit Some(0); strict Some(false); ratio Some(0.0) Some(0.0); ` +
		`route Get Some("") Some(0) Some("") Some(-1); serve Some("") Some(0) Some(-1) Some(0)`
	if err := present.Serve(want, &empty, &workers, &offset, &backlog); err != nil {
		t.Fatal(err)
	}
}
"#;

#[test]
fn go_optional_service_parameters_compile_and_reach_core() {
    let workspace = Workspace::new("optional-go");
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
