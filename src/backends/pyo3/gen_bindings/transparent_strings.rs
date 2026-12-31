use crate::codegen::conversions::bytes_vec::{bytes_list_to_core, is_bytes_list};
use crate::codegen::generators::binding_helpers::resolve_err_conv;
use crate::codegen::generators::{AdapterBodies, RustBindingConfig};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{
    CoreWrapper, EnumDef, FieldDef, FunctionDef, MethodDef, NewtypeContainer, NewtypeConversion, NewtypeWrapper,
    ParamDef, ReceiverKind, TypeDef, TypeRef,
};

fn has_explicit_paths(wrapper: &str) -> bool {
    NewtypeWrapper::decode(wrapper).is_ok_and(|decoded| !decoded.explicit_paths().is_empty())
}

fn root_optional_transparent_constructor(wrapper: &str) -> Option<String> {
    let decoded = NewtypeWrapper::decode(wrapper).ok()?;
    let [metadata] = decoded.explicit_paths() else {
        return None;
    };
    if metadata.containers.as_slice() != [NewtypeContainer::Optional] {
        return None;
    }
    let NewtypeConversion::TransparentString { from, .. } = &metadata.conversion else {
        return None;
    };
    Some(format!("{}::{from}", metadata.rust_path))
}

fn apply_newtype_to_core(expr: &str, ty: &TypeRef, optional: bool, wrapper: &str) -> String {
    root_optional_transparent_constructor(wrapper).map_or_else(
        || crate::codegen::conversions::helpers::apply_field_newtype_to_core(expr, ty, optional, wrapper),
        |constructor| format!("({expr}).map({constructor})"),
    )
}

fn root_optional_closure_rewrite(source: &str, wrapper: &str) -> Option<(String, String)> {
    let constructor = root_optional_transparent_constructor(wrapper)?;
    Some((
        format!("({source}).map(|value| {constructor}(value))"),
        format!("({source}).map({constructor})"),
    ))
}

fn apply_expected_closure_rewrites(
    mut generated: String,
    rewrites: impl IntoIterator<Item = (String, String)>,
    owner: &str,
) -> String {
    let mut expected = std::collections::BTreeMap::<String, (String, usize)>::new();
    for (redundant, direct) in rewrites {
        let entry = expected.entry(redundant).or_insert((direct, 0));
        entry.1 += 1;
    }
    for (redundant, (direct, expected_count)) in expected {
        let redundant_count = generated.matches(&redundant).count();
        let direct_count = generated.matches(&direct).count();
        match (redundant_count, direct_count) {
            (count, 0) if count == expected_count => generated = generated.replace(&redundant, &direct),
            (0, count) if count >= expected_count => {}
            _ => panic!(
                "PyO3 root-optional transparent-string conversion for {owner} expected {expected_count} exact closure(s), \
                 found {redundant_count} redundant and {direct_count} direct"
            ),
        }
    }
    generated
}

pub(super) fn rewrite_function_root_optional_params(generated: String, function: &FunctionDef) -> String {
    let rewrites = function.params.iter().enumerate().filter_map(|(index, param)| {
        let source = if crate::codegen::shared::is_promoted_optional(&function.params, index) {
            format!("{}.expect(\"'{}' is required\")", param.name, param.name)
        } else {
            param.name.clone()
        };
        root_optional_closure_rewrite(&source, param.newtype_wrapper.as_deref()?)
    });
    apply_expected_closure_rewrites(generated, rewrites, &function.name)
}

pub(super) fn rewrite_data_enum_root_optional_fields(
    generated: String,
    enum_def: &EnumDef,
    is_host_enum: bool,
) -> String {
    let rewrites = crate::codegen::generators::collect_pyo3_variant_constructors(enum_def)
        .into_iter()
        .filter(|constructor| {
            enum_def
                .variants
                .iter()
                .find(|variant| variant.name == constructor.variant_name)
                .is_some_and(|variant| {
                    crate::codegen::generators::variant_constructor_is_reachable(variant, is_host_enum)
                })
        })
        .flat_map(|constructor| {
            constructor
                .params
                .iter()
                .enumerate()
                .filter_map(|(index, param)| {
                    let source = if crate::codegen::shared::is_promoted_optional(&constructor.params, index) {
                        format!("{}.unwrap_or_default()", param.name)
                    } else {
                        param.name.clone()
                    };
                    root_optional_closure_rewrite(&source, param.newtype_wrapper.as_deref()?)
                })
                .collect::<Vec<_>>()
        });
    apply_expected_closure_rewrites(generated, rewrites, &enum_def.name)
}

