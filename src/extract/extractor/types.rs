use crate::core::ir::{
    CoreWrapper, DefaultValue, EnumDef, ErrorDef, ErrorVariant, FieldDef, NewtypeWrapper, NewtypeWrapperMetadata,
    TypeDef, TypeRef,
};
use ahash::AHashMap;
use syn;

use super::helpers::extract_binding_exclusion_reason;
use crate::extract::type_resolver;

use super::helpers::{
    build_rust_path, detect_core_wrapper, detect_vec_inner_core_wrapper, extract_alef_error_code,
    extract_alef_transparent_string, extract_cfg_condition, extract_doc_comments, extract_enum_variant,
    extract_error_message_template, extract_field, extract_field_binding_exclusion_reason,
    extract_field_type_rust_path, extract_serde_container_conversion, extract_serde_deserialization_policy,
    extract_serde_rename_all, extract_serde_rename_all_fields, extract_serde_skip, extract_serde_skip_serializing_if,
    extract_variant_field_aliases, extract_variant_write_only_fields, extract_version_annotation, has_alef_sensitive,
    has_cfg_attribute, has_container_serde_default, has_derive, has_field_attr, has_serde_deny_unknown_fields,
    has_serde_untagged, is_error_transparent, is_pub, is_static_str_ref, parse_alef_transparent_string,
    syn_type_is_boxed,
};

pub(crate) fn validate_transparent_string_struct(item: &syn::ItemStruct) -> Result<Option<(String, String)>, String> {
    let Some(conversion) = parse_alef_transparent_string(&item.attrs)? else {
        return Ok(None);
    };
    let syn::Fields::Unnamed(fields) = &item.fields else {
        return Err("transparent_string requires a single-field tuple struct".to_string());
    };
    if fields.unnamed.len() != 1 {
        return Err("transparent_string requires exactly one tuple field".to_string());
    }
    if type_resolver::resolve_type(&fields.unnamed[0].ty) != crate::core::ir::TypeRef::String {
        return Err("transparent_string requires an inner String field".to_string());
    }
    Ok(Some(conversion))
}

/// Extract `tag` value from `#[serde(tag = "...")]` or
/// `#[cfg_attr(..., serde(tag = "..."))]` attributes on enums.
fn extract_serde_name_value(attrs: &[syn::Attribute], key: &str) -> Option<String> {
    for attr in attrs {
        let tokens = if let Ok(list) = attr.meta.require_list() {
            format!("{}", list.tokens)
        } else {
            continue;
        };
        if let Some(pos) = tokens.find(key) {
            let rest = &tokens[pos..];
            let after_key = &rest[key.len()..];
            if !after_key.starts_with('=') && !after_key.trim_start().starts_with('=') {
                continue;
            }
            if let Some(eq_pos) = rest.find('=') {
                let after_eq = rest[eq_pos + 1..].trim_start();
                if let Some(start) = after_eq.find('"') {
                    let after_start = &after_eq[start + 1..];
                    if let Some(end) = after_start.find('"') {
                        return Some(after_start[..end].to_string());
                    }
                }
            }
        }
    }
    None
}

fn extract_serde_tag(attrs: &[syn::Attribute]) -> Option<String> {
    extract_serde_name_value(attrs, "tag")
}

fn extract_serde_content(attrs: &[syn::Attribute]) -> Option<String> {
    extract_serde_name_value(attrs, "content")
}

