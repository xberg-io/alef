//! Compile and run the Rust the Dart backend generates for `usize` in trait callbacks, opaque
//! method parameters and map keys.
//!
//! The mirror types, their conversions, the opaque wrapper and the trait bridge are cut out of the
//! generated `lib.rs` and built with `rustc` against the same core source the generator read.

use std::process::Command;

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use quote::ToTokens;

const CORE: &str = r#"
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug)]
pub struct Error(String);
impl From<String> for Error {
    fn from(message: String) -> Error { Error(message) }
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Table {
    pub by_size: HashMap<usize, String>,
    pub narrow: HashMap<u32, usize>,
    pub groups: HashMap<usize, Vec<usize>>,
    pub optional: Option<HashMap<usize, usize>>,
}

#[derive(Clone)]
pub enum Index {
    Sizes { by_size: HashMap<usize, usize> },
}

pub fn echo_table(table: Table) -> Table { table }
pub fn echo_index(index: Index) -> Index { index }

#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub id: usize }
pub fn echo_item(item: Item) -> Item { item }

pub struct Store {}
impl Store {
    pub fn new() -> Store { Store {} }
    pub fn forever(&self) -> Duration { Duration::MAX }
    pub fn from_sizes(_sizes: Vec<usize>) -> Store { Store {} }
    pub fn total(&self, values: Vec<usize>) -> usize { values.iter().sum() }
    pub fn borrowed(&self, values: &[usize]) -> usize { values.iter().sum() }
    pub fn maybe(&self, values: Option<Vec<usize>>) -> usize { values.map_or(0, |v| v.iter().sum()) }
}

pub trait Sizer: 'static {
    fn owned(&self, values: Vec<usize>, limit: Option<usize>) -> usize;
    fn lent(&self, values: &[usize], keyed: HashMap<usize, usize>, narrow: Option<u32>) -> Option<usize>;
    fn shared(&self, keyed: &HashMap<usize, usize>) -> HashMap<usize, usize>;
    fn nested(&self, rows: Vec<Option<usize>>) -> Option<Vec<usize>>;
    fn pause(&self) -> Duration;
    fn found(&self) -> Option<Item>;
    fn items(&self) -> Vec<Item>;
    fn grid(&self) -> Result<Vec<Vec<Item>>>;
    fn by_name(&self) -> HashMap<String, Item>;
    fn by_id(&self) -> HashMap<usize, Vec<Item>>;
    fn count(&self, owned: Vec<Item>, lent: &[Item], rows: Vec<Vec<Item>>, maybe: Option<Item>) -> usize;
    fn wait(&self) -> Result<Duration>;
    fn pauses(&self) -> Vec<Vec<Duration>>;
    fn gaps(&self) -> Vec<Vec<Option<usize>>>;
    fn cube(&self) -> Vec<Vec<Vec<usize>>>;
    fn pages(&self) -> Vec<Vec<HashMap<usize, usize>>>;
}
"#;

