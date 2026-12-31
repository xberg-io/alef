use super::{Exports, append_exports};
use crate::core::config::{AdapterConfig, AdapterPattern};

const BINDINGS: &str = r#"
#[napi(js_name = "Worker")]
pub struct JsWorker;

#[napi]
impl JsWorker {
    #[napi]
    pub async fn run(&self, input: String) -> Result<String> { todo!() }
    #[napi(js_name = "create")]
    pub async fn create() -> JsWorker { todo!() }
    #[napi]
    pub async fn stream(&self) -> Result<Iterator> { todo!() }
    #[napi]
    pub async fn dispose(&self) -> napi::Result<()> { todo!() }
    #[napi]
    pub fn name(&self) -> String { todo!() }
}

#[cfg(feature = "net")]
#[napi(js_name = "fetchAll")]
pub async fn fetch_all(urls: Vec<String>, limit: Option<u32>) -> Result<Vec<String>> { todo!() }

#[napi]
pub async fn ping() {}

async fn helper() {}
"#;

fn stream_adapter() -> AdapterConfig {
    let adapter: AdapterConfig =
        toml::from_str("name = 'stream'\ncore_path = 'stream'\npattern = 'streaming'\nowner_type = 'Worker'")
            .expect("adapter");
    assert!(matches!(adapter.pattern, AdapterPattern::Streaming));
    adapter
}

fn generated() -> String {
    let mut source = BINDINGS.to_string();
    append_exports(&mut source, &[stream_adapter()], "Js", false).expect("cancellable exports");
    syn::parse_file(&source).expect("generated Rust parses");
    source
}

#[test]
fn every_async_export_gets_a_sibling_that_drops_its_future() {
    let source = generated();
    for expected in [
        "pub async fn __alef_cancellable_run(&self, input: String, alef_cancellation: &AlefCancellation) -> Result<String> {",
        "alef_cancellable(alef_cancellation.clone(), alef_boxed(move || async move { self.run(input).await })).await",
        "#[inline(never)]\nfn alef_boxed<F>(work: impl FnOnce() -> F) -> std::pin::Pin<Box<F>> {\n    Box::pin(work())\n}",
        "pub async fn __alef_cancellable_create(alef_cancellation: &AlefCancellation) -> napi::Result<JsWorker> {",
        "async move { Ok(Self::create().await) }",
        "#[cfg(feature = \"net\")]\n#[allow(clippy::missing_errors_doc)]\n#[napi(js_name = \"__alefCancellable_fetchAll\")]",
        "async move { fetch_all(urls, limit).await }",
        "async move { ping().await;\nOk(()) }",
        "#[napi(js_name = \"__alefCancellation\")]",
    ] {
        assert!(source.contains(expected), "missing {expected}:\n{source}");
    }
    assert!(
        source.starts_with(BINDINGS),
        "existing exports must stay byte-identical"
    );
    for absent in ["_dispose(", "_name(", "_helper(", "ALEF_CANCEL", "blocking"] {
        assert!(!source.contains(absent), "unexpected {absent}:\n{source}");
    }
}

#[test]
fn streaming_adapters_hand_the_cancellation_to_the_stream_only_on_their_owner() {
    let mut source = r#"
#[napi]
impl JsWorker {
    #[napi]
    pub async fn stream(&self) -> Result<Iterator> { todo!() }
}

#[napi]
impl JsOther {
    #[napi]
    pub async fn stream(&self) -> Result<String> { todo!() }
}

#[napi]
pub async fn stream(engine: &JsWorker) -> Result<Iterator> { todo!() }
"#
    .to_string();
    append_exports(&mut source, &[stream_adapter()], "Js", false).expect("cancellable exports");
    assert_eq!(source.matches("fn __alef_cancellable_stream(").count(), 3, "{source}");
    for scoped in [
        "async move { ALEF_STREAM.scope(alef_cancellation.clone(), self.stream()).await }",
        "async move { ALEF_STREAM.scope(alef_cancellation.clone(), stream(engine)).await }",
        "async move { self.stream().await }",
    ] {
        assert_eq!(source.matches(scoped).count(), 1, "{scoped}:\n{source}");
    }
}

#[test]
fn raw_identifiers_keep_their_prefix_only_in_the_call() {
    let mut source = "#[napi]\npub async fn r#move(r#type: String) -> Result<()> { todo!() }\n".to_string();
    append_exports(&mut source, &[], "Js", false).expect("cancellable exports");
    syn::parse_file(&source).expect("generated Rust parses");
    for expected in [
        "#[napi(js_name = \"__alefCancellable_move\")]",
        "pub async fn __alef_cancellable_move(r#type: String, ",
        "async move { r#move(r#type).await }",
    ] {
        assert!(source.contains(expected), "missing {expected}:\n{source}");
    }
}

