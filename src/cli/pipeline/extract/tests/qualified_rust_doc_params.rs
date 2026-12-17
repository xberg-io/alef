use super::{sanitize_unknown_types, strip_binding_excluded};

#[test]
fn qualified_rust_only_enum_sample_from_extraction_typechecks_with_an_ambiguous_short_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lib_rs = dir.path().join("lib.rs");
    let source = r#"
        pub mod one {
            #[cfg_attr(alef, alef(skip))]
            pub enum Policy { One }
        }

        pub mod two {
            #[cfg_attr(alef, alef(skip))]
            pub enum Policy { Two }
        }

        #[cfg_attr(alef, alef(skip))]
        pub fn choose(policy: two::Policy) {
            let _ = policy;
        }
        "#;
    std::fs::write(&lib_rs, source).expect("write fixture");

    let mut api =
        crate::extract::extractor::extract(&[lib_rs.as_path()], "sample", "0.0.0", None).expect("extract fixture");
    strip_binding_excluded(&mut api).expect("strip binding exclusions");
    sanitize_unknown_types(&mut api);

    let choose = api
        .functions
        .iter()
        .find(|function| function.name == "choose")
        .expect("choose function");
    assert_eq!(choose.params[0].original_type.as_deref(), Some("two::Policy"));

    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
        [workspace]
        languages = ["rust"]

        [[crates]]
        name = "sample"
        sources = ["src/lib.rs"]
        "#,
    )
    .expect("valid config");
    let config = config.resolve().expect("resolved config").remove(0);
    let files = crate::docs::generate_docs(&api, &config, &[crate::core::config::Language::Rust], "out")
        .expect("generate docs");
    let rust = files
        .iter()
        .find(|file| file.path.ends_with("api-rust.md"))
        .expect("Rust reference");
    let snippet = rust
        .content
        .split("```rust")
        .skip(1)
        .find(|block| block.contains("choose(") && block.contains(';'))
        .and_then(|block| block.split("```").next())
        .expect("choose example");
    assert!(
        snippet.contains("choose(two::Policy::Two);") || snippet.contains("choose(sample::two::Policy::Two);"),
        "qualified example must select the second enum: {snippet}"
    );

    let library = dir.path().join("libsample.rlib");
    let library_output = std::process::Command::new("rustc")
        .current_dir(dir.path())
        .args(["--edition=2024", "--crate-name", "sample", "--crate-type=lib"])
        .arg(&lib_rs)
        .arg("-o")
        .arg(&library)
        .output()
        .expect("run rustc for fixture library");
    assert!(
        library_output.status.success(),
        "fixture library must compile: {}",
        String::from_utf8_lossy(&library_output.stderr)
    );

    let main_rs = dir.path().join("main.rs");
    std::fs::write(&main_rs, format!("use sample::*;\nfn main() {{\n{snippet}\n}}\n"))
        .expect("write generated example");
    let example_output = std::process::Command::new("rustc")
        .current_dir(dir.path())
        .args(["--edition=2024"])
        .arg(&main_rs)
        .arg("--extern")
        .arg(format!("sample={}", library.display()))
        .arg("-o")
        .arg(dir.path().join("example"))
        .output()
        .expect("run rustc for generated example");
    assert!(
        example_output.status.success(),
        "generated Rust example must typecheck: {}\n{snippet}",
        String::from_utf8_lossy(&example_output.stderr)
    );
}

