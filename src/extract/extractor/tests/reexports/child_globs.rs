use super::*;

fn extract_files(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let sources: Vec<std::path::PathBuf> = files
        .iter()
        .map(|(name, content)| {
            let path = directory.path().join("src").join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("create source directory");
            std::fs::write(&path, content).expect("write source");
            path
        })
        .collect();
    let sources: Vec<&Path> = sources.iter().map(std::path::PathBuf::as_path).collect();
    let surface = extract(&sources, "sample", "0.1.0", None).expect("extract");
    let mut types: Vec<(String, String)> = surface.types.into_iter().map(|ty| (ty.name, ty.rust_path)).collect();
    types.sort();
    types
}

fn paths(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(name, path)| ((*name).to_string(), (*path).to_string()))
        .collect()
}

#[test]
fn a_child_glob_of_a_private_module_publishes_only_the_child_at_the_reexporting_module() {
    let inner = r#"
pub struct Unexported;
pub struct Named;

pub mod child {
    pub struct Exported;

    pub mod below {
        pub struct Deep;
    }
}
"#;
    let types = extract_files(&[
        (
            "lib.rs",
            "mod inner;\npub use inner::Named;\npub use inner::child::*;\n",
        ),
        ("inner.rs", inner),
    ]);

    assert_eq!(
        types,
        paths(&[
            ("Deep", "sample::below::Deep"),
            ("Exported", "sample::Exported"),
            ("Named", "sample::Named"),
        ])
    );
}

/// A child listed in `sources` ahead of the crate root is extracted on its own, then re-pathed
/// from what its parent re-exports.
#[test]
fn a_child_glob_keeps_the_path_of_a_public_module_listed_before_its_parent() {
    let types = extract_files(&[
        (
            "outer.rs",
            "pub struct Own;\npub mod child {\n    pub struct Inner;\n}\n",
        ),
        ("lib.rs", "pub mod outer;\npub use outer::child::*;\n"),
    ]);

    assert_eq!(
        types,
        paths(&[("Inner", "sample::outer::child::Inner"), ("Own", "sample::outer::Own")])
    );
}
