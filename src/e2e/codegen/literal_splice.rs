//! Runtime values spliced into the string literals an argument expression was rendered with.
//!
//! An emitter renders a fixture value at any depth: a constructor argument, a list item, a key of a
//! JSON document held in one literal. Two things in it are only known when the generated code runs:
//! the mock server's address ([`MOCK_URL_PLACEHOLDER`]) and the bytes of a
//! `docs.presentation.files` entry. Rewriting the finished literals covers every shape at once.

use super::{MOCK_URL_PLACEHOLDER, mock_url_env_key};
use crate::e2e::escape::{
    escape_csharp, escape_elixir, escape_java, escape_kotlin, escape_php, escape_r, escape_swift, go_string_literal,
    ruby_string_literal,
};
use crate::e2e::fixture::{Fixture, FixtureDocsFileInput};

const FILE_MARKER_PREFIX: &str = "__ALEF_DOC_FILE_";

/// How one host language spells the expressions a splice needs.
pub(crate) struct Host {
    /// The quote characters that delimit a string literal.
    quotes: &'static [char],
    literal: fn(&str) -> String,
    /// `expression` with every `needle` literal replaced by `with`.
    replace: fn(expression: &str, needle: &str, with: &str) -> String,
    /// The variable holding the mock server's address, and the statement declaring it.
    mock_base: fn(argument: &str, fixture_id: &str, env_key: &str) -> (String, String),
    /// Whether the replaced needle includes the JSON quotes around a file's marker, because the
    /// bytes are written as a JSON array rather than as a base64 string.
    bytes_are_array: bool,
    /// The JSON text of the bytes of the file at the `path` literal.
    file_json: fn(path: &str) -> String,
    /// The host bytes value of the file at the `path` literal.
    file_value: fn(path: &str) -> String,
}

/// `value` with each `docs.presentation.files` entry under `prefix` replaced by a marker that
/// [`splice`] turns into a read of that file. Only a position still holding the file's path is
/// marked: anywhere else the value is the fixture's own data. A file that is the whole argument is
/// left alone, because the emitter lowers a `bytes` or `file_path` argument itself.
pub(crate) fn mark_docs_files(
    value: &serde_json::Value,
    files: &[FixtureDocsFileInput],
    prefix: &str,
) -> serde_json::Value {
    let mut marked = value.clone();
    for (index, file) in files.iter().enumerate() {
        if file.field.is_empty() {
            continue;
        }
        let Some(pointer) = file.field.strip_prefix(prefix) else {
            continue;
        };
        if let Some(target) = marked.pointer_mut(pointer)
            && target.as_str() == Some(file.path.as_str())
        {
            *target = serde_json::Value::String(format!("{FILE_MARKER_PREFIX}{index}__"));
        }
    }
    marked
}

/// Where one argument's output starts in the setup lines and argument list.
#[derive(Clone, Copy)]
pub(crate) struct ArgStart {
    pub(crate) arg: usize,
    pub(crate) setup: usize,
    pub(crate) part: usize,
}

impl ArgStart {
    /// The start of argument `arg`, before it has rendered anything.
    pub(crate) fn new(arg: usize, setup_lines: &[String], parts: &[String]) -> Self {
        Self {
            arg,
            setup: setup_lines.len(),
            part: parts.len(),
        }
    }
}

/// Rewrite the literals each argument rendered, and declare the mock server's address ahead of
/// the first setup line of an argument that needs it.
///
/// `takes_mock_url` names the arguments whose placeholders this emitter leaves to the splice.
pub(crate) fn splice(
    host: &Host,
    fixture: &Fixture,
    args: &[crate::e2e::config::ArgMapping],
    starts: &[ArgStart],
    setup_lines: &mut Vec<String>,
    parts: &mut [&mut String],
    takes_mock_url: fn(&crate::e2e::config::ArgMapping) -> bool,
) {
    let mut setup_end = setup_lines.len();
    let mut part_end = parts.len();
    for start in starts.iter().rev() {
        let arg = &args[start.arg];
        // A backend stub is a block of host code rather than rendered fixture data.
        if arg.arg_type != "test_backend" {
            let output = ArgOutput {
                setup_lines: &mut *setup_lines,
                setup: start.setup..setup_end,
                parts: &mut parts[start.part..part_end],
            };
            splice_arg(host, fixture, arg, output, takes_mock_url(arg));
        }
        setup_end = start.setup;
        part_end = start.part;
    }
}

