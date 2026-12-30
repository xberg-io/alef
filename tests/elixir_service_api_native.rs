//! Builds the generated Rustler service NIF and drives the generated `service.ex`.

#![cfg(unix)]

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::NewAlefConfig;
use alef::core::ir::{
    ApiSurface, EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, ParamDef, ReceiverKind, RegistrationDef,
    ServiceDef, TypeRef,
};
use std::path::Path;
use std::process::Command;

/// The owner dispatches every registered handler at once, as a server does per connection.
const CORE: &str = r#"
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[inline(never)]
fn burn(depth: u32) -> u8 {
    let mut frame = [0u8; 64 * 1024];
    std::hint::black_box(&mut frame);
    if depth == 0 { frame[0] } else { burn(depth - 1).wrapping_add(frame[1]) }
}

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
    pub async fn run(self) -> Result<(), CoreError> {
        // A deep future needs far more than the default stack of a thread. ~keep
        burn(128);
        for (path, handler) in self.handlers {
            let request = serde_json::json!({ "path": path });
            if path == "/forever" {
                std::future::pending::<()>().await;
            }
            if path == "/cancel" {
                if tokio::time::timeout(Duration::from_millis(200), handler.call(request)).await.is_ok() {
                    return Err(CoreError("the request was not cancelled".into()));
                }
                continue;
            }
            let response = tokio::time::timeout(Duration::from_secs(30), handler.call(request.clone()))
                .await
                .unwrap_or_else(|_| {
                    eprintln!("FAIL {path}: the request never ended");
                    std::process::exit(1)
                })
                .map_err(|e| CoreError(e.to_string()))?;
            if response != request {
                return Err(CoreError(format!("{path}: unexpected response {response}")));
            }
        }
        Ok(())
    }
}
"#;

/// Appended to the generated `service.rs`, whose reply map is private to that module.
const PROBE: &str = r#"
#[rustler::nif]
pub fn pending_replies() -> usize {
    trait_reply_map().lock().unwrap().len()
}
"#;

const CHECK: &str = r#"
defmodule Jason do
  def encode(value), do: {:ok, JSON.encode!(value)}
  def encode!(value), do: JSON.encode!(value)
  def decode(json), do: JSON.decode(json)
end

Code.require_file("native.ex", __DIR__)
Code.require_file("service.ex", __DIR__)

defmodule Check do
  alias SampleCore.App

  def check(label, actual, expected) do
    if actual != expected do
      IO.puts("FAIL #{label}: expected #{inspect(expected)}, got #{inspect(actual)}")
      System.halt(1)
    end
  end

  def error(label, result, part) do
    case result do
      {:error, message} when is_binary(message) -> check(label, message =~ part, true)
      other -> check(label, other, {:error, part})
    end
  end

  def serve(path, handler) do
    task = Task.async(fn -> App.new() |> App.register(path, handler) |> App.run() end)

    case Task.yield(task, 10_000) do
      {:ok, result} -> result
      nil -> :timeout
    end
  end
end

echo = fn request -> request end

# The only dirty CPU scheduler stays free while a server runs.
spawn(fn -> Check.serve("/forever", echo) end)
Process.sleep(500)
Check.check("second server", Check.serve("/ok", echo), :ok)

# A handler process that is already gone fails the request.
gone = spawn(fn -> :ok end)
Process.sleep(100)
Check.error("dead handler", Check.serve("/dead", gone), "handler process")

# So does one that exits after receiving the request.
quitter = spawn(fn -> receive(do: ({:trait_call, _, _, _} -> :ok)) end)
Check.error("exiting handler process", Check.serve("/quit", quitter), "handler process")

# And a handler function whose process is killed, or exits.
Check.error("killed handler", Check.serve("/kill", fn _ -> Process.exit(self(), :kill) end), "killed")
Check.error("exit in handler", Check.serve("/exit", fn _ -> exit(:boom) end), "boom")

# A cancelled request leaves no pending reply behind.
Check.check("cancelled", Check.serve("/cancel", fn _ -> Process.sleep(:infinity) end), :ok)
Check.check("pending replies", SampleCore.Native.pending_replies(), 0)