fn flattened_optional_wrapper(wrapper: &str) -> String {
    let NewtypeWrapper::Explicit(mut paths) =
        NewtypeWrapper::decode(wrapper).expect("newtype metadata must be validated before PyO3 codegen")
    else {
        return wrapper.to_string();
    };
    for path in &mut paths {
        if path.containers.first() == Some(&NewtypeContainer::Optional) {
            path.containers.remove(0);
        }
    }
    NewtypeWrapper::encode_explicit(&paths)
}

fn contains_named(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => contains_named(inner),
        TypeRef::Map(key, value) => contains_named(key) || contains_named(value),
        _ => false,
    }
}

fn container_type_hint(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Optional(inner) => format!("Option<{}>", container_type_hint(inner)),
        TypeRef::Vec(inner) => format!("Vec<{}>", container_type_hint(inner)),
        TypeRef::Map(key, value) => format!(
            "std::collections::HashMap<{}, {}>",
            container_type_hint(key),
            container_type_hint(value)
        ),
        _ => "_".to_string(),
    }
}

fn convert_named_leaves(expr: &str, ty: &TypeRef) -> String {
    if !contains_named(ty) {
        return expr.to_string();
    }
    match ty {
        TypeRef::Named(_) => format!("({expr}).into()"),
        TypeRef::Optional(inner) => {
            let converted = convert_named_leaves("value", inner);
            let type_hint = container_type_hint(inner);
            format!("({expr}).map(|value: {type_hint}| {converted})")
        }
        TypeRef::Vec(inner) => {
            let converted = convert_named_leaves("value", inner);
            format!("({expr}).into_iter().map(|value| {converted}).collect()")
        }
        TypeRef::Map(key, value) => {
            let converted_key = convert_named_leaves("key", key);
            let converted_value = convert_named_leaves("value", value);
            format!("({expr}).into_iter().map(|(key, value)| ({converted_key}, {converted_value})).collect()")
        }
        _ => expr.to_string(),
    }
}

fn explicit_field_wrapper(field: &FieldDef) -> Option<&str> {
    field
        .newtype_wrapper
        .as_deref()
        .filter(|wrapper| has_explicit_paths(wrapper))
}

fn has_additional_core_wrappers(field: &FieldDef) -> bool {
    field.is_boxed || field.core_wrapper != CoreWrapper::None || field.vec_inner_core_wrapper != CoreWrapper::None
}

pub(super) fn reject_unsupported_flattened_wrapper_fields(
    api: &crate::core::ir::ApiSurface,
    mut type_is_emitted: impl FnMut(&TypeDef) -> bool,
) -> anyhow::Result<()> {
    for typ in api.types.iter().filter(|typ| type_is_emitted(typ)) {
        for field in &typ.fields {
            if field.binding_excluded {
                continue;
            }
            let flattened_explicit =
                field.optional && matches!(field.ty, TypeRef::Optional(_)) && explicit_field_wrapper(field).is_some();
            if flattened_explicit && has_additional_core_wrappers(field) {
                anyhow::bail!(
                    "PyO3 cannot generate flattened explicit-wrapper field {}.{} with additional core wrapper {:?}, \
                     boxed={}, vec-inner wrapper {:?}",
                    typ.name,
                    field.name,
                    field.core_wrapper,
                    field.is_boxed,
                    field.vec_inner_core_wrapper,
                );
            }
        }
    }
    Ok(())
}