/// The text one argument rendered: a range of the setup lines, and its call arguments.
pub(crate) struct ArgOutput<'a, 'part> {
    pub(crate) setup_lines: &'a mut Vec<String>,
    pub(crate) setup: std::ops::Range<usize>,
    pub(crate) parts: &'a mut [&'part mut String],
}

/// [`splice`] for a single argument.
pub(crate) fn splice_arg(
    host: &Host,
    fixture: &Fixture,
    arg: &crate::e2e::config::ArgMapping,
    output: ArgOutput<'_, '_>,
    mock: bool,
) {
    let files = fixture.docs_files_for_arg(&arg.field);
    rewrite_output(host, fixture, arg, output, &files, mock);
}

/// [`splice_arg`] for an emitter that reads the file fields itself.
pub(crate) fn splice_mock_urls(
    host: &Host,
    fixture: &Fixture,
    arg: &crate::e2e::config::ArgMapping,
    output: ArgOutput<'_, '_>,
) {
    rewrite_output(host, fixture, arg, output, &[], true);
}

fn rewrite_output(
    host: &Host,
    fixture: &Fixture,
    arg: &crate::e2e::config::ArgMapping,
    output: ArgOutput<'_, '_>,
    files: &[FixtureDocsFileInput],
    mock: bool,
) {
    let base = mock.then(|| (host.mock_base)(&arg.name, &fixture.id, &mock_url_env_key(&fixture.id)));
    let base_var = base.as_ref().map(|(variable, _)| variable.as_str());
    let start = output.setup.start;
    let mut used_base = false;
    for text in output.setup_lines[output.setup].iter_mut() {
        used_base |= rewrite(host, text, files, base_var);
    }
    for text in output.parts.iter_mut() {
        used_base |= rewrite(host, text, files, base_var);
    }
    if used_base && let Some((_, declaration)) = base {
        output.setup_lines.insert(start, declaration);
    }
}

/// Rewrite every string literal in `code`; whether one of them took the mock server's address.
fn rewrite(host: &Host, code: &mut String, files: &[FixtureDocsFileInput], base_var: Option<&str>) -> bool {
    let wants_mock = base_var.is_some() && code.contains("mock_url");
    if !wants_mock && !code.contains(FILE_MARKER_PREFIX) {
        return false;
    }
    let mut used_base = false;
    let mut output = String::with_capacity(code.len());
    let mut rest = code.as_str();
    while let Some(open) = rest.find(|c| host.quotes.contains(&c)) {
        let quote = rest[open..].chars().next().unwrap_or('"');
        // Dart's `r'..'` is a raw literal: no escapes, and the prefix belongs to it.
        let raw = quote == '`' || rest[..open].ends_with('r') && !ends_with_identifier(&rest[..open - 1]);
        let start = if raw && quote != '`' { open - 1 } else { open };
        let Some(length) = closing_quote(&rest[open + 1..], quote, raw) else {
            break;
        };
        let end = open + 1 + length + 1;
        let body = &rest[open + 1..end - 1];
        let mut expression = rest[start..end].to_string();
        for (index, file) in files.iter().enumerate() {
            let marker = format!("{FILE_MARKER_PREFIX}{index}__");
            if body == marker {
                expression = (host.file_value)(&(host.literal)(&file.path));
            } else if body.contains(&marker) {
                let needle = if host.bytes_are_array {
                    (host.literal)(&format!("\"{marker}\""))
                } else {
                    (host.literal)(&marker)
                };
                let json = (host.file_json)(&(host.literal)(&file.path));
                expression = (host.replace)(&expression, &needle, &json);
            }
        }
        if let Some(variable) = base_var
            && (body.contains(MOCK_URL_PLACEHOLDER) || body.contains("\\$mock_url"))
        {
            expression = (host.replace)(&expression, &(host.literal)(MOCK_URL_PLACEHOLDER), variable);
            used_base = true;
        }
        output.push_str(&rest[..start]);
        output.push_str(&expression);
        rest = &rest[end..];
    }
    output.push_str(rest);
    *code = output;
    used_base
}

fn ends_with_identifier(text: &str) -> bool {
    text.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$')
}

