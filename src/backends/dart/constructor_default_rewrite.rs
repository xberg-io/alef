use anyhow::Context as _;

/// Apply only defaults explicitly carried by the generated mirror. FRB attributes cannot express enum or null defaults. ~keep
pub fn apply_constructor_defaults(source: &str, mirror: &str) -> anyhow::Result<String> {
    let mut result = source.to_string();
    for line in mirror.lines() {
        let Some(comment) = line.trim_start().strip_prefix("// ") else {
            continue;
        };
        let comment = comment.strip_prefix("~keep ").unwrap_or(comment);
        // `alef-field-default` covers every mirrored type, and FRB generates a class only for the
        // types the bridge reaches; a recorded constructor extension must exist. ~keep
        let (metadata, class_required, fallback) =
            if let Some(metadata) = comment.strip_prefix("alef-constructor-default: ") {
                (metadata, true, false)
            } else if let Some(metadata) = comment.strip_prefix("alef-field-default: ") {
                (metadata, false, false)
            } else if let Some(metadata) = comment.strip_prefix("alef-field-fallback: ") {
                (metadata, false, true)
            } else {
                continue;
            };
        let [owner, field, value]: [String; 3] =
            serde_json::from_str(metadata).context("reading generated FRB constructor default metadata")?;
        if !class_required && !class_pattern(&owner)?.is_match(&result) {
            continue;
        }
        // A field that already has a fallback keeps it on a second pass. ~keep
        if has_fallback(&result, &owner, &field)? {
            continue;
        }
        if fallback {
            apply_fallback(&mut result, &owner, &field, &value)?;
        } else {
            apply_default(&mut result, &owner, &field, &value)?;
        }
    }
    Ok(result)
}

fn class_pattern(owner: &str) -> anyhow::Result<regex::Regex> {
    Ok(regex::Regex::new(&format!(
        r"\bclass\s+{}\b[^{{]*\{{",
        regex::escape(owner)
    ))?)
}

/// The byte ranges of a generated constructor inside `source`.
struct Constructor {
    class_start: usize,
    class_end: usize,
    /// The constructor name.
    name: usize,
    /// Just past the `{` that opens the named parameters.
    parameters: usize,
}

fn constructor(source: &str, owner: &str) -> anyhow::Result<Constructor> {
    let class_start = class_pattern(owner)?
        .find(source)
        .ok_or_else(|| anyhow::anyhow!("FRB class {owner} is missing"))?
        .end();
    let class_end = delimiters(&source[class_start..], '}')
        .last()
        .copied()
        .context("FRB class has no closing brace")?
        + class_start;
    let pattern = regex::Regex::new(&format!(r"\b{}\s*\(\s*\{{", regex::escape(owner)))?;
    let found = pattern
        .find(&source[class_start..class_end])
        .ok_or_else(|| anyhow::anyhow!("FRB constructor {owner} is missing"))?;
    Ok(Constructor {
        class_start,
        class_end,
        name: class_start + found.start(),
        parameters: class_start + found.end(),
    })
}

/// The byte range of the `this.field` parameter, without its indentation.
fn parameter_range(source: &str, owner: &str, field: &str) -> anyhow::Result<std::ops::Range<usize>> {
    let constructor = constructor(source, owner)?;
    let start = constructor.parameters;
    let parameter = regex::Regex::new(&format!(r"^(?:required\s+)?this\.{}\b", regex::escape(field)))?;
    let mut previous = 0;
    for end in delimiters(&source[start..constructor.class_end], '}') {
        let segment = &source[start + previous..start + end];
        if parameter.is_match(segment.trim()) {
            let indent = segment.len() - segment.trim_start().len();
            return Ok(start + previous + indent..start + end);
        }
        previous = end + 1;
    }
    anyhow::bail!("FRB constructor {owner}.{field} is missing")
}

fn apply_default(source: &mut String, owner: &str, field: &str, value: &str) -> anyhow::Result<()> {
    let range = parameter_range(source, owner, field)?;
    let rendered = crate::backends::dart::template_env::render(
        "constructor_default_param.jinja",
        crate::alef_context! { name => field, default_value => value },
    );
    source.replace_range(range, rendered.trim().trim_end_matches(','));
    Ok(())
}