IO.puts("PASS")
System.halt(0)
"#;

fn api() -> ApiSurface {
    ApiSurface {
        crate_name: "sample_core".into(),
        version: "0.1.0".into(),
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

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).unwrap();
    std::fs::write(path, content).unwrap();
}

fn content(files: Vec<GeneratedFile>, name: &str) -> String {
    files
        .into_iter()
        .find(|f| f.path.file_name().is_some_and(|file| file == name))
        .unwrap_or_else(|| panic!("no generated {name}"))
        .content
}

/// The generated `native.ex` loads its NIF through Mix; load the built library instead.
fn load_without_mix(native: &str) -> String {
    let start = native.find("  use Rustler").expect("generated `use Rustler`");
    let end = start + native[start..].find("\n\n").expect("end of the `use` block");
    let loader = "  @on_load :load\n  def load, do: :erlang.load_nif(String.to_charlist(System.fetch_env!(\"NIF_PATH\")), 0)\n  def pending_replies, do: :erlang.nif_error(:nif_not_loaded)";
    format!("{}{loader}{}", &native[..start], &native[end..])
}

fn write_fixture(directory: &Path) {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"elixir\"]\n[[crates]]\nname = \"sample_core\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    let config = config.resolve().unwrap().remove(0);
    let api = api();
    let service = || RustlerBackend.generate_service_api(&api, &config).unwrap();

    write(
        &directory.join("core/Cargo.toml"),
        "[package]\nname = \"sample_core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\n\
         serde_json = \"1\"\ntokio = { version = \"1\", features = [\"rt\", \"time\"] }\n",
    );
    write(&directory.join("core/src/lib.rs"), CORE);
    write(
        &directory.join("Cargo.toml"),
        &format!(
            "[package]\nname = \"sample_core_nif\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
             [lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\nrustler = \"{}\"\n\
             serde = {{ version = \"1\", features = [\"derive\"] }}\nserde_json = \"1\"\n\
             tokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"sync\"] }}\n\
             sample_core = {{ path = \"core\" }}\n[profile.dev]\ndebug = 0\n[workspace]\n",
            alef::core::template_versions::cargo::RUSTLER,
        ),
    );
    write(
        &directory.join("src/lib.rs"),
        &content(RustlerBackend.generate_bindings(&api, &config).unwrap(), "lib.rs"),
    );
    write(
        &directory.join("src/service.rs"),
        &(content(service(), "service.rs") + PROBE),
    );
    write(&directory.join("service.ex"), &content(service(), "service.ex"));
    let native = content(RustlerBackend.generate_public_api(&api, &config).unwrap(), "native.ex");
    write(&directory.join("native.ex"), &load_without_mix(&native));
    write(&directory.join("check.exs"), CHECK);
    if cfg!(target_os = "macos") {
        write(
            &directory.join("build.rs"),
            "fn main() { println!(\"cargo:rustc-link-arg=-Wl,-undefined,dynamic_lookup\"); }\n",
        );
    }
}

#[test]
fn generated_elixir_service_frees_the_dirty_scheduler_and_fails_requests_of_dead_handlers() {
    let directory = tempfile::tempdir().expect("isolated native fixture dir");
    write_fixture(directory.path());

    let target = std::env::var_os("ALEF_LIFECYCLE_TARGET")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| directory.path().join("target"));
    let output = Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(directory.path().join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", &target)
        .env("RUSTC_WRAPPER", "")
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("cargo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let library = if cfg!(target_os = "macos") {
        "libsample_core_nif.dylib"
    } else {
        "libsample_core_nif.so"
    };
    // `load_nif` appends `.so` on every Unix. ~keep
    std::fs::copy(
        target.join("debug").join(library),
        directory.path().join("sample_core_nif.so"),
    )
    .expect("copy freshly built fixture");

    let output = Command::new("elixir")
        .arg(directory.path().join("check.exs"))
        .env("NIF_PATH", directory.path().join("sample_core_nif"))
        .env("ELIXIR_ERL_OPTIONS", "+SDcpu 1:1")
        .output()
        .expect("Elixir is required");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).trim().ends_with("PASS"),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
