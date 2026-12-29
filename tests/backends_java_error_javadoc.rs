//! Javadoc for generated Java exceptions whose Rust documentation carries a fenced example.

use alef::codegen::error_gen::gen_java_error_types;
use alef::core::ir::{ErrorDef, ErrorVariant};

const DOC: &str = "Failures of the parser, e.g. from a `Result<Value>`.\n\n\
# Examples\n\n\
```no_run\n\
#[derive(Debug)]\n\
fn parse() -> sample::Result<Value> { None }\n\
```\n\n\
Returns Vec<Value> & more.";

fn files() -> Vec<(String, String)> {
    let error = ErrorDef {
        name: "Sample".to_string(),
        rust_path: "sample::Error".to_string(),
        doc: DOC.to_string(),
        variants: vec![ErrorVariant {
            name: "Parse".to_string(),
            is_unit: true,
            doc: DOC.to_string(),
            ..Default::default()
        }],
        exception_base: None,
        original_rust_path: String::new(),
        methods: Vec::new(),
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    gen_java_error_types(&error, "dev.sample", "Root")
}

#[test]
fn fenced_rust_examples_are_rendered_as_escaped_code_blocks() {
    let files = files();
    assert_eq!(files.len(), 2);
    for (class, content) in files {
        assert!(
            content.contains(
                " * <pre><code>\n * #[derive(Debug)]\n * fn parse() -&gt; sample::Result&lt;Value&gt; { None }\n * </code></pre>\n"
            ),
            "{class}:\n{content}"
        );
        assert!(!content.contains("```"), "{class}:\n{content}");
        assert!(content.contains("Value[] &amp; more"), "{class}:\n{content}");
    }
}

#[test]
#[ignore = "requires a JDK with javadoc on PATH"]
fn generated_exceptions_pass_doclint() {
    let root = tempfile::tempdir().expect("temporary directory");
    let package = root.path().join("dev/sample");
    std::fs::create_dir_all(&package).expect("package directory");
    std::fs::write(
        package.join("RootException.java"),
        "package dev.sample;\n\n/** Root. */\npublic class RootException extends Exception {\n\
         \x20 private static final long serialVersionUID = 1L;\n\n\
         \x20 /** Root.\n   * @param message text\n   */\n\
         \x20 public RootException(String message) { super(message); }\n\n\
         \x20 /** Root.\n   * @param message text\n   * @param cause cause\n   */\n\
         \x20 public RootException(String message, Throwable cause) { super(message, cause); }\n}\n",
    )
    .expect("root exception");
    let mut sources = vec![package.join("RootException.java")];
    for (class, content) in files() {
        let path = package.join(format!("{class}.java"));
        std::fs::write(&path, content).expect("generated class");
        sources.push(path);
    }
    let output = std::process::Command::new("javadoc")
        .args(["-quiet", "-Xdoclint:all,-missing", "-Xwerror", "-d"])
        .arg(root.path().join("docs"))
        .args(&sources)
        .output()
        .expect("run javadoc");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
