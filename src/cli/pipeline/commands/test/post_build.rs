//! Post-build steps of an `e2e` suite run by `alef test`.

use crate::core::backend::{BuildConfig, PostBuildStep};
use crate::core::config::Language;

/// Run one suite's post-build steps, then format what they rewrote.
///
/// Flutter Rust Bridge codegen writes its files in its own layout, and generation formats them
/// afterwards. Without the same pass a test run would leave the committed files rewritten. ~keep
pub(super) fn post_build_suite(
    lang: Language,
    bc: &BuildConfig,
    post_build: &mut dyn FnMut(Language, &BuildConfig) -> anyhow::Result<()>,
    format: &mut dyn FnMut(Language) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    post_build(lang, bc)?;
    if rewrites_rust_sources(bc) {
        format(lang)?;
    }
    Ok(())
}

/// True when post-build regenerates committed sources through Flutter Rust Bridge.
pub(super) fn rewrites_rust_sources(bc: &BuildConfig) -> bool {
    bc.post_build.iter().any(|step| {
        matches!(
            step,
            PostBuildStep::CarryFrbCfgGates { .. } | PostBuildStep::SaltFrbContentHash { .. }
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_config(step: PostBuildStep) -> BuildConfig {
        BuildConfig {
            tool: "cargo",
            crate_suffix: "-dart",
            build_dep: crate::core::backend::BuildDependency::None,
            post_build: vec![step],
        }
    }

    /// FRB writes `frb_generated.dart` in its own layout. `alef generate` formats it afterwards, so
    /// a test run that stops at codegen rewrites the committed file.
    #[test]
    fn a_post_build_that_rewrites_bindings_is_followed_by_the_generation_format_pass() {
        let salting = build_config(PostBuildStep::SaltFrbContentHash {
            salt_source_path: "rust/src/lib.rs".into(),
            rust_generated_path: "rust/src/frb_generated.rs".into(),
            dart_generated_path: "lib/src/frb_generated.dart".into(),
        });
        let staging = build_config(PostBuildStep::StageFfiLibrary);
        let events = std::cell::RefCell::new(Vec::new());
        for bc in [&salting, &staging] {
            post_build_suite(
                Language::Dart,
                bc,
                &mut |_, _| {
                    events.borrow_mut().push("post-build");
                    Ok(())
                },
                &mut |_| {
                    events.borrow_mut().push("format");
                    Ok(())
                },
            )
            .expect("post-build succeeds");
        }

        assert_eq!(events.into_inner(), vec!["post-build", "format", "post-build"]);
    }
}
