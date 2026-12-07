//! Unit coverage for [`apply_sync_text_replacements_to_rendered`], the docs stage's in-memory
//! application of `[[workspace.sync.text_replacements]]`.
//!
//! The end-to-end wiring (`alef docs` writes the corrected page, a second run reproduces it,
//! `alef verify`'s render agrees) is covered by
//! `bin_cli::core_commands::verify::docs_drift_tests::a_committed_sync_text_replacement_survives_alef_docs_and_verifies_clean`;
//! these pin the shared step's rule-matching semantics against `sync-versions`'.

use crate::cli::pipeline::version_text::apply_sync_text_replacements_to_rendered;
use crate::core::config::TextReplacement;

fn rule(path: &str, search: &str, replace: &str) -> TextReplacement {
    TextReplacement {
        path: path.to_string(),
        search: search.to_string(),
        replace: replace.to_string(),
    }
}

fn apply(content: &str, rendered: &str, rules: &[TextReplacement], version: &str) -> String {
    apply_sync_text_replacements_to_rendered(
        content,
        std::path::Path::new(rendered),
        std::path::Path::new("/workspace"),
        rules,
        version,
    )
}

#[test]
fn applies_a_rule_matching_the_rendered_page_and_expands_the_version_placeholder() {
    let rules = [rule(
        "docs/reference/api-*.md",
        r"Page limit: \d+",
        "Page limit: {version}",
    )];
    let rendered = "# API\n\nPage limit: 10\n";

    assert_eq!(
        apply(rendered, "docs/reference/api-python.md", &rules, "1.2.3"),
        "# API\n\nPage limit: 1.2.3\n"
    );
}

#[test]
fn leaves_pages_the_rule_does_not_target_unchanged() {
    // The same rule `sync-versions` uses for a bindings source file must stay inert on every
    // page the docs stage renders but the glob does not name.
    let rules = [rule("packages/**/*.rs", "Page limit: 10", "Page limit: 20")];
    let rendered = "# API\n\nPage limit: 10\n";

    assert_eq!(
        apply(rendered, "docs/reference/api-python.md", &rules, "1.2.3"),
        rendered
    );
}

#[test]
fn reapplying_to_a_fresh_render_is_stable() {
    // `alef docs` re-renders from the template on every run and then applies the rules to that
    // fresh render, so the property that matters is that two independent applications agree.
    let rules = [rule("docs/reference/api-python.md", "Page limit: 10", "Page limit: 20")];
    let rendered = "# API\n\nPage limit: 10\n";

    let first = apply(rendered, "docs/reference/api-python.md", &rules, "1.2.3");
    let second = apply(rendered, "docs/reference/api-python.md", &rules, "1.2.3");
    assert_eq!(first, second);
    assert_eq!(first, "# API\n\nPage limit: 20\n");
}

#[test]
fn refuses_a_stampable_page_without_an_alef_marker() {
    // Reuses `sync-versions`' ownership guard: a `.rs` page with no alef marker but semver-shaped
    // text reads as hand-written, so the in-memory rewrite is refused exactly like the on-disk one.
    let rules = [rule(
        "packages/**/*.rs",
        r#"version = "\d+\.\d+\.\d+""#,
        r#"version = "{version}""#,
    )];
    let rendered = "pub const DOCS_VERSION: &str = \"0.1.0\";\nversion = \"0.1.0\"\n";

    assert_eq!(apply(rendered, "packages/python/src/lib.rs", &rules, "1.2.3"), rendered);
}

#[test]
fn invalid_regex_leaves_the_page_unchanged() {
    let rules = [rule("docs/reference/api-python.md", "Page limit: [", "Page limit: 20")];
    let rendered = "# API\n\nPage limit: 10\n";

    assert_eq!(
        apply(rendered, "docs/reference/api-python.md", &rules, "1.2.3"),
        rendered
    );
}
