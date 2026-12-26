//! The serde default of a field whose struct has no `Default`.
//!
//! A binding may let a caller omit such a field only when it can name the value serde would have
//! used; a field whose default it cannot name stays required.

use crate::core::ir::{CoreWrapper, DefaultValue, EnumDef, FieldDef, PrimitiveType, TypeDef, TypeRef};

/// Where the value of an omitted field comes from.
#[derive(Debug, Clone, Copy)]
pub(crate) enum OmittedDefault<'a> {
    /// A bare `#[serde(default)]`: the field type's own `Default`.
    Trait,
    /// A public zero-argument core function.
    Call(&'a str),
    /// The literal extraction folded out of the `default = "path"` function.
    Value(&'a DefaultValue),
}

/// The serde default of `field`, when `owner` has no `Default` that would supply one.
pub(crate) fn omitted_default<'a>(owner: &TypeDef, field: &'a FieldDef) -> Option<OmittedDefault<'a>> {
    if owner.has_default || field.binding_excluded || field.sanitized || matches!(field.ty, TypeRef::Optional(_)) {
        return None;
    }
    field.default.as_ref()?;
    if field.has_bare_serde_default() {
        return Some(OmittedDefault::Trait);
    }
    match field.typed_default.as_ref()? {
        DefaultValue::PublicFunctionCall(path) => Some(OmittedDefault::Call(path)),
        DefaultValue::FunctionCall(_) | DefaultValue::Unresolved(_) => None,
        value => Some(OmittedDefault::Value(value)),
    }
}

/// A Rust expression of the core field's type, evaluated when a binding caller omits the field.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RustDefault {
    /// `None` is `Default::default()`.
    expression: Option<String>,
    /// A literal, which needs no lazy evaluation.
    constant: bool,
}

impl RustDefault {
    fn trait_default() -> Self {
        Self {
            expression: None,
            constant: false,
        }
    }

    /// `option.<this>` yields the field value of a required core field.
    pub(crate) fn unwrap_suffix(&self) -> String {
        match &self.expression {
            None => "unwrap_or_default()".to_string(),
            Some(value) if self.constant => format!("unwrap_or({value})"),
            Some(value) => format!("unwrap_or_else(|| {value})"),
        }
    }

    /// `option.<this>` fills an `Option` core field, or `None` when the default is `None` itself.
    pub(crate) fn or_suffix(&self) -> Option<String> {
        match self.expression.as_deref()? {
            "None" => None,
            value if self.constant => Some(format!("or({value})")),
            value => Some(format!("or_else(|| {value})")),
        }
    }
}

/// The expression for `field`'s serde default in Rust glue that converts into the core type.
///
/// `binding_prefix` names the binding's mirror enums, which convert into the core enum. `None` when
/// the value has no Rust spelling here; the field then stays required.
pub(crate) fn rust_default(
    owner: &TypeDef,
    field: &FieldDef,
    binding_prefix: &str,
    enums: &[EnumDef],
) -> Option<RustDefault> {
    match omitted_default(owner, field)? {
        OmittedDefault::Trait => Some(RustDefault::trait_default()),
        OmittedDefault::Call(path) => Some(RustDefault {
            expression: Some(format!("{path}()")),
            constant: false,
        }),
        OmittedDefault::Value(DefaultValue::Empty) => {
            // `Some(Vec::new())` and `None` both fold to `Empty`.
            (!field.optional).then(RustDefault::trait_default)
        }
        OmittedDefault::Value(DefaultValue::None) => field.optional.then(|| RustDefault {
            expression: Some("None".to_string()),
            constant: true,
        }),
        OmittedDefault::Value(value) => {
            if field.newtype_wrapper.is_some()
                || field.is_boxed
                || !matches!(field.core_wrapper, CoreWrapper::None | CoreWrapper::Cow)
            {
                return None;
            }
            let (expression, constant) = literal(value, &field.ty, field.is_set, binding_prefix, enums)?;
            Some(RustDefault {
                expression: Some(if field.optional {
                    format!("Some({expression})")
                } else {
                    expression
                }),
                constant,
            })
        }
    }
}

/// Marks, in a generated constructor, where the fallback of the field `name` goes. The constructor
/// text is re-split on `", "` to rename parameters, which a default expression would not survive.
pub(crate) fn fallback_marker(name: &str) -> String {
    format!("__alef_default_{name}()")
}