fn binding_to_core_field_expr(field: &FieldDef, binding_name: &str) -> Option<String> {
    let wrapper = explicit_field_wrapper(field)?;
    if has_additional_core_wrappers(field) {
        return None;
    }
    let source = format!("val.{binding_name}");
    let flattened = field.optional && matches!(field.ty, TypeRef::Optional(_));
    if !flattened {
        let constructor = root_optional_transparent_constructor(wrapper)?;
        return Some(format!("({source}).map({constructor})"));
    }
    let adjusted_wrapper = flattened_optional_wrapper(wrapper);
    let converted = apply_newtype_to_core(&source, &field.ty, false, &adjusted_wrapper);
    let converted = convert_named_leaves(&converted, &field.ty);
    Some(format!("({converted}).map(Some)"))
}

fn core_to_binding_field_expr(field: &FieldDef) -> Option<String> {
    let wrapper = explicit_field_wrapper(field)?;
    if has_additional_core_wrappers(field) {
        return None;
    }
    let flattened = field.optional && matches!(field.ty, TypeRef::Optional(_));
    if !flattened {
        return None;
    }
    let source = format!("val.{}.flatten()", field.name);
    let adjusted_wrapper = flattened_optional_wrapper(wrapper);
    let converted = crate::codegen::conversions::helpers::apply_field_newtype_from_core(
        &source,
        &field.ty,
        false,
        &adjusted_wrapper,
    );
    Some(convert_named_leaves(&converted, &field.ty))
}

fn expression_terminator(source: &str, terminator: char) -> Option<usize> {
    let mut delimiters = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in source.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' | '[' | '{' | '<' => delimiters.push(ch),
            ')' | ']' | '}' | '>' => {
                delimiters.pop()?;
            }
            _ if ch == terminator && delimiters.is_empty() => return Some(index),
            _ => {}
        }
    }
    None
}

fn starts_at_identifier_boundary(source: &str, index: usize) -> bool {
    source[..index]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_' && ch != '#')
}

fn ends_at_identifier_boundary(source: &str, index: usize) -> bool {
    source[index..]
        .chars()
        .next()
        .is_none_or(|ch| !ch.is_alphanumeric() && ch != '_' && ch != '#')
}

fn replace_field_conversion(generated: &str, field_name: &str, source_name: &str, expr: &str) -> Option<String> {
    let initializer_prefix = format!("{field_name}: ");
    let assignment_prefix = format!("__result.{field_name} = ");
    let constructor_access = format!("val.{source_name}");
    let initializers: Vec<_> = generated
        .match_indices(&initializer_prefix)
        .filter(|(index, _)| starts_at_identifier_boundary(generated, *index))
        .map(|(index, _)| index)
        .collect();
    let assignments: Vec<_> = generated
        .match_indices(&assignment_prefix)
        .map(|(index, _)| index)
        .collect();
    let (start, prefix, terminator) = match (initializers.as_slice(), assignments.as_slice()) {
        ([start], []) => (*start, initializer_prefix, ','),
        ([], [start]) => (*start, assignment_prefix, ';'),
        ([], []) => {
            let constructor_arguments: Vec<_> = generated
                .match_indices(&constructor_access)
                .filter(|(index, matched)| {
                    starts_at_identifier_boundary(generated, *index)
                        && ends_at_identifier_boundary(generated, *index + matched.len())
                })
                .map(|(index, _)| index)
                .collect();
            let [start] = constructor_arguments.as_slice() else {
                return None;
            };
            let relative_end = expression_terminator(&generated[*start..], ',')?;
            let end = *start + relative_end + 1;
            let mut output = generated.to_string();
            output.replace_range(*start..end, &format!("{expr},"));
            return Some(output);
        }
        _ => return None,
    };
    let expression_start = start + prefix.len();
    let relative_end = expression_terminator(&generated[expression_start..], terminator)?;
    let end = expression_start + relative_end + terminator.len_utf8();
    let mut output = generated.to_string();
    output.replace_range(start..end, &format!("{prefix}{expr}{terminator}"));
    Some(output)
}

