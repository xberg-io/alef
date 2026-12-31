//! Builds the generated Magnus service binding and drives the generated `service.rb` and RBS.

#![cfg(unix)]

#[path = "support/managed_tool.rs"]
mod managed_tool;
#[path = "support/mise_task.rs"]
mod mise_task;

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{
    ApiSurface, EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, ParamDef, ReceiverKind, RegistrationDef,
    RegistrationVariant, RegistrationVariantOverride, ServiceDef, TypeDef, TypeRef, WrapperConstructorArg,
    WrapperConstructorCall,
};
use std::path::Path;
use std::process::Command;

/// The owner dispatches every registered handler at once, as a server does per connection.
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

pub enum Method { Get }

pub struct RoutePath(String);
impl RoutePath {
    pub fn new(_method: Method, path: String) -> Self { Self(path) }
}
impl From<String> for RoutePath {
    fn from(path: String) -> Self { Self(path) }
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
    pub fn register(&mut self, path: impl Into<RoutePath>, handler: Arc<dyn Handler>) {
        self.handlers.push((path.into().0, handler));
    }
    /// Uses `block_in_place`, which needs a multi-thread runtime.
    pub async fn run(self) -> Result<(), CoreError> {
        tokio::task::block_in_place(|| ());
        self.serve().await
    }
    /// A synchronous entrypoint that drives a runtime of its own.
    pub fn run_blocking(self) -> Result<(), CoreError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| CoreError(e.to_string()))?;
        runtime.block_on(self.serve())
    }
    async fn serve(mut self) -> Result<(), CoreError> {
        // A deep future needs far more than the default stack of a thread. ~keep
        burn(128);
        tokio::spawn(async { burn(128) }).await.map_err(|e| CoreError(e.to_string()))?;
        if let Some(index) = self.handlers.iter().position(|(path, _)| path == "/nested") {
            listen(self.handlers.remove(index).1)?;
        }
        let forever = self.handlers.iter().any(|(path, _)| path == "/forever");
        let requests: Vec<_> = self
            .handlers
            .into_iter()
            .map(|(path, handler)| {
                let request = serde_json::json!({ "path": path });
                let task = tokio::spawn({
                    let path = path.clone();
                    async move {
                        if path.starts_with("/late") {
                            // Give up on a request that is still waiting for a handler thread.
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            let call = handler.call(request.clone());
                            return match tokio::time::timeout(std::time::Duration::from_millis(300), call).await {
                                Ok(response) => response.map_err(|e| e.to_string()),
                                Err(_) => Ok(request),
                            };
                        }
                        let response = handler.call(request.clone()).await;
                        if path.starts_with("/tolerate") || path == "/forever" {
                            return Ok(response.unwrap_or(request));
                        }
                        response.map_err(|e| e.to_string())
                    }
                });
                (path, task)
            })
            .collect();
        for (path, request) in requests {
            let response = request.await.map_err(|e| CoreError(e.to_string()))?.map_err(CoreError)?;
            if response != serde_json::json!({ "path": path }) {
                return Err(CoreError(format!("{path}: unexpected response {response}")));
            }
        }
        if forever {
            std::future::pending::<()>().await;
        }
        Ok(())
    }
}

#[inline(never)]
fn burn(depth: u32) -> u8 {
    let mut frame = [0u8; 64 * 1024];
    std::hint::black_box(&mut frame);
    if depth == 0 { frame[0] } else { burn(depth - 1).wrapping_add(frame[1]) }
}

/// Stands in for a handler that requests its own server: each connection dispatches `handler`
/// and receives `ok` or the error.
fn listen(handler: Arc<dyn Handler>) -> Result<(), CoreError> {
    use std::io::Write;
    let fail = |e: std::io::Error| CoreError(e.to_string());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(fail)?;
    let port = listener.local_addr().map_err(fail)?.port();
    let port_file = std::env::var("ALEF_NESTED_PORT_FILE").map_err(|e| CoreError(e.to_string()))?;
    std::fs::write(port_file, port.to_string()).map_err(fail)?;
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        for mut socket in listener.incoming().flatten() {
            let (handler, runtime) = (handler.clone(), runtime.clone());
            std::thread::spawn(move || {
                let response = runtime.block_on(handler.call(serde_json::json!({ "path": "/nested" })));
                let reply = response.map_or_else(|e| e.to_string(), |_| "ok".to_string());
                let _ = socket.write_all(reply.as_bytes());
            });
        }
    });
    Ok(())
}
"#;

