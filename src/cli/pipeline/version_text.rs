mod cargo_lock;
pub(super) use cargo_lock::sync_cargo_lock_path_versions;

use super::version_core::to_pep440;
use crate::core::config::{CitationAuthor, CitationConfig, TextReplacement};
use crate::core::version::{to_r_version, to_rubygems_prerelease};
use std::sync::LazyLock;
use tracing::{debug, warn};

/// Regex for matching semantic version strings.
pub(super) static SEMVER_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\d+\.\d+\.\d+(-[a-zA-Z0-9._]+)*").expect("valid regex"));

/// Whether version-sync's *catch-all* rewrites may touch this file.
///
/// The named-filename branches above (`package.json`, `Cargo.toml`, `pyproject.toml`,
/// `version.rb`, `.gemspec`, `gleam.toml`) are a declared contract: a consumer listing
/// one is asking for that specific field to be rewritten, and they stay unguarded. The
/// two catch-alls are different — a blanket `SEMVER_RE.replace_all` and a user-supplied
/// regex will rewrite *whatever the glob happens to match*, so a slightly wide pattern
/// silently edits hand-written files.
///
/// Only marker-bearing extensions can be judged. Per `marker_comment_style`, a file alef
/// cannot stamp never carries a marker even when alef wrote every byte, so for those
/// (`.md`, `.json`, `.lock`, `Makefile`, …) absence proves nothing and they stay
/// permitted — refusing there would freeze legitimate regeneration, and it is why
/// `--regen` still replaces a generated README.
///
/// ~keep alef #A1: `sync.text_replacements`'s `search`/`replace` pair is consumer-authored and
/// path-named, unlike `sync.extra_paths`'s blanket `SEMVER_RE` -- one could argue that is
/// explicit-enough consent to skip this guard entirely. Deliberately kept anyway: a
/// `text_replacements` glob (`packages/*/README.md`, `docs/**/*.mdx`) can still reach a file the
/// consumer did not mean to hand alef write access to, and the regex itself only constrains
/// *what* gets replaced inside a match, not *which* files the glob touches -- the same "glob
/// wider than intended" risk `sync.extra_paths` has, just with a narrower blast radius per file.
/// The defect this fix actually closes is the CALL ORDER (below), not this guard's scope: the
/// caller now proves the substitution would change something before asking this guard whether
/// the write is even permitted, so an already-correct file is never refused in the first place.
pub(super) fn catch_all_rewrite_is_permitted(path: &std::path::Path, content: &str) -> bool {
    if super::generate::marker_comment_style(path).is_none() {
        return true;
    }
    if crate::core::hash::content_has_alef_marker(content) {
        return true;
    }
    // A refusal here changed nothing on disk if the file never had a semver-shaped
    // substring to begin with (e.g. a Cargo.toml member using `version.workspace =
    // true`, which has no literal version field for either the catch-all or the
    // named-filename branches to touch). That case is expected and not worth an
    // alarming `warn!` — only a file that actually had a rewrite candidate and got
    // refused anyway is the surprising, worth-a-warning case. ~keep
    if !SEMVER_RE.is_match(content) {
        debug!(
            path = %path.display(),
            "version-sync: skipping a catch-all rewrite; this stampable file carries no alef marker and \
             no semver-shaped substring"
        );
        return false;
    }
    warn!(
        path = %path.display(),
        "version-sync: skipping a catch-all rewrite; this stampable file carries no alef marker, so alef \
         treats it as hand-written. If alef does own it, give it a provenance marker or move it to a \
         named-filename branch"
    );
    false
}

/// Warn that a *declared* version-sync target -- a `sync.text_replacements` entry a consumer
/// named explicitly -- was not rewritten to the new version.
///
/// This is a stronger claim than an ordinary skipped rewrite: a consumer that lists a path here
/// is asking alef to keep that file's version pin current, so a refused write leaves the repo
/// internally inconsistent (this file stale, everything else current) with nothing at regen time
/// connecting the refusal to the sync contract it just broke. The break only surfaces later, at
/// `alef validate versions`, far from the cause -- so this stays a WARN emitted right here rather
/// than a hard error: failing `sync_versions` itself would turn one unwritable file into a stop
/// for the whole `alef all` pipeline, which is worse than the staleness it prevents. `alef
/// validate versions` remains the authoritative hard gate for the drift this leaves behind. ~keep
pub(super) fn warn_sync_target_not_updated(path: &std::path::Path, version: &str, reason: &str) {
    warn!(
        path = %path.display(),
        expected_version = version,
        "version-sync: declared sync.text_replacements target was not updated to {version} -- {reason}. It \
         stays pinned to a stale version until the write succeeds or the entry is removed from \
         sync.text_replacements"
    );
}

/// Warn that a declared `sync.text_replacements` `search` pattern matched nothing at all in a
/// file alef successfully opened.
///
/// ~keep alef #A2: a pattern that never matches is indistinguishable on disk from a file that is
/// already current -- both leave the file byte-for-byte unchanged -- so nothing here signalled
/// the difference before this warning existed. A real downstream incident this closes: a
/// `text_replacements` entry searched for a downstream repo's `.git` URL with `from:`, but the target file
/// had moved to a non-`.git` URL with `branch:`; the pattern matched nothing for three releases in
/// a row and every one of those runs looked identical to "already correct." The same rule applies
/// here as everywhere else this fix touches: a substitution must prove it changed something, or
/// it must say so.
pub(super) fn warn_sync_target_pattern_matched_nothing(path: &std::path::Path, pattern: &str) {
    warn!(
        path = %path.display(),
        pattern,
        "version-sync: declared sync.text_replacements search pattern '{pattern}' matched nothing in this \
         file. If the file's shape changed (a different URL scheme, a renamed field), update the pattern -- \
         a silent non-match is indistinguishable from an already-current file"
    );
}

