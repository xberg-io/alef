//! Rust-facing type and signature rendering for the `api-rust` reference page.
//!
//! Every other language page describes a *binding*, so it is rendered from the normalized IR
//! through [`crate::docs::type_mapping::doc_type`]. The Rust page describes the crate itself, so
//! it must show what the source declared: borrows, `&mut`, the receiver the method actually
//! takes, and type names the sanitizer replaced with bindable stand-ins. Keeping that logic here
//! rather than in `type_mapping` is deliberate — normalization is still correct for the other
//! sixteen languages, and this module must not change what they emit. ~keep

use crate::core::config::Language;
use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, ReceiverKind, TypeRef};
use crate::docs::type_mapping::doc_type;

/// Resolve source type paths recorded from a defining module against the crate's public types.
///
/// The sanitizer records the source spelling (`super::rehydration::RehydrationMap`,
/// `gline::GlinerManifestEntry`) so excluded/lossy types can be recovered for Rust docs. Those
/// module-relative paths are not readable from the generated page; shorten local paths to the
/// type name while keeping foreign paths such as `bytes::Bytes` qualified. An ambiguous local
/// leaf (`two::Policy` when `one::Policy` also exists) keeps its module path rather than binding
/// to whichever disambiguated declaration happens to carry the short name. ~keep
struct RustTypeRenderer<'a> {
    api: &'a ApiSurface,
    crate_module: String,
}

impl<'a> RustTypeRenderer<'a> {
    fn new(api: &'a ApiSurface) -> Self {
        Self {
            api,
            crate_module: api.crate_name.replace('-', "_"),
        }
    }

    fn local_type_leaf_is_unique(&self, name: &str) -> bool {
        let mut paths = std::collections::HashSet::new();
        let declared_paths = self
            .api
            .types
            .iter()
            .map(|ty| ty.rust_path.as_str())
            .chain(self.api.enums.iter().map(|en| en.rust_path.as_str()))
            .chain(self.api.errors.iter().map(|error| error.rust_path.as_str()))
            .chain(self.api.excluded_type_paths.values().map(String::as_str));
        for path in declared_paths {
            let normalized = path.replace('-', "_");
            if normalized.rsplit("::").next() == Some(name) {
                paths.insert(normalized);
            }
        }
        paths.len() == 1
    }

    fn should_shorten_path(&self, path: &syn::Path) -> bool {
        if path.leading_colon.is_some() || path.segments.len() < 2 {
            return false;
        }
        let first = path.segments.first().map(|segment| segment.ident.to_string());
        let first = first.as_deref().unwrap_or_default();
        if first == self.crate_module {
            return false;
        }
        path.segments
            .last()
            .is_some_and(|segment| self.local_type_leaf_is_unique(&segment.ident.to_string()))
    }

    fn rewrite_type(&self, ty: &mut syn::Type) {
        match ty {
            syn::Type::Array(array) => self.rewrite_type(&mut array.elem),
            syn::Type::FnPtr(fn_ptr) => {
                for input in &mut fn_ptr.inputs {
                    self.rewrite_type(&mut input.ty);
                }
                if let syn::ReturnType::Type(_, output) = &mut fn_ptr.output {
                    self.rewrite_type(output.as_mut());
                }
            }
            syn::Type::Group(group) => self.rewrite_type(&mut group.elem),
            syn::Type::ImplTrait(impl_trait) => self.rewrite_type_param_bounds(&mut impl_trait.bounds),
            syn::Type::Paren(paren) => self.rewrite_type(&mut paren.elem),
            syn::Type::Path(type_path) => self.rewrite_type_path(type_path),
            syn::Type::Ptr(ptr) => self.rewrite_type(&mut ptr.elem),
            syn::Type::Reference(reference) => self.rewrite_type(&mut reference.elem),
            syn::Type::Slice(slice) => self.rewrite_type(&mut slice.elem),
            syn::Type::TraitObject(trait_object) => self.rewrite_type_param_bounds(&mut trait_object.bounds),
            syn::Type::Tuple(tuple) => {
                for elem in &mut tuple.elems {
                    self.rewrite_type(elem);
                }
            }
            syn::Type::Infer(_) | syn::Type::Macro(_) | syn::Type::Never(_) | syn::Type::Verbatim(_) => {}
            _ => {}
        }
    }

