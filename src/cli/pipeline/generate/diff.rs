use super::normalization::{format_rust_content, normalize_content, normalize_whitespace};
use crate::core::backend::GeneratedFile;
use crate::core::config::Language;
use crate::core::hash;
use rayon::prelude::*;
use std::path::Path;

/// Diff generated files against what's on disk.
///
/// For Rust files, both sides are formatted with rustfmt before comparison.
/// For all files, whitespace is normalized (trailing whitespace stripped,
/// trailing newline ensured) so that formatter-only diffs are ignored.
pub fn diff_files(files: &[(Language, Vec<GeneratedFile>)], base_dir: &Path) -> anyhow::Result<Vec<String>> {
    diff_files_inner(files, base_dir, &[], "")
}

/// [`diff_files`] with the workspace's `[[workspace.sync.text_replacements]]` rules applied to
/// the rendered side, matching what `alef generate` does after writing.
///
/// The writer's post-write `sync_versions` pass applies these rules to every glob-matched file,
/// so a preview that compares disk against the raw backend render reports permanent diffs for
/// exactly the files a real generate would rewrite and then consider current. The rules live in
/// `alef.toml`, not in the backend output, so the caller has to supply the resolved config. ~keep
pub fn diff_files_with_sync(
    files: &[(Language, Vec<GeneratedFile>)],
    base_dir: &Path,
    config: &crate::core::config::ResolvedCrateConfig,
) -> anyhow::Result<Vec<String>> {
    let replacements = config
        .sync
        .as_ref()
        .map_or(&[][..], |sync| sync.text_replacements.as_slice());
    let version = config.resolved_version().unwrap_or_default();
    diff_files_inner(files, base_dir, replacements, &version)
}