/// Update the `RequireNativeSetup_<ident>` version-skew sentinel in
/// `packages/go/native_setup.go` after a version bump.
///
/// `new_ident` is taken as an already-computed value rather than derived here from a raw
/// version string. This is deliberate, not a convenience: the caller (`version.rs`) calls
/// `to_go_version_ident` exactly once per sync-versions run and threads that single
/// `String` into both this function and [`sync_go_cmd_setup_version_ident`], so the
/// identifier this sentinel gets and the identifier `cmd/setup/main.go`'s `versionIdent`
/// const gets can never be computed by two different call sites and drift apart. That
/// drift is exactly what alef#159 reported: `cmd/setup/main.go`'s
/// `moduleVersion` value was patched on every sync-versions run, but its separate
/// `versionIdent` const was never touched, while this sentinel's identifier WAS derived
/// fresh from the version on every run — so after a few sync-versions-only releases the
/// two files silently disagreed and the generated `cmd/setup`-written shim referenced a
/// `RequireNativeSetup_<ident>` symbol that no longer existed, failing the Go build.
///
/// Both the identifier suffix and the string value are rewritten together, so a plain
/// value-only substitution (like the `moduleVersion` constant in `cmd/setup/main.go`)
/// isn't enough — the whole `const RequireNativeSetup_<ident> = "<version>"` line must be
/// rewritten so the identifier the generated `cmd/setup`-written shim references
/// (`RequireNativeSetup_<new_ident>`) actually exists in the freshly bumped binding
/// package.
///
/// Returns `Some(new_content)` when the sentinel changed, `None` when it already matches
/// `new_ident`/`new_version` (idempotent).
pub(super) fn sync_go_native_setup_sentinel(content: &str, new_ident: &str, new_version: &str) -> Option<String> {
    static SENTINEL_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"RequireNativeSetup_\w+\s*=\s*"[^"]*""#).expect("valid regex"));

    let replacement = format!(r#"RequireNativeSetup_{new_ident} = "{new_version}""#);
    let new_content = SENTINEL_RE.replace(content, replacement.as_str()).into_owned();
    (new_content != content).then_some(new_content)
}

/// Update the `versionIdent = "..."` const in `packages/go/cmd/setup/main.go`.
///
/// `renderShim` (in the generated `cmd/setup/main.go`) embeds this const into the
/// `RequireNativeSetup_<versionIdent>` reference it writes into the machine-local cgo
/// link shim at `cmd/setup` runtime — that reference must name a symbol that actually
/// exists in `native_setup.go`. See [`sync_go_native_setup_sentinel`]'s doc for why
/// `new_ident` is a caller-supplied, single-computed value rather than derived
/// independently here: that pairing is the fix for alef#159.
///
/// Returns `Some(new_content)` when the const's value changed, `None` when it already
/// matches `new_ident` (idempotent).
pub(super) fn sync_go_cmd_setup_version_ident(content: &str, new_ident: &str) -> Option<String> {
    // The alignment padding around `=` is captured and replayed verbatim: `versionIdent` sits in
    // a gofmt-aligned `const (...)` block in `cmd_setup_main.go.jinja`, and collapsing it to a
    // single space here left the regenerated file failing `gofmt -l`. The template owns the
    // column; this rewriter only owns the quoted value. ~keep
    static VERSION_IDENT_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(versionIdent[ \t]*=[ \t]*)"[^"]*""#).expect("valid regex"));

    let replacement = format!(r#"${{1}}"{new_ident}""#);
    let new_content = VERSION_IDENT_RE.replace(content, replacement.as_str()).into_owned();
    (new_content != content).then_some(new_content)
}

/// Update all `<gem-name> (<old-version>)` entries in a Gemfile.lock to `new_ruby_version`.
///
/// Gemfile.lock records the path-gem version in two places:
///
/// 1. Under `PATH > specs:` — four-space indent, may include dependency lines below it.
/// 2. Under `CHECKSUMS` — two-space indent, no sha256 suffix (path gems are not downloaded).
///
/// Both patterns look like `  <name> (<version>)` with varying indentation. We replace
/// every occurrence of `<name> (<old>)` with `<name> (<new>)` regardless of indent, so
/// the function handles any future Gemfile.lock layout changes automatically.
///
/// Returns `Some(new_content)` when at least one substitution was made, `None` when the
/// lockfile already contains the target version everywhere (idempotent).
pub(super) fn sync_gemfile_lock(content: &str, new_ruby_version: &str) -> Option<String> {
    use std::sync::LazyLock;
    static GEM_VERSION_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?m)^([ \t]*)([A-Za-z0-9_-]+) \(([^)]+)\)$").expect("valid regex"));

    let path_gem_names: std::collections::HashSet<String> = {
        let mut names = std::collections::HashSet::new();
        let mut in_specs = false;
        for line in content.lines() {
            line.trim_start().starts_with("specs:");
            if line == "PATH" {
                in_specs = true;
                continue;
            }
            if in_specs && line.starts_with("  specs:") {
                continue;
            }
            if in_specs && line.starts_with("    ") {
                if let Some(caps) = GEM_VERSION_RE.captures(line) {
                    let indent = &caps[1];
                    let name = &caps[2];
                    if indent.len() == 4 {
                        names.insert(name.to_string());
                    }
                }
                continue;
            }
            if in_specs
                && !line.starts_with("    ")
                && !line.trim().is_empty()
                && line != "PATH"
                && !line.starts_with("  ")
            {
                in_specs = false;
            }
        }
        names
    };

    if path_gem_names.is_empty() {
        return None;
    }

    let mut changed = false;
    let new_content = content
        .lines()
        .map(|line| {
            if let Some(caps) = GEM_VERSION_RE.captures(line) {
                let gem_name = &caps[2];
                let current_version = &caps[3];
                if path_gem_names.contains(gem_name) && current_version != new_ruby_version {
                    changed = true;
                    let indent = &caps[1];
                    return format!("{indent}{gem_name} ({new_ruby_version})");
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");

    let new_content = if content.ends_with('\n') {
        format!("{new_content}\n")
    } else {
        new_content
    };

    if changed { Some(new_content) } else { None }
}

/// Rewrite the dependency `<version>` and `<systemPath>` in an e2e `pom.xml`
/// for a path-scope system dependency on the library JAR.
///
/// The e2e `pom.xml` carries a `<dependency>` block like:
/// ```xml
/// <dependency>
///   <groupId>dev.sample_core.sample_widget</groupId>
///   <artifactId>sample-widget</artifactId>
///   <version>0.3.0-rc.27</version>
///   <scope>system</scope>
///   <systemPath>.../sample-widget-0.3.0-rc.27.jar</systemPath>
/// </dependency>
/// ```
/// Unlike `packages/java/pom.xml`, this file has a *separate* `<version>0.1.0</version>`
/// for the e2e project itself at the top — we must not touch that one.
///
/// Strategy: two passes.
///
/// 1. Collect the byte-ranges of every `<dependency>...</dependency>` block
///    that contains a `<systemPath>` element.
/// 2. Within those ranges, rewrite `<version>X</version>` and the version
///    fragment inside `<systemPath>`.
///
/// All other `<version>` tags are left untouched.
///
/// Returns `Some(new_content)` when a replacement was made, `None` otherwise.
pub(super) fn sync_e2e_java_pom(content: &str, new_version: &str) -> Option<String> {
    use std::sync::LazyLock;

    static DEP_BLOCK_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?s)<dependency>(.*?)</dependency>").expect("valid regex"));
    static VERSION_TAG_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"<version>([^<]*)</version>").expect("valid regex"));
    static SYSTEM_PATH_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(<systemPath>[^<]*?-)(\d+\.\d+\.\d+(?:-[A-Za-z0-9._]+)*)(\.[a-zA-Z]+</systemPath>)")
            .expect("valid regex")
    });

    let mut result = content.to_string();
    let mut changed = false;

    let dep_matches: Vec<(usize, usize, String)> = DEP_BLOCK_RE
        .find_iter(content)
        .filter_map(|m| {
            let block = m.as_str();
            if !block.contains("<systemPath>") {
                return None;
            }
            let new_block = VERSION_TAG_RE
                .replace(block, |caps: &regex::Captures<'_>| {
                    let ver = &caps[1];
                    if ver != new_version && !ver.contains('$') && !ver.contains('.') && ver.parse::<u64>().is_err() {
                        format!("<version>{ver}</version>")
                    } else if ver != new_version && ver.contains('.') && !ver.contains('$') {
                        format!("<version>{new_version}</version>")
                    } else {
                        format!("<version>{ver}</version>")
                    }
                })
                .into_owned();
            let new_block = SYSTEM_PATH_RE
                .replace(&new_block, |caps: &regex::Captures<'_>| {
                    format!("{}{}{}", &caps[1], new_version, &caps[3])
                })
                .into_owned();
            if new_block != block {
                Some((m.start(), m.end(), new_block))
            } else {
                None
            }
        })
        .collect();

    for (start, end, new_block) in dep_matches.into_iter().rev() {
        result.replace_range(start..end, &new_block);
        changed = true;
    }

    if changed { Some(result) } else { None }
}