const CHECK: &str = r##"
require "json"
require "rbs"
require "socket"
require "sample_core/service"

def check(label, condition)
  abort("FAIL #{label}") unless condition
end

seen = []
echo = ->(request) { seen << request["path"]; request }

# Every registration form registers a route that the server dispatches.
app = SampleCore::App.new
app.register("/base", &echo)
app.register_register("/direct", echo)
app.get("/verb", &echo)
app.health(&echo)
app.run
check("routes #{seen.sort}", seen.sort == ["/base", "/direct", "/health", "/verb"])

# A blocked handler does not stop other requests.
released = Queue.new
app = SampleCore::App.new
app.get("/slow") do |request|
  raise "blocked every other request" unless released.pop(timeout: 10)

  request
end
app.get("/fast") do |request|
  released << true
  request
end
app.run

# A raising handler fails the server's request with its message.
app = SampleCore::App.new
app.get("/boom") { raise "handler exploded" }
begin
  app.run
  abort("FAIL expected an error")
rescue RuntimeError => e
  check("message #{e.message}", e.message.include?("handler exploded"))
end

# The thread running the server can be interrupted.
app = SampleCore::App.new
app.get("/forever", &echo)
server = Thread.new { app.run }
sleep 0.5
server.kill
check("run ignored the interrupt", server.join(10))

# Handler threads are bounded, and every request is still served.
lock = Mutex.new
running = peak = served = 0
app = SampleCore::App.new
127.times do |i|
  app.get("/busy#{i}") do |request|
    lock.synchronize { peak = [peak, running += 1].max }
    sleep 0.2
    lock.synchronize do
      running -= 1
      served += 1
    end
    request
  end
end
app.run
check("served #{served}", served == 127)
check("#{peak} handler threads at once", peak <= 64)

# A request that was given up while it waited does not run its handler.
late = false
app = SampleCore::App.new
64.times { |i| app.get("/busy#{i}") { |request| sleep(1) && request } }
app.get("/late") do |request|
  late = true
  request
end
app.run
sleep 0.5
check("ran the handler of a cancelled request", !late)

# Handlers that all wait on a request to their own server do not deadlock it.
port_file = File.join(__dir__, "port")
ENV["ALEF_NESTED_PORT_FILE"] = port_file
arrived = Queue.new
gate = Queue.new
replies = Queue.new
app = SampleCore::App.new
app.get("/nested", &echo)
64.times do |i|
  app.get("/outer#{i}") do |request|
    arrived << true
    gate.pop
    socket = TCPSocket.new("127.0.0.1", File.read(port_file).to_i)
    raise "nested request deadlocked" unless IO.select([socket], nil, nil, 20)

    replies << socket.read
    socket.close
    request
  end
end
server = Thread.new { app.run }
64.times { check("outer handlers did not start", arrived.pop(timeout: 20)) }
gate.close
check("nested requests hung", server.join(30))
replies = Array.new(replies.size) { replies.pop }
refused = replies.reject { |reply| reply == "ok" }
check("no nested request was refused", !refused.empty?)
check("unexpected replies #{refused.uniq}", refused.all? { |reply| reply.include?("too many requests") })

# A handler thread that cannot start fails its request.
def without_threads
  Thread.new do
    group = ThreadGroup.new
    group.add(Thread.current)
    group.freeze
    yield
  end
end
app = SampleCore::App.new
app.get("/nothread", &echo)
server = without_threads do
  app.run
  "no error"
rescue RuntimeError => e
  e.message
end
check("thread failure hung", server.join(10))
check("message #{server.value}", server.value.include?("could not start a handler thread"))

# The server keeps running after it, also once Ruby collects what the thread would have run.
app = SampleCore::App.new
16.times { |i| app.get("/tolerate#{i}", &echo) }
app.get("/forever", &echo)
server = without_threads { app.run }
sleep 0.5
3.times { GC.start }
sleep 0.5
check("a failed thread start broke the server", server.alive?)
server.kill
check("server ignored the interrupt", server.join(10))

# A synchronous entrypoint may build its own runtime.
seen.clear
app = SampleCore::App.new
app.get("/sync", &echo)
app.run_blocking
check("sync entrypoint", seen == ["/sync"])

