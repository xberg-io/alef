//! The arguments of a fixture's `repeat` calls (#1263).

/// How an argument is shared by repeated calls: the binding it needs, if it is built in place,
/// then the text the last call passes and the text every earlier call passes.
pub(super) fn share_argument(expression: &str, position: usize) -> (Option<String>, String, String) {
    let is_name = |text: &str| {
        !matches!(text, "None" | "true" | "false")
            && text.chars().all(|c| c.is_alphanumeric() || c == '_')
            && text.starts_with(|c: char| c.is_alphabetic() || c == '_')
    };
    let clone = |name: &str| format!("std::clone::Clone::clone(&{name})");
    if is_name(expression) {
        return (None, expression.to_string(), clone(expression));
    }
    if let Some(name) = expression.strip_prefix("Some(").and_then(|rest| rest.strip_suffix(')'))
        && is_name(name)
    {
        return (None, expression.to_string(), format!("Some({})", clone(name)));
    }
    if !expression.starts_with("std::sync::Arc::new(") {
        // Borrows, literals and conversions of a binding, which leave the binding in place. ~keep
        return (None, expression.to_string(), expression.to_string());
    }
    let name = format!("repeat_arg_{position}");
    let earlier = clone(&name);
    (Some(format!("let {name} = {expression};")), name, earlier)
}

#[cfg(test)]
mod tests {
    use super::share_argument;

    #[test]
    fn a_stub_built_in_place_is_bound_once_and_cloned_for_earlier_calls() {
        let (declaration, last, earlier) = share_argument("std::sync::Arc::new(Stub { _name: \"a\" })", 2);
        assert_eq!(
            declaration.as_deref(),
            Some("let repeat_arg_2 = std::sync::Arc::new(Stub { _name: \"a\" });")
        );
        assert_eq!(last, "repeat_arg_2");
        assert_eq!(earlier, "std::clone::Clone::clone(&repeat_arg_2)");
    }

    #[test]
    fn owned_bindings_are_cloned_and_borrows_are_passed_as_written() {
        let earlier = |expression| share_argument(expression, 1).2;
        assert_eq!(earlier("config"), "std::clone::Clone::clone(&config)");
        assert_eq!(earlier("Some(config)"), "Some(std::clone::Clone::clone(&config))");
        for borrowed in ["&config", "Some(config.clone())", "path.to_string()", "None", "3"] {
            assert_eq!(earlier(borrowed), borrowed);
        }
    }
}
