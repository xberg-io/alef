//! Builds the generated PyO3 service binding and serves requests through it.

#![cfg(unix)]

#[path = "support/python_native.rs"]
mod python_native;

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{
    ApiSurface, EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, ParamDef, ReceiverKind, RegistrationDef,
    ServiceDef, TypeRef,
};

/// The owner dispatches every request on a spawned task, as a server does per connection.
const CORE: &str = r#"
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

pub trait Handler: Send + Sync {
    fn call(
        &self,
        request: serde_json::Value,
    ) -> Pin<Box<dyn Future<Output = Result<serde_json::Value, BoxError>> + Send + '_>>;
}

#[derive(Debug)]
pub struct CoreError(String);
impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for CoreError {}

pub struct App { handlers: Vec<(String, Arc<dyn Handler>)> }
impl App {
    pub fn new() -> Self { Self { handlers: Vec::new() } }
    pub fn register(&mut self, path: String, handler: Arc<dyn Handler>) {
        self.handlers.push((path, handler));
    }
    pub async fn run(&self) -> Result<(), CoreError> {
        let requests: Vec<_> = self
            .handlers
            .iter()
            .map(|(path, handler)| {
                let handler = handler.clone();
                let request = serde_json::json!({ "path": path });
                (path.clone(), tokio::spawn(async move { handler.call(request).await.map_err(|e| e.to_string()) }))
            })
            .collect();
        for (path, request) in requests {
            let response = request.await.map_err(|e| CoreError(e.to_string()))?.map_err(CoreError)?;
            if response != serde_json::json!({ "path": path }) {
                return Err(CoreError(format!("{path}: unexpected response {response}")));
            }
        }
        Ok(())
    }
}
"#;

const TEST_MODULE: &str = r##"
#[cfg(test)]
mod service_tests {
    use super::*;
    #[test]
    fn async_and_sync_handlers_serve_requests() {
        // A shutdown that hangs would hang the test. ~keep
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(90));
            eprintln!("FAIL the service entrypoint never returned");
            std::process::exit(1);
        });
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let handlers = PyModule::from_code(
                py,
                cr#"
import asyncio
import time

loops = []

async def asynchronous(request):
    await asyncio.sleep(0.01)
    loops.append(asyncio.get_running_loop())
    return request

def synchronous(request):
    return request

async def ignore_cancellation():
    while True:
        try:
            await asyncio.sleep(3600)
        except asyncio.CancelledError:
            pass

tasks = []

async def leaves_a_task(request):
    tasks.append(asyncio.create_task(ignore_cancellation()))
    await asyncio.sleep(0)
    return request

async def block_when_cancelled():
    try:
        await asyncio.sleep(3600)
    except asyncio.CancelledError:
        time.sleep(3600)

async def blocks_the_loop(request):
    tasks.append(asyncio.create_task(block_when_cancelled()))
    await asyncio.sleep(0)
    return request

stubborn = [("register", ("/stubborn",), leaves_a_task)]
blocking = [("register", ("/blocking",), blocks_the_loop)]

registrations = [
    ("register", ("/async",), asynchronous),
    ("register", ("/sync",), synchronous),
    ("register", ("/async-again",), asynchronous),
]
"#,
                c"handlers.py",
                c"handlers",
            )
            .unwrap();
            let registrations = handlers.getattr("registrations").unwrap();
            let run = module.getattr("app_run").unwrap();
            run.call1((&registrations,)).unwrap();
            run.call1((&registrations,)).unwrap();
            let check = cr#"
assert len(loops) == 4, loops
assert loops[0] is loops[1] and loops[2] is loops[3], "one loop per server"
assert all(loop.is_closed() for loop in loops), "loop outlived its server"
"#;
            py.run(check, Some(&handlers.dict()), None).unwrap();
            // Neither a task that ignores cancellation nor a call that blocks the loop
            // keeps the entrypoint from returning.
            for name in ["stubborn", "blocking"] {
                let registrations = handlers.getattr(name).unwrap();
                run.call1((&registrations,)).unwrap();
            }
        });
    }
}
"##;

fn api() -> ApiSurface {
    ApiSurface {
        services: vec![ServiceDef {
            name: "App".into(),
            rust_path: "sample_core::App".into(),
            constructor: MethodDef {
                name: "new".into(),
                ..Default::default()
            },
            configurators: vec![],
            registrations: vec![RegistrationDef {
                method: "register".into(),
                callback_param: "handler".into(),
                callback_contract: "Handler".into(),
                metadata_params: vec![ParamDef {
                    name: "path".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                receiver: Some(ReceiverKind::RefMut),
                ..Default::default()
            }],
            entrypoints: vec![EntrypointDef {
                method: "run".into(),
                kind: EntrypointKind::Run,
                is_async: true,
                params: vec![],
                return_type: TypeRef::Unit,
                error_type: Some("CoreError".into()),
                doc: String::new(),
            }],
            doc: String::new(),
            cfg: None,
        }],
        handler_contracts: vec![HandlerContractDef {
            trait_name: "Handler".into(),
            rust_path: "sample_core::Handler".into(),
            dispatch: MethodDef {
                name: "call".into(),
                is_async: true,
                ..Default::default()
            },
            optional_methods: vec![],
            wire_request_type: None,
            wire_response_type: None,
            dispatch_extra_params: vec![],
            wire_param_name: None,
            dispatch_return_type: None,
            response_adapter: None,
            doc: String::new(),
        }],
        ..Default::default()
    }
}

#[test]
fn generated_service_runs_async_handlers_on_an_asyncio_loop() {
    let dir = tempfile::tempdir().unwrap();
    let core = dir.path().join("sample-core");
    std::fs::create_dir_all(core.join("src")).unwrap();
    std::fs::write(
        core.join("Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nserde_json='1'\ntokio={version='1',features=['full']}\n",
    )
    .unwrap();
    std::fs::write(core.join("src/lib.rs"), CORE).unwrap();
    let binding = dir.path().join("binding");
    std::fs::create_dir_all(binding.join("src")).unwrap();
    std::fs::write(
        binding.join("Cargo.toml"),
        "[package]\nname='service-py'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nsample-core={path='../sample-core'}\nserde={version='1',features=['derive']}\nserde_json='1'\naxum='0.8'\npyo3={version='0.29',features=['auto-initialize']}\npyo3-async-runtimes={version='0.29',features=['tokio-runtime']}\ntokio={version='1',features=['full']}\n",
    )
    .unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=[]\n[crates.python]\nmodule_name='_sample'\n",
    )
    .unwrap();
    let config = config.resolve().unwrap().remove(0);
    let api = api();
    let mut source = Pyo3Backend
        .generate_bindings(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .unwrap()
        .content;
    source.push_str(TEST_MODULE);
    std::fs::write(binding.join("src/lib.rs"), source).unwrap();
    let service = Pyo3Backend
        .generate_service_api(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("service.rs"))
        .unwrap()
        .content;
    std::fs::write(binding.join("src/service.rs"), service).unwrap();
    let target = std::env::var_os("ALEF_LIFECYCLE_TARGET")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| dir.path().join("target"));
    let mut command = std::process::Command::new("cargo");
    python_native::configure_python(&mut command);
    let output = command
        .args(["test", "--quiet", "--manifest-path"])
        .arg(binding.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", target)
        .env("RUSTC_WRAPPER", "")
        .output()
        .unwrap();
    let diagnostics = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.status.success() && diagnostics.contains("1 passed"),
        "{diagnostics}"
    );
}