/// Rewrite the version for a module in a `go.mod` `require` block.
///
/// The e2e `go.mod` requires the library module in one of two shapes:
/// ```text
/// require github.com/sample-core-dev/sample-widget/packages/go v0.3.0-rc.27
/// ```
/// or, inside a parenthesized `require ( ... )` block:
/// ```text
/// require (
/// \tgithub.com/sample-core-dev/sample-widget/packages/go/v2 v2.0.3
/// )
/// ```
/// We want to update ONLY the line whose module path is *exactly* `module_path`
/// (e.g. `"github.com/sample-core-dev/sample-widget/packages/go"`, or that same
/// path with a `/vN` major-version suffix). All other `require` entries are left
/// untouched.
///
/// When the same module is the target of a local `replace` directive
/// (`require ... => ../../packages/go`), Go ignores the `require` version and
/// the `alef all` generate path emits the conventional placeholder `v0.0.0`.
/// Bumping the require line in that case produces drift versus the generated
/// output, so this function leaves a locally-replaced module untouched.
///
/// Returns `Some(new_content)` when a replacement was made, `None` otherwise.
pub(super) fn sync_e2e_go_mod(content: &str, module_path: &str, new_version: &str) -> Option<String> {
    let has_local_replace = content.lines().any(|line| {
        let trimmed = line.trim_start();
        let trimmed = trimmed.strip_prefix("replace ").unwrap_or(trimmed);
        if let Some((lhs, rhs)) = trimmed.split_once("=>") {
            lhs.trim() == module_path && {
                let dest = rhs.trim();
                dest.starts_with("./") || dest.starts_with("../") || dest.starts_with('/')
            }
        } else {
            false
        }
    });
    if has_local_replace {
        return None;
    }

    let mut changed = false;
    let lines: Vec<String> = content
        .lines()
        .map(
            |line| match rewrite_go_mod_require_line(line, module_path, new_version) {
                Some(new_line) => {
                    changed = true;
                    new_line
                }
                None => line.to_string(),
            },
        )
        .collect();

    if !changed {
        return None;
    }
    let new_content = lines.join("\n");
    let new_content = if content.ends_with('\n') {
        format!("{new_content}\n")
    } else {
        new_content
    };
    Some(new_content)
}

/// Rewrite one `go.mod` line's version pin when it requires exactly `module_path`, whether
/// written as a single-line `require <module> v<version>` or as a bare `<module> v<version>`
/// entry inside a `require ( ... )` block. A trailing comment (e.g. `// indirect`) is preserved.
/// Returns `None` when the line does not require `module_path` or its pin already matches
/// `new_version`.
fn rewrite_go_mod_require_line(line: &str, module_path: &str, new_version: &str) -> Option<String> {
    let indent_len = line.len() - line.trim_start().len();
    let (indent, rest) = line.split_at(indent_len);
    let (keyword, rest) = match rest.strip_prefix("require ") {
        Some(rest) => ("require ", rest),
        None => ("", rest),
    };
    let (body, trailing_comment) = match rest.find("//") {
        Some(pos) => (&rest[..pos], rest[pos..].trim_end()),
        None => (rest, ""),
    };
    let mut fields = body.split_whitespace();
    let module = fields.next()?;
    let version = fields.next()?;
    if fields.next().is_some() || module != module_path {
        return None;
    }
    if version == format!("v{new_version}") {
        return None;
    }
    let comment_sep = if trailing_comment.is_empty() { "" } else { " " };
    Some(format!(
        "{indent}{keyword}{module} v{new_version}{comment_sep}{trailing_comment}"
    ))
}