# Interrupting it must not freeze the VM, though the Rust call cannot be stopped.
app = SampleCore::App.new
app.get("/forever", &echo)
server = Thread.new { app.run_blocking }
sleep 0.5
server.kill
check("sync run ignored the interrupt", server.join(10))

# Every method the RBS declares exists.
_, _, declarations = RBS::Parser.parse_signature(File.read(File.join(__dir__, "types.rbs")))
classes = declarations.flat_map(&:members).grep(RBS::AST::Declarations::Class)
declared = classes.find { |c| c.name.name == :App }
check("no App class in the RBS", declared)
names = declared.members.grep(RBS::AST::Members::MethodDefinition).map(&:name)
missing = names.reject { |n| SampleCore::App.method_defined?(n) || SampleCore::App.private_method_defined?(n) }
check("RBS declares missing methods #{missing}", missing.empty?)
check("RBS omits verbs #{names}", %i[initialize register register_register get health run run_blocking].all? { |n| names.include?(n) })

puts "PASS"
"##;

fn string_param(name: &str) -> ParamDef {
    ParamDef {
        name: name.into(),
        ty: TypeRef::String,
        ..Default::default()
    }
}

fn variants() -> Vec<RegistrationVariant> {
    let method = "sample_core::Method::Get".to_string();
    vec![
        RegistrationVariant {
            name: "get".into(),
            overrides: vec![RegistrationVariantOverride {
                param_name: "method".into(),
                value_expr: method.clone(),
            }],
            wrapper_call: Some(WrapperConstructorCall {
                metadata_param: "path".into(),
                wrapper_type_path: "sample_core::RoutePath".into(),
                wrapper_type_name: "RoutePath".into(),
                constructor_method: "new".into(),
                args: vec![
                    WrapperConstructorArg::Fixed {
                        param_name: "method".into(),
                        value_expr: method,
                    },
                    WrapperConstructorArg::Free {
                        param: string_param("path"),
                    },
                ],
                options: vec![],
            }),
            signature_params: vec![string_param("path")],
            ..Default::default()
        },
        RegistrationVariant {
            name: "health".into(),
            overrides: vec![RegistrationVariantOverride {
                param_name: "path".into(),
                value_expr: "\"/health\".to_string()".into(),
            }],
            signature_params: vec![],
            ..Default::default()
        },
    ]
}

fn api() -> ApiSurface {
    ApiSurface {
        crate_name: "sample_core".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "App".into(),
            rust_path: "sample_core::App".into(),
            is_opaque: true,
            binding_excluded: true,
            methods: vec![MethodDef {
                name: "on_request".into(),
                receiver: Some(ReceiverKind::RefMut),
                ..Default::default()
            }],
            ..Default::default()
        }],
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
                metadata_params: vec![string_param("path")],
                receiver: Some(ReceiverKind::RefMut),
                variants: variants(),
                ..Default::default()
            }],
            entrypoints: [("run", true), ("run_blocking", false)]
                .map(|(method, is_async)| EntrypointDef {
                    method: method.into(),
                    kind: EntrypointKind::Run,
                    is_async,
                    params: vec![],
                    return_type: TypeRef::Unit,
                    error_type: Some("CoreError".into()),
                    doc: String::new(),
                })
                .to_vec(),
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

