//! A trait callback passes an excluded type as its JSON carrier, also inside lists, maps and
//! options. The generated bridge is compiled against the trait and run.

use std::process::Command;

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{TraitBridgeConfig, new_config::NewAlefConfig};

const CORE: &str = r#"
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hidden { pub size: u32 }

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shown { pub size: u32 }

#[derive(Debug)]
pub struct Error(pub String);

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[async_trait::async_trait]
pub trait Plugin: Send + Sync {
    fn borrowed(&self, items: &[Hidden]) -> Vec<Hidden>;
    fn owned(&self, items: Vec<Hidden>) -> Option<Hidden>;
    fn maybe(&self, items: Option<Vec<Hidden>>) -> Option<Vec<Hidden>>;
    fn mapped(&self, items: &HashMap<String, Hidden>) -> HashMap<String, Hidden>;
    fn checked(&self, items: Vec<Hidden>) -> Result<Vec<Hidden>>;
    async fn later(&self, items: Vec<Hidden>) -> Vec<Hidden>;
    async fn later_checked(&self, items: Vec<Hidden>) -> Result<Option<Hidden>>;
    fn sparse(&self, items: &[Option<Shown>]) -> u32;
    fn hidden_sparse(&self, items: &[Option<Hidden>]) -> Vec<Option<Hidden>>;
    fn rows(&self, items: &[Vec<Shown>]) -> u32;
}
"#;

fn generated_lib() -> String {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, CORE).unwrap();
    let mut api = alef::extract::extractor::extract(&[&source], "sample", "1.0.0", None).unwrap();
    api.types.retain(|typ| typ.name != "Hidden");
    api.excluded_type_paths
        .insert("Hidden".to_string(), "sample::Hidden".to_string());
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
        .unwrap_or_else(|| panic!("`{marker}` not generated:\n{source}"));
    let rest = &source[start..];
    let end = rest.find("\n}\n").expect("closing brace") + 2;
    rest[..end].to_string()
}

const MAIN: &str = r#"
type Items = Vec<HiddenBridge>;

fn ready<T: Send + 'static>(value: T) -> DartFnFuture<T> {
    Box::pin(async move { value })
}

fn main() {
    use sample::{Hidden, Plugin};
    let callbacks = PluginDartCallbacks {
        borrowed: std::sync::Arc::new(|items: Items| ready(items)),
        owned: std::sync::Arc::new(|items: Items| ready(items.into_iter().next())),
        maybe: std::sync::Arc::new(|items: Option<Items>| ready(items)),
        mapped: std::sync::Arc::new(|items: std::collections::HashMap<String, HiddenBridge>| ready(items)),
        checked: std::sync::Arc::new(|items: Items| {
            let broken = HiddenBridge { json: "nonsense".to_string() };
            ready(if items.is_empty() { vec![broken] } else { items })
        }),
        later: std::sync::Arc::new(|items: Items| ready(items)),
        later_checked: std::sync::Arc::new(|items: Items| ready(items.into_iter().next())),
        sparse: std::sync::Arc::new(|items: Vec<Option<Shown>>| ready(items.into_iter().flatten().map(|x| x.size).sum())),
        hidden_sparse: std::sync::Arc::new(|items: Vec<Option<HiddenBridge>>| ready(items)),
        rows: std::sync::Arc::new(|items: Vec<Vec<Shown>>| ready(items.into_iter().flatten().map(|x| x.size).sum())),
    };
    let one = vec![Hidden { size: 7 }];
    let map = std::collections::HashMap::from([("a".to_string(), Hidden { size: 1 })]);
    assert_eq!(callbacks.borrowed(&one), one);
    assert_eq!(callbacks.owned(one.clone()), Some(Hidden { size: 7 }));
    assert_eq!(callbacks.owned(Vec::new()), None);
    assert_eq!(callbacks.maybe(None), None);
    assert_eq!(callbacks.maybe(Some(one.clone())), Some(one.clone()));
    assert_eq!(callbacks.mapped(&map), map);
    assert_eq!(callbacks.checked(one.clone()).unwrap(), one);
    assert!(callbacks.checked(Vec::new()).is_err());
    assert_eq!(alef_dart_block_on(callbacks.later(one.clone())), one);
    assert_eq!(alef_dart_block_on(callbacks.later_checked(one.clone())).unwrap(), Some(Hidden { size: 7 }));
    let shown = sample::Shown { size: 3 };
    assert_eq!(callbacks.sparse(&[Some(shown.clone()), None]), 3);
    assert_eq!(callbacks.rows(&[vec![shown.clone()], vec![shown]]), 6);
    let sparse = [Some(Hidden { size: 2 }), None];
    assert_eq!(callbacks.hidden_sparse(&sparse), sparse);
    println!("excluded_ok");
}
"#;

#[test]
fn should_pass_excluded_types_inside_containers_through_their_carriers() {
    let lib = generated_lib();
    let carrier = brace_block(&lib, "pub struct HiddenBridge {");
    let callbacks = brace_block(&lib, "struct PluginDartCallbacks {");
    let mirror = brace_block(&lib, "pub struct Shown {");
    let conversion = brace_block(&lib, "impl From<sample::Shown> for Shown {");
    let implementation = brace_block(&lib, "impl sample::Plugin for PluginDartCallbacks {");
    let source = format!(
        r#"
#![allow(unused_variables, dead_code)]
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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
{carrier}

#[derive(Clone)]
{mirror}

{conversion}

#[derive(Clone)]
{callbacks}

#[async_trait::async_trait]
{implementation}
{MAIN}
"#
    );
    cargo_run(&source.replace("tracing::warn!", "__alef_warn!"));
}

fn cargo_run(source: &str) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/main.rs"), source).unwrap();
    std::fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[dependencies]\n\
         async-trait = \"0.1\"\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n\n\
         [workspace]\n",
    )
    .unwrap();
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("dart-excluded-probe");
    let output = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()))
        .args(["run", "--quiet"])
        .current_dir(directory.path())
        .env("CARGO_TARGET_DIR", &target)
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output()
        .expect("cargo must be available for the generated-crate probe");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("excluded_ok"),
        "generated bridge failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
