use alef::backends::dart::DartBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::NewAlefConfig;
use quote::ToTokens;
use std::path::Path;

const CORE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub size: usize,
    pub optional: Option<usize>,
    pub values: Vec<usize>,
    pub named: std::collections::HashMap<String, usize>,
    pub offset: isize,
}
pub fn echo_size(value: usize) -> usize { value }
pub fn echo_optional(value: Option<usize>) -> Option<usize> { value }
pub fn echo_values(values: Vec<usize>) -> Vec<usize> { values }
pub fn echo_offset(value: isize) -> isize { value }
pub fn echo_limits(limits: Limits) -> Limits { limits }

pub struct Store { sizes: Vec<usize> }
impl Store {
    pub fn count(&self) -> usize { self.sizes.len() }
    pub fn first(&self) -> Option<usize> { self.sizes.first().copied() }
    pub fn all(&self) -> Vec<usize> { self.sizes.clone() }
}
"#;

fn generated(root: &Path) -> Vec<GeneratedFile> {
    generated_with(root, "")
}

fn generated_with(root: &Path, dart_config: &str) -> Vec<GeneratedFile> {
    let source = root.join("core/src/lib.rs");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, CORE).unwrap();
    let api = alef::extract::extractor::extract(&[&source], "size-sample", "1.0.0", None).unwrap();
    assert_eq!(api.functions.len(), 5);
    let manifest =
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n";
    let config: NewAlefConfig = toml::from_str(&format!("{manifest}{dart_config}")).unwrap();
    let config = config.resolve().unwrap().remove(0);
    DartBackend.generate_bindings(&api, &config).unwrap()
}

fn emitted(suffix: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    generated(directory.path())
        .into_iter()
        .find(|file| file.path.ends_with(suffix))
        .unwrap()
        .content
}

#[test]
fn should_mirror_usize_fields_as_u64_and_keep_isize_signed() {
    let parsed = syn::parse_file(&emitted("rust/src/lib.rs")).unwrap();
    let record = parsed
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(item) if item.ident == "Limits" => Some(item),
            _ => None,
        })
        .unwrap();
    let types = record
        .fields
        .iter()
        .map(|field| field.ty.to_token_stream().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        types,
        [
            "u64",
            "Option < u64 >",
            "Vec < u64 >",
            "std :: collections :: HashMap < String , u64 >",
            "i64",
        ]
    );
}

#[test]
fn should_carry_usize_arguments_and_results_as_u64_and_check_them_on_the_way_in() {
    let source = emitted("rust/src/lib.rs");
    let parsed = syn::parse_file(&source).unwrap();
    let mut checked = 0;
    for item in &parsed.items {
        let syn::Item::Fn(item) = item else { continue };
        let expected = match item.sig.ident.to_string().as_str() {
            "echo_size" => "u64",
            "echo_optional" => "Option < u64 >",
            "echo_values" => "Vec < u64 >",
            "echo_offset" => "i64",
            _ => continue,
        };
        let syn::FnArg::Typed(argument) = item.sig.inputs.first().unwrap() else {
            panic!("free argument")
        };
        assert_eq!(argument.ty.to_token_stream().to_string(), expected);
        let body = item.block.to_token_stream().to_string().replace(' ', "");
        let target = if expected == "i64" { "isize" } else { "usize" };
        assert!(body.contains(&format!("{target}::try_from")), "{body}");
        checked += 1;
    }
    assert_eq!(checked, 4);
}

#[test]
fn should_type_the_dart_facade_with_bigint_for_usize_and_int_for_isize() {
    let facade = emitted("lib/src/size_sample.dart");
    assert!(facade.contains("BigInt value"), "{facade}");
    assert!(facade.contains("BigInt? value"), "{facade}");
    assert!(facade.contains("Uint64List values"), "{facade}");
    assert!(facade.contains("int value"), "{facade}");
}

#[test]
fn should_widen_usize_results_of_opaque_methods() {
    let source = emitted("rust/src/lib.rs")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("");
    for conversion in ["vasu64", "v.map(|x|xasu64)", "v.into_iter().map(|x|xasu64)"] {
        assert!(source.contains(conversion), "missing {conversion}: {source}");
    }
}

#[test]
fn should_keep_usize_an_int_in_the_dart_ffi_style() {
    let directory = tempfile::tempdir().unwrap();
    let files = generated_with(directory.path(), "[crates.dart]\nstyle = \"ffi\"\n");
    let dart = files.iter().map(|file| file.content.as_str()).collect::<String>();
    assert!(dart.contains("int size"), "{dart}");
    assert!(!dart.contains("BigInt"), "{dart}");
}

#[test]
fn should_build_a_recorded_usize_constructor_default_in_dart() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(
        &source,
        r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
#[alef(legacy_constructor_fields = ["enabled"])]
pub struct Options { pub enabled: bool, pub limit: usize }
impl Default for Options { fn default() -> Self { Self { enabled: false, limit: 7 } } }
pub fn run(options: Options) -> usize { options.limit }
"#,
    )
    .unwrap();
    let api = alef::extract::extractor::extract(&[&source], "size-sample", "1.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    let files = DartBackend
        .generate_bindings(&api, &config.resolve().unwrap().remove(0))
        .unwrap();
    let mirror = &files
        .iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap()
        .content;
    let frb_class = "class Options {\n  final BigInt limit;\n\n  const Options({\n    required this.enabled,\n    required this.limit,\n  });\n}\n";
    let rewritten = alef::backends::dart::apply_constructor_defaults(frb_class, mirror).unwrap();
    assert!(rewritten.contains("limit = limit ?? BigInt.from(7)"), "{rewritten}");
}
