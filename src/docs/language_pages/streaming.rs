use crate::core::config::{AdapterConfig, AdapterPattern, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, MethodDef, TypeRef};
use crate::docs::doc_cleaning::{clean_doc_in_api, demote_headings_to_start_at, extract_param_docs};
use crate::docs::examples::MethodExampleOverride;
use crate::docs::examples::render_method_example_with_override;
use crate::docs::naming::{func_name, lang_code_fence, method_name, to_camel_case, type_name};
use crate::docs::signatures::{MethodSignatureOverride, render_method_signature_with_override, takes_abort_signal};
use crate::docs::type_mapping::FFI_HANDLE_TYPE_NAME;
use crate::docs::{doc_type, template_env};
use heck::{ToPascalCase, ToSnakeCase};

use super::function_render::{
    ReturnsRender, push_errors, push_parameters_table, push_returns_with_override, push_version_annotation,
};

/// The request parameter name the rustler streaming wrapper actually declares.
///
/// Mirrors `rustler::gen_bindings::public_api`'s derivation exactly (first configured adapter
/// param through the backend's own `elixir_safe_param_name`, else `request`) rather than
/// restating a literal, so the documented signature cannot drift from the emitted one. ~keep
fn elixir_streaming_request_param(adapter: &AdapterConfig) -> String {
    adapter
        .params
        .first()
        .map(|p| crate::backends::rustler::gen_bindings::helpers::elixir_safe_param_name(&p.name))
        .unwrap_or_else(|| "request".to_string())
}

#[derive(Debug, Clone)]
pub(super) struct MethodDocsOverride {
    pub(super) heading_name: String,
    pub(super) signature: MethodSignatureOverride,
    pub(super) example: MethodExampleOverride,
    pub(super) return_type: String,
}

pub(super) fn streaming_method_docs_override(
    config: &ResolvedCrateConfig,
    method: &MethodDef,
    type_name_str: &str,
    lang: Language,
    ffi_prefix: &str,
    crate_name: &str,
) -> Option<MethodDocsOverride> {
    let adapter = config.adapters.iter().find(|adapter| {
        matches!(adapter.pattern, AdapterPattern::Streaming)
            && adapter.owner_type.as_deref() == Some(type_name_str)
            && !adapter.skip_languages.iter().any(|skip| skip == &lang.to_string())
            && streaming_adapter_matches_method(adapter, method)
    })?;
    let item_type = adapter.item_type.as_deref()?;
    let heading_name = streaming_method_name(adapter, method, lang, ffi_prefix);
    let signature =
        streaming_method_signature_override(adapter, method, type_name_str, item_type, lang, ffi_prefix, crate_name);
    let return_type = streaming_return_type(adapter, type_name_str, item_type, lang, ffi_prefix, true);
    let example = MethodExampleOverride {
        body: streaming_example(config, adapter, method, type_name_str, item_type, lang, ffi_prefix),
    };

    Some(MethodDocsOverride {
        heading_name,
        signature,
        example,
        return_type,
    })
}

/// Matches on `adapter.core_path`'s final segment via the shared
/// [`crate::core::config::extras::adapter_method_name_matches`] predicate, plus a docs-only
/// fallback on `adapter.name` itself.
///
/// The `adapter.name` arm is deliberately NOT part of the shared predicate: `mark_adapter_handled_methods`
/// and `adapter_binds_method_for_language` answer "does this adapter's `core_path` (the
/// documented full Rust path) identify this method", which `adapter.name` — the adapter's own,
/// possibly-renamed public label — does not reliably answer. No fixture in this codebase
/// configures an adapter whose `name` differs from its `core_path`'s final segment, so folding
/// this arm into the shared predicate would be an unproven behavior change at the other two call
/// sites; keeping it local here preserves this page's existing matching exactly. ~keep
pub(super) fn streaming_adapter_matches_method(adapter: &AdapterConfig, method: &MethodDef) -> bool {
    let method_name = method.name.to_snake_case();
    adapter.name.to_snake_case() == method_name
        || crate::core::config::extras::adapter_method_name_matches(adapter, &method_name)
}

pub(super) fn streaming_adapter_skips_method(
    config: &ResolvedCrateConfig,
    method: &MethodDef,
    type_name_str: &str,
    lang: Language,
) -> bool {
    config.adapters.iter().any(|adapter| {
        matches!(adapter.pattern, AdapterPattern::Streaming)
            && adapter.owner_type.as_deref() == Some(type_name_str)
            && adapter.skip_languages.iter().any(|skip| skip == &lang.to_string())
            && streaming_adapter_matches_method(adapter, method)
    })
}

pub(super) fn method_visible_in_lang(
    config: &ResolvedCrateConfig,
    method: &MethodDef,
    type_name_str: &str,
    lang: Language,
) -> bool {
    (lang == Language::Rust || !method.binding_excluded)
        && !streaming_adapter_skips_method(config, method, type_name_str, lang)
}

fn streaming_method_name(adapter: &AdapterConfig, method: &MethodDef, lang: Language, ffi_prefix: &str) -> String {
    match lang {
        Language::Csharp => {
            let base = func_name(&adapter.name, lang, ffi_prefix);
            if base.ends_with("Async") {
                base
            } else {
                format!("{base}Async")
            }
        }
        Language::Ffi | Language::C | Language::Jni => streaming_c_start_name(adapter, method, ffi_prefix),
        Language::Zig => adapter.name.to_snake_case(),
        _ => func_name(&adapter.name, lang, ffi_prefix),
    }
}