pub(super) fn rewrite_binding_to_core_fields(
    mut generated: String,
    typ: &TypeDef,
    config: &crate::codegen::conversions::ConversionConfig<'_>,
    by_ref: bool,
) -> String {
    for field in &typ.fields {
        if field.binding_excluded {
            continue;
        }
        let binding_name = config.binding_field_name_owned(&typ.name, &field.name);
        if let Some(expr) = binding_to_core_field_expr(field, &binding_name) {
            generated = replace_field_conversion(&generated, &field.name, &binding_name, &expr).unwrap_or_else(|| {
                panic!(
                    "PyO3 explicit-wrapper binding-to-core conversion for {}.{} must replace exactly one field",
                    typ.name, field.name
                )
            });
            continue;
        }
        // The shared converter handles a bare `Vec<u8>` binding value, but PyO3 stores bytes as
        // `AlefPyBytes`. It already covers the direct map cases; a map whose *value* is itself
        // optional, or a map nested in `Vec`/`Option`, falls through to a raw `collect()` that
        // asks for `(String, AlefPyBytes)` where the core wants `(String, Vec<u8>)` (#1073).
        // Rewrite every byte-carrying shape here so both `From<Binding>` and `From<&Binding>`
        // decode each value exactly once.
        if field.sanitized && field.core_wrapper != CoreWrapper::Cow {
            continue;
        }
        let source = if by_ref {
            format!("val.{binding_name}.clone()")
        } else {
            format!("val.{binding_name}")
        };
        if let Some(expr) = bytes_field_conversion_expr(field, &source) {
            generated = replace_field_conversion(&generated, &field.name, &binding_name, &expr).unwrap_or_else(|| {
                panic!(
                    "PyO3 byte-map binding-to-core conversion for {}.{} must replace exactly one field",
                    typ.name, field.name
                )
            });
        }
    }
    generated
}

/// Rewrite the lossy `self` -> core struct literal that delegated methods build.
///
/// `gen_lossy_binding_to_core_fields` formats a map value it does not know about as `v`, which is
/// an `AlefPyBytes` in a PyO3 binding while the core field wants `Vec<u8>` (#1073). Replace each
/// byte-carrying field initializer with the same decoding expression the owned conversion uses.
pub(super) fn rewrite_lossy_self_bytes_fields(mut generated: String, typ: &TypeDef) -> String {
    for field in &typ.fields {
        if field.binding_excluded || field.cfg.is_some() {
            continue;
        }
        if field.sanitized && field.core_wrapper != CoreWrapper::Cow {
            continue;
        }
        let source = format!("self.{}.clone()", field.name);
        let expr = if is_bytes_list(field) {
            Some(bytes_list_to_core(&source, field))
        } else {
            bytes_field_conversion_expr(field, &source)
        };
        if let Some(expr) = expr {
            generated = replace_self_field_initializers(&generated, &field.name, &expr);
        }
    }
    generated
}

/// Replace every `field: self....,` initializer in a generated struct literal.
///
/// A type can have several delegated methods, each with its own `let core_self = Core { ... }`
/// block, so this replaces all of them rather than requiring a single occurrence.
fn replace_self_field_initializers(generated: &str, field_name: &str, expr: &str) -> String {
    let needle = format!("\n            {field_name}: ");
    let mut out = String::with_capacity(generated.len());
    let mut cursor = 0;
    while let Some(relative) = generated[cursor..].find(&needle) {
        let expression_start = cursor + relative + needle.len();
        let Some(length) = expression_terminator(&generated[expression_start..], ',') else {
            break;
        };
        out.push_str(&generated[cursor..expression_start]);
        out.push_str(expr);
        cursor = expression_start + length;
    }
    out.push_str(&generated[cursor..]);
    out
}