#[test]
fn skipped_tuple_param_renders_as_rust_syntax_after_extraction() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lib_rs = dir.path().join("lib.rs");
    std::fs::write(
        &lib_rs,
        r#"
        #[cfg_attr(alef, alef(skip))]
        pub fn record(entry: (String, u32)) {
            let _ = entry;
        }

        #[cfg_attr(alef, alef(skip))]
        pub fn record_many(entries: &[(String, u32)]) {
            let _ = entries;
        }

        #[cfg_attr(alef, alef(skip))]
        pub fn record_optional(entries: Option<&[(String, u32)]>) {
            let _ = entries;
        }
        "#,
    )
    .expect("write fixture");

    let mut api =
        crate::extract::extractor::extract(&[lib_rs.as_path()], "sample", "0.0.0", None).expect("extract fixture");
    strip_binding_excluded(&mut api).expect("strip binding exclusions");
    sanitize_unknown_types(&mut api);

    let record = api
        .functions
        .iter()
        .find(|function| function.name == "record")
        .expect("record function");
    assert!(record.binding_excluded);
    assert_eq!(record.params[0].original_type.as_deref(), Some("(String,u32)"));

    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
        [workspace]
        languages = ["rust"]

        [[crates]]
        name = "sample"
        sources = ["src/lib.rs"]
        "#,
    )
    .expect("valid config");
    let config = config.resolve().expect("resolved config").remove(0);
    let files = crate::docs::generate_docs(&api, &config, &[crate::core::config::Language::Rust], "out")
        .expect("generate docs");
    let rust = files
        .iter()
        .find(|file| file.path.ends_with("api-rust.md"))
        .expect("Rust reference");

    assert!(
        rust.content.contains("pub fn record(entry: (String, u32))"),
        "Rust docs must render the tuple type as Rust syntax; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains("pub fn record_many(entries: &[(String, u32)])"),
        "Rust docs must preserve borrowed tuple slices; got:\n{}",
        rust.content
    );
    assert!(
        rust.content
            .contains("pub fn record_optional(entries: Option<&[(String, u32)]>)"),
        "Rust docs must preserve optional borrowed tuple slices; got:\n{}",
        rust.content
    );
}

#[test]
fn qualified_named_leaves_inside_containers_survive_extraction_into_rust_docs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lib_rs = dir.path().join("lib.rs");
    std::fs::write(
        &lib_rs,
        r#"
        pub mod one {
            #[cfg_attr(alef, alef(skip))]
            pub enum Policy { One }
        }

        pub mod two {
            #[cfg_attr(alef, alef(skip))]
            pub enum Policy { Two }
        }

        #[cfg_attr(alef, alef(skip))]
        pub fn choose_many(policies: Vec<two::Policy>) {
            let _ = policies;
        }

        #[cfg_attr(alef, alef(skip))]
        pub fn choose_by_name(policies: std::collections::HashMap<String, two::Policy>) {
            let _ = policies;
        }
        "#,
    )
    .expect("write fixture");

    let mut api =
        crate::extract::extractor::extract(&[lib_rs.as_path()], "sample", "0.0.0", None).expect("extract fixture");
    strip_binding_excluded(&mut api).expect("strip binding exclusions");
    sanitize_unknown_types(&mut api);

    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
        [workspace]
        languages = ["rust"]

        [[crates]]
        name = "sample"
        sources = ["src/lib.rs"]
        "#,
    )
    .expect("valid config");
    let config = config.resolve().expect("resolved config").remove(0);
    let files = crate::docs::generate_docs(&api, &config, &[crate::core::config::Language::Rust], "out")
        .expect("generate docs");
    let rust = files
        .iter()
        .find(|file| file.path.ends_with("api-rust.md"))
        .expect("Rust reference");

    assert!(
        rust.content.contains("pub fn choose_many(policies: Vec<two::Policy>)"),
        "Rust docs must preserve qualified vector leaves; got:\n{}",
        rust.content
    );
    assert!(
        rust.content
            .contains("pub fn choose_by_name(policies: std::collections::HashMap<String, two::Policy>)"),
        "Rust docs must preserve qualified map leaves; got:\n{}",
        rust.content
    );
}