fn streaming_method_signature_override(
    adapter: &AdapterConfig,
    method: &MethodDef,
    type_name_str: &str,
    item_type: &str,
    lang: Language,
    ffi_prefix: &str,
    crate_name: &str,
) -> MethodSignatureOverride {
    let name = streaming_method_name(adapter, method, lang, ffi_prefix);
    let return_type = streaming_return_type(adapter, type_name_str, item_type, lang, ffi_prefix, false);
    let signature = match lang {
        // ~keep #446: a streaming method's `.pyi` stub (`gen_method_stub`,
        // `src/backends/pyo3/gen_stubs/classes.rs`) deliberately types it as plain `def`, never
        // `async def`, even though the real generated wrapper (`adapter_streaming_wrapper.jinja`)
        // IS an `async def ...: ... yield ...` async generator function -- calling an async
        // generator function returns the iterator synchronously (no `await` needed), and typing
        // the call as `async def -> AsyncIterator[T]` would type-check it as
        // `Coroutine[Any, Any, AsyncIterator[T]]`, rejecting the exact `async for chunk in
        // stream_method(...)` call (no `await`) both the real runtime shape and this page's OWN
        // example (below) use.
        Language::Python => Some(format!(
            "def {}(self, req: {}) -> {}",
            adapter.name.to_snake_case(),
            first_param_type(method, lang, ffi_prefix),
            return_type
        )),
        Language::Rust => Some(format!(
            "fn {}(&self, req: {}) -> {}",
            adapter.name.to_snake_case(),
            first_param_type(method, Language::Rust, ffi_prefix),
            return_type
        )),
        // ~keep Named by `backends::java::naming::exception_class_name`, the same derivation
        // `JavaBackend::resolve_main_class` feeds into `<MainClass>Exception.java`. This arm
        // used to pascal-case the crate name itself, which is a third spelling of the class
        // alongside the non-streaming signature renderer's and the backend's.
        Language::Java => Some(format!(
            "public java.util.stream.Stream<{}> {}({} req) throws {}",
            type_name(item_type, lang, ffi_prefix),
            name,
            first_param_type(method, lang, ffi_prefix),
            crate::backends::java::naming::exception_class_name(crate_name)
        )),
        Language::Csharp => Some(format!(
            "public async IAsyncEnumerable<{}> {}({} req, CancellationToken cancellationToken = default)",
            type_name(item_type, lang, ffi_prefix),
            name,
            first_param_type(method, lang, ffi_prefix)
        )),
        Language::Swift => Some(format!(
            "public func {}(_ req: {}) async throws -> {}",
            name,
            first_param_type(method, lang, ffi_prefix),
            return_type
        )),
        // ~keep The rustler backend always names the receiver param `obj`, never `client`
        // (`gen_bindings/helpers/conversions.rs`'s `def_args.push("obj".to_string())`).
        // ~keep #446: the real wrapper is `elixir_streaming_unfold_wrapper.jinja`'s
        // `def {{ stream_fn }}(client, {{ req_param }})` -- the receiver is literally `client`,
        // not `obj`, and the request parameter takes its name from the adapter's first configured
        // param (falling back to `request`), not a hardcoded `req`. Both are derived here the
        // same way `rustler::gen_bindings::public_api` derives them, through the backend's own
        // `elixir_safe_param_name`, so the two cannot drift apart again.
        Language::Elixir => Some(format!(
            "def {}(client, {})",
            adapter.name.to_snake_case(),
            elixir_streaming_request_param(adapter)
        )),
        // ~keep Go streaming no longer returns a bare `<-chan Item`: issue #441 found that
        // shape indistinguishable from a mid-stream error, since a null next-chunk pointer
        // means either clean end-of-stream or failure and the channel just closes either way.
        // The fix wraps the channel in a `<Recv><Method>Stream` accessor type with `Chan()` and
        // `Err()`, so a consumer can check `Err()` after the range loop ends. `stream_type`
        // reuses `type_name`/`name` (both already `crate::codegen::naming`-backed) rather than
        // inventing a third casing of the receiver or method -- see
        // `test_streaming_go_stream_type_name_matches_backend_naming_primitives` below for the
        // parity check against `codegen::naming::{go_type_name, to_go_name}` directly.
        // ~keep Issue #448: the cancellable starting method's first parameter is always `ctx
        // context.Context` (Go convention) -- an unbuffered channel used to park the
        // forwarding goroutine forever when a consumer `break`s out of `range stream.Chan()`
        // early, leaking both the goroutine and the native stream handle. `ctx` lets the
        // caller unblock that send. The original name remains a channel-returning compatibility
        // wrapper; the accessor-returning method uses the `WithContext` suffix. `params` is
        // seeded with the context the same way
        // `gen_streaming_method_wrapper` (`backends/go/gen_bindings/methods.rs`) seeds its own
        // params vec, so the two stay in lockstep -- see
        // `test_streaming_go_signature_documents_the_stream_accessor_type` below.
        Language::Go => {
            let go_receiver_type = type_name(type_name_str, lang, ffi_prefix);
            let stream_type = format!("{go_receiver_type}{name}Stream");
            let method_with_context_name = format!("{name}WithContext");
            let item = type_name(item_type, lang, ffi_prefix);
            let method_params = method
                .params
                .iter()
                .map(|param| {
                    format!(
                        "{} {}",
                        to_camel_case(&param.name),
                        doc_type(&param.ty, lang, ffi_prefix)
                    )
                })
                .collect::<Vec<_>>();
            let mut context_params: Vec<String> = vec!["ctx context.Context".to_string()];
            context_params.extend(method_params.iter().cloned());
            Some(format!(
                "type {stream_type} struct{{ /* ... */ }}\n\
                 func (s *{stream_type}) Chan() <-chan {item}\n\
                 func (s *{stream_type}) Err() error\n\
                 \n\
                 func (o *{go_receiver_type}) {name}({}) (<-chan {item}, error)\n\
                 func (o *{go_receiver_type}) {name}WithErr({}) (*{stream_type}, error)\n\
                 func (o *{go_receiver_type}) {method_with_context_name}({}) (*{stream_type}, error)",
                method_params.join(", "),
                method_params.join(", "),
                context_params.join(", ")
            ))
        }
        Language::Ffi | Language::C | Language::Jni => Some(streaming_c_start_signature(
            adapter,
            method,
            type_name_str,
            item_type,
            ffi_prefix,
        )),
        Language::Zig => Some(format!(
            "pub fn {}(self: *{}, req: []const u8) {}",
            adapter.name.to_snake_case(),
            type_name(type_name_str, lang, ffi_prefix),
            streaming_zig_return_type(method, item_type, ffi_prefix)
        )),
        _ => None,
    };

    MethodSignatureOverride {
        name: Some(name),
        return_type: Some(return_type),
        signature,
    }
}

