//! A Dart trait bridge must implement the trait with the trait's exact types.
//!
//! `bytes::Bytes` and `serde_json::Value` lower to the same IR types as `Vec<u8>` and `String`, so
//! the callback closures carry the lowered types while the `impl Trait` signature keeps the
//! declared ones. The generated bridge is extracted into a crate that depends on the real `bytes`
//! and `serde_json` and compiled with `cargo check`, then run.

use std::process::Command;

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{TraitBridgeConfig, new_config::NewAlefConfig};

const CORE: &str = r#"
pub trait Plugin: Send + Sync {
    fn run(&self, data: bytes::Bytes, meta: serde_json::Value) -> bytes::Bytes;
    fn peek(&self, data: &bytes::Bytes, meta: &serde_json::Value) -> serde_json::Value;
    fn maybe(&self, data: Option<bytes::Bytes>) -> Option<bytes::Bytes>;
    fn plain(&self, data: Vec<u8>, name: String) -> Vec<u8>;
}
"#;

fn generated_lib() -> String {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, CORE).unwrap();
    let api = alef::extract::extractor::extract(&[&source], "sample", "1.0.0", None).unwrap();
    let cfg: NewAlefConfig =
        toml::from_str("[workspace]\nlanguages=[\"dart\"]\n[[crates]]\nname=\"sample\"\nsources=[\"src/lib.rs\"]\n")
            .unwrap();
    let mut config = cfg.resolve().unwrap().remove(0);
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        trait_name: "Plugin".to_string(),
        ..Default::default()
    }]);
    DartBackend
        .generate_bindings(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .expect("generated lib.rs")
        .content
}

fn brace_block(source: &str, marker: &str) -> String {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("`{marker}` not generated"));
    let rest = &source[start..];
    let end = rest.find("\n}\n").expect("closing brace") + 2;
    rest[..end].to_string()
}

#[test]
fn bridge_impl_uses_the_traits_exact_bytes_and_value_types() {
    let lib = generated_lib();
    let callbacks = format!(
        "#[derive(Clone)]\n{}",
        brace_block(&lib, "struct PluginDartCallbacks {")
    );
    let implementation = brace_block(&lib, "impl sample::Plugin for PluginDartCallbacks {");
    let main = r#"
fn main() {
    use sample::Plugin;
    let callbacks = PluginDartCallbacks {
        run: std::sync::Arc::new(|data: Vec<u8>, meta: String| -> DartFnFuture<Vec<u8>> {
            Box::pin(async move { [data, meta.into_bytes()].concat() })
        }),
        peek: std::sync::Arc::new(|data: Vec<u8>, meta: String| -> DartFnFuture<String> {
            Box::pin(async move { format!("{{\"len\":{},\"meta\":{}}}", data.len(), meta) })
        }),
        maybe: std::sync::Arc::new(|data: Option<Vec<u8>>| -> DartFnFuture<Option<Vec<u8>>> {
            Box::pin(async move { data })
        }),
        plain: std::sync::Arc::new(|data: Vec<u8>, _name: String| -> DartFnFuture<Vec<u8>> {
            Box::pin(async move { data })
        }),
    };
    let meta = serde_json::json!({"k": 1});
    assert_eq!(
        callbacks.run(bytes::Bytes::from_static(b"ab"), meta.clone()),
        bytes::Bytes::from_static(b"ab{\"k\":1}")
    );
    let peeked = callbacks.peek(&bytes::Bytes::from_static(b"abc"), &meta);
    assert_eq!(peeked, serde_json::json!({"len": 3, "meta": {"k": 1}}));
    assert_eq!(callbacks.maybe(None), None);
    assert_eq!(
        callbacks.maybe(Some(bytes::Bytes::from_static(b"x"))),
        Some(bytes::Bytes::from_static(b"x"))
    );
    assert_eq!(callbacks.plain(vec![1], "n".to_string()), vec![1]);
    println!("core_types_ok");
}
"#;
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

{callbacks}

{implementation}
{main}
"#
    );
    syn::parse_file(&source).expect("extracted probe must parse");
    cargo_check_and_run(&source.replace("tracing::warn!", "__alef_warn!"));
}

fn cargo_check_and_run(source: &str) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/main.rs"), source).unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[dependencies]\nbytes = \"1\"\nserde_json = \"1\"\n\n[workspace]\n",
    )
    .unwrap();
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("dart-core-types-probe");
    let run = |subcommand: &str| {
        Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()))
            .args([subcommand, "--quiet"])
            .current_dir(directory.path())
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .output()
            .expect("cargo must be available for the generated-crate probe")
    };
    let check = run("check");
    assert!(
        check.status.success(),
        "generated bridge failed cargo check:\n{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let executed = run("run");
    assert!(
        executed.status.success()
            && String::from_utf8_lossy(&executed.stdout)
                .matches("core_types_ok")
                .count()
                == 1,
        "generated bridge failed at runtime:\n{}\n{}",
        String::from_utf8_lossy(&executed.stdout),
        String::from_utf8_lossy(&executed.stderr)
    );
}
