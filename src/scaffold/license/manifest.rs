//! Reads the licence each registry manifest declares and the files it publishes.

use std::path::Path;

/// File names alef reads a licence from. `pubspec.yaml`, `Package.swift`, `build.zig.zon` and
/// `go.mod` have no licence field: their registries read the bundled file.
pub(super) fn is_package_manifest(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    matches!(
        name,
        "Cargo.toml"
            | "pyproject.toml"
            | "package.json"
            | "composer.json"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "mix.exs"
            | "pubspec.yaml"
            | "DESCRIPTION"
            | "build.zig.zon"
            | "Package.swift"
            | "go.mod"
            | "gleam.toml"
    ) || [".gemspec", ".csproj", ".podspec"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

const ZIG_PATHS: &str = r"(?s)\.paths\s*=\s*\.\{(.*?)\}";

/// What a manifest says about its licence.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Declared {
    /// An SPDX expression, or the registry's own spelling of it.
    License(String),
    /// Points at a licence file instead of naming the licence.
    File,
    Missing,
    /// Not a publishable package manifest, or a format without a licence field.
    NotApplicable,
}

fn quoted(text: &str) -> Vec<String> {
    let pattern = regex::Regex::new(r#"["']([^"']*)["']"#).expect("valid pattern");
    pattern
        .captures_iter(text)
        .map(|capture| capture[1].to_string())
        .collect()
}

/// The value list of the first line matching `pattern`, joined as SPDX alternatives.
fn assigned(content: &str, pattern: &str) -> Declared {
    let pattern = regex::Regex::new(pattern).expect("valid pattern");
    let values = pattern.captures(content).map(|capture| quoted(&capture[1]));
    match values {
        Some(values) if !values.is_empty() => Declared::License(values.join(" OR ")),
        _ => Declared::Missing,
    }
}

fn toml_value(document: &toml::Value, keys: &[&str]) -> Option<toml::Value> {
    keys.iter().try_fold(document, |value, key| value.get(key)).cloned()
}

fn cargo(content: &str, workspace_license: Option<&str>) -> Declared {
    let Ok(document) = toml::from_str::<toml::Value>(content) else {
        return Declared::Missing;
    };
    let Some(package) = document.get("package") else {
        return match toml_value(&document, &["workspace", "package", "license"])
            .and_then(|v| v.as_str().map(String::from))
        {
            Some(license) => Declared::License(license),
            None => Declared::NotApplicable,
        };
    };
    match package.get("license") {
        Some(toml::Value::String(license)) => Declared::License(license.clone()),
        Some(value) if value.get("workspace").is_some() => {
            workspace_license.map_or(Declared::Missing, |license| Declared::License(license.to_string()))
        }
        _ if package.get("license-file").is_some() => Declared::File,
        _ => Declared::Missing,
    }
}

/// A `[project]` table that only owns a workspace's tooling: PyPI rejects it, or it holds no
/// code.
fn is_workspace_only(document: &toml::Value) -> bool {
    let private = toml_value(document, &["project", "classifiers"])
        .and_then(|value| value.as_array().cloned())
        .is_some_and(|classifiers| {
            classifiers
                .iter()
                .filter_map(toml::Value::as_str)
                .any(|classifier| classifier.starts_with("Private ::"))
        });
    let unpackaged = toml_value(document, &["tool", "uv", "package"]) == Some(toml::Value::Boolean(false));
    let empty = toml_value(document, &["tool", "setuptools", "packages"])
        .and_then(|value| value.as_array().map(Vec::is_empty))
        == Some(true);
    private || unpackaged || empty
}

fn pyproject(content: &str) -> Declared {
    let Ok(document) = toml::from_str::<toml::Value>(content) else {
        return Declared::Missing;
    };
    if document.get("project").is_none() || is_workspace_only(&document) {
        return Declared::NotApplicable;
    }
    match toml_value(&document, &["project", "license"]) {
        Some(toml::Value::String(license)) => Declared::License(license),
        Some(value) => match value.get("text").and_then(toml::Value::as_str) {
            Some(license) => Declared::License(license.to_string()),
            None => Declared::File,
        },
        None => Declared::Missing,
    }
}

fn json(content: &str, name: &str) -> Declared {
    let Ok(document) = serde_json::from_str::<serde_json::Value>(content) else {
        return Declared::Missing;
    };
    if name == "package.json" && document.get("private") == Some(&serde_json::Value::Bool(true)) {
        return Declared::NotApplicable;
    }
    if document.get("name").is_none() {
        return Declared::NotApplicable;
    }
    match document.get("license") {
        Some(serde_json::Value::String(license)) if license.starts_with("SEE LICENSE IN") => Declared::File,
        Some(serde_json::Value::String(license)) => Declared::License(license.clone()),
        Some(serde_json::Value::Array(licenses)) => Declared::License(
            licenses
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join(" OR "),
        ),
        _ => Declared::Missing,
    }
}

fn pom(content: &str) -> Declared {
    let pattern = regex::Regex::new(r"(?s)<licenses>.*?<name>\s*(.*?)\s*</name>").expect("valid pattern");
    pattern
        .captures(content)
        .map_or(Declared::Missing, |capture| Declared::License(capture[1].to_string()))
}

fn gradle(content: &str) -> Declared {
    if !content.contains("pom {") && !content.contains("mavenPublishing") {
        return Declared::NotApplicable;
    }
    assigned(content, r#"(?s)licenses\s*\{.*?name(?:\.set\(|\s*=\s*)("[^"]*")"#)
}

fn is_packable(content: &str) -> bool {
    !content.contains("<IsPackable>false</IsPackable>") && content.contains("<PackageId>")
}

/// The base names of the files a csproj packs.
fn packed(content: &str) -> Vec<String> {
    let item = regex::Regex::new(r"<(?:None|Content)\s[^>]*>").expect("valid pattern");
    let include = regex::Regex::new(r#"Include\s*=\s*"([^"]*)""#).expect("valid pattern");
    item.find_iter(content)
        .map(|found| found.as_str())
        .filter(|item| item.to_ascii_lowercase().contains("pack=\"true\""))
        .filter_map(|item| include.captures(item))
        .flat_map(|capture| {
            capture[1]
                .split(';')
                .filter_map(|path| path.rsplit(['/', '\\']).next())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn csproj(content: &str) -> Declared {
    if !is_packable(content) {
        return Declared::NotApplicable;
    }
    let pattern =
        regex::Regex::new(r"<PackageLicenseExpression>\s*(.*?)\s*</PackageLicenseExpression>").expect("valid pattern");
    match pattern.captures(content) {
        Some(capture) => Declared::License(capture[1].to_string()),
        None if content.contains("<PackageLicenseFile>") => Declared::File,
        None => Declared::Missing,
    }
}

fn description(content: &str) -> Declared {
    let Some(value) = content.lines().find_map(|line| line.strip_prefix("License:")) else {
        return Declared::Missing;
    };
    let value = value.trim().trim_end_matches("+ file LICENSE").trim();
    if value.is_empty() || value == "file LICENSE" {
        return Declared::File;
    }
    let terms: Vec<String> = value.split('|').map(|term| from_r_license(term.trim())).collect();
    Declared::License(terms.join(" OR "))
}

const R_LICENSES: [(&str, &str); 5] = [
    ("Apache-2.0", "Apache License (== 2.0)"),
    ("GPL-2.0-only", "GPL-2"),
    ("GPL-3.0-only", "GPL-3"),
    ("LGPL-2.1-only", "LGPL-2.1"),
    ("LGPL-3.0-only", "LGPL-3"),
];

/// The R `License:` spelling of an SPDX expression.
pub(crate) fn to_r_license(spdx: &str) -> String {
    spdx.split(" OR ")
        .map(|term| {
            let term = term.trim();
            R_LICENSES.iter().find(|(id, _)| *id == term).map_or(term, |(_, r)| *r)
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn from_r_license(term: &str) -> String {
    R_LICENSES
        .iter()
        .find(|(_, r)| *r == term)
        .map_or(term, |(id, _)| *id)
        .to_string()
}

pub(super) fn declared(path: &Path, content: &str, workspace_license: Option<&str>) -> Declared {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    match name {
        "Cargo.toml" => cargo(content, workspace_license),
        "pyproject.toml" => pyproject(content),
        "package.json" | "composer.json" => json(content, name),
        "pom.xml" => pom(content),
        "build.gradle" | "build.gradle.kts" => gradle(content),
        "mix.exs" if content.contains("package:") => assigned(content, r"licenses:\s*\[([^\]]*)\]"),
        "gleam.toml" => assigned(content, r"(?m)^licen[cs]es\s*=\s*\[([^\]]*)\]"),
        "DESCRIPTION" => description(content),
        _ if name.ends_with(".gemspec") => assigned(content, r"\.licenses?\s*=\s*(\[[^\]]*\]|[^\n]+)"),
        _ if name.ends_with(".podspec") => assigned(
            content,
            r#"\.license\s*=\s*(?:\{[^}]*?:type\s*=>\s*)?("[^"]*"|'[^']*')"#,
        ),
        _ if name.ends_with(".csproj") => csproj(content),
        _ => Declared::NotApplicable,
    }
}

/// The alternatives of an SPDX expression, so `(MIT OR Apache-2.0)` and `Apache-2.0 OR MIT`
/// compare equal.
pub(super) fn alternatives(expression: &str) -> std::collections::BTreeSet<String> {
    let trimmed = expression.trim();
    let inner = trimmed
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(trimmed);
    inner
        .split(" OR ")
        .flat_map(|term| term.split('/'))
        .map(|term| term.trim().to_string())
        .filter(|term| !term.is_empty())
        .collect()
}

/// The bundled names a manifest's publish allow-list leaves out.
pub(super) fn unlisted(path: &Path, content: &str, names: &[String]) -> Vec<String> {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let list = match name {
        "Cargo.toml" => r"(?sm)^include\s*=\s*\[(.*?)\]",
        "package.json" => r#"(?s)"files"\s*:\s*\[(.*?)\]"#,
        "pyproject.toml" => r"(?sm)^license-files\s*=\s*\[(.*?)\]",
        "mix.exs" => r"files:\s*~w\((.*?)\)",
        "build.zig.zon" => ZIG_PATHS,
        _ if name.ends_with(".gemspec") => r"Dir\.glob\(%W?\[(.*?)\]",
        _ if name.ends_with(".csproj") && is_packable(content) => "",
        _ => return Vec::new(),
    };
    let entries: Vec<String> = if list.is_empty() {
        packed(content)
    } else {
        let pattern = regex::Regex::new(list).expect("valid pattern");
        let Some(capture) = pattern.captures(content) else {
            return Vec::new();
        };
        if name == "mix.exs" || name.ends_with(".gemspec") {
            capture[1].split_whitespace().map(str::to_string).collect()
        } else {
            quoted(&capture[1])
        }
    };
    // Zig reads an empty path as the whole package. ~keep
    if name == "build.zig.zon" && entries.iter().any(|entry| entry.is_empty() || entry == ".") {
        return Vec::new();
    }
    // npm always packs LICENSE and LICENCE files, whatever `files` lists. ~keep
    names
        .iter()
        .filter(|file| !(name == "package.json" && super::is_license_name(file)))
        .filter(|file| {
            !entries.iter().any(|entry| {
                let entry = entry.trim_start_matches('/');
                entry == file.as_str() || entry.strip_suffix('*').is_some_and(|prefix| file.starts_with(prefix))
            })
        })
        .cloned()
        .collect()
}

/// The entries of a `build.zig.zon` `.paths` list.
pub(super) fn zig_paths(content: &str) -> Vec<String> {
    let pattern = regex::Regex::new(ZIG_PATHS).expect("valid pattern");
    pattern
        .captures(content)
        .map(|capture| quoted(&capture[1]))
        .unwrap_or_default()
}

/// Append the names missing from the array opened by `opening`, keeping its layout.
pub(crate) fn add_to_array(content: &str, opening: &str, prefix: &str, names: &[String]) -> String {
    let Some(start) = content.find(opening).map(|at| at + opening.len()) else {
        return content.to_string();
    };
    let Some(length) = content[start..].find(']') else {
        return content.to_string();
    };
    let body = &content[start..start + length];
    let present = quoted(body);
    let additions: Vec<String> = names
        .iter()
        .map(|name| format!("{prefix}{name}"))
        .filter(|entry| !present.contains(entry))
        .map(|entry| format!("\"{entry}\""))
        .collect();
    if additions.is_empty() {
        return content.to_string();
    }
    let entries = body.trim_end().trim_end_matches(',');
    let tail = &body[body.trim_end().len()..];
    let separator = match body.find('\n') {
        Some(_) => {
            let indent: String = body
                .trim_start_matches(['\r', '\n'])
                .chars()
                .take_while(|c| *c == ' ')
                .collect();
            format!(",\n{indent}")
        }
        None => ", ".to_string(),
    };
    let comma = if entries.trim().is_empty() {
        ""
    } else {
        separator.as_str()
    };
    format!(
        "{}{entries}{comma}{}{tail}{}",
        &content[..start],
        additions.join(&separator),
        &content[start + length..]
    )
}
