//! Test suite for alef-adapters crate covering all adapter patterns and languages.

use alef::adapters::build_adapter_bodies;
use alef::core::config::{AdapterConfig, AdapterParam, AdapterPattern, Language, NewAlefConfig, ResolvedCrateConfig};

/// Helper to create a minimal ResolvedCrateConfig with the given languages.
fn make_config(languages: Vec<Language>) -> ResolvedCrateConfig {
    let lang_strs: Vec<String> = languages.iter().map(|l| format!("\"{l}\"")).collect();
    let langs_toml = lang_strs.join(", ");
    let toml_str = format!(
        r#"
[workspace]
languages = [{langs_toml}]

[[crates]]
name = "test-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"
"#
    );
    let cfg: NewAlefConfig = toml::from_str(&toml_str).expect("valid toml");
    cfg.resolve().expect("resolve ok").remove(0)
}

fn two_streaming_adapters_on_one_owner() -> Vec<AdapterConfig> {
    vec![
        AdapterConfig {
            name: "crawl_stream".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "crawl_stream".to_string(),
            params: vec![AdapterParam {
                name: "req".to_string(),
                ty: "CrawlStreamRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: Some("CrawlError".to_string()),
            owner_type: Some("CrawlEngineHandle".to_string()),
            item_type: Some("CrawlEvent".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: Some("sample_crawler::CrawlStreamRequest".to_string()),

            skip_languages: vec![],
        },
        AdapterConfig {
            name: "batch_crawl_stream".to_string(),
            pattern: AdapterPattern::Streaming,
            core_path: "batch_crawl_stream".to_string(),
            params: vec![AdapterParam {
                name: "req".to_string(),
                ty: "BatchCrawlStreamRequest".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: Some("CrawlError".to_string()),
            owner_type: Some("CrawlEngineHandle".to_string()),
            item_type: Some("CrawlEvent".to_string()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: Some("sample_crawler::BatchCrawlStreamRequest".to_string()),

            skip_languages: vec![],
        },
    ]
}

#[path = "adapters_adapter_test/worker_stack.rs"]
mod worker_stack;

#[path = "adapters_adapter_test/stream_parameter_types.rs"]
mod stream_parameter_types;

#[path = "adapters_adapter_test/cases_1.rs"]
mod cases_1;

#[path = "adapters_adapter_test/cases_2.rs"]
mod cases_2;
