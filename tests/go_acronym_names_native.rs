//! The generated Go package compiles and runs when type names hold acronyms, which Go spells
//! `HTTPRoute` where Rust has `HttpRoute`.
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpRoute {
    pub path: String,
}

#[derive(Clone)]
pub struct HttpClient {
    id: u32,
}

impl HttpClient {
    pub fn id(&self) -> u32 {
        self.id
    }
}

pub struct HttpRouter {
    routes: u32,
}

impl HttpRouter {
    pub fn routes(&self) -> u32 {
        self.routes
    }
}

#[derive(Default)]
pub struct App {
    routes: Vec<String>,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attach(&mut self, client: HttpClient) -> Result<(), RouteError> {
        if client.id == 7 {
            Ok(())
        } else {
            Err(RouteError("unknown client".to_owned()))
        }
    }

    pub fn mount(&mut self, route: HttpRoute, handler: Arc<dyn Handler>) -> Result<(), RouteError> {
        let _ = handler;
        if !route.path.starts_with('/') {
            return Err(RouteError("a path starts with `/`".to_owned()));
        }
        self.routes.push(route.path);
        Ok(())
    }

    pub fn serve(self, fallback: HttpRoute) -> Result<(), RouteError> {
        if fallback.path == "/fallback" {
            Ok(())
        } else {
            Err(RouteError("unexpected fallback".to_owned()))
        }
    }

    pub fn into_router(self) -> HttpRouter {
        HttpRouter {
            routes: self.routes.len() as u32,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HtmlReport {
    pub outcome: String,
}

pub fn load_report(name: String) -> Result<HtmlReport, RouteError> {
    Ok(HtmlReport { outcome: name })
}

pub fn rename_report(report: &mut HtmlReport) {
    report.outcome.push('!');
}

pub fn open_client() -> HttpClient {
    HttpClient { id: 7 }
}

pub fn find_client(known: bool) -> Option<HttpClient> {
    known.then(open_client)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HtmlNode {
    pub tag: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub enum HttpOutcome {
    #[default]
    Continue,
    Skip,
}

pub trait Walker: Send {
    fn visit_node(&mut self, context: &HtmlNode) -> HttpOutcome {
        let _ = context;
        HttpOutcome::Continue
    }
}

pub type WalkerHandle = Arc<Mutex<dyn Walker + Send>>;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct HttpOptions {
    pub retries: u32,
    #[serde(skip)]
    pub walker: Option<WalkerHandle>,
}

pub fn walk(options: Option<HttpOptions>) -> Result<HtmlReport, String> {
    let Some(walker) = options.and_then(|options| options.walker) else {
        return Ok(HtmlReport {
            outcome: "no walker".to_owned(),
        });
    };
    let node = HtmlNode { tag: "div".to_owned() };
    let outcome = walker.lock().map_err(|error| error.to_string())?.visit_node(&node);
    let outcome = match outcome {
        HttpOutcome::Continue => "continue",
        HttpOutcome::Skip => "skip",
    };
    Ok(HtmlReport {
        outcome: outcome.to_owned(),
    })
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
visitor_callbacks = true

[[crates.services]]
owner_type = "App"
constructor = "new"
configurators = ["attach"]
[[crates.services.registrations]]
method = "mount"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.entrypoints]]
method = "serve"
kind = "run"
[[crates.services.entrypoints]]
method = "into_router"
kind = "finalize"

[[crates.handler_contracts]]
trait_name = "Handler"
dispatch_method = "call"
wire_request_type = "Request"
wire_response_type = "Response"

[[crates.trait_bridges]]
trait_name = "Walker"
type_alias = "WalkerHandle"
param_name = "walker"
bind_via = "options_field"
options_type = "HttpOptions"
options_field = "walker"
context_type = "HtmlNode"
result_type = "HttpOutcome"
"#;

const DRIVER: &str = r#"
import "testing"

type skipping struct{ BaseVisitor }

func (skipping) VisitNode(HtmlNode) HttpOutcome { return HttpOutcomeSkip() }

func TestOpaqueHandlesAndRecords(t *testing.T) {
	client := OpenClient()
	defer client.Free()
	if FindClient(false) != nil {
		t.Fatal("no client expected")
	}
	if found := FindClient(true); found == nil || found.ID() != 7 {
		t.Fatal("client 7 expected", found)
	}
	report, err := LoadReport("a")
	if err != nil || report.Outcome != "a" {
		t.Fatal("load", report, err)
	}
	if renamed, err := RenameReport(*report); err != nil || renamed.Outcome != "a!" {
		t.Fatal("rename", renamed, err)
	}
	if walked, err := Walk(&HTTPOptions{Walker: skipping{}}); err != nil || walked.Outcome != "skip" {
		t.Fatal("walk", walked, err)
	}
}

func TestServiceHandlesAndRecords(t *testing.T) {
	client := OpenClient()
	defer client.Free()
	handler := func([]byte) ([]byte, error) { return nil, nil }

	app, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer app.Close()
	if err := app.Attach(client); err != nil {
		t.Fatal("attach", err)
	}
	if err := app.RegisterMount(handler, &HTTPRoute{Path: "a"}); err == nil {
		t.Fatal("the core must see the path")
	}
	if err := app.RegisterMount(handler, &HTTPRoute{Path: "/a"}); err != nil {
		t.Fatal("mount", err)
	}
	router := app.IntoRouter()
	if router == nil || router.Routes() != 1 {
		t.Fatal("one route expected", router)
	}
	router.Free()

	server, err := NewApp()
	if err != nil {
		t.Fatal(err)
	}
	defer server.Close()
	if err := server.Serve(HTTPRoute{Path: "/fallback"}); err != nil {
		t.Fatal("serve", err)
	}
}
"#;

#[test]
fn go_package_with_acronym_type_names_compiles_and_runs() {
    let workspace = Workspace::new("acronym-go");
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