const HARNESS: &str = r#"
fn main() {
    use size_sample::Sizer;
    let big = usize::MAX;
    let wide = usize::MAX as u64;

    let table = size_sample::Table {
        by_size: [(big, "max".to_string())].into(),
        narrow: [(7u32, big)].into(),
        groups: [(big, vec![big])].into(),
        optional: Some([(big, 1)].into()),
    };
    let mirror = Table::from(table);
    assert_eq!(mirror.by_size[&wide], "max");
    assert_eq!(mirror.narrow[&7i64], wide);
    assert_eq!(mirror.groups[&wide], vec![wide]);
    assert_eq!(mirror.optional.as_ref().unwrap()[&wide], 1u64);
    let back = size_sample::Table::from(mirror);
    assert_eq!(back.by_size[&big], "max");
    assert_eq!(back.narrow[&7u32], big);
    assert_eq!(back.groups[&big], vec![big]);
    assert_eq!(back.optional.unwrap()[&big], 1);

    let index = Index::from(size_sample::Index::Sizes { by_size: [(big, big)].into() });
    let Index::Sizes { by_size } = &index;
    assert_eq!(by_size[&wide], wide);
    let size_sample::Index::Sizes { by_size } = size_sample::Index::from(index);
    assert_eq!(by_size[&big], big);

    let _ = Store::from_sizes(vec![wide]);
    let store = Store::new();
    assert_eq!(store.total(vec![wide]), wide);
    assert_eq!(store.borrowed(vec![wide]), wide);
    assert_eq!(store.maybe(Some(vec![wide])), wide);
    assert_eq!(store.maybe(None), 0);

    assert_eq!(store.forever(), i64::MAX);

    let item = move || Item { id: wide };
    let bridge = SizerDartCallbacks {
        found: std::sync::Arc::new(move || -> DartFnFuture<Option<Item>> { Box::pin(async move { Some(item()) }) }),
        items: std::sync::Arc::new(move || -> DartFnFuture<Vec<Item>> { Box::pin(async move { vec![item()] }) }),
        grid: std::sync::Arc::new(move || -> DartFnFuture<Vec<Vec<Item>>> {
            Box::pin(async move { vec![vec![item()]] })
        }),
        by_name: std::sync::Arc::new(move || -> DartFnFuture<std::collections::HashMap<String, Item>> {
            Box::pin(async move { [("a".to_string(), item())].into() })
        }),
        by_id: std::sync::Arc::new(move || -> DartFnFuture<std::collections::HashMap<u64, Vec<Item>>> {
            Box::pin(async move { [(wide, vec![item()])].into() })
        }),
        count: std::sync::Arc::new(
            |owned: Vec<Item>, lent: Vec<Item>, rows: Vec<Vec<Item>>, maybe: Option<Item>| -> DartFnFuture<u64> {
                let count = owned.len() + lent.len() + rows.iter().map(Vec::len).sum::<usize>() + usize::from(maybe.is_some());
                Box::pin(async move { count as u64 })
            },
        ),
        pause: std::sync::Arc::new(|| -> DartFnFuture<i64> { Box::pin(async { 5 }) }),
        wait: std::sync::Arc::new(|| -> DartFnFuture<i64> { Box::pin(async { -1 }) }),
        pauses: std::sync::Arc::new(|| -> DartFnFuture<Vec<Vec<i64>>> { Box::pin(async { vec![vec![5]] }) }),
        gaps: std::sync::Arc::new(move || -> DartFnFuture<Vec<Vec<Option<u64>>>> {
            Box::pin(async move { vec![vec![Some(wide), None]] })
        }),
        cube: std::sync::Arc::new(move || -> DartFnFuture<Vec<Vec<Vec<u64>>>> {
            Box::pin(async move { vec![vec![vec![wide]]] })
        }),
        pages: std::sync::Arc::new(move || -> DartFnFuture<Vec<Vec<std::collections::HashMap<u64, u64>>>> {
            Box::pin(async move { vec![vec![[(wide, wide)].into()]] })
        }),
        owned: std::sync::Arc::new(|values: Vec<u64>, limit: Option<u64>| -> DartFnFuture<u64> {
            Box::pin(async move { limit.unwrap_or(values[0]) })
        }),
        lent: std::sync::Arc::new(
            |values: Vec<u64>, keyed: std::collections::HashMap<u64, u64>, narrow: Option<i64>|
             -> DartFnFuture<Option<u64>> {
                Box::pin(async move { Some(keyed[&values[0]] - narrow.unwrap_or(0) as u64) })
            },
        ),
        shared: std::sync::Arc::new(
            |keyed: std::collections::HashMap<u64, u64>| -> DartFnFuture<std::collections::HashMap<u64, u64>> {
                Box::pin(async move { keyed })
            },
        ),
        nested: std::sync::Arc::new(|rows: Vec<Option<u64>>| -> DartFnFuture<Option<Vec<u64>>> {
            Box::pin(async move { Some(rows.into_iter().flatten().collect()) })
        }),
    };
    assert_eq!(bridge.owned(vec![big], None), big);
    assert_eq!(bridge.owned(vec![1], Some(big)), big);
    let keyed: std::collections::HashMap<usize, usize> = [(big, big)].into();
    assert_eq!(bridge.lent(&[big], keyed.clone(), Some(1)), Some(big - 1));
    assert_eq!(bridge.shared(&keyed), keyed);
    assert_eq!(bridge.nested(vec![Some(big), None]), Some(vec![big]));
    let core = size_sample::Item { id: big };
    assert_eq!(bridge.found(), Some(core.clone()));
    assert_eq!(bridge.items(), vec![core.clone()]);
    assert_eq!(bridge.grid().unwrap(), vec![vec![core.clone()]]);
    assert_eq!(bridge.by_name()["a"], core);
    assert_eq!(bridge.by_id()[&big], vec![core.clone()]);
    let one = || vec![core.clone()];
    assert_eq!(bridge.count(one(), &one(), vec![one()], Some(core.clone())), 4);
    let five = std::time::Duration::from_millis(5);
    assert_eq!(bridge.pause(), five);
    let refused = bridge.wait().expect_err("a negative duration is refused");
    assert!(format!("{refused:?}").contains("valid duration range"), "{refused:?}");
    assert_eq!(bridge.pauses(), vec![vec![five]]);
    assert_eq!(bridge.gaps(), vec![vec![Some(big), None]]);
    assert_eq!(bridge.cube(), vec![vec![vec![big]]]);
    assert_eq!(bridge.pages(), vec![vec![keyed.clone()]]);
    println!("usize_shapes_ok");
}
"#;