#[test]
fn generic_trait_and_impl_method_returns_render_full_source_types_on_rust_docs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lib_rs = dir.path().join("lib.rs");
    std::fs::write(
        &lib_rs,
        r#"
        pub struct Loop;
        pub struct Request;
        pub struct Response;
        pub struct ReactorError;

        pub trait Reactor {
            fn poll_ready(&mut self) -> Poll<Result<(), ReactorError>>;
            fn call(&mut self, req: Request) -> impl Future<Output = Result<Response, ReactorError>> + Send;
        }

        impl Reactor for Loop {
            fn poll_ready(&mut self) -> Poll<Result<(), ReactorError>> {
                unimplemented!()
            }

            fn call(&mut self, req: Request) -> impl Future<Output = Result<Response, ReactorError>> + Send {
                unimplemented!()
            }
        }
        "#,
    )
    .expect("write fixture");

    let mut api =
        crate::extract::extractor::extract(&[lib_rs.as_path()], "sample", "0.0.0", None).expect("extract fixture");
    strip_binding_excluded(&mut api).expect("strip binding exclusions");
    sanitize_unknown_types(&mut api);

    for owner in ["Reactor", "Loop"] {
        let typ = api
            .types
            .iter()
            .find(|typ| typ.name == owner)
            .unwrap_or_else(|| panic!("{owner} not extracted"));
        let poll_ready = typ
            .methods
            .iter()
            .find(|method| method.name == "poll_ready")
            .expect("poll_ready method");
        assert_eq!(
            poll_ready.original_return_type.as_deref(),
            Some("Poll<Result<(),ReactorError>>"),
            "{owner}::poll_ready must retain its full generic return type"
        );
        let call = typ
            .methods
            .iter()
            .find(|method| method.name == "call")
            .expect("call method");
        assert_eq!(
            call.original_return_type.as_deref(),
            Some("impl Future<Output = Result<Response,ReactorError>> + Send"),
            "{owner}::call must retain its impl-Trait return type"
        );
    }

    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
        [workspace]
        languages = ["rust"]

        [[crates]]
        name = "sample"
        sources = ["src/lib.rs"]
        "#,
    )
    .expect("valid config");
    let config = config.resolve().expect("resolved config").remove(0);
    let files = crate::docs::generate_docs(&api, &config, &[crate::core::config::Language::Rust], "out")
        .expect("generate docs");
    let rust = files
        .iter()
        .find(|file| file.path.ends_with("api-rust.md"))
        .expect("Rust reference");

    assert!(
        rust.content
            .contains("pub fn poll_ready(&mut self) -> Poll<Result<(), ReactorError>>"),
        "Rust method signatures must restore the full Poll return type; got:\n{}",
        rust.content
    );
    assert!(
        rust.content
            .matches("**Returns:** `Poll<Result<(), ReactorError>>`")
            .count()
            >= 2,
        "both trait and impl Returns lines must restore the full Poll return type; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains(
            "pub fn call(&mut self, req: Request) -> impl Future<Output = Result<Response, ReactorError>> + Send"
        ),
        "Rust method signatures must restore the full impl-Future return type; got:\n{}",
        rust.content
    );
    assert!(
        rust.content
            .contains("**Returns:** `impl Future<Output = Result<Response, ReactorError>> + Send`"),
        "Rust Returns lines must restore the full impl-Future return type; got:\n{}",
        rust.content
    );
    assert!(
        !rust.content.contains("**Returns:** `Poll`") && !rust.content.contains("**Returns:** `Future`"),
        "the lowered generic return wrapper must not reach the Rust reference; got:\n{}",
        rust.content
    );
}