/// Rewrite the `from:` version bound on the *first-party* SwiftPM dependency in
/// a generated `Package.swift`, leaving external `.package(url:..., from:...)`
/// dependencies untouched.
///
/// A generated test_apps / e2e `Package.swift` may declare several SwiftPM
/// dependencies, only one of which is the consumer's own published package, e.g.
/// ```swift
/// .package(url: "https://github.com/example-org/example-swift-package", from: "1.10.2"),
/// .package(url: "https://github.com/tree-sitter/swift-tree-sitter", from: "0.25.0"),
/// ```
/// The naive `replace_version_pattern(content, "from:\\s*\"[^\"]*\"", version)`
/// rewrites the *first* `from:` it finds — which clobbers the external
/// `swift-tree-sitter` pin when that entry happens to appear first. Only the
/// first-party entry (the one whose URL matches `repo_url`, modulo a trailing
/// `.git` / `/`) tracks the workspace version.
///
/// Matching is done per `.package(url:...)` line: a line is first-party when its
/// quoted URL, normalised (strip scheme, trailing `.git`, trailing `/`), is a
/// prefix-or-equal match of the normalised `repo_url`. Returns `Some(new_content)`
/// when a first-party `from:` actually changed, `None` otherwise (idempotent).
/// Rewrite the version-bearing clause of a first-party `.package(url: ..., ...)` entry to
/// `new_version`, matching either shape a consumer's SwiftPM manifest declares it in.
///
/// ~keep alef #A3: `from: "X.Y.Z"` was the only shape this ever understood, but every consumer's
/// own release workflow publishes the artifact under a `branch: "release/swift/X.Y.Z"` ref
/// instead -- `from:` pins a semver *tag*, which none of the four affected repos actually cut.
/// Against the real shape this built-in silently no-opped everywhere, which is exactly why
/// consumers reached for a hand-authored `sync.text_replacements` entry in the first place (and
/// then hit alef #A1's ownership-guard-ordering bug on top of that). Each shape is rewritten back
/// into itself -- `from:` stays `from:`, `branch: "release/swift/..."` stays
/// `branch: "release/swift/..."` -- never cross-converted, since which one a manifest declares is
/// the consumer's own choice about how they consume the release, not something alef gets to
/// decide.
pub(super) fn sync_swift_first_party_from(content: &str, repo_url: &str, new_version: &str) -> Option<String> {
    use std::sync::LazyLock;
    static PACKAGE_URL_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"\.package\(\s*url:\s*"([^"]*)"\s*,\s*(?:from:\s*"([^"]*)"|branch:\s*"release/swift/([^"]*)")"#,
        )
        .expect("valid regex")
    });

    let target = normalize_repo_url(repo_url);
    if target.is_empty() {
        return None;
    }

    let mut changed = false;
    let new_content = PACKAGE_URL_RE
        .replace_all(content, |caps: &regex::Captures<'_>| {
            let url = &caps[1];
            let normalized = normalize_repo_url(url);
            let is_first_party = !normalized.is_empty() && repo_url_matches(&normalized, &target);
            if !is_first_party {
                return caps[0].to_string();
            }
            if let Some(from_version) = caps.get(2) {
                if from_version.as_str() == new_version {
                    return caps[0].to_string();
                }
                changed = true;
                format!(r#".package(url: "{url}", from: "{new_version}""#)
            } else if let Some(branch_version) = caps.get(3) {
                if branch_version.as_str() == new_version {
                    return caps[0].to_string();
                }
                changed = true;
                format!(r#".package(url: "{url}", branch: "release/swift/{new_version}""#)
            } else {
                caps[0].to_string()
            }
        })
        .into_owned();

    if changed { Some(new_content) } else { None }
}

/// Rewrite the version segment of the artifactbundle release-download URL in a
/// root `Package.swift`.
///
/// `scaffold_swift` emits the `.binaryTarget` URL with a
/// `releases/download/v__ALEF_SWIFT_VERSION__/…` placeholder that the first
/// `sync-versions` substitutes to a concrete `releases/download/vX.Y.Z/…`.  On
/// every *subsequent* bump the placeholder is already gone, so the plain
/// placeholder substitution is a no-op and the URL stays pinned at the
/// previously-released tag — a downstream consumer resolving `from: "X.Y.Z"`
/// then downloads the wrong (older) artifactbundle.  This helper rewrites the
/// concrete `releases/download/vX.Y.Z/` segment to `new_version` so the URL
/// always tracks the workspace version.  It mirrors the check that
/// `verify_versions` already performs against the exact same URL shape.
///
/// The regex is anchored to the literal `releases/download/v` prefix and the
/// trailing `/`, so unrelated `vX.Y.Z` text elsewhere in the manifest (target
/// names, comments) is never touched.  Returns `Some(new_content)` only when a
/// version segment actually changed — idempotent otherwise.
pub(super) fn sync_swift_binary_release_url(content: &str, new_version: &str) -> Option<String> {
    static RELEASE_URL_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(releases/download/v)(\d+\.\d+\.\d+(?:-[a-zA-Z0-9._]+)*)(/)").expect("valid regex")
    });
    let mut changed = false;
    let new_content = RELEASE_URL_RE
        .replace_all(content, |caps: &regex::Captures<'_>| {
            if &caps[2] != new_version {
                changed = true;
            }
            format!("{}{}{}", &caps[1], new_version, &caps[3])
        })
        .into_owned();
    if changed { Some(new_content) } else { None }
}

/// Normalise a repository URL for first-party comparison: drop the scheme, a
/// trailing `.git`, and any trailing slash so `https://host/org/repo`,
/// `https://host/org/repo.git`, and `host/org/repo/` all compare equal.
fn normalize_repo_url(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    after_scheme.trim_end_matches('/').trim_end_matches(".git").to_string()
}

