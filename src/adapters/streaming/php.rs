use super::{call_args, core_let_bindings_cloned, php_stream_handle_name, source_type};
use crate::core::config::{AdapterConfig, ResolvedCrateConfig};

pub(super) fn gen_php_body(
    adapter: &AdapterConfig,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<(String, Option<String>)> {
    gen_php_body_through(adapter, config, "self.inner", "&self.inner")
}

/// [`gen_php_body`], calling the core through `receiver`, or `borrowed` for a qualified path.
pub(super) fn gen_php_body_through(
    adapter: &AdapterConfig,
    config: &ResolvedCrateConfig,
    receiver: &str,
    borrowed: &str,
) -> anyhow::Result<(String, Option<String>)> {
    let core_import = config.core_import_name();
    let item_type = source_type(adapter.item_type.as_deref().unwrap_or("()"), &core_import);
    let error_type = source_type(adapter.error_type.as_deref().unwrap_or("anyhow::Error"), &core_import);
    let handle = php_stream_handle_name(adapter);
    let namespace = crate::backends::php::naming::php_autoload_namespace(config);
    let function = crate::codegen::naming::abi_symbol_from_components([
        "alef_stream",
        adapter.owner_type.as_deref().unwrap_or(""),
        &adapter.name,
    ]);
    let context = crate::alef_context! {
        core_path => &adapter.core_path,
        core_call => crate::adapters::rust_callable::receiver_call(&adapter.core_path, receiver, borrowed, &call_args(adapter).join(", "))?,
        namespace => &namespace,
        function => &function,
        function_name => format!("{namespace}\\{function}"),
        class_name => format!("{namespace}\\{handle}"),
        handle => &handle,
        callbacks => crate::backends::php::routes_callbacks(),
        return_type => crate::backends::php::STREAM_RESULT_TYPE,
        stream_type => format!("futures_util::stream::BoxStream<'static, std::result::Result<{item_type}, {error_type}>>"),
        call_args => call_args(adapter).join(", "),
        let_bindings => core_let_bindings_cloned(adapter, &core_import),
    };
    let body = crate::backends::php::template_env::render("php_stream_body.rs.jinja", context.clone());
    let handle = crate::backends::php::template_env::render("php_stream_handle.rs.jinja", context);
    Ok((body.trim_end().to_string(), Some(handle.trim_end().to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::extras::{AdapterConfig, AdapterParam, AdapterPattern};
    use crate::core::config::resolved::ResolvedCrateConfig;

    fn streaming_adapter() -> AdapterConfig {
        AdapterConfig {
            name: "stream_items".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "stream_items".to_string(),
            params: vec![AdapterParam {
                name: "request".to_string(),
                ty: "StreamRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: Some("StreamError".to_string()),
            owner_type: Some("Engine".to_string()),
            item_type: Some("StreamItem".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: Some("sample_crate::StreamRequest".to_string()),
            skip_languages: Vec::new(),
        }
    }

    fn config() -> ResolvedCrateConfig {
        ResolvedCrateConfig {
            name: "sample-crate".to_string(),
            ..ResolvedCrateConfig::default()
        }
    }

    fn generated_handle() -> String {
        let handle = gen_php_body(&streaming_adapter(), &config())
            .expect("the streaming handle is generated")
            .1
            .expect("the PHP streaming adapter emits a handle");
        syn::parse_file(&handle).expect("the generated PHP stream handle is valid Rust");
        handle
    }

    /// The handle's `next()` must release the stream mutex before the blocking poll. Holding it
    /// across `WORKER_RUNTIME.block_on(stream.next())` makes `close()` wait for the next chunk,
    /// which deadlocks when the producer stalls.
    #[test]
    fn stream_next_releases_the_lock_before_the_blocking_poll() {
        let handle = generated_handle();
        let next = handle.split("pub fn next").nth(1).expect("the handle emits next()");
        let next = next.split("pub fn close").next().expect("next() precedes close()");
        let poll = next.find("block_on").expect("next() polls the stream");
        let before = &next[..poll];
        assert!(
            before.contains(".take()"),
            "the stream must be taken out of the mutex before the blocking poll:\n{next}"
        );
        assert!(
            !before.contains(".as_mut()"),
            "no guard may borrow the stream across the blocking poll:\n{next}"
        );
        let after = &next[poll..];
        assert!(
            after.contains("stream.lock()"),
            "the stream must be put back after the poll:\n{next}"
        );
        assert!(
            after.contains("*guard = Some(stream)"),
            "a successful poll must restore the stream for the next call:\n{next}"
        );
        assert!(
            after.contains("self.closed.load"),
            "the restore must be gated on the handle still being open:\n{next}"
        );
    }

    /// `close()` must be able to mark the handle closed while a poll is in flight, and the
    /// handle must carry that flag so `next()` cannot resurrect the dropped stream afterwards.
    #[test]
    fn close_marks_the_handle_closed_before_dropping_the_stream() {
        let handle = generated_handle();
        assert!(
            handle.contains("closed: std::sync::atomic::AtomicBool"),
            "the handle needs a closed flag for the close/next race:\n{handle}"
        );
        let close = handle.split("pub fn close").nth(1).expect("the handle emits close()");
        let mark = close
            .find("closed.store(true")
            .expect("close() must mark the handle closed");
        let drop = close.find("= None").expect("close() must drop the stream");
        assert!(
            mark < drop,
            "close() must publish the closed flag before dropping the stream:\n{close}"
        );
    }
}