fn write_fixture(directory: &Path) {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ruby\"]\n[[crates]]\nname = \"sample_core\"\nsources = [\"src/lib.rs\"]\n[crates.ruby.stubs]\noutput = \"sig\"\n",
    )
    .unwrap();
    let config = config.resolve().unwrap().remove(0);
    let api = api();
    let content = |files: Vec<alef::core::backend::GeneratedFile>, suffix: &str| {
        files
            .into_iter()
            .find(|f| f.path.to_string_lossy().ends_with(suffix))
            .unwrap_or_else(|| panic!("no generated {suffix}"))
            .content
    };
    let service = || MagnusBackend.generate_service_api(&api, &config).unwrap();

    write(
        &directory.join("core/Cargo.toml"),
        "[package]\nname = \"sample_core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\n\
         serde_json = \"1\"\ntokio = { version = \"1\", features = [\"rt\", \"rt-multi-thread\", \"time\"] }\n",
    );
    write(&directory.join("core/src/lib.rs"), CORE);
    write(
        &directory.join("Cargo.toml"),
        &format!(
            "[package]\nname = \"sample_core_rb\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
             [lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\nmagnus = \"{}\"\n\
             rb-sys = {{ version = \"{}\", default-features = false }}\n\
             serde_json = \"1\"\n\
             tokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"sync\"] }}\n\
             sample_core = {{ path = \"core\" }}\n[profile.dev]\ndebug = 0\n[workspace]\n",
            alef::core::template_versions::cargo::MAGNUS,
            alef::core::template_versions::cargo::RB_SYS,
        ),
    );
    write(
        &directory.join("src/lib.rs"),
        &content(MagnusBackend.generate_bindings(&api, &config).unwrap(), "lib.rs"),
    );
    write(&directory.join("src/service.rs"), &content(service(), "service.rs"));
    write(
        &directory.join("sample_core/service.rb"),
        &content(service(), "service.rb"),
    );
    write(
        &directory.join("types.rbs"),
        &content(MagnusBackend.generate_type_stubs(&api, &config).unwrap(), ".rbs"),
    );
    write(
        &directory.join("sample_core.rb"),
        "require_relative \"sample_core_rb\"\n",
    );
    write(&directory.join("check.rb"), CHECK);
    write(
        &directory.join("mise.toml"),
        "[tasks.build]\nrun = 'cargo build --quiet'\n",
    );
    if cfg!(target_os = "macos") {
        write(
            &directory.join("build.rs"),
            "fn main() { println!(\"cargo:rustc-link-arg=-Wl,-undefined,dynamic_lookup\"); }\n",
        );
    }
}

#[test]
fn generated_ruby_service_registers_routes_and_serves_requests_concurrently() {
    let ruby = managed_tool::executable("ruby");
    let directory = tempfile::tempdir().expect("isolated native fixture dir");
    write_fixture(directory.path());

    let target = std::env::var_os("ALEF_LIFECYCLE_TARGET")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| directory.path().join("target"));
    let mut build = mise_task::mise_run_without_lock(directory.path(), "build");
    build
        .env("RUBY", &ruby)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .env_remove("CARGO_BUILD_TARGET");
    let output = build.output().expect("build isolated Magnus fixture");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let extension = Command::new(&ruby)
        .args(["-rrbconfig", "-e", "print RbConfig::CONFIG.fetch('DLEXT')"])
        .output()
        .expect("selected Ruby is required");
    let extension = String::from_utf8(extension.stdout).unwrap();
    let library = if cfg!(target_os = "macos") {
        "libsample_core_rb.dylib"
    } else {
        "libsample_core_rb.so"
    };
    std::fs::copy(
        target.join("debug").join(library),
        directory.path().join(format!("sample_core_rb.{extension}")),
    )
    .expect("copy freshly built fixture");

    // Gems of another installed Ruby must not shadow the ones of the selected one. ~keep
    // A frozen VM cannot time itself out. ~keep
    // Files, not pipes: nothing drains a pipe while Ruby runs, and the backtraces of the expected
    // thread panics fill one, which blocks Ruby. ~keep
    let stdout = directory.path().join("check.stdout");
    let stderr = directory.path().join("check.stderr");
    let capture = |path: &Path| std::fs::File::create(path).expect("capture file");
    let mut child = Command::new(&ruby)
        .env_remove("GEM_HOME")
        .env_remove("GEM_PATH")
        .env_remove("RUBYLIB")
        .env_remove("RUBYOPT")
        .arg("-I")
        .arg(directory.path())
        .arg(directory.path().join("check.rb"))
        .stdout(capture(&stdout))
        .stderr(capture(&stderr))
        .spawn()
        .expect("execute Ruby runtime check");
    let started = std::time::Instant::now();
    while child.try_wait().expect("poll Ruby").is_none() {
        if started.elapsed() > std::time::Duration::from_secs(90) {
            child.kill().expect("kill the hung Ruby check");
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let status = child.wait().expect("Ruby exit status");
    let read = |path: &Path| String::from_utf8_lossy(&std::fs::read(path).expect("captured output")).into_owned();
    let (stdout, stderr) = (read(&stdout), read(&stderr));
    assert!(
        status.success() && stdout.trim() == "PASS",
        "{status}\n{stdout}\n{stderr}"
    );
}
