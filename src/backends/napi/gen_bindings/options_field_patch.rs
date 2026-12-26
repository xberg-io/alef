//! Point the options-to-core conversion at the trait bridge instead of the field's default.

use anyhow::Context;
use syn::spanned::Spanned;
use syn::visit::Visit;

/// In every `From`/`TryFrom<{js_type}>` impl for `options_type`, replace the value of
/// `__result.{field} = Default::default()` with `value`.
///
/// The impls are found in the parsed source: a conversion made fallible is re-emitted from its
/// tokens, spaced unlike anything a text match on the other form would find (#1273).
pub(super) fn use_bridge_for_field(
    content: &mut String,
    js_type: &str,
    options_type: &str,
    field: &str,
    value: &str,
) -> anyhow::Result<()> {
    let file = syn::parse_file(content).context("parsing the generated Node bindings")?;
    let mut defaults = Defaults {
        field,
        ranges: Vec::new(),
    };
    for item in &file.items {
        let syn::Item::Impl(item) = item else { continue };
        if converts(item, js_type, options_type) {
            defaults.visit_item_impl(item);
        }
    }
    for range in defaults.ranges.into_iter().rev() {
        content.replace_range(range, value);
    }
    Ok(())
}

fn converts(item: &syn::ItemImpl, js_type: &str, options_type: &str) -> bool {
    let Some(conversion) = item.trait_.as_ref().and_then(|(path, _)| path.segments.last()) else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(arguments) = &conversion.arguments else {
        return false;
    };
    let from_js = arguments.args.iter().any(
        |argument| matches!(argument, syn::GenericArgument::Type(syn::Type::Path(ty)) if ty.path.is_ident(js_type)),
    );
    let to_options = matches!(&*item.self_ty, syn::Type::Path(ty)
        if ty.path.segments.last().is_some_and(|segment| segment.ident == options_type));
    (conversion.ident == "From" || conversion.ident == "TryFrom") && from_js && to_options
}

struct Defaults<'a> {
    field: &'a str,
    ranges: Vec<std::ops::Range<usize>>,
}

impl<'ast> Visit<'ast> for Defaults<'_> {
    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        let target = matches!(&*assign.left, syn::Expr::Field(access)
            if matches!(&access.member, syn::Member::Named(name) if name == self.field)
                && matches!(&*access.base, syn::Expr::Path(base) if base.path.is_ident("__result")));
        let default = matches!(&*assign.right, syn::Expr::Call(call)
            if matches!(&*call.func, syn::Expr::Path(function)
                if function.path.segments.iter().map(|segment| segment.ident.to_string()).eq(["Default", "default"])));
        if target && default {
            self.ranges.push(assign.right.span().byte_range());
        }
        syn::visit::visit_expr_assign(self, assign);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patched(source: &str) -> String {
        let mut content = source.to_string();
        use_bridge_for_field(&mut content, "JsConfig", "Config", "hook", "bridged(val.hook)").expect("parses");
        content
    }

    #[test]
    fn replaces_the_default_in_both_conversion_forms_and_nowhere_else() {
        let infallible = "impl From<JsConfig> for core::Config { fn from(val: JsConfig) -> Self { \
                          let mut __result = core::Config::default(); __result.hook = Default::default(); __result } }";
        let fallible = "impl TryFrom < JsConfig > for core :: Config { type Error = E ; fn try_from (val : JsConfig) \
                        -> Result < Self , E > { Ok ({ __result . hook = Default :: default () ; __result }) } }";
        let other = "impl From<JsOther> for core::Other { fn from(val: JsOther) -> Self { \
                     __result.hook = Default::default(); __result } }";

        for conversion in [infallible, fallible] {
            let out = patched(&format!("{other}\n{conversion}"));
            assert!(out.starts_with(other), "{out}");
            assert!(out.contains("bridged(val.hook)"), "{out}");
            assert_eq!(out.matches("Default").count(), 1, "{out}");
        }
    }
}
