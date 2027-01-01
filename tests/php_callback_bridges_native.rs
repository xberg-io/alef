//! PHP callback bridges in a real PHP: a generated extension over `tests/fixtures/php_callbacks`,
//! driven by the scripts beside it.

use alef::backends::php::PhpBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{EntrypointDef, EntrypointKind, MethodDef, ParamDef, ReceiverKind, ServiceDef, TypeRef};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

#[path = "support/mise_task.rs"]
mod mise_task;

const CONFIG: &str = r#"
[workspace]
languages = ["php"]

[[crates]]
name = "fixture"
sources = ["lib.rs"]
error_constructor = "fixture::Error::Plugin { message: {msg}, source: {source} }"

[[crates.trait_bridges]]
trait_name = "Backend"
super_trait = "fixture::Plugin"
registry_getter = "fixture::registry::get_backend_registry"
register_fn = "register_backend"
unregister_fn = "unregister_backend"
clear_fn = "clear_backends"

[[crates.trait_bridges]]
trait_name = "Visitor"
type_alias = "VisitorHandle"
param_name = "visitor"
bind_via = "options_field"
options_type = "Options"
context_type = "Context"
result_type = "Outcome"

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "Source"
item_type = "String"
error_type = "fixture::Error"

[[crates.adapters]]
name = "peek"
pattern = "sync_function"
core_path = "peek"
owner_type = "Source"

[[crates.adapters]]
name = "describe"
pattern = "sync_function"
core_path = "fixture::Source::describe"
owner_type = "Source"
params = [{ name = "name", type = "String" }]
returns = "String"
error_type = "fixture::Error"

[[crates.adapters]]
name = "tail"
pattern = "streaming"
core_path = "fixture::Source::tail"
owner_type = "Source"
item_type = "String"
error_type = "fixture::Error"

[[crates.adapters]]
name = "fetch"
pattern = "async_method"
core_path = "fetch"
owner_type = "Source"
params = [{ name = "name", type = "String" }]
returns = "String"
error_type = "fixture::Error"

[[crates.adapters]]
name = "fetch_path"
pattern = "async_method"
core_path = "fixture::Source::fetch_path"
owner_type = "Source"
params = [{ name = "name", type = "String" }]
returns = "String"
error_type = "fixture::Error"

[[crates.adapters]]
name = "store"
pattern = "async_method"
core_path = "store"
owner_type = "Source"
params = [{ name = "name", type = "String" }]
error_type = "fixture::Error"

[[crates.adapters]]
name = "touch"
pattern = "async_method"
core_path = "touch"
owner_type = "Source"
"#;

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_run_php_callbacks_only_on_their_request_thread() {
    let fixture = tempfile::tempdir().unwrap();
    let library = build_extension(fixture.path());
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/php_callbacks");

    let probe = run_php(&library, &scripts.join("probe.php"));
    let stdout = String::from_utf8_lossy(&probe.stdout);
    assert!(probe.status.success(), "{}", describe(&probe));
    assert_eq!(
        stdout.lines().filter(|line| line.starts_with("ok ")).count(),
        26,
        "{}",
        describe(&probe)
    );

    let exit = run_php(&library, &scripts.join("exit.php"));
    assert_eq!(exit.status.code(), Some(3), "{}", describe(&exit));
    assert_eq!(
        String::from_utf8_lossy(&exit.stdout),
        "exiting\nshutdown function ran\n",
        "{}",
        describe(&exit)
    );

    for (script, message) in [
        ("fatal.php", "fatal in a callback"),
        (
            "reentrant_initialize.php",
            "cannot call the library while it is being registered or removed",
        ),
    ] {
        let output = run_php(&library, &scripts.join(script));
        let text = describe(&output);
        assert_eq!(output.status.code(), Some(255), "{script}: {text}");
        assert!(text.contains(message), "{script}: {text}");
        assert!(!text.contains("not reached"), "{script}: {text}");
    }

    assert_requests_do_not_share_registrations(&library, &scripts);
}

