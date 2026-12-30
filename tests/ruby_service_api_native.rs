//! Builds the generated Magnus service binding and drives the generated `service.rb` and RBS.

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
    pub async fn run(self) -> Result<(), CoreError> {
        let forever = self.handlers.iter().any(|(path, _)| path == "/forever");
        let requests: Vec<_> = self
            .handlers
            .into_iter()
            .map(|(path, handler)| {
                let request = serde_json::json!({ "path": path });
                (path, tokio::spawn(async move { handler.call(request).await.map_err(|e| e.to_string()) }))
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
"#;

const CHECK: &str = r#"
require "json"
require "rbs"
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

# Every method the RBS declares exists.
_, _, declarations = RBS::Parser.parse_signature(File.read(File.join(__dir__, "types.rbs")))
classes = declarations.flat_map(&:members).grep(RBS::AST::Declarations::Class)
declared = classes.find { |c| c.name.name == :App }
check("no App class in the RBS", declared)
names = declared.members.grep(RBS::AST::Members::MethodDefinition).map(&:name)
missing = names.reject { |n| SampleCore::App.method_defined?(n) || SampleCore::App.private_method_defined?(n) }
check("RBS declares missing methods #{missing}", missing.empty?)
check("RBS omits verbs #{names}", %i[initialize register register_register get health run].all? { |n| names.include?(n) })

puts "PASS"
"#;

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
         serde_json = \"1\"\ntokio = { version = \"1\", features = [\"rt\"] }\n",
    );
    write(&directory.join("core/src/lib.rs"), CORE);
    write(
        &directory.join("Cargo.toml"),
        &format!(
            "[package]\nname = \"sample_core_rb\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
             [lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\nmagnus = \"{}\"\n\
             rb-sys = {{ version = \"{}\", default-features = false }}\n\
             serde = {{ version = \"1\", features = [\"derive\"] }}\nserde_json = \"1\"\n\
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
#[cfg(unix)]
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
    let output = Command::new(&ruby)
        .env_remove("GEM_HOME")
        .env_remove("GEM_PATH")
        .env_remove("RUBYLIB")
        .env_remove("RUBYOPT")
        .arg("-I")
        .arg(directory.path())
        .arg(directory.path().join("check.rb"))
        .output()
        .expect("execute Ruby runtime check");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "PASS",
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