fn first_param_type(method: &MethodDef, lang: Language, ffi_prefix: &str) -> String {
    method
        .params
        .first()
        .map(|param| doc_type(&param.ty, lang, ffi_prefix))
        .unwrap_or_else(|| "void".to_string())
}

fn streaming_return_type(
    adapter: &AdapterConfig,
    type_name_str: &str,
    item_type: &str,
    lang: Language,
    ffi_prefix: &str,
    include_outer_result: bool,
) -> String {
    let item = type_name(item_type, lang, ffi_prefix);
    match lang {
        Language::Python => format!("AsyncIterator[{item}]"),
        // ~keep #446: `gen_dts`'s streaming branch (`src/backends/napi/gen_bindings/errors.rs`)
        // declares the class method's return type as `Promise<AsyncGenerator<Item, void,
        // undefined>>` unconditionally -- there is no separate named iterator type the way
        // Wasm's `#[wasm_bindgen]` method emits one. Node and Wasm are two different backends
        // (napi vs wasm-bindgen) that happened to share this arm; they no longer agree.
        Language::Node => {
            let generator = format!("AsyncGenerator<{item}, void, undefined>");
            if include_outer_result {
                format!("Promise<{generator}>")
            } else {
                generator
            }
        }
        Language::Wasm => {
            let iter = format!("{}Iterator", adapter.name.to_pascal_case());
            if include_outer_result {
                format!("Promise<{iter}>")
            } else {
                iter
            }
        }
        Language::Ruby => format!("{}Iterator", adapter.name.to_pascal_case()),
        // ~keep #446: `gen_php_streaming_method_wrapper`
        // (`src/backends/php/gen_bindings/opaque_files.rs`) declares the streaming method's
        // return type as `\Generator` (a PHP `Generator`, consumed with `foreach`), never
        // `array<string>` -- there is no PHP `_start`/`_next`/`_free` handle here (PHP can't
        // easily pass opaque types as function parameters), so the wrapper keeps the streaming
        // loop on the class itself and returns the generator object directly.
        Language::Php => "\\Generator".to_string(),
        Language::Elixir => "{:ok, Stream.t()}".to_string(),
        Language::Go => {
            // ~keep Mirrors the `Language::Go` arm of `streaming_method_signature_override`:
            // the stream is now a `*<Recv><Method>Stream` handle, not a bare channel. `name`
            // isn't in scope here, so the Go method name is rederived via `func_name` directly
            // -- `streaming_method_name`'s own `_ => func_name(&adapter.name, lang, ffi_prefix)`
            // arm is exactly this call for Go, since Go isn't one of the languages that arm
            // special-cases.
            let go_receiver_type = type_name(type_name_str, lang, ffi_prefix);
            let go_method_name = func_name(&adapter.name, lang, ffi_prefix);
            let stream_type = format!("{go_receiver_type}{go_method_name}Stream");
            if include_outer_result {
                format!("(*{stream_type}, error)")
            } else {
                format!("*{stream_type}")
            }
        }
        Language::Java => format!("java.util.stream.Stream<{item}>"),
        Language::Csharp => format!("IAsyncEnumerable<{item}>"),
        Language::Rust => format!("BoxFuture<'_, Result<BoxStream<'static, Result<{item}>>>>"),
        // ~keep #446: `kotlin_streaming_client_method.jinja` (and its JNI-emitter counterpart,
        // `jni_streaming_client_method.jinja`) declares the fully-qualified
        // `kotlinx.coroutines.flow.Flow<...>`, not the bare `Flow<...>` this used to say --
        // matching the `Language::KotlinAndroid` arm just below, which already used the
        // fully-qualified spelling for the same shared Kotlin/JNI emitter.
        Language::Kotlin => format!("kotlinx.coroutines.flow.Flow<{item}>"),
        Language::KotlinAndroid => format!("kotlinx.coroutines.flow.Flow<{item}>"),
        Language::Swift => format!("AsyncThrowingStream<{item}, Error>"),
        Language::Dart => format!("Stream<{item}>"),
        Language::Ffi | Language::C | Language::Jni => streaming_c_handle_type(ffi_prefix),
        Language::Zig => streaming_zig_return_type_placeholder(item_type, ffi_prefix),
        // ~keep #456: R's real adapter body (`gen_r_body`, `src/adapters/streaming.rs`) eagerly
        // drains the whole stream with `stream.collect::<Vec<_>>().await` and returns
        // `serde_json::to_string(&chunks)` -- one `character` scalar holding a JSON array, never
        // an incremental value. The bare item type this used to print implied per-item iteration,
        // which the real R wrapper cannot do: the whole stream is buffered before the call
        // returns at all.
        Language::R => format!("character (a single JSON-encoded array of {item})"),
        // ~keep #456: Gleam has no streaming adapter at all -- `Capabilities::supports_streaming`
        // is `false` (`backends/gleam/gen_bindings/mod.rs`) and `build_adapter_bodies` is never
        // called with `Language::Gleam` (grep every call site: extendr, go, rustler, wasm, php,
        // magnus, ffi, csharp, pyo3, napi -- never gleam), so this return type can never be
        // backed by real generated code. Reuses the exact placeholder wording
        // `render_method_signature_with_override`'s own Gleam fallback already prints for this
        // same method's signature line (`signatures.rs`'s
        // `Language::Gleam => "// Phase 1: {lang} backend method signature generation"`) rather
        // than inventing new wording for a capability this backend does not have.
        Language::Gleam => format!("// Phase 1: {lang} backend streaming not yet implemented"),
    }
}