/// Extract a public struct into a `TypeDef`.
/// Returns `None` for structs with type or const generic parameters — they can't be
/// directly exposed to FFI. Structs with only lifetime parameters (e.g. `Foo<'a>`) are
/// accepted; `has_lifetime_params` is set to `true` so backends can emit the appropriate
/// lifetime placeholders in `From<T<'_>>` and `T<'static>` positions. ~keep
/// Returns the extracted `TypeDef` alongside the serde reader's per-field defaults (field name →
/// value), for the caller to thread on to `functions::impl_blocks` so a later manual
/// `impl Default` can still be compared against them — see `serde_defaults` above. ~keep
pub(crate) fn extract_struct(
    item: &syn::ItemStruct,
    crate_name: &str,
    module_path: &str,
) -> Option<(TypeDef, AHashMap<String, DefaultValue>)> {
    let has_non_lifetime = item
        .generics
        .params
        .iter()
        .any(|p| !matches!(p, syn::GenericParam::Lifetime(_)));
    if has_non_lifetime {
        return None;
    }
    let has_lifetime_params = !item.generics.params.is_empty();
    let binding_exclusion_reason = extract_binding_exclusion_reason(&item.attrs);
    let binding_excluded = binding_exclusion_reason.is_some();
    let cfg = extract_cfg_condition(&item.attrs);
    let name = item.ident.to_string();
    let rust_path = build_rust_path(crate_name, module_path, &name);
    let transparent_string = extract_alef_transparent_string(&item.attrs);

    let has_private_fields = match &item.fields {
        syn::Fields::Named(named) => named.named.iter().any(|f| !is_pub(&f.vis)),
        syn::Fields::Unnamed(unnamed) => {
            transparent_string.is_some() && unnamed.unnamed.iter().any(|f| !is_pub(&f.vis))
        }
        syn::Fields::Unit => false,
    };
    let private_fields: Vec<FieldDef> = match &item.fields {
        syn::Fields::Named(named) => named
            .named
            .iter()
            .filter(|f| !is_pub(&f.vis))
            .map(|f| extract_field(f, Some(crate_name)).0)
            .collect(),
        _ => Vec::new(),
    };

    let extracted_fields: Vec<(FieldDef, Option<DefaultValue>)> = match &item.fields {
        syn::Fields::Named(named) => named
            .named
            .iter()
            .filter(|f| is_pub(&f.vis))
            .map(|f| extract_field(f, Some(crate_name)))
            .collect(),
        syn::Fields::Unnamed(unnamed)
            if unnamed.unnamed.len() == 1 && (is_pub(&unnamed.unnamed[0].vis) || transparent_string.is_some()) =>
        {
            let field = &unnamed.unnamed[0];
            let (mut extracted, serde_default) = extract_field(field, Some(crate_name));
            extracted.name = "_0".to_string();
            if let Some((from, into)) = &transparent_string
                && extracted.ty == crate::core::ir::TypeRef::String
            {
                let metadata = NewtypeWrapperMetadata::transparent_string(
                    rust_path.replace('-', "_"),
                    from.clone(),
                    into.clone(),
                    vec![],
                );
                extracted.newtype_wrapper = Some(NewtypeWrapper::encode_explicit(&[metadata]));
            }
            vec![(extracted, serde_default)]
        }
        _ => vec![],
    };

    // The serde reader's own default for each field, captured here because
    // `#[derive(Default)]` below — or a manual `impl Default`, folded later by
    // `functions::impl_blocks` — unconditionally overwrites `FieldDef::typed_default` and would
    // otherwise erase it. Compared against the final value by a single deferred pass,
    // `postprocess::warn_on_default_disagreements`, run once the whole crate has been extracted
    // (see `extract::extractor::mod::extract`) via the `pending_serde_defaults` map threaded
    // through `extract::extractor::mod::extract_items`. ~keep
    let serde_defaults: AHashMap<String, DefaultValue> = extracted_fields
        .iter()
        .filter_map(|(field, serde_default)| serde_default.clone().map(|value| (field.name.clone(), value)))
        .collect();
    let mut fields: Vec<FieldDef> = extracted_fields.into_iter().map(|(field, _)| field).collect();

    let is_clone = has_derive(item.attrs.as_slice(), "Clone");
    let is_copy = has_derive(item.attrs.as_slice(), "Copy");
    let has_default = has_derive(item.attrs.as_slice(), "Default");
    let has_serde = has_derive(item.attrs.as_slice(), "Serialize") && has_derive(item.attrs.as_slice(), "Deserialize");
    let serde_container_default = has_container_serde_default(&item.attrs);
    let serde_container_conversion = extract_serde_container_conversion(&item.attrs);
    let serde_rename_all = extract_serde_rename_all(&item.attrs);
    let doc = extract_doc_comments(&item.attrs);
    let is_opaque = fields.is_empty() && !(has_default && has_serde);

    // `#[derive(Default)]` is the one case where `DefaultValue::Empty` is an *assertion* rather
    // than a fallback: the derived impl gives every field its type's zero, so a backend
    // substituting its own zero is exact. A manual `impl Default` is read instead by
    // `extract::extractor::defaults`, which writes `DefaultValue::Unresolved` when it cannot
    // recover the real values — the distinction this seeding must not be confused with. Note that
    // `has_default` itself does *not* carry it: `functions::impl_blocks` sets the same flag for a
    // manual impl.
    //
    // That assertion is scoped to fields the derived impl actually fills, which is why this is a
    // *precedence* rule and not an assignment. A field carrying `#[serde(default = "path")]` is
    // filled by `path()` when its wire key is absent — `Default::default()` is never consulted —
    // so its value is whatever that function returns and emphatically not the type's zero.
    // Blanket-overwriting the `FunctionCall` that `helpers::fields::extract_field` recorded
    // downgraded "alef does not know this value" to "alef knows it is empty", and every backend
    // that keys its refusal on `FunctionCall` (`backends::kotlin`'s `kotlin_field_default`,
    // `backends::swift`'s `emit_decoder_init`, `backends::csharp`'s `gen_record_type`) then
    // fabricated `emptyList()`/`[]`/`null` over a populated allow-list or deny-list. `Empty` is
    // therefore seeded only where nothing stronger was already recorded; a bare
    // `#[serde(default)]` records no `typed_default` at all and still lands on `Empty`, which is
    // correct because for it `Default::default()` genuinely is the value. ~keep
    if has_default {
        for field in &mut fields {
            if field.typed_default.is_none() {
                field.typed_default = Some(DefaultValue::Empty);
            }
        }
    }

    let has_stripped_cfg_fields = fields.iter().any(|f| f.cfg.is_some());

    let mut typedef = TypeDef {
        rust_path,
        original_rust_path: String::new(),
        name,
        fields,
        methods: vec![],
        is_opaque,
        is_clone,
        is_copy,
        is_trait: false,
        has_default,
        has_stripped_cfg_fields,
        is_return_type: false,
        doc,
        cfg,
        serde_rename_all,
        has_serde,
        serde_container_default,
        serde_deserialization: extract_serde_deserialization_policy(item),
        serde_container_conversion,
        super_traits: vec![],
        binding_excluded,
        binding_exclusion_reason,
        is_variant_wrapper: false,
        version: extract_version_annotation(&item.attrs),
        ..Default::default()
    };
    typedef.has_lifetime_params = has_lifetime_params;
    typedef.has_private_fields = has_private_fields;
    typedef.private_fields = private_fields;
    Some((typedef, serde_defaults))
}