fn repo_url_matches(candidate: &str, target: &str) -> bool {
    candidate == target
        || candidate
            .strip_prefix(target)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

/// Rewrite the `version:` field for a path-source package in a Dart `pubspec.lock`.
///
/// Dart's pub lockfile has entries like:
/// ```yaml
///   sample-widget:
///     dependency: "direct main"
///     description:
///       path: "../../packages/dart"
///       relative: true
///     source: path
///     version: "0.3.0-rc.23"
/// ```
/// We match the package name, confirm it is a `source: path` entry, and rewrite
/// only its `version:` scalar. Registry (hosted) packages are left untouched.
///
/// Returns `Some(new_content)` when a replacement was made, `None` otherwise.
pub(super) fn sync_e2e_dart_pubspec_lock(content: &str, new_version: &str) -> Option<String> {
    let lines: Vec<&str> = content.lines().collect();
    let n = lines.len();
    let mut result: Vec<String> = Vec::with_capacity(n);
    let mut changed = false;
    let mut i = 0;

    while i < n {
        let line = lines[i];
        if line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':') {
            let block_start = i;
            i += 1;
            while i < n && (lines[i].starts_with("    ") || lines[i].trim().is_empty()) {
                i += 1;
            }
            let block = &lines[block_start..i];

            let is_path_source = block.iter().any(|l| l.trim() == "source: path");
            if is_path_source {
                let block_changed = rewrite_path_source_version(block, new_version, &mut result);
                changed = changed || block_changed;
            } else {
                for &bline in block {
                    result.push(bline.to_string());
                }
            }
        } else {
            result.push(line.to_string());
            i += 1;
        }
    }

    if !changed {
        return None;
    }
    let new_content = result.join("\n");
    let new_content = if content.ends_with('\n') {
        format!("{new_content}\n")
    } else {
        new_content
    };
    Some(new_content)
}

fn rewrite_path_source_version(block: &[&str], new_version: &str, result: &mut Vec<String>) -> bool {
    let mut changed = false;
    for &bline in block {
        let trimmed = bline.trim();
        if !trimmed.starts_with("version:") {
            result.push(bline.to_string());
            continue;
        }
        let val = trimmed.trim_start_matches("version:").trim().trim_matches('"');
        if val == new_version {
            result.push(bline.to_string());
            continue;
        }
        changed = true;
        let indent = &bline[..bline.len() - bline.trim_start().len()];
        result.push(format!("{indent}version: \"{new_version}\""));
    }
    changed
}

/// Read the workspace license string (`[workspace.package].license`) from a
/// Cargo.toml path. Used as the fallback `license:` value for CITATION.cff
/// when the `[workspace.citation]` block omits it. Returns `None` on any
/// read/parse failure or when the field is absent — caller decides what to do.
pub(super) fn read_workspace_license(version_from: &str) -> Option<String> {
    let content = std::fs::read_to_string(version_from).ok()?;
    let value: toml::Value = toml::from_str(&content).ok()?;
    value
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("license"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            value
                .get("package")
                .and_then(|p| p.get("license"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
}

/// Render a full `CITATION.cff` YAML document from config + canonical version.
///
/// Emits fields in the canonical CFF order (`cff-version`, `message`, `title`,
/// `abstract`, `authors`, `repository-code`, `url`, `license`, `version`,
/// `date-released`, `doi`). Author entries are emitted as either person-form
/// (`family-names` + `given-names`) or entity-form (`name`) depending on which
/// fields are populated; if both styles are set on a single author the person
/// form wins. Strings containing characters that need escaping (`:`, `#`, `\`,
/// `"`) are emitted double-quoted; otherwise the renderer uses bare scalars.
///
/// `date-released` policy: `[workspace.citation].date-released` in `alef.toml`
/// is an optional override. When set, that exact value is emitted verbatim.
/// When omitted (the recommended default), the caller-supplied `today` date
/// is emitted instead — this lets `alef sync-versions` auto-stamp the current
/// system date on every regen, so consumers do not need to hand-edit alef.toml
/// per release. `today` must already be formatted as `YYYY-MM-DD` per the CFF
/// spec.
pub(super) fn render_citation_cff(
    citation: &CitationConfig,
    version: &str,
    fallback_license: Option<&str>,
    today: &str,
) -> String {
    let mut out = String::new();
    out.push_str(crate::core::hash::CITATION_CFF_HEADER_LINE);
    out.push('\n');
    out.push_str("# Source: [workspace.citation] in alef.toml + workspace version in Cargo.toml.\n");
    out.push_str("cff-version: 1.2.0\n");
    out.push_str(&format!("message: {}\n", yaml_scalar(&citation.message)));
    out.push_str(&format!("title: {}\n", yaml_scalar(&citation.title)));
    out.push_str(&format!("abstract: {}\n", yaml_scalar(&citation.abstract_)));
    out.push_str("authors:\n");
    for author in &citation.authors {
        out.push_str(&render_citation_author(author));
    }
    out.push_str(&format!(
        "repository-code: {}\n",
        yaml_scalar(&citation.repository_code)
    ));
    if let Some(url) = &citation.url {
        out.push_str(&format!("url: {}\n", yaml_scalar(url)));
    }
    let license = citation.license.as_deref().or(fallback_license);
    if let Some(license) = license {
        out.push_str(&format!("license: {}\n", yaml_scalar(license)));
    }
    out.push_str(&format!("version: {version}\n"));
    let date_value = citation.date_released.as_deref().unwrap_or(today);
    out.push_str(&format!("date-released: {}\n", yaml_scalar(date_value)));
    if let Some(doi) = &citation.doi {
        out.push_str(&format!("doi: {}\n", yaml_scalar(doi)));
    }
    out
}

/// Render a single `authors:` list entry. Two-space indent (`  - key: value`)
/// matches the canonical CITATION.cff layout produced by `cffinit`.
fn render_citation_author(author: &CitationAuthor) -> String {
    let mut entry = String::new();
    let person_form = author.family_names.is_some() || author.given_names.is_some();
    if person_form {
        if let Some(family) = &author.family_names {
            entry.push_str(&format!("  - family-names: {}\n", yaml_scalar(family)));
            if let Some(given) = &author.given_names {
                entry.push_str(&format!("    given-names: {}\n", yaml_scalar(given)));
            }
        } else if let Some(given) = &author.given_names {
            entry.push_str(&format!("  - given-names: {}\n", yaml_scalar(given)));
        }
        if let Some(email) = &author.email {
            entry.push_str(&format!("    email: {}\n", yaml_scalar(email)));
        }
        if let Some(orcid) = &author.orcid {
            entry.push_str(&format!("    orcid: {}\n", yaml_scalar(orcid)));
        }
    } else if let Some(name) = &author.name {
        entry.push_str(&format!("  - name: {}\n", yaml_scalar(name)));
        if let Some(email) = &author.email {
            entry.push_str(&format!("    email: {}\n", yaml_scalar(email)));
        }
        if let Some(orcid) = &author.orcid {
            entry.push_str(&format!("    orcid: {}\n", yaml_scalar(orcid)));
        }
    }
    entry
}

/// Emit a YAML scalar — double-quoted with escaping when the value contains
/// characters that would change YAML parsing semantics (`:`, `#`, leading
/// special chars, embedded quotes), bare otherwise. Tuned for the limited set
/// of strings that appear in CITATION.cff (titles, names, URLs, abstracts).
pub(super) fn yaml_scalar(value: &str) -> String {
    let needs_quoting = value.is_empty()
        || value.contains(':')
        || value.contains('#')
        || value.contains('"')
        || value.contains('\\')
        || value.contains('\n')
        || value.contains('\t')
        || value.contains(' ')
        || value.contains('\'')
        || value.contains('@')
        || value.starts_with(['!', '&', '*', '?', '|', '>', '"', '%', '`', '[', ']', '{', '}', ',']);
    if needs_quoting {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_string()
    }
}

/// Regex for the top-level `version:` key in a CITATION.cff YAML file.
/// Anchored to start-of-line so nested `version:` keys inside `references:` /
/// `preferred-citation:` blocks (which are indented) are not touched.
/// The Rust `regex` crate has no backreferences, so each quote style is its
/// own alternation arm and the matching arm tells us which to emit back.
/// Capture groups:
///   1. literal `version:` + spacing
///   2. value when double-quoted
///   3. value when single-quoted
///   4. value when unquoted (bare scalar)
static CITATION_VERSION_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?m)^(version:[ \t]+)(?:"([^"\n]*)"|'([^'\n]*)'|([^\s#'"]+))[ \t]*(?:#[^\n]*)?$"#)
        .expect("valid regex")
});