fn has_fallback(source: &str, owner: &str, field: &str) -> anyhow::Result<bool> {
    if !class_pattern(owner)?.is_match(source) {
        return Ok(false);
    }
    let constructor = constructor(source, owner)?;
    let field = regex::escape(field);
    let pattern = regex::Regex::new(&format!(
        r"\b{field}\s*=\s*(?:{field}\s*\?\?|identical\(\s*{field}\s*,)"
    ))?;
    Ok(pattern.is_match(&source[constructor.parameters..constructor.class_end]))
}

/// Make the parameter of `field` optional and give the field `value` when it is omitted. The
/// constructor loses `const`, which cannot evaluate the fallback.
///
/// A nullable field takes a sentinel instead of `null`, so that an explicit `null` stays `null`.
fn apply_fallback(source: &mut String, owner: &str, field: &str, value: &str) -> anyhow::Result<()> {
    let found = constructor(source, owner)?;
    let declaration = regex::Regex::new(&format!(r"\bfinal\s+([^;=]+?)\s+{}\s*;", regex::escape(field)))?;
    let ty = declaration
        .captures(&source[found.class_start..found.class_end])
        .map(|captures| captures[1].to_string())
        .ok_or_else(|| anyhow::anyhow!("FRB field {owner}.{field} is missing"))?;
    let nullable = ty.ends_with('?');
    let (parameter, initializer) = if nullable {
        (
            format!("Object? {field} = const _AlefUnset()"),
            format!("{field} = identical({field}, const _AlefUnset()) ? {value} : {field} as {ty}"),
        )
    } else {
        (format!("{ty}? {field}"), format!("{field} = {field} ?? {value}"))
    };

    // Edit from the end of the constructor to its start, so earlier offsets stay valid. ~keep
    let body = &source[found.parameters..found.class_end];
    let brace = delimiters(body, '}')
        .last()
        .copied()
        .context("FRB constructor has no closing brace")?;
    let close = found.parameters
        + brace
        + body[brace..]
            .find(')')
            .context("FRB constructor has no closing parenthesis")?
        + 1;
    let end = delimiters(&source[close..found.class_end], ';')
        .last()
        .copied()
        .context("FRB constructor has no end")?
        + close;
    let separator = if source[close..end].trim_start().starts_with(':') {
        ",\n       "
    } else {
        " : "
    };
    source.insert_str(end, &format!("{separator}{initializer}"));
    let range = parameter_range(source, owner, field)?;
    source.replace_range(range, &parameter);
    let prefix = source[..found.name].trim_end();
    if let Some(start) = prefix.strip_suffix("const").map(str::len) {
        source.replace_range(start..found.name, "");
    }
    if nullable && !source.contains("class _AlefUnset") {
        source.push_str("\nclass _AlefUnset {\n  const _AlefUnset();\n}\n");
    }
    Ok(())
}

fn delimiters(source: &str, closing: char) -> Vec<usize> {
    let mut result = Vec::new();
    let mut depth = 0;
    let mut characters = source.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if skip_literal_or_comment(character, &mut characters) {
            continue;
        }
        if depth == 0 && character == closing {
            result.push(index);
            break;
        }
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => result.push(index),
            _ => {}
        }
    }
    result
}

fn skip_literal_or_comment(character: char, characters: &mut std::iter::Peekable<std::str::CharIndices<'_>>) -> bool {
    if matches!(character, '\'' | '"') {
        while let Some((_, next)) = characters.next() {
            if next == '\\' {
                characters.next();
            } else if next == character {
                break;
            }
        }
        return true;
    }
    if character != '/' {
        return false;
    }
    match characters.peek().map(|(_, character)| *character) {
        Some('/') => {
            characters.find(|(_, character)| *character == '\n');
            true
        }
        Some('*') => {
            characters.next();
            while let Some((_, next)) = characters.next() {
                if next == '*' && characters.next_if(|(_, character)| *character == '/').is_some() {
                    break;
                }
            }
            true
        }
        _ => false,
    }
}