#[test]
fn impl_trait_and_bytes_parameter_source_types_render_on_rust_docs_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lib_rs = dir.path().join("lib.rs");
    std::fs::write(
        &lib_rs,
        r#"
        pub struct ExtractInputWithOptions;
        pub struct ExtractionResult;
        pub struct ExtractionConfig;
        pub struct OcrConfig;
        pub struct ExtractedDocument;
        pub struct ExtractionError;

        pub async fn extract_batch_streaming(
            inputs: Vec<ExtractInputWithOptions>,
            config: &ExtractionConfig,
            on_item: impl FnMut(ExtractionResult) + Send + 'static,
        ) -> Result<(), ExtractionError> {}

        pub async fn encode_shared(shared: Arc<Vec<u8>>) -> Result<Vec<u8>, ExtractionError> {}

        pub trait OcrBackend {
            async fn process_image_owned(
                &self,
                image_bytes: bytes::Bytes,
                config: &OcrConfig,
            ) -> Result<ExtractedDocument, ExtractionError>;
        }
        "#,
    )
    .expect("write fixture");

    let mut api =
        crate::extract::extractor::extract(&[lib_rs.as_path()], "sample", "0.0.0", None).expect("extract fixture");
    strip_binding_excluded(&mut api).expect("strip binding exclusions");
    sanitize_unknown_types(&mut api);

    let batch = api
        .functions
        .iter()
        .find(|function| function.name == "extract_batch_streaming")
        .expect("extract_batch_streaming function");
    assert_eq!(
        batch.params[2].original_type.as_deref(),
        Some("impl FnMut(ExtractionResult) + Send + 'static"),
        "the impl-FnMut parameter must record its source type"
    );
    let encode = api
        .functions
        .iter()
        .find(|function| function.name == "encode_shared")
        .expect("encode_shared function");
    assert_eq!(
        encode.params[0].original_type.as_deref(),
        Some("Arc<Vec<u8>>"),
        "the Arc<Vec<u8>> parameter must record its source type"
    );
    let ocr = api
        .types
        .iter()
        .find(|typ| typ.name == "OcrBackend")
        .expect("OcrBackend trait");
    let process_image = ocr
        .methods
        .iter()
        .find(|method| method.name == "process_image_owned")
        .expect("process_image_owned method");
    assert_eq!(
        process_image.params[0].original_type.as_deref(),
        Some("bytes::Bytes"),
        "the bytes::Bytes method parameter must record its source type"
    );

    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
        [workspace]
        languages = ["python", "rust"]

        [[crates]]
        name = "sample"
        sources = ["src/lib.rs"]
        "#,
    )
    .expect("valid config");
    let config = config.resolve().expect("resolved config").remove(0);
    let files = crate::docs::generate_docs(
        &api,
        &config,
        &[
            crate::core::config::Language::Python,
            crate::core::config::Language::Rust,
        ],
        "out",
    )
    .expect("generate docs");
    let rust = files
        .iter()
        .find(|file| file.path.ends_with("api-rust.md"))
        .expect("Rust reference");
    let python = files
        .iter()
        .find(|file| file.path.ends_with("api-python.md"))
        .expect("Python reference");

    assert!(
        rust.content.contains(
            "pub async fn extract_batch_streaming(inputs: Vec<ExtractInputWithOptions>, config: &ExtractionConfig, on_item: impl FnMut(ExtractionResult) + Send + 'static) -> Result<(), ExtractionError>"
        ),
        "Rust signature must print the source impl-FnMut parameter; got:\n{}",
        rust.content
    );
    assert!(
        rust.content
            .contains("| `on_item` | `impl FnMut(ExtractionResult) + Send + 'static` | Yes |"),
        "Rust parameter table must print the source impl-FnMut parameter; got:\n{}",
        rust.content
    );
    assert!(
        rust.content
            .contains("pub async fn encode_shared(shared: Arc<Vec<u8>>) -> Result<Vec<u8>, ExtractionError>"),
        "Rust signature must print the source Arc<Vec<u8>> parameter; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains("| `shared` | `Arc<Vec<u8>>` | Yes |"),
        "Rust parameter table must print the source Arc<Vec<u8>> parameter; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains(
            "pub async fn process_image_owned(&self, image_bytes: bytes::Bytes, config: &OcrConfig) -> Result<ExtractedDocument, ExtractionError>"
        ),
        "Rust method signature must print the source bytes::Bytes parameter; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains("| `image_bytes` | `bytes::Bytes` | Yes |"),
        "Rust parameter table must print the source bytes::Bytes parameter; got:\n{}",
        rust.content
    );
    assert!(
        !rust.content.contains("| `on_item` | `FnMut` |")
            && !rust.content.contains("| `image_bytes` | `Vec<u8>` |")
            && !rust.content.contains("| `shared` | `Vec<u8>` |"),
        "lowered IR parameter types must not reach the Rust reference; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains("encode_shared(Arc::new(vec![100, 97, 116, 97]))"),
        "the Arc<Vec<u8>> example must construct the wrapper, not emit a byte literal; got:\n{}",
        rust.content
    );
    assert!(
        rust.content.contains("bytes::Bytes::from(vec![100, 97, 116, 97])"),
        "the bytes::Bytes example must construct Bytes, not emit a byte literal; got:\n{}",
        rust.content
    );
    assert!(
        !rust.content.contains("encode_shared(b\"data\")") && !rust.content.contains("process_image_owned(b\"data\""),
        "wrapper-authored examples must not pass inner byte literals to wrapped signatures; got:\n{}",
        rust.content
    );
    assert!(
        python.content.contains("on_item: str") && python.content.contains("shared: bytes"),
        "binding docs must keep rendering mapped parameter types; got:\n{}",
        python.content
    );
    assert!(
        !python.content.contains("impl FnMut") && !python.content.contains("Arc<Vec<u8>>"),
        "Rust-only source parameter types must not leak into binding docs; got:\n{}",
        python.content
    );
}
