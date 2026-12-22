//! A Dart free function taking `Box<dyn Trait>` receives the trait bridge's opaque handle and boxes
//! the handle's callbacks, rather than transmuting an opaque wrapper into an unsized trait object.
//! The generated pieces are extracted into a crate and compiled with `cargo check`, then run.

use std::process::Command;

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, TraitBridgeConfig, new_config::NewAlefConfig};

const CORE: &str = r#"
pub trait Plugin: Send + Sync {
    fn name(&self) -> String;
}
pub fn register(plugin: Box<dyn Plugin>) -> String { plugin.name() }
pub fn register_optional(plugin: Option<Box<dyn Plugin>>) -> String {
    plugin.map(|p| p.name()).unwrap_or_default()
}
"#;

fn config(bridged: bool) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig =
        toml::from_str("[workspace]\nlanguages=[\"dart\"]\n[[crates]]\nname=\"sample\"\nsources=[\"src/lib.rs\"]\n")
            .unwrap();
    let mut config = cfg.resolve().unwrap().remove(0);
    if bridged {
        config.replace_trait_bridges(vec![TraitBridgeConfig {
            trait_name: "Plugin".to_string(),
            ..Default::default()
        }]);
    }
    config
}

fn api_from(core: &str) -> alef::core::ir::ApiSurface {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, core).unwrap();
    alef::extract::extractor::extract(&[&source], "sample", "1.0.0", None).unwrap()
}

fn api() -> alef::core::ir::ApiSurface {
    api_from(CORE)
}

fn block(source: &str, marker: &str) -> String {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("`{marker}` not generated"));
    let rest = &source[start..];
    rest[..rest.find("\n}\n").expect("closing brace") + 2].to_string()
}

#[test]
fn boxed_trait_parameters_take_the_bridge_handle_and_compile() {
    let files = DartBackend.generate_bindings(&api(), &config(true)).unwrap();
    let facade = &files
        .iter()
        .find(|file| file.path.ends_with("lib/src/sample.dart"))
        .expect("generated Dart facade")
        .content;
    assert!(facade.contains("register(PluginDartImpl plugin)"), "{facade}");
    assert!(
        facade.contains("registerOptional({PluginDartImpl? plugin})"),
        "{facade}"
    );
    let lib = files
        .into_iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .expect("generated lib.rs")
        .content;
    assert!(
        !lib.contains("transmute::<Plugin"),
        "trait object was transmuted:\n{lib}"
    );

    let pieces = [
        format!("#[derive(Clone)]\n{}", block(&lib, "struct PluginDartCallbacks {")),
        block(&lib, "impl sample::Plugin for PluginDartCallbacks {"),
        "pub use sample::Plugin;".to_string(),
        block(&lib, "pub struct PluginDartImpl {"),
        block(&lib, "pub fn create_plugin_dart_impl("),
        block(&lib, "pub fn register("),
        block(&lib, "pub fn register_optional("),
    ]
    .join("\n\n");
    let source = format!(
        r#"
// The stubbed `tracing::warn!` below drops the fields that consume these bindings in a real crate.
#![allow(unused_variables)]
macro_rules! __alef_warn {{ ($($tt:tt)*) => {{ let _ = stringify!($($tt)*); }}; }}

fn alef_dart_block_on<F: std::future::Future>(future: F) -> F::Output {{
    use std::{{pin::pin, task::{{Context, Poll, Waker}}}};
    let mut cx = Context::from_waker(Waker::noop());
    let mut future = pin!(future);
    loop {{
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {{
            return value;
        }}
    }}
}}

pub type DartFnFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'static>>;

mod sample {{
{CORE}
}}

{pieces}

fn main() {{
    let handle = || create_plugin_dart_impl(|| -> DartFnFuture<String> {{ Box::pin(async {{ "dart-plugin".to_string() }}) }});
    assert_eq!(register(handle()), "dart-plugin");
    assert_eq!(register_optional(Some(handle())), "dart-plugin");
    assert_eq!(register_optional(None), "");
    println!("boxed_trait_ok");
}}
"#
    )
    .replace("tracing::warn!", "__alef_warn!");
    syn::parse_file(&source).expect("extracted probe must parse");

    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/main.rs"), &source).unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("dart-boxed-trait-probe");
    let cargo = |subcommand: &str| {
        Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()))
            .args([subcommand, "--quiet"])
            .current_dir(directory.path())
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .output()
            .expect("cargo must be available for the generated-crate probe")
    };
    let check = cargo("check");
    assert!(
        check.status.success(),
        "generated bridge failed cargo check:\n{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let run = cargo("run");
    assert!(
        run.status.success() && String::from_utf8_lossy(&run.stdout).matches("boxed_trait_ok").count() == 1,
        "generated bridge failed at runtime:\n{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn boxed_trait_parameter_without_a_bridge_is_rejected_by_name() {
    let error = DartBackend.generate_bindings(&api(), &config(false)).unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("`register`") && message.contains("Box<dyn Plugin>") && message.contains("trait bridge"),
        "{message}"
    );
}

#[test]
fn bridge_handle_without_a_boxed_trait_consumer_compiles_under_deny_warnings() {
    let core = "pub trait Plugin: Send + Sync {\n    fn name(&self) -> String;\n}\n";
    let files = DartBackend.generate_bindings(&api_from(core), &config(true)).unwrap();
    let lib = files
        .into_iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .expect("generated lib.rs")
        .content;
    let pieces = [
        format!("#[derive(Clone)]\n{}", block(&lib, "struct PluginDartCallbacks {")),
        block(&lib, "impl sample::Plugin for PluginDartCallbacks {"),
        "pub use sample::Plugin;".to_string(),
        block(&lib, "pub struct PluginDartImpl {"),
        block(&lib, "pub fn create_plugin_dart_impl("),
    ]
    .join("\n\n");
    let source = format!(
        r#"
#![allow(unused_variables)]
macro_rules! __alef_warn {{ ($($tt:tt)*) => {{ let _ = stringify!($($tt)*); }}; }}

pub fn alef_dart_block_on<F: std::future::Future>(_future: F) -> F::Output {{ unimplemented!() }}

pub type DartFnFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'static>>;

pub mod sample {{
{core}
}}

{pieces}
"#
    )
    .replace("tracing::warn!", "__alef_warn!");
    syn::parse_file(&source).expect("extracted probe must parse");

    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/lib.rs"), &source).unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("dart-deny-warnings-probe");
    let check = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()))
        .args(["check", "--quiet"])
        .current_dir(directory.path())
        .env("CARGO_TARGET_DIR", &target)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("RUSTFLAGS", "-D warnings")
        .output()
        .expect("cargo must be available for the generated-crate probe");
    assert!(
        check.status.success(),
        "generated bridge failed cargo check with -D warnings:\n{}",
        String::from_utf8_lossy(&check.stderr)
    );
}