    fn rewrite_type_param_bounds(
        &self,
        bounds: &mut syn::punctuated::Punctuated<syn::TypeParamBound, syn::token::Plus>,
    ) {
        for bound in bounds {
            if let syn::TypeParamBound::Trait(trait_bound) = bound {
                for segment in &mut trait_bound.path.segments {
                    self.rewrite_path_arguments(&mut segment.arguments);
                }
            }
        }
    }

    fn rewrite_type_path(&self, type_path: &mut syn::TypePath) {
        if let Some(qself) = &mut type_path.qself {
            self.rewrite_type(&mut qself.ty);
        }
        for segment in &mut type_path.path.segments {
            self.rewrite_path_arguments(&mut segment.arguments);
        }
        if self.should_shorten_path(&type_path.path)
            && let Some(last) = type_path.path.segments.last().cloned()
        {
            type_path.path.leading_colon = None;
            type_path.path.segments.clear();
            type_path.path.segments.push(last);
        }
    }

    fn rewrite_path_arguments(&self, arguments: &mut syn::PathArguments) {
        match arguments {
            syn::PathArguments::None => {}
            syn::PathArguments::AngleBracketed(arguments) => {
                for argument in &mut arguments.args {
                    self.rewrite_generic_argument(argument);
                }
            }
            syn::PathArguments::Parenthesized(arguments) => {
                for input in &mut arguments.inputs {
                    self.rewrite_type(&mut input.ty);
                }
                if let syn::ReturnType::Type(_, output) = &mut arguments.output {
                    self.rewrite_type(output.as_mut());
                }
            }
        }
    }

    fn rewrite_generic_argument(&self, argument: &mut syn::GenericArgument) {
        match argument {
            syn::GenericArgument::Type(ty) => self.rewrite_type(ty),
            syn::GenericArgument::AssocType(assoc) => {
                self.rewrite_type(&mut assoc.ty);
                if let Some(generics) = &mut assoc.generics {
                    for argument in &mut generics.args {
                        self.rewrite_generic_argument(argument);
                    }
                }
            }
            syn::GenericArgument::Constraint(constraint) => self.rewrite_type_param_bounds(&mut constraint.bounds),
            _ => {}
        }
    }

    fn render_source_type(&self, source_type: &syn::Type) -> String {
        let mut resolved = source_type.clone();
        self.rewrite_type(&mut resolved);
        format_syn_type(&resolved)
    }
}

fn render_recorded_type(original: &str, renderer: Option<&RustTypeRenderer<'_>>) -> String {
    let Ok(source_type) = syn::parse_str::<syn::Type>(original) else {
        return normalize_type_spacing(original);
    };
    match renderer {
        Some(renderer) => renderer.render_source_type(&source_type),
        None => format_syn_type(&source_type),
    }
}

fn format_syn_type(ty: &syn::Type) -> String {
    use quote::ToTokens as _;
    normalize_type_spacing(&ty.to_token_stream().to_string())
}