/// Update the top-level `version:` scalar in a CITATION.cff. Preserves the
/// original quote style (unquoted, single-, or double-quoted). Returns
/// `Some(new_content)` only when the value actually changes — guards against
/// idempotent re-writes that would dirty the working tree on every sync.
pub(super) fn replace_citation_version(content: &str, new_version: &str) -> Option<String> {
    let captures = CITATION_VERSION_RE.captures(content)?;
    let (current, replacement) = if let Some(value) = captures.get(2) {
        (value.as_str(), format!("{}\"{new_version}\"", &captures[1]))
    } else if let Some(value) = captures.get(3) {
        (value.as_str(), format!("{}'{new_version}'", &captures[1]))
    } else {
        let value = captures.get(4)?;
        (value.as_str(), format!("{}{new_version}", &captures[1]))
    };
    if current == new_version {
        return None;
    }
    let new_content = CITATION_VERSION_RE.replace(content, replacement.as_str()).into_owned();
    if new_content == content {
        return None;
    }
    Some(new_content)
}

/// Replace version pattern in content. Returns `Some(new_content)` only when
/// the regex match exists *and* the captured version string actually differs
/// from the target. This is the idempotency guard against:
///   1. backend codegen that emits a manifest with the right value but in a
///      slightly different syntactic form (e.g. Magnus emits `VERSION =
///      "4.10.0.pre.rc.9"` while the regex's replacement template uses
///      single-quotes); without this guard the two paths ping-pong and every
///      warm `alef generate` rewrites the manifest, triggers README regen,
///      and looks like real drift to downstream tooling.
///   2. trivial round-trips where new content == old content despite the
///      regex matching.
pub(super) fn replace_version_pattern(content: &str, pattern: &str, version: &str) -> Option<String> {
    let regex = regex::Regex::new(pattern).ok()?;
    let captures = regex.captures(content)?;
    let matched = captures.get(0)?.as_str();
    if matched_version_equals(matched, version) {
        return None;
    }

    let replacement = match pattern {
        p if p.contains("version =") && !p.contains("spec") && !p.contains("VERSION") => {
            format!(r#"version = "{version}""#)
        }
        p if p.contains("\"version\"") && p.contains("\"") => format!(r#""version": "{version}""#),
        p if p.contains("spec") => format!("spec.version = \"{version}\""),
        p if p.contains("<version>") => format!("<version>{version}</version>"),
        p if p.contains("<InformationalVersion>") => {
            format!("<InformationalVersion>{version}</InformationalVersion>")
        }
        p if p.contains("<Version>") => format!("<Version>{version}</Version>"),
        p if p.contains("@version") => format!(r#"@version "{version}""#),
        p if p.contains("version:") && p.contains(":") => format!(r#"version: "{version}""#),
        p if p.contains("__version__") => format!(r#"__version__ = "{version}""#),
        p if p.contains("defaultFFIVersion") => format!(r#"defaultFFIVersion = "{version}""#),
        p if p.contains("moduleVersion") => format!(r#"moduleVersion = "{version}""#),
        p if p.contains("Version:") => format!("Version: {version}"),
        p if p.contains("from:") => format!(r#"from: "{version}""#),
        p if p.contains("VERSION=\"") => format!(r#"VERSION="{version}""#),
        p if p.contains("VERSION") => format!("VERSION = \"{version}\""),
        _ => return None,
    };

    let new_content = regex.replace(content, replacement.as_str()).to_string();
    if new_content == content {
        return None;
    }
    Some(new_content)
}

/// Extract the version-literal substring from a regex match string and decide
/// whether it already equals `target`. The match string is something like
/// `VERSION = "1.2.3"`, `version = "1.2.3"`, `<version>1.2.3</version>`,
/// `Version: 1.2.3`. We look for the first chunk after the delimiter and
/// compare it to `target`; quote style is irrelevant.
pub(super) fn matched_version_equals(matched: &str, target: &str) -> bool {
    extract_version_literal(matched).is_some_and(|v| v == target)
}

/// Restore canonical hex dependency version ranges in `gleam.toml`.
///
/// Earlier alef releases sometimes routed `gleam.toml` through the catch-all
/// `SEMVER_RE.replace_all` path, which rewrote every `\d+\.\d+\.\d+` literal
/// in the file with the workspace version — turning
/// `gleam_stdlib = ">= 0.34.0 and < 2.0.0"` into
/// `gleam_stdlib = ">= 5.0.0-rc.1 and < 5.0.0-rc.1"` (an empty version range
/// that gleam refuses to resolve).
///
/// This helper deterministically restores the canonical ranges from
/// `template_versions::hex` whenever it sees a `gleam_stdlib` or `gleeunit`
/// dependency line, so a single `alef sync-versions` heals affected
/// manifests without manual intervention.
pub(super) fn restore_gleam_dep_ranges(content: &str) -> String {
    use crate::core::template_versions::hex;
    static GLEAM_DEP_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?m)^(gleam_stdlib|gleeunit)\s*=\s*"([^"]*)""#).expect("valid regex"));

    GLEAM_DEP_RE
        .replace_all(content, |caps: &regex::Captures<'_>| {
            let name = &caps[1];
            let canonical = match name {
                "gleam_stdlib" => hex::GLEAM_STDLIB_VERSION_RANGE,
                "gleeunit" => hex::GLEEUNIT_VERSION_RANGE,
                _ => return caps[0].to_string(),
            };
            format!("{name} = \"{canonical}\"")
        })
        .into_owned()
}

fn extract_version_literal(matched: &str) -> Option<&str> {
    if let Some(start) = matched.find(['"', '\'']) {
        let quote = matched.as_bytes()[start];
        let rest = &matched[start + 1..];
        if let Some(end) = rest.find(quote as char) {
            return Some(&rest[..end]);
        }
    }
    if let Some(close) = matched.find('>') {
        let rest = &matched[close + 1..];
        if let Some(end) = rest.find('<') {
            return Some(&rest[..end]);
        }
    }
    if let Some(colon) = matched.find(':') {
        return Some(matched[colon + 1..].trim());
    }
    if let Some(eq) = matched.find('=') {
        return Some(matched[eq + 1..].trim());
    }
    None
}

/// Bump the top-level project `version = "..."` assignment in a Gradle Kotlin
/// DSL build file (`build.gradle.kts`).
///
/// Gradle build files embed several version-bearing constructs that must NOT be
/// touched:
///   - plugin declarations:  `kotlin("jvm") version "2.3.21"`,
///     `id("org.jlleitschuh.gradle.ktlint") version "1.0.0"`
///   - extension config:      `version.set("1.0.0")` (e.g. the ktlint block)
///   - dependency coordinates: `api("net.java.dev.jna:jna:5.14.0")`
///
/// Only the project version is expressed as a start-of-line `version = "..."`
/// assignment (Gradle Kotlin DSL `Project.version`). The regex anchors to the
/// line start (after optional leading whitespace) and requires the `=`
/// assignment form, so the plugin/extension/coordinate shapes above — which use
/// a space-delimited `version "..."`, a `version.set(...)` call, or no `version`
/// token at all — are left intact.
///
/// Returns the rewritten content when the project version changed, or `None`
/// when the file has no such line or it already matches `new_version`.
pub(super) fn replace_gradle_project_version(content: &str, new_version: &str) -> Option<String> {
    static GRADLE_VERSION_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?m)^(\s*)version\s*=\s*"[^"]*""#).expect("valid regex"));
    let captures = GRADLE_VERSION_RE.captures(content)?;
    let matched = captures.get(0)?.as_str();
    if matched_version_equals(matched, new_version) {
        return None;
    }
    let indent = captures.get(1).map(|m| m.as_str()).unwrap_or("");
    let replacement = format!(r#"{indent}version = "{new_version}""#);
    let new_content = GRADLE_VERSION_RE.replace(content, replacement.as_str()).into_owned();
    if new_content == content {
        return None;
    }
    Some(new_content)
}

/// Remove the explicit Kotlin Android plugin line when the centralized Android
/// Gradle Plugin pin is 9.0 or newer.
///
/// AGP 9+ provides built-in Kotlin support and rejects re-applying
/// `org.jetbrains.kotlin.android`, so older generated `build.gradle.kts` files
/// need this cleanup during `sync_versions` even though their plugin version pins
/// are otherwise intentionally left untouched.
pub(super) fn remove_stale_kotlin_android_plugin(content: &str) -> Option<String> {
    let agp_major = crate::core::template_versions::maven::ANDROID_GRADLE_PLUGIN
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .unwrap_or(0);
    if agp_major < 9 {
        return None;
    }

    static KOTLIN_ANDROID_PLUGIN_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?m)^\s*kotlin\("android"\)\s+version\s+"[^"]*"\s*\n"#).expect("valid regex")
    });
    let new_content = KOTLIN_ANDROID_PLUGIN_RE.replace_all(content, "").into_owned();
    if new_content == content {
        return None;
    }
    Some(new_content)
}