fn diff_files_inner(
    files: &[(Language, Vec<GeneratedFile>)],
    base_dir: &Path,
    sync_replacements: &[crate::core::config::TextReplacement],
    version: &str,
) -> anyhow::Result<Vec<String>> {
    let all_items: Vec<_> = files
        .iter()
        .flat_map(|(lang, lang_files)| lang_files.iter().map(move |f| (*lang, f)))
        .collect();

    let diffs: Vec<String> = all_items
        .par_iter()
        .filter_map(|(lang, file)| {
            let full_path = base_dir.join(&file.path);
            // Binary output is compared as bytes or not at all. `read_to_string` fails on a
            // jar and `unwrap_or_default()` turns that failure into an empty string, which
            // then differs from the base64 `file.content` no matter what is on disk -- so
            // every repo with a kotlin-android target reported `gradle-wrapper.jar` as
            // pending on every run, forever, and `alef diff --exit-code` could never
            // return 0. A permanently un-actionable diff entry is worse than none: it
            // teaches the reader to skim past the list where real drift appears. ~keep
            if super::binary::is_base64_binary_output(&file.path) {
                let matches = super::binary::decode_base64_binary(&file.path, &file.content)
                    .ok()
                    .zip(std::fs::read(&full_path).ok())
                    .is_some_and(|(generated, on_disk)| generated == on_disk);
                return (!matches).then(|| format!("[{lang}] {}", file.path.display()));
            }
            let existing = std::fs::read_to_string(&full_path).unwrap_or_default();
            let is_rust = file.path.extension().is_some_and(|ext| ext == "rs");
            let generated_content = if file.generated_header
                && file.path.extension().is_some_and(|extension| extension == "toml")
                && !existing.is_empty()
            {
                super::scaffold::merge_managed_toml_preview(&existing, &file.content, base_dir, &file.path)
                    .unwrap_or_else(|_| file.content.clone())
            } else {
                file.content.clone()
            };
            // The preview seeds from the on-disk document, so it carries that file's
            // `# alef:hash:` line while the disk side below is stripped of it. Both sides must be
            // hash-free, or every managed TOML is reported as pending forever, which is how
            // `alef diff --exit-code` becomes permanently red. ~keep
            let generated_content = hash::strip_hash_line(&generated_content);
            let generated = normalize_content(base_dir, &file.path, &generated_content);
            let generated = if file.generated_header {
                super::write::ensure_generated_header(&file.path, &generated)
            } else {
                generated
            };
            // Apply the same post-generation sync pass `alef generate` runs after writing, so a
            // file whose only difference is a configured `text_replacements` entry is not a
            // pending change. Rules are already path-scoped by their own globs. ~keep
            let generated = crate::cli::pipeline::apply_sync_text_replacements_to_rendered(
                &generated,
                &file.path,
                base_dir,
                sync_replacements,
                version,
            );
            let on_disk = if is_rust {
                format_rust_content(base_dir, &full_path, &existing)
            } else {
                existing
            };
            let on_disk_body = hash::strip_hash_line(&on_disk);
            if normalize_whitespace(&on_disk_body) != normalize_whitespace(&generated) {
                Some(format!("[{lang}] {}", file.path.display()))
            } else {
                None
            }
        })
        .collect();

    Ok(diffs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::backend::GeneratedFile;
    use base64::Engine;

    const WRAPPER_BYTES: &[u8] = &[0x50, 0x4b, 0x03, 0x04, 0x00, 0xff, 0xfe, 0x01];
    const JAR_PATH: &str = "packages/kotlin-android/gradle/wrapper/gradle-wrapper.jar";

    fn jar_output(content: String) -> Vec<(Language, Vec<GeneratedFile>)> {
        vec![(
            Language::KotlinAndroid,
            vec![GeneratedFile {
                path: std::path::PathBuf::from(JAR_PATH),
                content,
                generated_header: false,
            }],
        )]
    }

    fn seed_jar(base: &Path, bytes: &[u8]) {
        let full = base.join(JAR_PATH);
        std::fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        std::fs::write(&full, bytes).expect("seed jar");
    }

    /// The permanent false positive. A jar whose bytes on disk are exactly what alef would
    /// write is not a pending change, and reporting it as one on every run in every repo is
    /// an entry nobody can ever act on -- which is how the entries that *do* matter, listed
    /// right beside it, stop being read. ~keep
    #[test]
    fn a_binary_output_matching_its_generated_bytes_reports_no_diff() {
        let dir = tempfile::tempdir().expect("tempdir");
        let encoded = base64::engine::general_purpose::STANDARD.encode(WRAPPER_BYTES);
        seed_jar(dir.path(), WRAPPER_BYTES);

        let diffs = diff_files(&jar_output(encoded), dir.path()).expect("diff");

        assert_eq!(diffs, Vec::<String>::new(), "an unchanged jar must not be reported");
    }

    /// A managed TOML's diff preview is seeded from the on-disk document, so it carries that
    /// file's `# alef:hash:` line; comparing it to a hash-stripped disk side reported every
    /// managed TOML as pending on every run. ~keep
    #[test]
    fn a_managed_toml_that_matches_its_generated_content_reports_no_diff() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = "crates/thing/Cargo.toml";
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        let header = "# This file is auto-generated by alef — DO NOT EDIT.\n# To regenerate: alef generate\n# To verify freshness: alef verify\n";
        let body = "[package]\nname = \"thing\"\nversion = \"0.1.0\"\n";
        std::fs::write(&full, format!("{header}# alef:hash:0000000000000000\n{body}")).expect("seed toml");

        let files = vec![(
            Language::Rust,
            vec![GeneratedFile {
                path: std::path::PathBuf::from(path),
                content: body.to_string(),
                generated_header: true,
            }],
        )];

        let diffs = diff_files(&files, dir.path()).expect("diff");

        assert_eq!(
            diffs,
            Vec::<String>::new(),
            "a managed TOML identical to its generated content must not be reported as pending"
        );
    }

    /// A config carrying one `[[workspace.sync.text_replacements]]` rule, matching the surface
    /// `alef generate` applies after writing. ~keep
    fn sync_replacement_config(path: &str) -> crate::core::config::ResolvedCrateConfig {
        let cfg: crate::core::config::NewAlefConfig = toml::from_str(&format!(
            r#"
[workspace]
languages = ["rust"]

[[workspace.sync.text_replacements]]
path = "{path}"
search = "old"
replace = "new"

[[crates]]
name = "sample"
sources = ["src/lib.rs"]
"#
        ))
        .expect("valid config");
        cfg.resolve().expect("resolvable").remove(0)
    }

    /// `alef diff` previews what `alef generate` would change. The writer applies
    /// `sync.text_replacements` after writing, so a file whose only disk difference is that
    /// applied rule is not a pending change. The plain `diff_files` call beside it is the
    /// negative control: before the fix it reported this exact file, which is the bug. ~keep
    #[test]
    fn a_file_changed_only_by_a_configured_sync_replacement_reports_no_diff() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = "lib.rs";
        let file = GeneratedFile {
            path: std::path::PathBuf::from(path),
            content: "pub fn greet() -> &'static str { \"old\" }\n".to_owned(),
            generated_header: true,
        };
        let rendered = crate::cli::commands::adopt::managed_outputs(std::slice::from_ref(&file), dir.path())
            .pop()
            .expect("one managed output")
            .content;
        std::fs::write(dir.path().join(path), rendered.replace("\"old\"", "\"new\"")).expect("seed post-sync bytes");
        let files = vec![(Language::Rust, vec![file])];

        let diffs = diff_files_with_sync(&files, dir.path(), &sync_replacement_config(path)).expect("diff");

        assert_eq!(
            diffs,
            Vec::<String>::new(),
            "a file whose only change is the writer's configured sync.text_replacements pass is not pending"
        );
        assert!(
            !diff_files(&files, dir.path()).expect("diff").is_empty(),
            "the negative control must prove the raw render comparison reported this file before the fix"
        );
    }

    /// The paired positive control: the fix must not be "never report binaries", which would
    /// pass the assertion above while examining nothing. ~keep
    #[test]
    fn a_binary_output_differing_from_its_generated_bytes_is_reported() {
        let dir = tempfile::tempdir().expect("tempdir");
        let encoded = base64::engine::general_purpose::STANDARD.encode(WRAPPER_BYTES);
        seed_jar(dir.path(), &[0x50, 0x4b, 0x03, 0x04]);

        let diffs = diff_files(&jar_output(encoded), dir.path()).expect("diff");

        assert_eq!(
            diffs,
            vec![format!("[kotlin_android] {JAR_PATH}")],
            "a jar whose bytes differ from alef's is a real pending change"
        );
    }
}