/// Normalize `quote`'s cosmetic token spacing into conventional Rust type formatting.
///
/// The extractor's `type_to_string` deliberately removes spaces adjacent to punctuation, which
/// is right for its canonical IR spellings but turns `(usize, f64)` into `(usize,f64)` and
/// `Cow<'static, str>` into `Cow<'static ,str>`. Docs print source types, so restore the spaces
/// readers expect while keeping `::`, generics, references and fixed arrays compact. ~keep
fn normalize_type_spacing(raw: &str) -> String {
    let chars: Vec<char> = raw.trim().chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut index = 0;
    while index < chars.len() {
        if !chars[index].is_whitespace() {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }
        let previous = out.chars().last();
        if needs_type_space(previous, chars[index]) && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

fn needs_type_space(previous: Option<char>, next: char) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if matches!(next, ',' | ';' | ')' | ']' | '}' | '>' | '<' | '(' | ':' | '?') {
        return false;
    }
    if matches!(previous, '<' | '(' | '[' | '{' | ':' | '&' | '*' | '!' | '.') {
        return false;
    }
    if previous == ',' {
        return !matches!(next, '>' | ')' | ']' | '}');
    }
    if previous == '+' || next == '+' || next == '-' {
        return true;
    }
    if previous == '>' {
        return next.is_alphanumeric() || matches!(next, '_' | '&' | '*');
    }
    true
}

/// Render `param` as the Rust source type the function signature declares.
///
/// The IR cannot distinguish `Option<&T>` from `&Option<T>`: `extract_params` sets `is_ref` for
/// both, one from `syn::Type::Reference` and one from `option_inner_is_ref`. This resolves the
/// ambiguity toward `Option<&T>`, the shape `option_inner_is_ref` exists to detect and by far
/// the more common Rust API. ~keep
#[cfg(test)]
pub(crate) fn rust_param_type(param: &ParamDef, ffi_prefix: &str) -> String {
    rust_param_type_with(param, ffi_prefix, None)
}

pub(crate) fn rust_param_type_in(param: &ParamDef, ffi_prefix: &str, api: &ApiSurface) -> String {
    let renderer = RustTypeRenderer::new(api);
    rust_param_type_with(param, ffi_prefix, Some(&renderer))
}

fn rust_param_type_with(param: &ParamDef, ffi_prefix: &str, renderer: Option<&RustTypeRenderer<'_>>) -> String {
    if let Some(original) = param.original_type.as_deref()
        && let Ok(source_type) = syn::parse_str::<syn::Type>(original)
        && source_type_carries_param_wrappers(&source_type, param)
    {
        return render_recorded_type(original, renderer);
    }

    let inner = match param.original_type.as_deref() {
        Some(original) if param.is_ref => {
            let borrow = if param.is_mut { "&mut " } else { "&" };
            let source_type = decode_tuple_original_type(original, param.optional)
                .unwrap_or_else(|| render_recorded_type(original, renderer));
            format!("{borrow}{source_type}")
        }
        Some(original) => decode_tuple_original_type(original, param.optional)
            .unwrap_or_else(|| render_recorded_type(original, renderer)),
        None => rust_borrowed_type(
            &param.ty,
            param.is_ref,
            param.is_mut,
            param.vec_inner_is_ref,
            ffi_prefix,
        ),
    };
    if param.optional && !inner.starts_with("Option<") {
        format!("Option<{inner}>")
    } else {
        inner
    }
}

fn source_type_carries_param_wrappers(source_type: &syn::Type, param: &ParamDef) -> bool {
    (!param.is_ref || source_type_has_outer_reference(source_type))
        && (!param.optional || source_type_has_outer_option(source_type))
}

fn source_type_has_outer_reference(source_type: &syn::Type) -> bool {
    match source_type {
        syn::Type::Reference(_) => true,
        syn::Type::Path(type_path) => outer_option_inner(type_path)
            .is_some_and(|inner| matches!(peel_grouped_type(inner), syn::Type::Reference(_))),
        syn::Type::Paren(paren) => source_type_has_outer_reference(&paren.elem),
        syn::Type::Group(group) => source_type_has_outer_reference(&group.elem),
        _ => false,
    }
}

fn source_type_has_outer_option(source_type: &syn::Type) -> bool {
    match source_type {
        syn::Type::Reference(reference) => source_type_has_outer_option(&reference.elem),
        syn::Type::Path(type_path) => outer_option_inner(type_path).is_some(),
        syn::Type::Paren(paren) => source_type_has_outer_option(&paren.elem),
        syn::Type::Group(group) => source_type_has_outer_option(&group.elem),
        _ => false,
    }
}

fn outer_option_inner(type_path: &syn::TypePath) -> Option<&syn::Type> {
    let segment = type_path.path.segments.last()?;
    if segment.ident != "Option" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    arguments.args.iter().find_map(|argument| match argument {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    })
}

fn peel_grouped_type(source_type: &syn::Type) -> &syn::Type {
    match source_type {
        syn::Type::Paren(paren) => peel_grouped_type(&paren.elem),
        syn::Type::Group(group) => peel_grouped_type(&group.elem),
        _ => source_type,
    }
}

/// Decode the recursive `TypeRef::Debug` shapes the extractor stores for tuple parameters.
///
/// The outer `Optional` is omitted because `ParamDef::optional` renders it after borrow placement;
/// nested optionals still render normally. Other `Debug` variants are deliberately rejected so a
/// future extractor metadata change cannot silently turn arbitrary IR diagnostics into Rust. ~keep
fn decode_tuple_original_type(original: &str, omit_outer_optional: bool) -> Option<String> {
    let original = if omit_outer_optional {
        debug_variant_inner(original, "Optional").unwrap_or(original)
    } else {
        original
    };

    if let Some(named) = original
        .strip_prefix("Named(\"")
        .and_then(|value| value.strip_suffix("\")"))
    {
        return named.starts_with('(').then(|| named.to_string());
    }
    if let Some(inner) = debug_variant_inner(original, "Vec") {
        return decode_tuple_original_type(inner, false).map(|inner| format!("Vec<{inner}>"));
    }
    if let Some(inner) = debug_variant_inner(original, "Optional") {
        return decode_tuple_original_type(inner, false).map(|inner| format!("Option<{inner}>"));
    }
    None
}

fn debug_variant_inner<'a>(original: &'a str, variant: &str) -> Option<&'a str> {
    original.strip_prefix(variant)?.strip_prefix('(')?.strip_suffix(')')
}