/// The conversion expression for a field that carries `Vec<u8>` payloads, or `None` when the
/// field has no byte payload.
///
/// Works in both directions because `AlefPyBytes` has `From<Vec<u8>>` and `Into<Vec<u8>>`:
/// `source` is a value of the binding type (`val.field`, `val.field.clone()` or
/// `self.field.clone()`) when converting binding -> core, and the core value (`val.field`) when
/// converting core -> binding. Every nested value gets the same decode/encode step a scalar
/// `Vec<u8>` field uses.
fn bytes_field_conversion_expr(field: &FieldDef, source: &str) -> Option<String> {
    // The shared conversion already handles a list of byte payloads in both directions. ~keep
    if is_bytes_list(field) {
        return None;
    }
    let ty = if field.optional {
        match &field.ty {
            // `optional` and `TypeRef::Optional` together are `Option<Option<T>>` -- the shared
            // converter mirrors that with `.map(Some)`. ~keep
            TypeRef::Optional(_) => TypeRef::Optional(Box::new(field.ty.clone())),
            ty => TypeRef::Optional(Box::new(ty.clone())),
        }
    } else {
        field.ty.clone()
    };
    match field.core_wrapper {
        // A bare `Vec<u8>` field takes the wrapper's own `Into` at every leaf.
        CoreWrapper::None => binding_bytes_value_expr(&ty, source, ByteLeaf::Direct),
        // A field whose core type is `bytes::Bytes` has to pass through `Vec<u8>` on the way, in
        // both directions: `AlefPyBytes -> Vec<u8> -> Bytes` and `Bytes -> Vec<u8> -> AlefPyBytes`.
        // Apply that step at the leaf only; wrapping an already-mapped expression leaves the inner
        // `Into` without a target type (E0282/E0283).
        CoreWrapper::Bytes => binding_bytes_value_expr(&ty, source, ByteLeaf::ThroughVec),
        // `Cow`/`Box`/`Arc` byte fields are outside the shape this issue covers; keep the shared
        // conversion rather than guessing its ownership step.
        _ => None,
    }
}

/// How one `Bytes` leaf converts between the binding wrapper and the core value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ByteLeaf {
    /// `AlefPyBytes -> Vec<u8>` (or the reverse): the wrapper's own `Into`.
    Direct,
    /// A `bytes::Bytes` core field: pass through `Vec<u8>` on the way.
    ThroughVec,
}

impl ByteLeaf {
    fn render(self, value: &str) -> String {
        match self {
            Self::Direct => format!("{value}.into()"),
            Self::ThroughVec => format!("Vec::<u8>::from({value}).into()"),
        }
    }
}

/// Core expression for one binding value of `ty`, applying `leaf` to every `Bytes` value.
///
/// The scalar and optional-scalar spellings match the shared converter exactly
/// (`.into()` / `.map(Into::into)`) so a replacement stays the shared spelling for the direct
/// wrapper; the `Vec<u8>` detour is only added for a `bytes::Bytes` core field.
fn binding_bytes_value_expr(ty: &TypeRef, source: &str, leaf: ByteLeaf) -> Option<String> {
    match ty {
        TypeRef::Bytes => Some(leaf.render(source)),
        TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => Some(match leaf {
            ByteLeaf::Direct => format!("{source}.map(Into::into)"),
            ByteLeaf::ThroughVec => format!("{source}.map(|v| {})", leaf.render("v")),
        }),
        TypeRef::Optional(inner) => {
            // A map inside an option uses `m`, matching the shared converter's spelling.
            let binding = if matches!(inner.as_ref(), TypeRef::Map(_, _)) {
                "m"
            } else {
                "v"
            };
            let inner_expr = binding_bytes_value_expr(inner, binding, leaf)?;
            Some(format!("{source}.map(|{binding}| {inner_expr})"))
        }
        TypeRef::Vec(inner) => {
            let inner_expr = binding_bytes_value_expr(inner, "v", leaf)?;
            Some(format!("{source}.into_iter().map(|v| {inner_expr}).collect()"))
        }
        TypeRef::Map(key, value) => {
            // A JSON-keyed map uses a parse step in the shared converter; leave those to it.
            if matches!(key.as_ref(), TypeRef::Json) {
                return None;
            }
            let value_expr = binding_bytes_value_expr(value, "v", leaf)?;
            // A named/path key crosses the boundary through its own conversion; every other key
            // type has the same binding and core representation.
            let key_expr = match key.as_ref() {
                TypeRef::Named(_) | TypeRef::Path => "k.into()",
                _ => "k",
            };
            Some(format!(
                "{source}.into_iter().map(|(k, v)| ({key_expr}, {value_expr})).collect()"
            ))
        }
        _ => None,
    }
}