/// Extract a public enum into an `EnumDef`.
/// Returns `None` for generic enums — they can't be directly exposed to FFI.
pub(crate) fn extract_enum(item: &syn::ItemEnum, crate_name: &str, module_path: &str) -> Option<EnumDef> {
    if !item.generics.params.is_empty() {
        return None;
    }
    let binding_exclusion_reason = extract_binding_exclusion_reason(&item.attrs);
    let binding_excluded = binding_exclusion_reason.is_some();
    let cfg = extract_cfg_condition(&item.attrs);
    let name = item.ident.to_string();
    let doc = extract_doc_comments(&item.attrs);

    let all_variants: Vec<_> = item.variants.iter().map(extract_enum_variant).collect();
    let (excluded_variants, variants): (Vec<_>, Vec<_>) = all_variants.into_iter().partition(|v| v.binding_excluded);

    let rust_path = build_rust_path(crate_name, module_path, &name);
    let serde_tag = extract_serde_tag(&item.attrs);
    let serde_content = extract_serde_content(&item.attrs);
    let serde_untagged = has_serde_untagged(&item.attrs);
    let serde_rename_all = extract_serde_rename_all(&item.attrs);
    let rename_all_fields = extract_serde_rename_all_fields(&item.attrs);
    let is_copy = has_derive(item.attrs.as_slice(), "Copy");
    let is_clone = is_copy || has_derive(item.attrs.as_slice(), "Clone");
    let has_serde = has_derive(item.attrs.as_slice(), "Serialize") && has_derive(item.attrs.as_slice(), "Deserialize");
    let has_default = has_derive(item.attrs.as_slice(), "Default");
    let is_non_exhaustive = item.attrs.iter().any(|attr| attr.path().is_ident("non_exhaustive"));

    Some(EnumDef {
        rust_path,
        original_rust_path: String::new(),
        name,
        variants,
        methods: vec![],
        excluded_variants,
        doc,
        cfg,
        serde_tag,
        serde_content,
        serde_untagged,
        serde_rename_all,
        rename_all_fields,
        serde_deny_unknown_fields: has_serde_deny_unknown_fields(&item.attrs),
        serde_variant_field_aliases: extract_variant_field_aliases(item),
        serde_variant_write_only_fields: extract_variant_write_only_fields(item),
        is_copy,
        has_serde,
        has_default,
        is_non_exhaustive,
        binding_excluded,
        binding_exclusion_reason,
        is_clone,
        version: extract_version_annotation(&item.attrs),
    })
}