/// Render `field` as the Rust source type the struct declares.
///
/// A field whose named type is not part of the binding surface reaches codegen as `String`; the
/// sanitizer records what it was in `FieldDef::original_type`, which is what makes the real name
/// recoverable here.
///
/// Trusts `original_type` whenever it is set, not only when `sanitized` is also `true`. The
/// sanitizer sets `original_type` in exactly two places (`sanitize_field`'s lossy-rewrite branch,
/// which also sets `sanitized`, and a lossless rewrite such as a known-typed fixed-size array
/// (`[Point; 4]`) collapsing to `Vec<Point>`, which does not) -- both exist for the same reason:
/// recovering what the crate actually declared once `field.ty` has been normalized away from it.
/// Gating on `sanitized` hid the second population, so a lossless array lowering rendered the Rust
/// reference page as `Vec<Point>` instead of `[Point; 4]`, the same "shows the binding shape, not
/// canonical Rust" defect this module exists to avoid everywhere else. ~keep
#[cfg(test)]
pub(crate) fn rust_field_type(field: &FieldDef, ffi_prefix: &str) -> String {
    rust_field_type_with(field, ffi_prefix, None)
}

pub(crate) fn rust_field_type_in(field: &FieldDef, ffi_prefix: &str, api: &ApiSurface) -> String {
    let renderer = RustTypeRenderer::new(api);
    rust_field_type_with(field, ffi_prefix, Some(&renderer))
}

fn rust_field_type_with(field: &FieldDef, ffi_prefix: &str, renderer: Option<&RustTypeRenderer<'_>>) -> String {
    let inner = match field.original_type.as_deref() {
        Some(original) => render_recorded_type(original, renderer),
        None => doc_type(&field.ty, Language::Rust, ffi_prefix),
    };
    if field.optional && !inner.starts_with("Option<") {
        format!("Option<{inner}>")
    } else {
        inner
    }
}

/// The receiver `method` declares, or `None` for an associated function.
///
/// `receiver` is `None` on IR built before the extractor recorded receivers and on synthetic
/// methods; `&self` is the safe default there because it is what the previous unconditional
/// rendering assumed, and it is the receiver the overwhelming majority of bound methods take. ~keep
pub(crate) fn rust_receiver(method: &MethodDef) -> Option<&'static str> {
    if method.is_static {
        return None;
    }
    Some(match method.receiver {
        Some(ReceiverKind::RefMut) => "&mut self",
        Some(ReceiverKind::Owned) => "self",
        Some(ReceiverKind::Ref) | None => "&self",
    })
}