pub(super) fn rewrite_core_to_binding_fields(
    mut generated: String,
    typ: &TypeDef,
    config: &crate::codegen::conversions::ConversionConfig<'_>,
) -> String {
    for field in &typ.fields {
        if field.binding_excluded {
            continue;
        }
        let binding_name = config.binding_field_name_owned(&typ.name, &field.name);
        if let Some(expr) = core_to_binding_field_expr(field) {
            generated = replace_field_conversion(&generated, &binding_name, &field.name, &expr).unwrap_or_else(|| {
                panic!(
                    "PyO3 explicit-wrapper core-to-binding conversion for {}.{} must replace exactly one field",
                    typ.name, field.name
                )
            });
            continue;
        }
        if field.sanitized && field.core_wrapper != CoreWrapper::Cow {
            continue;
        }
        // The reverse direction has the same nested-value gap as `From<Binding>`: a map whose
        // value is itself optional reaches the binding as `Option<Vec<u8>>` where the field now
        // stores `Option<AlefPyBytes>` (#1073). `Into` exists in both directions, so the same
        // decoder applies; only the source expression differs (`val.<core field>`).
        if let Some(expr) = bytes_field_conversion_expr(field, &format!("val.{}", field.name)) {
            generated = replace_field_conversion(&generated, &binding_name, &field.name, &expr).unwrap_or_else(|| {
                panic!(
                    "PyO3 byte-map core-to-binding conversion for {}.{} must replace exactly one field",
                    typ.name, field.name
                )
            });
        }
    }
    generated
}

fn converted_param(param: &ParamDef, promoted: bool, index: usize) -> Option<(String, String)> {
    let wrapper = param.newtype_wrapper.as_deref()?;
    if !has_explicit_paths(wrapper) {
        return None;
    }
    let source = if promoted {
        format!("{}.expect(\"'{}' is required\")", param.name, param.name)
    } else {
        param.name.clone()
    };
    let effective = ParamDef {
        optional: param.optional && !promoted,
        ..param.clone()
    };
    let converted = match root_optional_transparent_constructor(wrapper) {
        Some(constructor) => format!("({source}).map({constructor})"),
        None => crate::codegen::conversions::helpers::apply_param_newtype_to_core(&source, &effective)?,
    };
    if !param.is_ref {
        return Some((String::new(), converted));
    }
    let local = format!("__alef_wrapper_arg_{index}");
    let mutable = if param.is_mut { "mut " } else { "" };
    let binding = format!("let {mutable}{local} = {converted};\n        ");
    let argument = match (param.optional && !promoted, param.is_mut) {
        (true, _) => format!("{local}.{}()", param.optional_borrow()),
        (false, true) => format!("&mut {local}"),
        (false, false) => format!("&{local}"),
    };
    Some((binding, argument))
}

fn converted_call_args(params: &[ParamDef], opaque_types: &ahash::AHashSet<String>) -> (String, String) {
    let fallback = crate::codegen::generators::binding_helpers::gen_call_args_vec(params, opaque_types);
    let converted: Vec<_> = params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let promoted = crate::codegen::shared::is_promoted_optional(params, index);
            converted_param(param, promoted, index).unwrap_or_else(|| (String::new(), fallback[index].clone()))
        })
        .collect();
    let bindings: String = converted.iter().map(|(binding, _)| binding.as_str()).collect();
    let args = converted
        .into_iter()
        .map(|(_, argument)| argument)
        .collect::<Vec<_>>()
        .join(", ");
    (bindings, args)
}

fn core_self_conversion(
    typ: &TypeDef,
    method: &MethodDef,
    core_import: &str,
    opaque_types: &ahash::AHashSet<String>,
) -> String {
    if method.is_static {
        return String::new();
    }
    if matches!(method.receiver, Some(ReceiverKind::RefMut)) {
        crate::codegen::generators::binding_helpers::gen_lossy_binding_to_core_fields_mut(
            typ,
            core_import,
            true,
            opaque_types,
            false,
            false,
            &[],
        )
    } else {
        crate::codegen::generators::binding_helpers::gen_lossy_binding_to_core_fields(
            typ,
            core_import,
            true,
            opaque_types,
            false,
            false,
            &[],
        )
    }
}