/// Extract a `#[derive(thiserror::Error)]` enum into an `ErrorDef`.
/// Returns `None` for generic enums.
pub(crate) fn extract_error_enum(item: &syn::ItemEnum, crate_name: &str, module_path: &str) -> Option<ErrorDef> {
    if !item.generics.params.is_empty() {
        return None;
    }
    let binding_exclusion_reason = extract_binding_exclusion_reason(&item.attrs);
    let binding_excluded = binding_exclusion_reason.is_some();
    let name = item.ident.to_string();
    let doc = extract_doc_comments(&item.attrs);
    let rust_path = build_rust_path(crate_name, module_path, &name);

    let variants = item
        .variants
        .iter()
        .filter(|v| !has_cfg_attribute(&v.attrs))
        .map(|v| {
            let message_template = extract_error_message_template(&v.attrs);
            let variant_doc = extract_doc_comments(&v.attrs);
            // An enum-wide `#[error(transparent)]` covers the variants without their own. ~keep
            let is_transparent = is_error_transparent(&v.attrs)
                || (is_error_transparent(&item.attrs) && !v.attrs.iter().any(|attr| attr.path().is_ident("error")));

            let (fields, has_source, has_from, is_unit, is_tuple) = match &v.fields {
                syn::Fields::Named(named) => {
                    let mut source = false;
                    let mut from = false;
                    let fields: Vec<FieldDef> = named
                        .named
                        .iter()
                        .map(|f| {
                            if has_field_attr(&f.attrs, "source") {
                                source = true;
                            }
                            if has_field_attr(&f.attrs, "from") {
                                from = true;
                                source = true; // #[from] implies source ~keep
                            }
                            // Error-enum fields carry no `impl Default` of their own; the serde
                            // default half of `extract_field`'s return is discarded. ~keep
                            let mut field = extract_field(f, Some(crate_name)).0;
                            if is_static_str_ref(&f.ty) {
                                field.core_wrapper = CoreWrapper::StaticStr;
                            }
                            // `Arc<Option<T>>` is kept as `Optional(T)`, not as an optional field:
                            // the `Option` is read through the pointer, not around it. ~keep
                            if field.core_wrapper == CoreWrapper::Arc
                                && field.optional
                                && type_resolver::is_option_type(&f.ty).is_none()
                            {
                                field.ty = TypeRef::Optional(Box::new(field.ty));
                                field.optional = false;
                            }
                            if has_unreadable_shared_pointer(&f.ty) {
                                field.vec_inner_core_wrapper = CoreWrapper::ArcMutex;
                            }
                            field
                        })
                        .collect();
                    (fields, source, from, false, false)
                }
                syn::Fields::Unnamed(unnamed) => {
                    let mut source = false;
                    let mut from = false;
                    let fields: Vec<FieldDef> = unnamed
                        .unnamed
                        .iter()
                        .enumerate()
                        .map(|(i, f)| {
                            if has_field_attr(&f.attrs, "source") {
                                source = true;
                            }
                            if has_field_attr(&f.attrs, "from") {
                                from = true;
                                source = true;
                            }
                            let ty = type_resolver::resolve_type(&f.ty);
                            let optional = type_resolver::is_option_type(&f.ty).is_some();
                            let binding_exclusion_reason = extract_field_binding_exclusion_reason(&f.attrs, &f.ty);
                            let binding_excluded = binding_exclusion_reason.is_some();
                            FieldDef {
                                name: format!("_{i}"),
                                ty,
                                optional,
                                default: None,
                                doc: extract_doc_comments(&f.attrs),
                                sanitized: false,
                                is_boxed: syn_type_is_boxed(&f.ty),
                                type_rust_path: extract_field_type_rust_path(&f.ty, Some(crate_name)),
                                cfg: None,
                                typed_default: None,
                                core_wrapper: if is_static_str_ref(&f.ty) {
                                    CoreWrapper::StaticStr
                                } else {
                                    match detect_core_wrapper(&f.ty) {
                                        wrapper @ (CoreWrapper::Cow | CoreWrapper::Arc | CoreWrapper::ArcMutex) => {
                                            wrapper
                                        }
                                        _ => CoreWrapper::None,
                                    }
                                },
                                vec_inner_core_wrapper: if has_unreadable_shared_pointer(&f.ty) {
                                    CoreWrapper::ArcMutex
                                } else {
                                    detect_vec_inner_core_wrapper(&f.ty)
                                },
                                newtype_wrapper: None,
                                is_set: false,
                                serde_rename: None,
                                serde_flatten: false,
                                serde_with: None,
                                serde_skip_serializing_if: extract_serde_skip_serializing_if(&f.attrs),
                                serde_skip: extract_serde_skip(&f.attrs),
                                sensitive: has_alef_sensitive(&f.attrs),
                                binding_excluded,
                                binding_exclusion_reason,
                                original_type: None,
                                core_field_wrapper_modeled: false,
                                carried_core_eligible: None,
                                version: extract_version_annotation(&f.attrs),
                            }
                        })
                        .collect();
                    (fields, source, from, false, true)
                }
                syn::Fields::Unit => (vec![], false, false, true, false),
            };

            ErrorVariant {
                name: v.ident.to_string(),
                error_code: extract_alef_error_code(&v.attrs),
                message_template,
                fields,
                has_source,
                has_from,
                is_transparent,
                is_unit,
                is_tuple,
                doc: variant_doc,
                doc_hidden: extract_binding_exclusion_reason(&v.attrs).as_deref() == Some("doc(hidden)"),
            }
        })
        .collect();

    Some(ErrorDef {
        exception_base: None,
        name,
        rust_path,
        original_rust_path: String::new(),
        variants,
        doc,
        methods: Vec::new(),
        binding_excluded,
        binding_exclusion_reason,
        version: extract_version_annotation(&item.attrs),
    })
}