/// Render `return_type` as the Rust source type a function or method declares.
///
/// `original_return_type` holds the declared source spelling recorded by extraction (preserving
/// generic arguments and wrappers the IR lowers) or by the sanitizer when a return type is
/// rewritten; every binding language keeps using the sanitized `return_type`. ~keep
#[cfg(test)]
pub(crate) fn rust_return_type(return_type: &TypeRef, original_return_type: Option<&str>, ffi_prefix: &str) -> String {
    rust_return_type_with(return_type, original_return_type, ffi_prefix, None)
}

pub(crate) fn rust_return_type_in(
    return_type: &TypeRef,
    original_return_type: Option<&str>,
    ffi_prefix: &str,
    api: &ApiSurface,
) -> String {
    let renderer = RustTypeRenderer::new(api);
    rust_return_type_with(return_type, original_return_type, ffi_prefix, Some(&renderer))
}

fn rust_return_type_with(
    return_type: &TypeRef,
    original_return_type: Option<&str>,
    ffi_prefix: &str,
    renderer: Option<&RustTypeRenderer<'_>>,
) -> String {
    match original_return_type {
        Some(original) => render_recorded_type(original, renderer),
        None => doc_type(return_type, Language::Rust, ffi_prefix),
    }
}

/// Render `ty` as Rust source, applying `&`/`&mut` when the source borrowed it.
///
/// A borrowed `String`/`Char` is `&str` and a borrowed `Bytes` is `&[u8]` — the unsized borrow
/// forms, not `&String`/`&Vec<u8>`. `element_borrow` carries `ParamDef::vec_inner_is_ref`, which
/// is what separates `&[&str]` from `&[String]`. ~keep
fn rust_borrowed_type(ty: &TypeRef, is_ref: bool, is_mut: bool, element_borrow: bool, ffi_prefix: &str) -> String {
    if !is_ref {
        return doc_type(ty, Language::Rust, ffi_prefix);
    }
    let borrow = if is_mut { "&mut " } else { "&" };
    let borrowed = match ty {
        TypeRef::String | TypeRef::Char => "str".to_string(),
        TypeRef::Bytes => "[u8]".to_string(),
        TypeRef::Vec(inner) => {
            let element = rust_borrowed_type(inner, element_borrow, false, false, ffi_prefix);
            format!("[{element}]")
        }
        _ => doc_type(ty, Language::Rust, ffi_prefix),
    };
    format!("{borrow}{borrowed}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::PrimitiveType;
    use crate::docs::test_helpers::{TEST_PREFIX, make_param, make_ref_param};

    #[test]
    fn borrowed_str_and_slice_params_use_the_unsized_forms() {
        assert_eq!(
            rust_param_type(&make_ref_param("name", TypeRef::String, false), TEST_PREFIX),
            "&str"
        );
        assert_eq!(
            rust_param_type(&make_ref_param("data", TypeRef::Bytes, false), TEST_PREFIX),
            "&[u8]"
        );
        assert_eq!(
            rust_param_type(
                &make_ref_param(
                    "ids",
                    TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U32))),
                    false
                ),
                TEST_PREFIX
            ),
            "&[u32]"
        );
    }

    #[test]
    fn a_slice_of_borrowed_elements_borrows_the_element_too() {
        let param = ParamDef {
            vec_inner_is_ref: true,
            ..make_ref_param("names", TypeRef::Vec(Box::new(TypeRef::String)), false)
        };
        assert_eq!(rust_param_type(&param, TEST_PREFIX), "&[&str]");
    }

    #[test]
    fn an_optional_borrowed_param_borrows_inside_the_option() {
        let param = make_ref_param("options", TypeRef::Named("TextOptions".to_string()), true);
        assert_eq!(rust_param_type(&param, TEST_PREFIX), "Option<&TextOptions>");
    }

    #[test]
    fn an_owned_param_keeps_its_owned_type() {
        assert_eq!(
            rust_param_type(&make_param("name", TypeRef::String, false), TEST_PREFIX),
            "String"
        );
        assert_eq!(
            rust_param_type(&make_param("data", TypeRef::Bytes, false), TEST_PREFIX),
            "Vec<u8>"
        );
    }

    #[test]
    fn tuple_debug_types_render_through_vec_and_optional_wrappers() {
        let mut direct = make_param("entry", TypeRef::String, false);
        direct.original_type = Some("Named(\"(String, u32)\")".to_string());
        assert_eq!(rust_param_type(&direct, TEST_PREFIX), "(String, u32)");

        let mut nested = make_param("entries", TypeRef::String, false);
        nested.original_type = Some("Vec(Optional(Named(\"(String, u32)\")))".to_string());
        assert_eq!(rust_param_type(&nested, TEST_PREFIX), "Vec<Option<(String, u32)>>");

        let mut optional_borrow = make_ref_param("entries", TypeRef::String, true);
        optional_borrow.original_type = Some("Optional(Vec(Named(\"(String, u32)\")))".to_string());
        assert_eq!(
            rust_param_type(&optional_borrow, TEST_PREFIX),
            "Option<&Vec<(String, u32)>>"
        );
    }

    #[test]
    fn ordinary_original_types_remain_unchanged() {
        let mut param = make_param("policy", TypeRef::String, false);
        param.original_type = Some("two::Policy".to_string());
        assert_eq!(rust_param_type(&param, TEST_PREFIX), "two::Policy");
    }

    #[test]
    fn rust_return_type_prefers_original_type_when_present() {
        assert_eq!(
            rust_return_type(
                &TypeRef::Vec(Box::new(TypeRef::String)),
                Some("Vec<SplitSegment>"),
                TEST_PREFIX
            ),
            "Vec<SplitSegment>"
        );
    }

    #[test]
    fn rust_return_type_falls_back_to_doc_type_when_original_type_is_absent() {
        assert_eq!(
            rust_return_type(&TypeRef::Vec(Box::new(TypeRef::String)), None, TEST_PREFIX),
            "Vec<String>"
        );
    }

    /// ~keep Reproduces the lossless fixed-size-array lowering the extract sanitizer performs
    /// for a field declared `[Point; 4]`: `field.ty` becomes `Vec<Point>` (a lossless
    /// representation -- only the fixed length is not itself tracked in the IR) and
    /// `field.original_type` records what the crate actually declared, but `field.sanitized`
    /// stays `false` because nothing was lost. `"[Point ; 4]"` (space before the semicolon) is
    /// asserted verbatim, not the prettier `"[Point; 4]"`, because `TypeRef::Named`'s payload is
    /// exactly what `type_resolver::normalize_type_string` produces: it strips the cosmetic
    /// spaces `quote` inserts around `< > [ ] ( ) , * & :`, and `;` is not in that set.
    #[test]
    fn rust_field_type_prefers_original_type_for_a_lossless_array_lowering() {
        let field = FieldDef {
            ty: TypeRef::Vec(Box::new(TypeRef::Named("Point".to_string()))),
            original_type: Some("[Point ; 4]".to_string()),
            sanitized: false,
            ..crate::docs::test_helpers::make_field(
                "points",
                TypeRef::Vec(Box::new(TypeRef::Named("Point".to_string()))),
                false,
                None,
            )
        };
        assert_eq!(rust_field_type(&field, TEST_PREFIX), "[Point; 4]");
    }

    /// ~keep Control: an ordinary field with no `original_type` at all must keep rendering from
    /// `field.ty` through `doc_type` -- guards against a fix that trusts `original_type`
    /// unconditionally instead of falling back when it is genuinely absent.
    #[test]
    fn rust_field_type_falls_back_to_doc_type_when_original_type_is_absent() {
        let field = crate::docs::test_helpers::make_field("name", TypeRef::String, false, None);
        assert_eq!(rust_field_type(&field, TEST_PREFIX), "String");
    }
}