/// Bump the `version-badge` span in generated docs API-reference pages.
///
/// `alef docs` injects the workspace version into the `<span class="version-badge">v…</span>`
/// marker when it regenerates each `api-{lang}.md` heading. A `sync-versions`-only
/// bump (the path consumers take on every release) regenerates READMEs but not
/// the docs tree, so without this the badge stays pinned at the previous version.
/// This rewrites the badge text in-place across all `{docs_reference_dir}/api-*.md`
/// pages so a plain `alef sync-versions` leaves a fully version-consistent tree.
///
/// The match is anchored to the literal `version-badge` span class and the `v`
/// prefix the docs template emits, so unrelated `v…` text in prose is untouched.
/// Returns the list of files whose badge was rewritten.
pub(super) fn sync_docs_version_badges(
    docs_reference_dir: &std::path::Path,
    new_version: &str,
    writable: &crate::cli::git::IgnoreFilter,
) -> Vec<String> {
    static BADGE_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(<span class="version-badge">v)[^<]*(</span>)"#).expect("valid regex"));
    let mut updated = Vec::new();
    let pattern = docs_reference_dir.join("api-*.md");
    let Some(pattern_str) = pattern.to_str() else {
        return updated;
    };
    for entry in writable.glob(pattern_str) {
        let Ok(content) = std::fs::read_to_string(&entry) else {
            continue;
        };
        let replacement = format!("${{1}}{new_version}${{2}}");
        let new_content = BADGE_RE.replace_all(&content, replacement.as_str()).into_owned();
        if new_content != content {
            if let Err(e) = std::fs::write(&entry, &new_content) {
                debug!("Could not write {}: {e}", entry.display());
            } else {
                updated.push(entry.to_string_lossy().to_string());
            }
        }
    }
    updated
}

