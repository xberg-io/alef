//! A parameter named like the function it belongs to.
//!
//! `#[extendr]` and `#[rustler::nif]` expand into a wrapper that binds one local per parameter name
//! and then calls the function by its bare name, so such a local shadows the function (`E0618`).

/// Rename each parameter of `item` that carries its own function's name, and bind it back to that
/// name as the first statement of the body.
pub(crate) fn rename_shadowing_params(item: String) -> String {
    let Some((signature_start, name)) = function_name(&item) else {
        return item;
    };
    let open = signature_start + name.len();
    let Some(close) = closing_paren(&item, open) else {
        return item;
    };
    let Some(body) = item[close..].find('{').map(|offset| close + offset + 1) else {
        return item;
    };
    let params = &item[open + 1..close];
    let Some(at) = param_position(params, name) else {
        return item;
    };
    let mut replacement = format!("{name}_arg");
    while param_position(params, &replacement).is_some() {
        replacement.push('_');
    }
    let mutability = if params[..at].ends_with("mut ") { "mut " } else { "" };
    let at = open + 1 + at;
    format!(
        "{}{replacement}{}\n    let {mutability}{name} = {replacement};{}",
        &item[..at],
        &item[at + name.len()..body],
        &item[body..]
    )
}

/// The byte offset and name of the first function `item` declares, outside comments.
fn function_name(item: &str) -> Option<(usize, &str)> {
    let mut offset = 0;
    for line in item.split_inclusive('\n') {
        let code = line.trim_start();
        if !code.starts_with("//")
            && let Some(at) = line.find("fn ")
        {
            let start = offset + at + "fn ".len();
            let name = item[start..].split(['(', '<']).next()?;
            return (!name.is_empty() && item[start + name.len()..].starts_with('(')).then_some((start, name));
        }
        offset += line.len();
    }
    None
}

fn closing_paren(item: &str, open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, character) in item[open..].char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where `params` declares a parameter called `name`.
fn param_position(params: &str, name: &str) -> Option<usize> {
    let declaration = format!("{name}:");
    params.match_indices(&declaration).map(|(at, _)| at).find(|&at| {
        let before = params[..at].trim_end();
        let before = before.strip_suffix("mut").map_or(before, str::trim_end);
        before.is_empty() || before.ends_with(',')
    })
}

#[cfg(test)]
mod tests {
    use super::rename_shadowing_params;

    #[test]
    fn should_rename_a_parameter_named_like_its_function() {
        let item = "#[extendr]\npub fn holder(holder: &Holder) -> Holder {\n    core::holder(holder)\n}";

        assert_eq!(
            rename_shadowing_params(item.to_string()),
            "#[extendr]\npub fn holder(holder_arg: &Holder) -> Holder {\n    let holder = holder_arg;\n    \
             core::holder(holder)\n}"
        );
    }

    #[test]
    fn should_keep_mutability_and_avoid_a_taken_name() {
        let item = "/// fn label(x)\npub fn label(label_arg: u32, mut label: String) -> String { label }";

        assert_eq!(
            rename_shadowing_params(item.to_string()),
            "/// fn label(x)\npub fn label(label_arg: u32, mut label_arg_: String) -> String {\n    \
             let mut label = label_arg_; label }"
        );
    }

    #[test]
    fn should_leave_other_functions_alone() {
        let item = "pub fn keep(value: Holder, unkeep: u32) -> Holder { value }";

        assert_eq!(rename_shadowing_params(item.to_string()), item);
    }
}