/// Whether `ty` holds an `Arc` or `Rc` that serializing it cannot get past: anywhere but around
/// the whole value or around the elements of a list. A lock behind either counts too. ~keep
fn has_unreadable_shared_pointer(ty: &syn::Type) -> bool {
    let value = generic_argument(ty, "Option").unwrap_or(ty);
    let value = match generic_argument(value, "Arc") {
        // The elements are read through only when the list itself is not shared. ~keep
        Some(shared) => shared,
        None => generic_argument(value, "Vec")
            .map(|element| generic_argument(element, "Arc").unwrap_or(element))
            .unwrap_or(value),
    };
    names_any(value, &["Arc", "Rc", "Mutex", "RwLock"])
}

/// `T` when `ty` is `wrapper<T>`.
fn generic_argument<'a>(ty: &'a syn::Type, wrapper: &str) -> Option<&'a syn::Type> {
    let syn::Type::Path(path) = ty else { return None };
    let segment = path.path.segments.last().filter(|segment| segment.ident == wrapper)?;
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    arguments.args.iter().find_map(|argument| match argument {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    })
}

/// Whether one of `names` appears as a type anywhere in `ty`.
fn names_any(ty: &syn::Type, names: &[&str]) -> bool {
    match ty {
        syn::Type::Path(path) => path.path.segments.iter().any(|segment| {
            names.iter().any(|name| segment.ident == name)
                || matches!(&segment.arguments, syn::PathArguments::AngleBracketed(arguments)
                    if arguments.args.iter().any(|argument| matches!(argument,
                        syn::GenericArgument::Type(inner) if names_any(inner, names))))
        }),
        syn::Type::Reference(reference) => names_any(&reference.elem, names),
        syn::Type::Array(array) => names_any(&array.elem, names),
        syn::Type::Slice(slice) => names_any(&slice.elem, names),
        syn::Type::Tuple(tuple) => tuple.elems.iter().any(|element| names_any(element, names)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::extract_error_enum;

    #[test]
    fn error_enum_fields_preserve_sensitive_metadata() {
        let item: syn::ItemEnum = syn::parse_quote! {
            enum RequestError {
                Named {
                    #[cfg_attr(alef, alef(sensitive))]
                    token: String,
                    message: String,
                },
                Tuple(
                    #[cfg_attr(alef, alef(sensitive))]
                    String,
                    String,
                ),
            }
        };

        let error = extract_error_enum(&item, "sample", "errors").expect("error enum must extract");

        assert!(error.variants[0].fields[0].sensitive);
        assert!(!error.variants[0].fields[1].sensitive);
        assert!(error.variants[1].fields[0].sensitive);
        assert!(!error.variants[1].fields[1].sensitive);
    }

    #[test]
    fn tuple_error_fields_record_their_shared_pointers() {
        let item: syn::ItemEnum = syn::parse_quote! {
            enum RequestError {
                Shared(std::sync::Arc<Config>),
                Maybe(Option<std::sync::Arc<String>>),
                Many(Vec<std::sync::Arc<Config>>),
            }
        };

        let error = extract_error_enum(&item, "sample", "errors").expect("error enum must extract");

        let field = |variant: usize| &error.variants[variant].fields[0];
        assert_eq!(field(0).core_wrapper, super::CoreWrapper::Arc);
        assert_eq!(field(1).core_wrapper, super::CoreWrapper::Arc);
        assert_eq!(field(2).vec_inner_core_wrapper, super::CoreWrapper::Arc);
    }

    fn variants(item: syn::ItemEnum) -> Vec<crate::core::ir::ErrorVariant> {
        extract_error_enum(&item, "sample", "").expect("an error enum").variants
    }

    #[test]
    fn an_optional_value_behind_an_arc_is_told_apart_from_an_optional_arc() {
        use crate::core::ir::{PrimitiveType, TypeRef};
        let variants = variants(syn::parse_quote! {
            #[derive(thiserror::Error)]
            enum RequestError {
                #[error("shared")]
                Shared { limit: Arc<Option<u64>> },
                #[error("maybe")]
                Maybe { limit: Option<Arc<u64>> },
            }
        });
        let shared = &variants[0].fields[0];
        assert!(!shared.optional);
        assert_eq!(
            shared.ty,
            TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64)))
        );
        let maybe = &variants[1].fields[0];
        assert!(maybe.optional);
        assert_eq!(maybe.ty, TypeRef::Primitive(PrimitiveType::U64));
    }

    #[test]
    fn shared_pointers_that_cannot_be_read_through_are_marked() {
        use crate::core::ir::CoreWrapper;
        let variants = variants(syn::parse_quote! {
            enum RequestError {
                Nested(Vec<Vec<Arc<String>>>, HashMap<String, Arc<u64>>, Vec<Arc<Mutex<u64>>>, Vec<Rc<u64>>, Arc<Vec<Arc<String>>>),
                Read(Vec<Arc<String>>, Arc<String>),
            }
        });
        for field in &variants[0].fields {
            assert_eq!(field.vec_inner_core_wrapper, CoreWrapper::ArcMutex, "{}", field.name);
        }
        assert_eq!(variants[1].fields[0].vec_inner_core_wrapper, CoreWrapper::Arc);
        assert_eq!(variants[1].fields[1].vec_inner_core_wrapper, CoreWrapper::None);
    }

    #[test]
    fn transparent_variants_are_recorded_with_or_without_a_source_attribute() {
        let own = variants(syn::parse_quote! {
            enum RequestError {
                #[error(transparent)]
                Other(anyhow::Error),
                #[error("failed")]
                Failed(String),
            }
        });
        assert!(own[0].is_transparent);
        assert!(!own[1].is_transparent);
        let enum_wide = variants(syn::parse_quote! {
            #[error(transparent)]
            enum RequestError {
                Other(anyhow::Error),
            }
        });
        assert!(enum_wide[0].is_transparent);
    }
}
