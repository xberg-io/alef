//! Constant folding of arithmetic and of array constants converted into collections.

use super::{EvalScope, resolve_ident};
use crate::core::ir::{DefaultValue, TypeRef};

/// Integer and float arithmetic, or `None` where the result is not certain.
pub(super) fn fold_binary(op: &syn::BinOp, lhs: DefaultValue, rhs: DefaultValue) -> Option<DefaultValue> {
    use DefaultValue::{FloatLiteral, IntLiteral};
    match (lhs, rhs) {
        (IntLiteral(a), IntLiteral(b)) => match op {
            syn::BinOp::Add(_) => a.checked_add(b),
            syn::BinOp::Sub(_) => a.checked_sub(b),
            syn::BinOp::Mul(_) => a.checked_mul(b),
            syn::BinOp::Div(_) => a.checked_div(b),
            syn::BinOp::Rem(_) => a.checked_rem(b),
            syn::BinOp::Shl(_) if (0..63).contains(&b) => Some(a << b).filter(|shifted| shifted >> b == a),
            syn::BinOp::Shr(_) if (0..63).contains(&b) => Some(a >> (b as u32)),
            syn::BinOp::BitOr(_) => Some(a | b),
            syn::BinOp::BitAnd(_) => Some(a & b),
            syn::BinOp::BitXor(_) => Some(a ^ b),
            _ => None,
        }
        .map(IntLiteral),
        (FloatLiteral(a), FloatLiteral(b)) => match op {
            syn::BinOp::Add(_) => Some(a + b),
            syn::BinOp::Sub(_) => Some(a - b),
            syn::BinOp::Mul(_) => Some(a * b),
            syn::BinOp::Div(_) if b != 0.0 => Some(a / b),
            _ => None,
        }
        .map(FloatLiteral),
        _ => None,
    }
}

/// The list an array constant becomes once converted into a collection: `NAMES.to_vec()`,
/// `NAMES.map(String::from).to_vec()`, `NAMES.iter().map(..).collect()`.
///
/// Only conversions that keep every element are read, and `map` only over strings. ~keep
pub(super) fn converted_list(expr: &syn::Expr, scope: &EvalScope<'_>) -> Option<DefaultValue> {
    match expr {
        syn::Expr::Path(_) => resolve_ident(expr, scope)
            .filter(|value| matches!(value, DefaultValue::ListLiteral(_) | DefaultValue::Empty)),
        syn::Expr::Reference(syn::ExprReference { expr: inner, .. })
        | syn::Expr::Paren(syn::ExprParen { expr: inner, .. }) => converted_list(inner, scope),
        syn::Expr::MethodCall(call) => {
            let list = converted_list(&call.receiver, scope)?;
            match call.method.to_string().as_str() {
                "to_vec" | "to_owned" | "into" | "iter" | "into_iter" | "copied" | "cloned" | "collect"
                    if call.args.is_empty() =>
                {
                    Some(list)
                }
                "map" if call.args.len() == 1 && is_string_conversion(call.args.first()?) => match &list {
                    DefaultValue::ListLiteral(values)
                        if values.iter().all(|v| matches!(v, DefaultValue::StringLiteral(_))) =>
                    {
                        Some(list)
                    }
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// `String::from`, `ToString::to_string` and friends, or a closure that only converts its argument.
fn is_string_conversion(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Path(path) => {
            let segments: Vec<String> = path.path.segments.iter().map(|s| s.ident.to_string()).collect();
            matches!(
                segments.iter().map(String::as_str).collect::<Vec<_>>().as_slice(),
                ["String", "from"]
                    | ["ToString", "to_string"]
                    | ["ToOwned", "to_owned"]
                    | ["Into", "into"]
                    | ["str", "to_string" | "to_owned" | "into"]
            )
        }
        syn::Expr::Closure(closure) => {
            let mut inputs = closure.inputs.iter();
            let (Some(syn::Pat::Ident(argument)), None) = (inputs.next(), inputs.next()) else {
                return false;
            };
            let syn::Expr::MethodCall(body) = &*closure.body else {
                return false;
            };
            body.args.is_empty()
                && matches!(body.method.to_string().as_str(), "to_string" | "to_owned" | "into")
                && matches!(&*body.receiver, syn::Expr::Path(path) if path.path.is_ident(&argument.ident))
        }
        _ => false,
    }
}

/// Whether collecting into a field of this type keeps the elements apart.
pub(super) fn is_collection(field_ty: Option<&TypeRef>) -> bool {
    match field_ty {
        Some(TypeRef::Vec(_)) => true,
        Some(TypeRef::Optional(inner)) => is_collection(Some(&**inner)),
        _ => false,
    }
}