const PRELUDE: &str = r#"
#![allow(unused, clippy::all)]
macro_rules! __alef_warn {
    ($($tt:tt)*) => {{}};
}

pub type DartFnFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'static>>;

fn alef_dart_block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::{pin::pin, task::{Context, Poll, Waker}};
    let mut cx = Context::from_waker(Waker::noop());
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}
"#;

fn generated_lib() -> String {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("core/src/lib.rs");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, CORE).unwrap();
    let api = alef::extract::extractor::extract(&[&source], "size-sample", "1.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n\
         [[crates.trait_bridges]]\ntrait_name = \"Sizer\"\n",
    )
    .unwrap();
    let config = config.resolve().unwrap().remove(0);
    DartBackend
        .generate_bindings(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap()
        .content
}

/// Drop the `flutter_rust_bridge` attributes, which need the real crate.
fn strip_frb(attributes: &mut Vec<syn::Attribute>) {
    attributes.retain(|attribute| !attribute.to_token_stream().to_string().contains("frb"));
}

/// The generated items for the three shapes, without anything needing a third-party crate.
fn probe_items(lib: &str) -> String {
    const NAMES: [&str; 5] = ["Table", "Index", "Item", "Store", "SizerDartCallbacks"];
    let parsed = syn::parse_file(lib).expect("generated lib.rs parses");
    let mut kept = Vec::new();
    for mut item in parsed.items {
        let text = item.to_token_stream().to_string();
        let keep = match &mut item {
            syn::Item::Enum(item) => {
                strip_frb(&mut item.attrs);
                NAMES.iter().any(|name| item.ident == name)
            }
            syn::Item::Struct(item) => {
                strip_frb(&mut item.attrs);
                item.fields.iter_mut().for_each(|field| strip_frb(&mut field.attrs));
                NAMES.iter().any(|name| item.ident == name)
            }
            syn::Item::Impl(item) => {
                strip_frb(&mut item.attrs);
                for member in &mut item.items {
                    if let syn::ImplItem::Fn(method) = member {
                        strip_frb(&mut method.attrs);
                    }
                }
                let target = item.self_ty.to_token_stream().to_string().replace(' ', "");
                NAMES
                    .iter()
                    .any(|name| target == *name || target == format!("size_sample::{name}"))
                    && !text.contains("Debug for")
            }
            _ => false,
        };
        if keep {
            kept.push(item.to_token_stream().to_string());
        }
    }
    kept.join("\n")
}

#[test]
fn generated_rust_carries_usize_through_callbacks_opaque_parameters_and_map_keys() {
    let lib = generated_lib();
    let source = format!(
        "{PRELUDE}\nmod size_sample {{\n{CORE}\n}}\n{}\n{HARNESS}",
        probe_items(&lib).replace("tracing :: warn !", "__alef_warn !")
    );

    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("probe.rs"), &source).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024", "probe.rs", "-o", "probe.bin"])
        .current_dir(directory.path())
        .output()
        .expect("run rustc");
    assert!(
        compile.status.success(),
        "{}\n{lib}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(directory.path().join("probe.bin")).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "usize_shapes_ok");
}