#[test]
fn run_local_futures_are_cancelled_through_a_task_local() {
    let mut source = format!("{BINDINGS}\nasync fn alef_run_local() {{}}\n");
    append_exports(&mut source, &[], "Js", false).expect("cancellable exports");
    assert!(
        source.contains("ALEF_CANCEL.scope(cancellation.clone(), work)"),
        "{source}"
    );
}

#[test]
fn the_stream_task_local_is_declared_only_for_bindings_that_use_it() {
    let mut source = BINDINGS.to_string();
    append_exports(&mut source, &[], "Js", false).expect("cancellable exports");
    assert!(!source.contains("ALEF_STREAM"), "{source}");

    // A sibling scopes the task local even when no body reads it.
    assert!(generated().contains("static ALEF_STREAM: AlefCancellation;"));

    // A body rewritten through `syn` arrives token-spaced (#1261).
    let mut source = format!("{BINDINGS}\nfn open() {{ let cancellation = alef_stream_cancellation () ; }}\n");
    append_exports(&mut source, &[], "Js", false).expect("cancellable exports");
    assert!(source.contains("fn alef_stream_cancellation()"), "{source}");
}

#[test]
fn sync_bindings_are_left_alone() {
    let mut source = "#[napi]\npub fn ping() {}\n".to_string();
    append_exports(&mut source, &[], "Js", false).expect("no exports");
    assert_eq!(source, "#[napi]\npub fn ping() {}\n");
}

#[test]
fn shim_table_and_declarations_name_the_same_exports() {
    let mut exports = Exports::default();
    exports.collect(&generated()).expect("siblings");

    let shim = exports.shim("const CANCELLABLE = {};").expect("table");
    assert_eq!(
        shim,
        "const CANCELLABLE = {\"functions\":{\"fetchAll\":2,\"ping\":0},\
         \"classes\":{\"Worker\":{\"statics\":{\"create\":0},\"methods\":{\"run\":1,\"stream\":0}}}};"
    );

    let declarations = exports.declare_signals(
        "export declare class Worker {\n  run(input: string): Promise<string>\n  static create(): Promise<Worker>\n  name(): string\n}\n\
         export declare class Other {\n  run(input: string): Promise<string>\n}\n\
         export declare function fetchAll(urls: Array<string>, limit?: number): Promise<Array<string>>;\n\
         export declare function other(): Promise<void>;\n",
    );
    assert_eq!(
        declarations,
        "export declare class Worker {\n  run(input: string, signal?: AbortSignal | undefined | null): Promise<string>\n  \
         static create(signal?: AbortSignal | undefined | null): Promise<Worker>\n  name(): string\n}\n\
         export declare class Other {\n  run(input: string): Promise<string>\n}\n\
         export declare function fetchAll(urls: Array<string>, limit?: number, signal?: AbortSignal | undefined | null): Promise<Array<string>>;\n\
         export declare function other(): Promise<void>;\n"
    );
}

#[test]
fn the_shipped_shim_has_a_table_to_fill() {
    let mut exports = Exports::default();
    exports.collect(&generated()).expect("siblings");
    let shim = exports
        .shim(include_str!("../../templates/binding.cjs"))
        .expect("table");
    assert!(shim.contains("const CANCELLABLE = {\"functions\":"), "{shim}");
}

#[test]
fn leaving_a_signalled_stream_early_removes_its_abort_listener() {
    let shim = include_str!("../../templates/binding.cjs").replace(
        "const CANCELLABLE = {};",
        "const CANCELLABLE = {\"functions\":{\"ticks\":0}};",
    );
    let directory = tempfile::tempdir().expect("tempdir");
    std::fs::write(directory.path().join("binding.cjs"), shim).expect("shim");
    let probe = r#"
const assert = require("node:assert/strict");
const { getEventListeners } = require("node:events");
const stream = () => ({
  [Symbol.asyncIterator]: () => ({
    next: async () => ({ done: false, value: 1 }),
    return: async () => ({ done: true }),
  }),
});
const binding = require("./binding.cjs")({
  __alefCancellation: class { cancel() {} },
  ticks: async () => stream(),
  __alefCancellable_ticks: async () => stream(),
});
(async () => {
  const { signal } = new AbortController();
  const opened = await binding.ticks(signal);
  assert.equal(getEventListeners(signal, "abort").length, 1);
  for await (const value of opened) break;
  assert.equal(getEventListeners(signal, "abort").length, 0);
  // Reading the stream again listens again, so an abort still interrupts a waiting read.
  await opened[Symbol.asyncIterator]().next();
  assert.equal(getEventListeners(signal, "abort").length, 1);
  console.log("ok");
})();
"#;
    let output = std::process::Command::new("node")
        .current_dir(directory.path())
        .args(["-e", probe])
        .output()
        .expect("Node is required for this runtime regression");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ok\n");
}
