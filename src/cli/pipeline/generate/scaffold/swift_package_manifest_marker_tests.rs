use super::*;

const RENDERED_BODY: &str = "// swift-tools-version: 6.0\nimport PackageDescription\n\nlet package = Package(\n  \
                                  name: \"E2eSwift\"\n)\n";

fn rendered_package_swift() -> GeneratedFile {
    GeneratedFile {
        path: "test_apps/swift_e2e/Package.swift".into(),
        content: RENDERED_BODY.to_owned(),
        generated_header: true,
    }
}

/// A `Package.swift` already on disk with an out-of-band marker (the shape a hand-authored
/// `sync.text_replacements`-based workaround, or an earlier `alef adopt`, leaves behind)
/// converges to alef's own header on the first overwrite, and -- the actual regression --
/// keeps carrying a marker across every subsequent overwrite instead of losing it on the
/// first render that never itself added one.
#[test]
fn overwriting_a_marked_swift_package_manifest_preserves_its_marker_across_repeated_runs() {
    let temporary = tempfile::tempdir().expect("temporary directory");
    let base = temporary.path();
    let relative = std::path::Path::new("test_apps/swift_e2e/Package.swift");
    std::fs::create_dir_all(base.join("test_apps/swift_e2e")).expect("test_apps/swift_e2e directory");
    std::fs::write(
        base.join(relative),
        "// swift-tools-version: 6.0\n\
             // The first-party dependency pin below is managed by alef (sync.text_replacements); do not edit it \
             by hand.\n\
             // alef:hash:0000000000000000000000000000000000000000000000000000000000000000\n\
             import PackageDescription\n\n\
             let package = Package(\n  name: \"E2eSwift\"\n)\n",
    )
    .expect("seed a Package.swift carrying an out-of-band marker");

    for run in 1..=3 {
        let report =
            write_scaffold_files_report(&[rendered_package_swift()], base, true).expect("overwrite must succeed");
        assert_eq!(
            report.refused_paths.len(),
            0,
            "run {run}: an already-marked Package.swift must never be refused, {:?}",
            report.refused_paths
        );
        let on_disk = std::fs::read_to_string(base.join(relative)).expect("read Package.swift");
        assert!(
            on_disk.starts_with("// swift-tools-version: 6.0\n"),
            "run {run}: swift-tools-version must stay the literal first line, got:\n{on_disk}"
        );
        assert!(
            crate::core::hash::content_has_alef_marker(&on_disk),
            "run {run}: THE REGRESSION -- Package.swift lost its provenance marker on an \
                 authorised overwrite, which is exactly what re-freezes it out of every later \
                 `alef generate`:\n{on_disk}"
        );
    }
}