fn streaming_zig_return_type_placeholder(item_type: &str, ffi_prefix: &str) -> String {
    format!("{}Stream", type_name(item_type, Language::Zig, ffi_prefix))
}

fn streaming_zig_return_type(method: &MethodDef, item_type: &str, ffi_prefix: &str) -> String {
    let stream_type = streaming_zig_return_type_placeholder(item_type, ffi_prefix);
    let error_type = method
        .error_type
        .as_deref()
        .map(|error| type_name(error, Language::Zig, ffi_prefix))
        .unwrap_or_else(|| "anyerror".to_string());
    // ~keep #446: `opaque_stream_method.jinja`/`opaque_stream_struct.jinja` declare
    // `error{OutOfMemory,HandleClosed}`, not just `error{OutOfMemory}` -- a stream handle that
    // outlives its owning client's `deinit()` returns `error.HandleClosed`, not `OutOfMemory`.
    format!("({error_type}||error{{OutOfMemory,HandleClosed}})!{stream_type}")
}

fn streaming_c_start_name(adapter: &AdapterConfig, method: &MethodDef, ffi_prefix: &str) -> String {
    let _ = method;
    crate::codegen::c_consumer::stream_adapter_symbol(
        &ffi_prefix.to_snake_case(),
        adapter.owner_type.as_deref().unwrap_or_default(),
        &adapter.name,
        "start",
    )
}

/// #446: under the handle-ABI migration, the real streaming `_start` function
/// (`gen_stream_handle_functions`, `src/backends/ffi/gen_bindings/helpers.rs`) returns the bare
/// scalar `AlefHandle` token, exactly like its own `client`/`req` parameters -- not a pointer to a
/// per-adapter `struct {PREFIX}{Prefix}{Owner}{Adapter}StreamHandle` (the pre-migration shape this
/// function used to hand-build). `type_name(FFI_HANDLE_TYPE_NAME, ..)` is the same single source
/// of truth `doc_type`'s `TypeRef::Named` arm for Ffi/C already uses for the `client`/`req`
/// params just below, and that `crate::codegen::c_consumer::handle_type` gives every other
/// consumer backend. ~keep
fn streaming_c_handle_type(ffi_prefix: &str) -> String {
    type_name(FFI_HANDLE_TYPE_NAME, Language::Ffi, ffi_prefix)
}

fn streaming_c_start_signature(
    adapter: &AdapterConfig,
    method: &MethodDef,
    type_name_str: &str,
    item_type: &str,
    ffi_prefix: &str,
) -> String {
    let handle_type = streaming_c_handle_type(ffi_prefix);
    let start_name = streaming_c_start_name(adapter, method, ffi_prefix);
    // ~keep The client and request params are scalar `AlefHandle` tokens under the
    // handle-ABI migration (see FFI_HANDLE_TYPE_NAME in type_mapping.rs), not pointers
    // to opaque structs -- `doc_type` already renders `TypeRef::Named` that way for Ffi/C.
    let owner_type = doc_type(&TypeRef::Named(type_name_str.to_string()), Language::Ffi, ffi_prefix);
    let request_param = method
        .params
        .first()
        .map(|param| match &param.ty {
            TypeRef::Named(_) => format!("{} req", doc_type(&param.ty, Language::Ffi, ffi_prefix)),
            _ => "const void *req".to_string(),
        })
        .unwrap_or_else(|| "const void *req".to_string());
    let _ = item_type;
    format!("{handle_type} {start_name}({owner_type} client, {request_param});")
}

