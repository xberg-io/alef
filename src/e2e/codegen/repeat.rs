//! Support for a fixture's `repeat`: every call must receive the same objects, so an argument the
//! generator builds inline is bound to a variable first.

/// Split `arguments` at its top-level commas and bind each expression that constructs a value.
/// Returns the declarations and the argument list that names them. `name` receives a 1-based
/// position; a `label:` or `keyword=` in front of an argument stays at the call.
pub(crate) fn hoist_arguments(
    arguments: &str,
    name: impl Fn(usize) -> String,
    declare: impl Fn(&str, &str) -> String,
) -> (Vec<String>, String) {
    hoist_arguments_keeping(arguments, |_| false, name, declare)
}

/// [`hoist_arguments`], leaving at the call any expression `keep` accepts, for a value whose type
/// the target can only infer from the parameter it is passed to.
pub(crate) fn hoist_arguments_keeping(
    arguments: &str,
    keep: impl Fn(&str) -> bool,
    name: impl Fn(usize) -> String,
    declare: impl Fn(&str, &str) -> String,
) -> (Vec<String>, String) {
    let mut declarations = Vec::new();
    let rebound: Vec<String> = split_arguments(arguments)
        .into_iter()
        .enumerate()
        .map(|(index, argument)| {
            let (label, expression) = split_label(argument.trim());
            if is_reusable(expression) || keep(expression) {
                return format!("{label}{expression}");
            }
            let variable = name(index + 1);
            declarations.push(declare(&variable, expression));
            format!("{label}{variable}")
        })
        .collect();
    (declarations, rebound.join(", "))
}

fn split_arguments(arguments: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut generics, mut start) = (0_i32, 0_i32, 0);
    let mut quote = None;
    let mut escaped = false;
    let mut previous = ' ';
    for (at, character) in arguments.char_indices() {
        if let Some(open) = quote {
            if !escaped && character == open {
                quote = None;
            }
            escaped = !escaped && character == '\\' && open != '`';
        } else {
            match character {
                '"' | '\'' | '`' => quote = Some(character),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '<' if previous.is_alphanumeric() => generics += 1,
                '>' if generics > 0 && !matches!(previous, '=' | '-') => generics -= 1,
                ',' if depth == 0 && generics == 0 => {
                    parts.push(&arguments[start..at]);
                    start = at + 1;
                }
                _ => {}
            }
        }
        previous = character;
    }
    parts.push(&arguments[start..]);
    parts.retain(|part| !part.trim().is_empty());
    parts
}

fn split_label(argument: &str) -> (&str, &str) {
    let word = argument
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(argument.len());
    let rest = &argument[word..];
    let separator = [": ", " = ", "="]
        .into_iter()
        .find(|separator| rest.starts_with(separator) && !rest.starts_with("=="));
    match separator {
        Some(separator) if word > 0 => argument.split_at(word + separator.len()),
        _ => ("", argument),
    }
}

/// A variable or a literal value, which evaluates to the same thing on every call.
fn is_reusable(expression: &str) -> bool {
    let is_name = expression
        .trim_start_matches(['$', '&'])
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_');
    let is_string = ['"', '\'', '`'].into_iter().any(|quote| {
        expression.len() > 1
            && expression.starts_with(quote)
            && expression.ends_with(quote)
            && !expression[1..expression.len() - 1].contains(quote)
    });
    is_name || is_string || expression.parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::hoist_arguments;

    fn hoist(arguments: &str) -> (Vec<String>, String) {
        hoist_arguments(
            arguments,
            |n| format!("a{n}"),
            |name, value| format!("{name} = {value}"),
        )
    }

    #[test]
    fn constructed_values_are_bound_and_literals_and_names_stay() {
        let (declarations, arguments) = hoist(r#""a,b", config, new Config { A = 1, B = "}" }, 3, null"#);
        assert_eq!(declarations, [r#"a3 = new Config { A = 1, B = "}" }"#]);
        assert_eq!(arguments, r#""a,b", config, a3, 3, null"#);
    }

    #[test]
    fn spaced_keyword_names_stay_at_the_call() {
        let (declarations, arguments) = hoist("path = \"x\", config = Config$default()");
        assert_eq!(declarations, ["a2 = Config$default()"]);
        assert_eq!(arguments, "path = \"x\", config = a2");
    }

    #[test]
    fn labels_stay_at_the_call_and_generic_commas_do_not_split() {
        let (declarations, arguments) = hoist("path: \"x\", config: make(1, 2), new Map<String, Object>()");
        assert_eq!(declarations, ["a2 = make(1, 2)", "a3 = new Map<String, Object>()"]);
        assert_eq!(arguments, "path: \"x\", config: a2, a3");
    }
}