/// The offset of the quote that closes a literal whose body starts `text`.
fn closing_quote(text: &str, quote: char, raw: bool) -> Option<usize> {
    let mut escaped = false;
    for (offset, character) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if character == '\\' && !raw {
            escaped = true;
        } else if character == quote {
            return Some(offset);
        }
    }
    None
}

fn method_replace(method: &str, expression: &str, needle: &str, with: &str) -> String {
    format!("{expression}.{method}({needle}, {with})")
}

pub(crate) const CSHARP: Host = Host {
    quotes: &['"'],
    literal: |text| format!("\"{}\"", escape_csharp(text)),
    replace: |expression, needle, with| method_replace("Replace", expression, needle, with),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{}_MockBaseUrl", heck::ToUpperCamelCase::to_upper_camel_case(argument));
        let server = super::csharp::MOCK_SERVER_URL_EXPR;
        let declaration = format!(
            "var {variable} = Environment.GetEnvironmentVariable(\"{env_key}\") ?? {server} + \"/fixtures/{fixture_id}\";"
        );
        (variable, declaration)
    },
    bytes_are_array: false,
    file_json: |path| format!("Convert.ToBase64String(System.IO.File.ReadAllBytes({path}))"),
    file_value: |path| format!("System.IO.File.ReadAllBytes({path})"),
};

pub(crate) const JAVA: Host = Host {
    quotes: &['"'],
    literal: |text| format!("\"{}\"", escape_java(text)),
    replace: |expression, needle, with| method_replace("replace", expression, needle, with),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{argument}MockBaseUrl");
        let declaration = format!(
            "String {variable} = System.getProperty(\"mockServer.{fixture_id}\", System.getenv().getOrDefault(\"{env_key}\", System.getProperty(\"mockServerUrl\", System.getenv(\"MOCK_SERVER_URL\")) + \"/fixtures/{fixture_id}\"));"
        );
        (variable, declaration)
    },
    bytes_are_array: false,
    file_json: |path| {
        format!(
            "java.util.Base64.getEncoder().encodeToString(java.nio.file.Files.readAllBytes(java.nio.file.Path.of({path})))"
        )
    },
    file_value: |path| format!("java.nio.file.Files.readAllBytes(java.nio.file.Path.of({path}))"),
};

pub(crate) const KOTLIN: Host = Host {
    quotes: &['"'],
    literal: |text| format!("\"{}\"", escape_kotlin(text)),
    replace: |expression, needle, with| method_replace("replace", expression, needle, with),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{argument}MockBaseUrl");
        let declaration = format!(
            "val {variable} = System.getProperty(\"mockServer.{fixture_id}\", System.getenv(\"{env_key}\") ?: (System.getProperty(\"mockServerUrl\", System.getenv(\"MOCK_SERVER_URL\") ?: \"\") + \"/fixtures/{fixture_id}\"))"
        );
        (variable, declaration)
    },
    bytes_are_array: false,
    file_json: |path| {
        format!(
            "java.util.Base64.getEncoder().encodeToString(java.nio.file.Files.readAllBytes(java.nio.file.Path.of({path})))"
        )
    },
    file_value: |path| format!("java.nio.file.Files.readAllBytes(java.nio.file.Path.of({path}))"),
};

pub(crate) const GO: Host = Host {
    quotes: &['"', '`'],
    literal: go_string_literal,
    replace: |expression, needle, with| format!("strings.ReplaceAll({expression}, {needle}, {with})"),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{argument}MockBaseURL");
        let declaration = format!(
            "{variable} := os.Getenv(\"{env_key}\")\n\tif {variable} == \"\" {{\n\t\t{variable} = os.Getenv(\"MOCK_SERVER_URL\") + \"/fixtures/{fixture_id}\"\n\t}}"
        );
        (variable, declaration)
    },
    bytes_are_array: false,
    file_json: |path| format!("base64.StdEncoding.EncodeToString(mustReadFile({path}))"),
    file_value: |path| format!("mustReadFile({path})"),
};

pub(crate) const PHP: Host = Host {
    quotes: &['"', '\''],
    literal: |text| format!("\"{}\"", escape_php(text)),
    replace: |expression, needle, with| format!("str_replace({needle}, {with}, {expression})"),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("${argument}MockBaseUrl");
        let declaration = format!(
            "{variable} = getenv(\"{env_key}\") ?: (getenv(\"MOCK_SERVER_URL\") . \"/fixtures/{fixture_id}\");"
        );
        (variable, declaration)
    },
    bytes_are_array: true,
    file_json: |path| format!("json_encode(array_values(unpack('C*', file_get_contents({path}))))"),
    file_value: |path| format!("file_get_contents({path})"),
};