fn streaming_example(
    config: &ResolvedCrateConfig,
    adapter: &AdapterConfig,
    method: &MethodDef,
    type_name_str: &str,
    item_type: &str,
    lang: Language,
    ffi_prefix: &str,
) -> String {
    let method_name = streaming_method_name(adapter, method, lang, ffi_prefix);
    let req_value = streaming_request_sample(method, lang, ffi_prefix);
    match lang {
        Language::Python => {
            format!("stream = instance.{method_name}({req_value})\nasync for chunk in stream:\n    print(chunk)")
        }
        Language::Node => format!(
            "const stream = await instance.{method_name}({req_value});\nfor await (const chunk of stream) {{\n  console.log(chunk);\n}}"
        ),
        Language::Wasm => format!(
            "const stream = await instance.{method_name}({req_value});\nwhile (true) {{\n  const chunk = await stream.next();\n  if (chunk === null) break;\n  console.log(chunk);\n}}"
        ),
        Language::Ruby => {
            format!("stream = instance.{method_name}({req_value})\nstream.each do |chunk|\n  puts chunk\nend")
        }
        Language::Php => {
            format!("foreach ($instance->{method_name}({req_value}) as $chunk) {{\n    var_dump($chunk);\n}}")
        }
        Language::Elixir => format!(
            "{{:ok, stream}} = {}.{}(instance, {req_value})\nEnum.each(stream, &IO.inspect/1)",
            config.name.to_pascal_case(),
            adapter.name.to_snake_case()
        ),
        // ~keep Ranges `stream.Chan()` and checks `stream.Err()` once the channel closes -- a
        // null next-chunk pointer means either clean end-of-stream or a stream error (issue
        // #441), and an example that only ranges the channel documents the bug the accessor
        // exists to fix. Calls the cancellable `WithContext` variant with
        // `context.Background()`; the original method name remains a channel-returning
        // compatibility wrapper.
        Language::Go => format!(
            "stream, err := instance.{method_name}WithContext(context.Background(), {req_value})\nif err != nil {{\n    return err\n}}\nfor chunk := range stream.Chan() {{\n    fmt.Println(chunk)\n}}\nif err := stream.Err(); err != nil {{\n    return err\n}}"
        ),
        Language::Java => format!(
            "try (var stream = instance.{method_name}({req_value})) {{\n    stream.forEach(System.out::println);\n}}"
        ),
        Language::Csharp => format!(
            "await foreach (var chunk in instance.{method_name}({req_value})) {{\n    Console.WriteLine(chunk);\n}}"
        ),
        Language::Rust => format!(
            "let mut stream = instance.{}({req_value}).await?;\nwhile let Some(chunk) = stream.next().await {{\n    let chunk = chunk?;\n    println!(\"{{chunk:?}}\");\n}}",
            adapter.name.to_snake_case()
        ),
        Language::Kotlin | Language::KotlinAndroid => {
            format!("instance.{method_name}({req_value}).collect {{ chunk ->\n    println(chunk)\n}}")
        }
        Language::Swift => format!(
            "let stream = try await instance.{method_name}({req_value})\nfor try await chunk in stream {{\n    print(chunk)\n}}"
        ),
        Language::Dart => {
            format!("await for (final chunk in instance.{method_name}({req_value})) {{\n  print(chunk);\n}}")
        }
        Language::Ffi | Language::C | Language::Jni => {
            streaming_c_example(adapter, method, type_name_str, item_type, ffi_prefix)
        }
        Language::Zig => format!(
            "var stream = try instance.{method_name}(\"{{}}\");\ndefer stream.deinit();\nwhile (try stream.next()) |chunk| {{\n    defer chunk.deinit();\n    _ = chunk.value;\n}}"
        ),
        // ~keep #456: mirrors the `Language::R` arm of `streaming_return_type` -- the real
        // adapter (`gen_r_body`) collects the whole stream and hands back one JSON-encoded
        // `character` scalar, so a real caller parses it once rather than iterating chunks.
        // `jsonlite` is already this codebase's established R JSON convention (see
        // `sync_method_complex_return.jinja`'s "R callbacks return JSON-encoded strings ... via
        // `jsonlite::toJSON`").
        Language::R => format!(
            "# The full stream is collected into memory before this call returns.\n\
             result <- instance.{method_name}({req_value})\n\
             chunks <- jsonlite::fromJSON(result)"
        ),
        // ~keep #456: see the `Language::Gleam` arm of `streaming_return_type` for why this
        // reuses the same placeholder wording instead of a fabricated iteration example.
        Language::Gleam => format!("// Phase 1: {lang} backend streaming not yet implemented"),
    }
}

fn streaming_request_sample(method: &MethodDef, lang: Language, ffi_prefix: &str) -> String {
    let Some(param) = method.params.first() else {
        return String::new();
    };
    match &param.ty {
        TypeRef::Named(name) => {
            let ty = type_name(name, lang, ffi_prefix);
            match lang {
                Language::Python | Language::Kotlin | Language::KotlinAndroid | Language::Swift | Language::Dart => {
                    format!("{ty}()")
                }
                Language::Node | Language::Wasm | Language::Java | Language::Csharp | Language::Php => {
                    format!("new {ty}()")
                }
                Language::Ruby => format!("{ty}.new"),
                Language::Go => format!("{ty}{{}}"),
                Language::Rust => format!("{ty}::default()"),
                Language::Zig => "\"{}\"".to_string(),
                Language::Elixir => "%{}".to_string(),
                Language::Ffi | Language::C | Language::Jni => "req".to_string(),
                Language::R | Language::Gleam => "{}".to_string(),
            }
        }
        _ => "req".to_string(),
    }
}