fn converted_return(
    expr: &str,
    typ: &TypeDef,
    method: &MethodDef,
    opaque_types: &ahash::AHashSet<String>,
    mapper: &dyn TypeMapper,
) -> String {
    let owned = if method.returns_cow {
        format!("({expr}).into_owned()")
    } else if method.returns_ref {
        format!("({expr}).clone()")
    } else {
        expr.to_string()
    };
    let unwrapped = crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
        &owned,
        &method.return_newtype_wrapper,
    );
    crate::codegen::generators::binding_helpers::wrap_return_with_mutex_mapped(
        &unwrapped,
        &method.return_type,
        &typ.name,
        opaque_types,
        &ahash::AHashSet::new(),
        false,
        false,
        false,
        mapper,
    )
}

fn method_adapter(
    typ: &TypeDef,
    method: &MethodDef,
    core_import: &str,
    opaque_types: &ahash::AHashSet<String>,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
) -> Option<String> {
    let unsupported_async_writeback =
        method.is_async && matches!(method.receiver, Some(ReceiverKind::RefMut)) && method.trait_source.is_none();
    if typ.is_opaque
        || method.sanitized
        || method.params.iter().any(|param| param.sanitized)
        || unsupported_async_writeback
    {
        return None;
    }
    if !method
        .params
        .iter()
        .any(|param| param.newtype_wrapper.as_deref().is_some_and(has_explicit_paths))
    {
        return None;
    }
    let field_conversions = core_self_conversion(typ, method, core_import, opaque_types);
    let receiver = if method.is_static {
        typ.rust_path.replace('-', "_")
    } else {
        "core_self".to_string()
    };
    let (argument_bindings, args) = converted_call_args(&method.params, opaque_types);
    let call = if method.is_static {
        format!("{receiver}::{}({args})", method.name)
    } else {
        format!("{receiver}.{}({args})", method.name)
    };
    let converted_result = converted_return("result", typ, method, opaque_types, mapper);
    let functional_ref_mut =
        matches!(method.receiver, Some(ReceiverKind::RefMut)) && method.trait_source.is_none() && !method.is_async;
    if functional_ref_mut {
        let error_conversion = format!("{}?", resolve_err_conv(cfg, method.error_type.as_deref()));
        return Some(if method.error_type.is_some() {
            format!("{field_conversions}{argument_bindings}{call}{error_conversion};\n        Ok(core_self.into())")
        } else {
            format!("{field_conversions}{argument_bindings}{call};\n        core_self.into()")
        });
    }
    if method.is_async {
        let return_type = mapper.map_type(&method.return_type);
        return Some(
            crate::codegen::generators::binding_helpers::gen_async_body_with_error_type(
                &call,
                cfg,
                method.error_type.is_some(),
                &converted_result,
                false,
                &format!("{field_conversions}{argument_bindings}"),
                matches!(method.return_type, TypeRef::Unit),
                Some(&return_type),
                method.error_type.as_deref(),
            ),
        );
    }
    if method.error_type.is_some() {
        let error_conversion = format!("{}?", resolve_err_conv(cfg, method.error_type.as_deref()));
        if matches!(method.return_type, TypeRef::Unit) {
            return Some(format!(
                "{field_conversions}{argument_bindings}{call}{error_conversion};\n        Ok(())"
            ));
        }
        return Some(format!(
            "{field_conversions}{argument_bindings}let result = {call}{error_conversion};\n        Ok({converted_result})"
        ));
    }
    let converted_call = converted_return(&call, typ, method, opaque_types, mapper);
    Some(format!("{field_conversions}{argument_bindings}{converted_call}"))
}

pub(super) fn add_adapters(
    adapters: &mut AdapterBodies,
    api: &crate::core::ir::ApiSurface,
    core_import: &str,
    opaque_types: &ahash::AHashSet<String>,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
) {
    for typ in &api.types {
        for method in &typ.methods {
            if let Some(body) = method_adapter(typ, method, core_import, opaque_types, mapper, cfg) {
                adapters.entry(format!("{}.{}", typ.name, method.name)).or_insert(body);
            }
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wrapper_rewrite_tests;