/// What applying one `sync.text_replacements` rule to a file's content did. ~keep
pub(super) enum TextReplacementOutcome {
    /// The rule's `search` regex matched nothing in this content.
    NotFound,
    /// The rule matched, but the content already holds the replacement text.
    AlreadyCurrent,
    /// The rule matched and rewrote the content.
    Rewritten(String),
}

/// Expand the version placeholders a `sync.text_replacements` `search`/`replace` value may
/// carry: `{version}`, `{python_version}`, `{ruby_version}` and `{r_version}`.
///
/// The one place these are expanded, so `sync-versions`' on-disk rewrite and the docs stage's
/// in-memory rewrite can never interpret the same configured rule differently. ~keep
fn expand_version_placeholders(template: &str, version: &str) -> String {
    template
        .replace("{python_version}", &to_pep440(version))
        .replace("{ruby_version}", &to_rubygems_prerelease(version))
        .replace("{r_version}", &to_r_version(version))
        .replace("{version}", version)
}

/// Apply one `sync.text_replacements` rule to a file's content.
///
/// This is the whole rule semantics in one place -- placeholder expansion, the `search` regex,
/// `replace_all`, and the "already current" idempotency check -- with no I/O and no ownership
/// decision, so both callers make those decisions themselves from the same outcome:
/// `apply_text_replacement_to_path` (the on-disk `sync-versions` path) and
/// [`apply_sync_text_replacements_to_rendered`] (the docs stage's in-memory pages). Returns the
/// compiled-regex error rather than logging it, so each caller reports it in its own vocabulary.
pub(super) fn apply_text_replacement_to_content(
    content: &str,
    replacement: &TextReplacement,
    version: &str,
) -> Result<TextReplacementOutcome, regex::Error> {
    let search = expand_version_placeholders(&replacement.search, version);
    let replace = expand_version_placeholders(&replacement.replace, version);
    let re = regex::Regex::new(&search)?;

    // A substitution must prove it changed something before the ownership guard or a write is
    // even considered. `is_match` first (not just comparing the rewritten bytes) separately
    // catches the pattern matching nothing at all, rather than folding it into the same silence
    // as "the file already has the target text" -- see
    // `warn_sync_target_pattern_matched_nothing`'s doc. ~keep
    if !re.is_match(content) {
        return Ok(TextReplacementOutcome::NotFound);
    }
    let new_content = re.replace_all(content, replace.as_str()).into_owned();
    if new_content == content {
        return Ok(TextReplacementOutcome::AlreadyCurrent);
    }
    Ok(TextReplacementOutcome::Rewritten(new_content))
}

/// Apply the workspace's `sync.text_replacements` rules to a rendered docs page's content.
///
/// `alef docs` renders every reference page in memory before writing it and `alef verify`
/// re-renders the same pages to diff them against disk. Neither used to run this stage, so a
/// committed correction to a generated page was reported as drift by `alef verify` and silently
/// overwritten by the next `alef docs` (alef#1060) -- the correction had no source of truth
/// outside the generated file itself. Both now call this function on the bytes they are about to
/// write or compare, so a rule targeting a rendered page is part of what "correct" means on both
/// sides of that comparison.
///
/// Semantics are deliberately the same as `sync-versions`' `apply_sync_text_replacements`: the
/// `path` glob is matched over the page's path relative to `workspace_root` (the in-memory
/// equivalent of expanding `glob::glob` from the workspace root), rules apply in declaration
/// order, and the regex work delegates to [`apply_text_replacement_to_content`] so search and
/// replacement cannot drift. The ownership guard is the same
/// [`catch_all_rewrite_is_permitted`] `sync-versions` consults, though generated pages carry the
/// alef marker so it always permits them. A rule whose glob or regex does not compile, whose
/// `search` matches nothing, or whose rewrite the guard refuses leaves the page unchanged and
/// warns exactly like the on-disk path does.
///
/// Only the files passed in are touched -- the docs stage's own rendered set -- so a rule aimed
/// at a bindings source file (which `sync-versions` legitimately rewrites) stays inert here.
pub(crate) fn apply_sync_text_replacements_to_rendered(
    content: &str,
    rendered_path: &std::path::Path,
    workspace_root: &std::path::Path,
    replacements: &[TextReplacement],
    version: &str,
) -> String {
    if replacements.is_empty() {
        return content.to_string();
    }
    // Match on `/`-separated strings: the glob a consumer writes uses `/`, while a Windows
    // `Path` renders its separators as `\`, and `Pattern::matches` is the same matcher
    // `glob::glob` expands with. Matching both the path as given and its `workspace_root`-
    // relative form covers an absolute `output` override without changing relative patterns. ~keep
    let normalize = |path: &std::path::Path| path.to_string_lossy().replace('\\', "/");
    let candidate = normalize(rendered_path);
    let relative = rendered_path
        .strip_prefix(workspace_root)
        .map(normalize)
        .unwrap_or_default();

    let mut current = content.to_string();
    for replacement in replacements {
        let pattern = match glob::Pattern::new(&replacement.path) {
            Ok(pattern) => pattern,
            Err(e) => {
                debug!("Invalid glob pattern '{}': {e}", replacement.path);
                continue;
            }
        };
        if !pattern.matches(&candidate) && (relative.is_empty() || !pattern.matches(&relative)) {
            continue;
        }
        match apply_text_replacement_to_content(&current, replacement, version) {
            Ok(TextReplacementOutcome::NotFound) => {
                warn_sync_target_pattern_matched_nothing(rendered_path, &replacement.search);
            }
            Ok(TextReplacementOutcome::AlreadyCurrent) => {}
            Ok(TextReplacementOutcome::Rewritten(rewritten)) => {
                if catch_all_rewrite_is_permitted(rendered_path, &current) {
                    current = rewritten;
                } else {
                    warn_sync_target_not_updated(
                        rendered_path,
                        version,
                        "alef's ownership guard refused the write (no alef marker on a stampable file, so it \
                         reads as hand-written)",
                    );
                }
            }
            Err(e) => {
                warn_sync_target_not_updated(
                    rendered_path,
                    version,
                    &format!("the configured search regex is invalid: {e}"),
                );
            }
        }
    }
    current
}