fn streaming_c_example(
    adapter: &AdapterConfig,
    method: &MethodDef,
    type_name_str: &str,
    item_type: &str,
    ffi_prefix: &str,
) -> String {
    let _ = type_name_str;
    let start_name = streaming_c_start_name(adapter, method, ffi_prefix);
    let handle_type = streaming_c_handle_type(ffi_prefix);
    let prefix = ffi_prefix.to_snake_case();
    // Spelled exactly as `streaming_c_start_name` spells it, so `_start`, `_next` and `_free`
    // on one page cannot name three different owners. The fallback is unreachable rather than
    // merely unlikely: `streaming_method_docs_override` only selects an adapter whose
    // `owner_type` is `Some(type_name_str)`, and the FFI backend skips an adapter without one
    // entirely (`lib_rs.rs` `continue`s past it), so an ownerless adapter has no C streaming
    // symbols for either side to name. ~keep
    let owner_type = adapter.owner_type.as_deref().unwrap_or_default();
    let next_name = crate::codegen::c_consumer::stream_adapter_symbol(&prefix, owner_type, &adapter.name, "next");
    let free_name = crate::codegen::c_consumer::stream_adapter_symbol(&prefix, owner_type, &adapter.name, "free");
    let item_c = type_name(item_type, Language::Ffi, ffi_prefix);
    // `item_free` is a different symbol family (the item type's own destructor), not a
    // streaming-adapter operation -- it stays a hand-built `{prefix}_{item_type}_free`
    // name. ~keep
    let item_free = format!("{}_{}_free", prefix, item_type.to_snake_case());
    format!(
        "{handle_type} stream = {start_name}(instance, req);\nwhile (stream != NULL) {{\n    {item_c} *chunk = {next_name}(stream);\n    if (chunk == NULL) {{\n        break;\n    }}\n    {item_free}(chunk);\n}}\n{free_name}(stream);"
    )
}