/// Two requests served by one process: the second starts with nothing registered by the first.
fn assert_requests_do_not_share_registrations(library: &Path, scripts: &Path) {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-S")
        .arg(format!("127.0.0.1:{port}"))
        .arg(scripts.join("server.php"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let responses: Vec<String> = ["first", "second"].iter().map(|path| get(port, path)).collect();
    server.kill().unwrap();
    server.wait().unwrap();

    for (response, call) in responses.iter().zip(["first", "second"]) {
        assert!(
            response.ends_with(&format!("before=[]\ncall=request:{call}\n")),
            "{response}"
        );
    }
}

fn get(port: u16, path: &str) -> String {
    let mut stream = (0..100)
        .find_map(|_| {
            TcpStream::connect(("127.0.0.1", port)).ok().or_else(|| {
                std::thread::sleep(Duration::from_millis(50));
                None
            })
        })
        .expect("PHP server did not start");
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    write!(
        stream,
        "GET /{path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

/// Run a script under a deadline, so that a callback that deadlocks fails the test.
fn run_php(library: &Path, script: &Path) -> Output {
    let mut child = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-d")
        .arg("display_errors=stderr")
        .arg(script)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    for _ in 0..1200 {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.kill().unwrap();
    let output = child.wait_with_output().unwrap();
    panic!("{} did not finish: {}", script.display(), describe(&output));
}

fn describe(output: &Output) -> String {
    format!(
        "status={} stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// `fixture::service::Runner`, whose configurator and entrypoint both take a locked handle.
fn service() -> ServiceDef {
    let method = |name: &str| MethodDef {
        name: name.into(),
        return_type: TypeRef::Unit,
        ..MethodDef::default()
    };
    let counter = |is_ref| ParamDef {
        name: "counter".into(),
        ty: TypeRef::Named("Counter".into()),
        is_ref,
        ..ParamDef::default()
    };
    ServiceDef {
        name: "Runner".into(),
        rust_path: "fixture::service::Runner".into(),
        constructor: method("new"),
        configurators: vec![MethodDef {
            params: vec![counter(true)],
            receiver: Some(ReceiverKind::RefMut),
            ..method("limit")
        }],
        registrations: Vec::new(),
        entrypoints: vec![EntrypointDef {
            method: "run".into(),
            kind: EntrypointKind::Run,
            is_async: false,
            params: vec![counter(false)],
            return_type: TypeRef::Unit,
            error_type: Some("Error".into()),
            doc: String::new(),
        }],
        doc: String::new(),
        cfg: None,
    }
}

/// Lay out the fixture core and its generated binding as two crates, and build the extension.
fn build_extension(directory: &Path) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/php_callbacks");
    let core = directory.join("core");
    let extension = directory.join("extension");
    std::fs::create_dir_all(core.join("src")).unwrap();
    std::fs::create_dir_all(extension.join("src")).unwrap();
    std::fs::create_dir_all(extension.join(".cargo")).unwrap();
    std::fs::copy(fixtures.join("api.rs"), core.join("src/api.rs")).unwrap();
    std::fs::copy(fixtures.join("lib.rs"), core.join("src/lib.rs")).unwrap();
    std::fs::write(core.join("Cargo.toml"), CORE_MANIFEST).unwrap();

    // Extracted as a crate root, so that the items get the paths `include!` gives them. ~keep
    let source = directory.join("lib.rs");
    std::fs::copy(fixtures.join("api.rs"), &source).unwrap();
    let mut api = alef::extract::extractor::extract(&[source.as_path()], "fixture", "1.0.0", None).unwrap();
    // The adapter supplies the body, and a stream is no type a method signature can name. ~keep
    let streams = api
        .types
        .iter_mut()
        .filter(|item| item.name == "Source")
        .flat_map(|item| &mut item.methods)
        .filter(|method| ["events", "tail"].contains(&method.name.as_str()));
    let mut seen = 0;
    for stream in streams {
        stream.return_type = TypeRef::Unit;
        stream.error_type = None;
        stream.sanitized = false;
        seen += 1;
    }
    assert_eq!(seen, 2, "both stream methods are extracted");
    let raw: NewAlefConfig = toml::from_str(CONFIG).unwrap();
    let mut config = raw.resolve().unwrap().remove(0);
    config.output_paths.insert("php".into(), extension.join("src"));
    api.services.push(service());
    let mut files = PhpBackend.generate_bindings(&api, &config).unwrap();
    files.extend(PhpBackend.generate_service_api(&api, &config).unwrap());
    let mut written = 0;
    for file in files
        .iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "rs"))
    {
        std::fs::write(
            extension.join("src").join(file.path.file_name().unwrap()),
            &file.content,
        )
        .unwrap();
        written += 1;
    }
    assert_eq!(written, 3, "lib.rs, callbacks.rs and service.rs");

    std::fs::write(
        extension.join("Cargo.toml"),
        EXTENSION_MANIFEST.replace("{ext_php_rs}", alef::core::template_versions::cargo::EXT_PHP_RS),
    )
    .unwrap();
    std::fs::write(
        extension.join(".cargo/config.toml"),
        "[target.'cfg(target_os = \"macos\")']\nrustflags=[\"-C\",\"link-arg=-Wl,-undefined,dynamic_lookup\"]\n",
    )
    .unwrap();
    // Not `--offline`: a clean CI runner has not fetched ext-php-rs. ~keep
    std::fs::write(extension.join("mise.toml"), "[tasks.build]\nrun = \"cargo build\"\n").unwrap();
    let target = std::env::var_os("ALEF_PHP_NATIVE_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| directory.join("target"));
    let output = mise_task::mise_run(&extension, "build")
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    target.join("debug").join(format!(
        "{}alef_php_callback_probe{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ))
}

const CORE_MANIFEST: &str = r#"[package]
name = "fixture"
version = "1.0.0"
edition = "2024"
[dependencies]
async-trait = "0.1"
futures-util = "0.3"
parking_lot = "0.12"
serde = { version = "1", features = ["derive"] }
thiserror = "2"
tokio = { version = "1", features = ["rt-multi-thread"] }
"#;

const EXTENSION_MANIFEST: &str = r#"[package]
name = "alef-php-callback-probe"
version = "0.0.0"
edition = "2024"
[lib]
crate-type = ["cdylib"]
[dependencies]
async-trait = "0.1"
ext-php-rs = "={ext_php_rs}"
fixture = { path = "../core" }
futures-util = "0.3"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
stacker = "0.1"
tokio = { version = "1", features = ["rt", "rt-multi-thread", "sync", "time", "macros"] }
tracing = "0.1"
[workspace]
"#;