/// The expression for `field`'s serde default in the types a wasm-bindgen constructor takes.
///
/// `mapped_ty` is the binding type of the field. A field holding an exported class stays required:
/// an `Option` parameter takes ownership of the caller's handle, where a required one borrows it.
pub(crate) fn wasm_default(
    owner: &TypeDef,
    field: &FieldDef,
    binding_prefix: &str,
    mapped_ty: &str,
    class_types: &ahash::AHashSet<String>,
    enums: &[EnumDef],
) -> Option<RustDefault> {
    let omitted = omitted_default(owner, field)?;
    let is_class = matches!(&field.ty, TypeRef::Named(name) if class_types.contains(name));
    if is_class
        || field.newtype_wrapper.is_some()
        || field.is_boxed
        || !matches!(field.core_wrapper, CoreWrapper::None | CoreWrapper::Cow)
    {
        return None;
    }
    // An enum the constructor takes as text (or as a `JsValue`) has no variant to name, and the
    // `Default` of that text is not the enum's.
    let element = match &field.ty {
        TypeRef::Vec(element) => element.as_ref(),
        ty => ty,
    };
    if let TypeRef::Named(name) = element
        && enums.iter().any(|candidate| candidate.name == *name)
        && mapped_ty != "JsValue"
    {
        let native = format!("{binding_prefix}{name}");
        if mapped_ty != native && mapped_ty != format!("Vec<{native}>") {
            return None;
        }
    }
    let present = |expression: String, constant: bool| RustDefault {
        expression: Some(if field.optional && expression != "None" {
            format!("Some({expression})")
        } else {
            expression
        }),
        constant,
    };
    match omitted {
        OmittedDefault::Trait => Some(RustDefault::trait_default()),
        OmittedDefault::Call(path) => {
            if field.core_wrapper != CoreWrapper::None || mapped_ty == "JsValue" {
                return None;
            }
            let call = format!("{path}()");
            let converted = match &field.ty {
                TypeRef::Primitive(_) | TypeRef::String => call,
                TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Primitive(_) | TypeRef::String) => call,
                TypeRef::Duration if field.optional => format!("{call}.map(|d| d.as_millis() as u64)"),
                TypeRef::Duration => format!("{call}.as_millis() as u64"),
                TypeRef::Named(_) if field.optional => format!("{call}.map(Into::into)"),
                TypeRef::Named(_) => format!("{call}.into()"),
                _ => return None,
            };
            Some(RustDefault {
                expression: Some(converted),
                constant: false,
            })
        }
        OmittedDefault::Value(DefaultValue::Empty) => (!field.optional).then(RustDefault::trait_default),
        OmittedDefault::Value(DefaultValue::None) => field.optional.then(|| present("None".to_string(), true)),
        OmittedDefault::Value(value) => {
            let (expression, constant) = match (value, &field.ty) {
                (DefaultValue::IntLiteral(millis), TypeRef::Duration) => (millis.to_string(), true),
                (DefaultValue::EnumVariant(variant), TypeRef::Named(name)) if mapped_ty != "JsValue" => (
                    format!("{binding_prefix}{name}::{}", native_unit_variant(enums, name, variant)?),
                    true,
                ),
                (DefaultValue::EnumVariant(_), TypeRef::Named(_)) => return None,
                _ => literal(value, &field.ty, field.is_set, binding_prefix, enums)?,
            };
            Some(present(expression, constant))
        }
    }
}

/// The name of `variant`, when a binding declares `enum_name` as a native unit enum holding it.
///
/// A tagged or data-carrying enum is mirrored by a struct or a wrapper with no variants, and a
/// constant such as `Limits::SMALL` reads like a variant but names none.
fn native_unit_variant<'a>(enums: &[EnumDef], enum_name: &str, variant: &'a str) -> Option<&'a str> {
    let variant = variant.rsplit("::").next()?;
    let definition = enums.iter().find(|candidate| candidate.name == enum_name)?;
    let native = definition.serde_tag.is_none()
        && definition.variants.iter().all(|candidate| candidate.fields.is_empty())
        && definition
            .variants
            .iter()
            .any(|candidate| candidate.name == variant && candidate.cfg.is_none() && !candidate.binding_excluded);
    native.then_some(variant)
}

/// `value` as a Rust expression of type `ty`, and whether it is a constant.
fn literal(
    value: &DefaultValue,
    ty: &TypeRef,
    is_set: bool,
    binding_prefix: &str,
    enums: &[EnumDef],
) -> Option<(String, bool)> {
    Some(match (value, ty) {
        (DefaultValue::BoolLiteral(value), TypeRef::Primitive(PrimitiveType::Bool)) => (value.to_string(), true),
        (DefaultValue::IntLiteral(value), TypeRef::Primitive(primitive))
            if !matches!(primitive, PrimitiveType::Bool | PrimitiveType::F32 | PrimitiveType::F64) =>
        {
            (value.to_string(), true)
        }
        // NAPI renames a wide integer to its checking wrapper or `bigint` marker; the core field is
        // still the integer. ~keep
        (DefaultValue::IntLiteral(value), TypeRef::Named(name))
            if crate::backends::napi::wide_ints::dts_scalar(name).is_some() =>
        {
            (value.to_string(), true)
        }
        (DefaultValue::IntLiteral(millis), TypeRef::Duration) => {
            (format!("std::time::Duration::from_millis({millis})"), true)
        }
        (DefaultValue::FloatLiteral(value), TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64)) => {
            (format!("{value:?}"), true)
        }
        (DefaultValue::StringLiteral(value), TypeRef::String | TypeRef::Path) => (format!("{value:?}.into()"), false),
        (DefaultValue::StringLiteral(value), TypeRef::Char) => {
            let first = value.chars().next()?;
            (format!("{first:?}"), true)
        }
        (DefaultValue::EnumVariant(variant), TypeRef::Named(name)) => {
            let variant = native_unit_variant(enums, name, variant)?;
            (format!("{binding_prefix}{name}::{variant}.into()"), false)
        }
        (DefaultValue::ListLiteral(items), TypeRef::Vec(element)) => {
            let items = items
                .iter()
                .map(|item| literal(item, element, false, binding_prefix, enums).map(|(item, _)| item))
                .collect::<Option<Vec<_>>>()?
                .join(", ");
            if is_set {
                (format!("[{items}].into_iter().collect()"), false)
            } else {
                (format!("vec![{items}]"), false)
            }
        }
        _ => return None,
    })
}
