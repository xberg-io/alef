//! The Swift reference documents each trait bridge callback as the generated protocol declares it.

use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;

const SOURCE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Input { pub text: String }

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Document { pub text: String }

#[derive(Debug, thiserror::Error)]
pub enum PluginError { #[error("failed")] Failed }

pub trait DocumentExtractor: Send + Sync {
    fn extract(&self, input: Input, max_pages: Option<u32>) -> Result<Document, PluginError>;
    async fn warm_up(&self) -> Result<(), PluginError>;
    fn processing_stage(&self) -> String;
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct NodeContext { pub depth: u32 }

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum VisitResult { Continue, Skip }

pub trait HtmlVisitor: Send {
    fn visit_text(&mut self, ctx: &NodeContext, text: &str) -> VisitResult { VisitResult::Continue }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options { pub visitor: Option<String> }
"#;

const CONFIG: &str = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "DocumentExtractor"
register_fn = "register_document_extractor"
registry_getter = "sample::registry"

[[crates.trait_bridges]]
trait_name = "HtmlVisitor"
type_alias = "VisitorHandle"
param_name = "visitor"
bind_via = "options_field"
options_type = "Options"
options_field = "visitor"
result_type = "VisitResult"
"#;

fn fixture() -> (ApiSurface, ResolvedCrateConfig) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, SOURCE).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extract");
    let config: NewAlefConfig = toml::from_str(CONFIG).expect("config");
    (api, config.resolve().expect("resolved config").remove(0))
}

/// The requirements of every `public protocol ... {` block in the generated Swift.
fn protocol_requirements(api: &ApiSurface, config: &ResolvedCrateConfig, method: &str) -> String {
    let files = SwiftBackend.generate_bindings(api, config).expect("generate");
    files
        .iter()
        .flat_map(|file| file.content.lines())
        .map(str::trim)
        .find(|line| line.starts_with(&format!("func {method}(")) && !line.ends_with('{'))
        .unwrap_or_else(|| panic!("no protocol requirement for {method}"))
        .to_string()
}

#[test]
fn swift_reference_repeats_the_generated_protocol_requirements() {
    let (api, config) = fixture();
    let docs = alef::docs::generate_docs(&api, &config, &[Language::Swift], "docs").expect("docs");
    let page = &docs
        .iter()
        .find(|file| file.path.ends_with("api-swift.md"))
        .expect("Swift page")
        .content;

    for method in ["extract", "warmUp", "processingStage", "visitText"] {
        let requirement = protocol_requirements(&api, &config, method);
        assert!(page.contains(&requirement), "missing `{requirement}`:\n{page}");
    }
    assert!(
        page.contains("try documentExtractor.extract(input: input, maxPages: maxPages)"),
        "{page}"
    );
    assert!(page.contains("htmlVisitor.visitText(ctx, text)"), "{page}");
    assert!(page.contains("| `input` | `String` | Yes |"), "{page}");
    assert!(page.contains("| `maxPages` | `UInt32?` | Yes |"), "{page}");
}