pub(crate) const RUBY: Host = Host {
    quotes: &['"', '\''],
    literal: ruby_string_literal,
    replace: |expression, needle, with| method_replace("gsub", expression, needle, with),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{argument}_mock_base_url");
        let declaration = format!(
            "{variable} = ENV.fetch('{env_key}', nil) || \"#{{ENV.fetch('MOCK_SERVER_URL')}}/fixtures/{fixture_id}\""
        );
        (variable, declaration)
    },
    bytes_are_array: true,
    file_json: |path| format!("File.binread({path}).bytes.to_s"),
    file_value: |path| format!("File.binread({path}).bytes"),
};

pub(crate) const ELIXIR: Host = Host {
    quotes: &['"'],
    literal: |text| format!("\"{}\"", escape_elixir(text)),
    replace: |expression, needle, with| format!("String.replace({expression}, {needle}, {with})"),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{argument}_mock_base_url");
        let declaration = format!(
            "{variable} = System.get_env(\"{env_key}\") || \"#{{System.fetch_env!(\"MOCK_SERVER_URL\")}}/fixtures/{fixture_id}\""
        );
        (variable, declaration)
    },
    bytes_are_array: true,
    file_json: |path| format!("Jason.encode!(:binary.bin_to_list(File.read!({path})))"),
    file_value: |path| format!(":binary.bin_to_list(File.read!({path}))"),
};

pub(crate) const R: Host = Host {
    quotes: &['"', '\''],
    literal: |text| format!("\"{}\"", escape_r(text)),
    replace: |expression, needle, with| format!("gsub({needle}, {with}, {expression}, fixed = TRUE)"),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!(".{argument}_mock_base_url");
        let declaration = format!(
            "{variable} <- Sys.getenv(\"{env_key}\", unset = paste0(Sys.getenv(\"MOCK_SERVER_URL\"), \"/fixtures/{fixture_id}\"))"
        );
        (variable, declaration)
    },
    bytes_are_array: true,
    file_json: |path| {
        format!("jsonlite::toJSON(as.integer(readBin({path}, what = \"raw\", n = file.info({path})$size)))")
    },
    file_value: |path| format!("readBin({path}, what = \"raw\", n = file.info({path})$size)"),
};

pub(crate) const SWIFT: Host = Host {
    quotes: &['"'],
    literal: |text| format!("\"{}\"", escape_swift(text)),
    replace: |expression, needle, with| format!("{expression}.replacingOccurrences(of: {needle}, with: {with})"),
    mock_base: |argument, fixture_id, env_key| {
        let variable = format!("{}MockBaseUrl", heck::ToLowerCamelCase::to_lower_camel_case(argument));
        let declaration = format!(
            "let {variable} = ProcessInfo.processInfo.environment[\"{env_key}\"] ?? (AlefE2EMockServer.baseURL + \"/fixtures/{fixture_id}\")"
        );
        (variable, declaration)
    },
    bytes_are_array: true,
    file_json: |path| {
        format!(
            "\"[\" + (try Data(contentsOf: URL(fileURLWithPath: {path}))).map(String.init).joined(separator: \",\") + \"]\""
        )
    },
    file_value: |path| format!("try Data(contentsOf: URL(fileURLWithPath: {path}))"),
};

pub(crate) const DART: Host = Host {
    quotes: &['"', '\''],
    literal: |text| format!("'{}'", super::dart::values::escape_dart(text)),
    replace: |expression, needle, with| method_replace("replaceAll", expression, needle, with),
    mock_base: |argument, fixture_id, _| {
        let variable = format!("{}MockBaseUrl", heck::ToLowerCamelCase::to_lower_camel_case(argument));
        let declaration = format!("final {variable} = _fixtureUrl(\"{fixture_id}\");");
        (variable, declaration)
    },
    bytes_are_array: true,
    file_json: |path| format!("jsonEncode(File({path}).readAsBytesSync())"),
    file_value: |path| format!("File({path}).readAsBytesSync()"),
};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod file_tests;