pub(super) fn render_method(
    method: &MethodDef,
    type_name_str: &str,
    lang: Language,
    config: &ResolvedCrateConfig,
    ffi_prefix: &str,
    crate_name: &str,
    api: &ApiSurface,
) -> String {
    if lang == Language::Swift
        && let Some(callback) = crate::backends::swift::gen_bindings::callback_signature::swift_bridge_callback(
            api,
            config,
            type_name_str,
            method,
        )
    {
        return super::swift_callback::render_swift_callback(
            method,
            type_name_str,
            &callback,
            api,
            ffi_prefix,
            crate_name,
        );
    }
    let mut out = String::new();
    let docs_override = streaming_method_docs_override(config, method, type_name_str, lang, ffi_prefix, crate_name);
    let mname = docs_override
        .as_ref()
        .map(|override_| override_.heading_name.clone())
        .unwrap_or_else(|| method_name(type_name_str, &method.name, lang, ffi_prefix));

    out.push_str(&template_env::render(
        "heading.jinja",
        crate::alef_context! { marker => "######", title => format!("{mname}()") },
    ));

    push_version_annotation(&mut out, &method.version);

    let param_docs = extract_param_docs(&method.doc);

    let doc = clean_doc_in_api(&method.doc, lang, api, Some(type_name_str), ffi_prefix);
    // Nest under the `######` heading emitted just above, rather than shifting by a fixed
    // number of levels. A fixed `+2` assumes the doc comment starts at `#`, and a section that
    // starts anywhere else lands ABOVE its own parent: a rustdoc `# Observability` surfaced as
    // `###` under a `####` item, so it read as a sibling of the page's `### Functions` section and
    // took a bogus entry in the table of contents with it. ~keep
    let doc = demote_headings_to_start_at(&doc, 6);
    if !doc.is_empty() {
        out.push_str(&doc);
        out.push('\n');
        out.push('\n');
    }

    // A Swift client method also throws when only its returned value can fail to decode, which
    // the renderers read from the error type.
    let mut declared = std::borrow::Cow::Borrowed(method);
    if lang == Language::Swift
        && method.error_type.is_none()
        && crate::backends::swift::gen_bindings::client_method_throws(api, config, type_name_str, method) == Some(true)
    {
        declared.to_mut().error_type = Some("Error".to_string());
    }

    let lang_code = lang_code_fence(lang);
    let sig = render_method_signature_with_override(
        &declared,
        type_name_str,
        lang,
        ffi_prefix,
        crate_name,
        docs_override.as_ref().map(|override_| &override_.signature),
        api,
    );
    out.push_str("**Signature:**\n\n");
    out.push_str(&template_env::render(
        "code_block.jinja",
        crate::alef_context! { lang_code => lang_code, body => sig },
    ));
    out.push('\n');

    out.push_str(&render_method_example_with_override(
        &declared,
        type_name_str,
        lang,
        ffi_prefix,
        docs_override.as_ref().map(|override_| &override_.example),
        api,
    ));
    let signal = takes_abort_signal(lang, method.is_async);
    push_parameters_table(
        &mut out,
        &method.params,
        &param_docs,
        lang,
        ffi_prefix,
        api,
        false,
        signal,
    );
    push_returns_with_override(
        &mut out,
        &ReturnsRender {
            return_type: &method.return_type,
            original_return_type: method.original_return_type.as_deref(),
            return_type_override: docs_override.as_ref().map(|override_| override_.return_type.as_str()),
            error_type: method.error_type.as_deref(),
            lang,
            ffi_prefix,
            api,
        },
    );
    let thrown = method
        .error_type
        .as_deref()
        .map(|error_type| crate::docs::formatting::thrown_error_type(error_type, lang, crate_name, api));
    push_errors(&mut out, thrown.as_deref(), &method.return_type, lang, crate_name);

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::AdapterParam;
    use crate::docs::test_helpers::{TEST_CRATE_NAME, TEST_PREFIX, make_method, make_param};

    #[test]
    fn a_swift_client_method_that_only_decodes_its_return_is_documented_as_throwing() {
        let mut config = ResolvedCrateConfig::default();
        config.swift = Some(crate::core::config::SwiftConfig {
            client_constructor_body: [("Client".to_string(), String::new())].into_iter().collect(),
            ..Default::default()
        });
        let api = ApiSurface {
            types: vec![crate::core::ir::TypeDef {
                name: "Client".to_string(),
                is_opaque: true,
                ..Default::default()
            }],
            enums: vec![crate::core::ir::EnumDef {
                name: "Mode".to_string(),
                has_serde: true,
                variants: vec![crate::core::ir::EnumVariant {
                    name: "Fast".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        for return_type in [
            TypeRef::Named("Mode".to_string()),
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        ] {
            let method = make_method("mode", vec![], return_type, false, false, None);
            let page = |owner| {
                render_method(
                    &method,
                    owner,
                    Language::Swift,
                    &config,
                    TEST_PREFIX,
                    TEST_CRATE_NAME,
                    &api,
                )
            };
            let doc = page("Client");
            assert!(doc.contains("func mode() throws -> "), "{doc}");
            assert!(doc.contains("let result = try "), "{doc}");
            // A type without a generated client class calls the bridge, which does not decode a map.
            if matches!(method.return_type, TypeRef::Map(..)) {
                let doc = page("Other");
                assert!(doc.contains("func mode() -> "), "{doc}");
            }
        }
    }

    #[test]
    fn swift_trait_bridge_callbacks_are_synchronous_but_ordinary_methods_stay_async() {
        use crate::core::config::TraitBridgeConfig;

        let mut config = ResolvedCrateConfig::default();
        for name in ["EmbeddingBackend", "RerankerBackend"] {
            config.push_trait_bridge(TraitBridgeConfig {
                trait_name: name.to_string(),
                ..Default::default()
            });
        }
        let embed = make_method(
            "embed",
            vec![make_param("texts", TypeRef::Vec(Box::new(TypeRef::String)), false)],
            TypeRef::String,
            true,
            false,
            Some("PluginError"),
        );
        let rerank = make_method("rerank", vec![], TypeRef::String, true, false, Some("PluginError"));
        let render = |method: &MethodDef, owner: &str, lang| {
            render_method(
                method,
                owner,
                lang,
                &config,
                TEST_PREFIX,
                TEST_CRATE_NAME,
                &ApiSurface::default(),
            )
        };
        for (method, owner, signature) in [
            (
                &embed,
                "EmbeddingBackend",
                "func embed(texts: [String]) throws -> String",
            ),
            (&rerank, "RerankerBackend", "func rerank() throws -> String"),
        ] {
            let doc = render(method, owner, Language::Swift);
            assert!(doc.contains(signature), "{doc}");
            assert!(!doc.contains("async throws"), "{doc}");
        }
        let ordinary = render(&embed, "EmbeddingClient", Language::Swift);
        assert!(ordinary.contains("async throws"), "{ordinary}");
        let other_language = render(&embed, "EmbeddingBackend", Language::Rust);
        assert!(other_language.contains("pub async fn"), "{other_language}");
    }

    fn make_adapter(name: &str, owner: &str, item_type: &str) -> AdapterConfig {
        AdapterConfig {
            name: name.to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: format!("sample_crate::{name}"),
            params: vec![AdapterParam {
                name: "req".to_string(),
                ty: "sample_crate::StreamRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: Some("String".to_string()),
            owner_type: Some(owner.to_string()),
            item_type: Some(item_type.to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: Some("sample_crate::StreamRequest".to_string()),
            skip_languages: vec![],
        }
    }

    /// ~keep Regression pin for the `stream_adapter_symbol` rewire in task #67: the old
    /// hand-rolled `format!("{prefix}_{owner}_{name}_start", ...)` and the shared
    /// `codegen::c_consumer::stream_adapter_symbol` produce the identical string for every
    /// owner/adapter-name shape configured today (see naming.rs's
    /// `type_component_agrees_with_the_streaming_backends_heck_conversion`), so this pins that
    /// the rewire really is a no-op rename, not a silent respelling.
    #[test]
    fn test_streaming_c_start_name_unchanged_by_the_stream_adapter_symbol_rewire() {
        let adapter = make_adapter("chat_stream", "DefaultClient", "ChatChunk");
        let method = make_method("chat_stream", vec![], TypeRef::Unit, false, false, None);
        let name = streaming_c_start_name(&adapter, &method, TEST_PREFIX);
        assert_eq!(name, "htm_default_client_chat_stream_start");
    }

    /// Same pin, for the `next`/`free` symbols `streaming_c_example` now derives through
    /// `stream_adapter_symbol` instead of an inline `format!`. `item_free` is deliberately
    /// left out of the rewire (a different symbol family, the item type's own destructor) and
    /// is asserted here unchanged too, so a future edit cannot "fix" it by accident.
    #[test]
    fn test_streaming_c_example_unchanged_by_the_stream_adapter_symbol_rewire() {
        let adapter = make_adapter("chat_stream", "DefaultClient", "ChatChunk");
        let method = make_method("chat_stream", vec![], TypeRef::Unit, false, false, None);
        let example = streaming_c_example(&adapter, &method, "DefaultClient", "ChatChunk", TEST_PREFIX);
        let expected = "HtmHandle stream = \
                         htm_default_client_chat_stream_start(instance, req);\n\
                         while (stream != NULL) {\n    \
                         HTMChatChunk *chunk = htm_default_client_chat_stream_next(stream);\n    \
                         if (chunk == NULL) {\n        break;\n    }\n    \
                         htm_chat_chunk_free(chunk);\n\
                         }\n\
                         htm_default_client_chat_stream_free(stream);";
        assert_eq!(example, expected);
    }

    /// The third surface in the "one symbol, three renderers" agreement -- the heading
    /// `render_method` prints for a C method must be the same `method_name` the signature
    /// (`signatures.rs`) and example (`examples.rs`) use. Pinned here rather than alongside
    /// the other two in `signatures/method_signatures.rs` because `render_method` is
    /// `pub(super)` to `language_pages` and is not reachable from that test module.
    #[test]
    fn test_render_method_heading_uses_the_same_c_symbol_as_signature_and_example() {
        let method = make_method(
            "convert",
            vec![make_param("options", TypeRef::Named("ParseOptions".to_string()), false)],
            TypeRef::Named("ConversionResult".to_string()),
            false,
            false,
            None,
        );
        let config = ResolvedCrateConfig::default();
        let doc = render_method(
            &method,
            "Converter",
            Language::C,
            &config,
            TEST_PREFIX,
            TEST_CRATE_NAME,
            &ApiSurface::default(),
        );
        let expected_symbol = method_name("Converter", &method.name, Language::C, TEST_PREFIX);
        assert_eq!(expected_symbol, "htm_converter_convert");
        assert!(
            doc.contains(&format!("###### {expected_symbol}()")),
            "heading must title the method with the same C symbol the signature and example \
             use: {doc}"
        );
    }

    /// Pins the shape from issue #441: a bare `<-chan Item` return is indistinguishable from a
    /// mid-stream error (a null next-chunk pointer means either), so the documented Go
    /// signature now shows the `<Recv><Method>Stream` accessor type (`Chan()`/`Err()`) alongside
    /// the starting method, not just the starting method's own return type.
    #[test]
    fn test_streaming_go_signature_documents_the_stream_accessor_type() {
        let adapter = make_adapter("chat_stream", "DefaultClient", "ChatChunk");
        let method = make_method(
            "chat_stream",
            vec![make_param("req", TypeRef::Named("StreamRequest".to_string()), false)],
            TypeRef::Unit,
            false,
            false,
            Some("String"),
        );
        let override_ = streaming_method_signature_override(
            &adapter,
            &method,
            "DefaultClient",
            "ChatChunk",
            Language::Go,
            TEST_PREFIX,
            TEST_CRATE_NAME,
        );
        let expected = "type DefaultClientChatStreamStream struct{ /* ... */ }\n\
                         func (s *DefaultClientChatStreamStream) Chan() <-chan ChatChunk\n\
                         func (s *DefaultClientChatStreamStream) Err() error\n\
                         \n\
                         func (o *DefaultClient) ChatStream(req StreamRequest) (<-chan ChatChunk, error)\n\
                         func (o *DefaultClient) ChatStreamWithErr(req StreamRequest) \
                         (*DefaultClientChatStreamStream, error)\n\
                         func (o *DefaultClient) ChatStreamWithContext(ctx context.Context, req StreamRequest) \
                         (*DefaultClientChatStreamStream, error)";
        assert_eq!(override_.signature.as_deref(), Some(expected));
    }

    /// A documented example that ranges the raw channel and never reads the error accessor
    /// teaches exactly the bug issue #441 fixes -- a mid-stream failure looks identical to a
    /// clean end-of-stream. This pins that the generated example checks `stream.Err()` after
    /// the range loop closes.
    #[test]
    fn test_streaming_go_example_checks_err_after_ranging_chan() {
        let adapter = make_adapter("chat_stream", "DefaultClient", "ChatChunk");
        let method = make_method(
            "chat_stream",
            vec![make_param("req", TypeRef::Named("StreamRequest".to_string()), false)],
            TypeRef::Unit,
            false,
            false,
            Some("String"),
        );
        let config = ResolvedCrateConfig::default();
        let example = streaming_example(
            &config,
            &adapter,
            &method,
            "DefaultClient",
            "ChatChunk",
            Language::Go,
            TEST_PREFIX,
        );
        let expected = "stream, err := instance.ChatStreamWithContext(context.Background(), StreamRequest{})\n\
                         if err != nil {\n    return err\n}\n\
                         for chunk := range stream.Chan() {\n    fmt.Println(chunk)\n}\n\
                         if err := stream.Err(); err != nil {\n    return err\n}";
        assert_eq!(example, expected);
    }

    /// Second-copy parity guard. This page hand-builds the Go streaming shape as a `format!`
    /// string rather than rendering `streaming_method_signature.jinja` /
    /// `streaming_method_body.jinja` (`src/backends/go/templates/`) the way the Go backend
    /// does, so nothing forces the two to track each other if only one side is edited. This
    /// pins the one piece checkable from `src/docs` without reaching into `backends::go`
    /// internals: the receiver-type and method-name casing must match the exact
    /// `crate::codegen::naming` primitives `gen_streaming_method_wrapper`
    /// (`backends/go/gen_bindings/methods.rs`) calls -- `go_type_name(&typ.name)` (the owning
    /// type's *already-PascalCase* Rust name, with no `to_pascal_case` pre-step) and
    /// `to_go_name(&method.name)`. It does not, and cannot from here, confirm the emitted Go
    /// *shape* (struct + `Chan()`/`Err()` + start method) matches the real templates -- see the
    /// handback report for what closing that gap would require.
    #[test]
    fn test_streaming_go_receiver_and_method_naming_matches_backend_primitives() {
        let owner = "DefaultClient";
        let method_rust_name = "chat_stream";
        let adapter = make_adapter(method_rust_name, owner, "ChatChunk");
        let method = make_method(method_rust_name, vec![], TypeRef::Unit, false, false, None);

        let docs_receiver = type_name(owner, Language::Go, TEST_PREFIX);
        let backend_receiver = crate::codegen::naming::go_type_name(owner);
        assert_eq!(docs_receiver, backend_receiver);

        let docs_method = streaming_method_name(&adapter, &method, Language::Go, TEST_PREFIX);
        let backend_method = crate::codegen::naming::to_go_name(method_rust_name);
        assert_eq!(docs_method, backend_method);
    }
}
