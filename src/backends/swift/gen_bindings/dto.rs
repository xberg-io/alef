mod aliases;
mod decoder;
pub(super) mod ffi_initializer;
mod field_defaults;
mod serde_policy;
mod skipped_fields;
#[cfg(test)]
pub(crate) use decoder::emit_decoder_init;

use crate::backends::swift::gen_rust_crate::default_construction::EnumKinds;
use crate::backends::swift::naming::{swift_rust_shim_ident as swift_ident, swift_source_ident as swift_case_ident};
use crate::backends::swift::type_map::SwiftMapper;
use crate::codegen::shared::binding_fields;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ApiSurface, DefaultValue, FieldDef, MethodDef, PrimitiveType, TypeDef, TypeRef};
use heck::{AsSnakeCase, ToLowerCamelCase, ToSnakeCase};
use std::collections::{HashMap, HashSet};

pub(super) fn can_emit_first_class_struct(
    ty: &TypeDef,
    _mapper: &SwiftMapper,
    _exclude_fields: &HashSet<String>,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
) -> bool {
    !ty.is_opaque
        && ty.has_serde
        && !ty.fields.is_empty()
        && !type_requires_opaque_bridge(ty, known_dto_names, recursion)
        && !first_class_visible_fields(ty, known_dto_names, recursion).is_empty()
        && !ty.fields.iter().all(|f| f.binding_excluded)
}

/// Inline (non-indirected) type edges between the struct candidates that may become Swift value
/// types.
///
/// `Vec`/`Map` allocate in Swift, so a cycle through either is legal and finite —
/// `struct Node { var children: [Node] }` compiles. `Named` and `Optional` do not allocate: a
/// value-type struct that reaches itself through only those edges has infinite size and Swift
/// rejects it (`struct Node { var next: Node? }`). This graph answers that question from the IR
/// alone, before classification: whether a field's type reaches its owner through inline edges
/// must not depend on the target already being in `known`, or a type admitted by one scalar field
/// could then bind a recursive `Optional<Self>` as a stored property.
#[derive(Debug, Default, Clone)]
pub(crate) struct InlineRecursion {
    edges: HashMap<String, Vec<String>>,
    /// Visible field types per candidate, for [`Self::is_leaf_only_candidate`].
    field_types: HashMap<String, Vec<TypeRef>>,
}

impl InlineRecursion {
    /// Build the inline-edge graph from every type that may be emitted as a Swift value type.
    pub(crate) fn new<'a>(types: impl IntoIterator<Item = &'a TypeDef>) -> Self {
        let mut edges = HashMap::new();
        let mut field_types = HashMap::new();
        for ty in types {
            if ty.is_trait || ty.is_opaque || !ty.has_serde {
                continue;
            }
            let mut targets = Vec::new();
            for field in binding_fields(&ty.fields) {
                inline_targets(&field.ty, &mut targets);
            }
            edges.insert(ty.name.clone(), targets);
            field_types.insert(
                ty.name.clone(),
                binding_fields(&ty.fields).map(|field| field.ty.clone()).collect(),
            );
        }
        Self { edges, field_types }
    }

    /// Whether `name` is a serde struct candidate whose every visible field is a leaf Swift can
    /// never store as a stored property (`Json`, `Bytes`, `Path`, `Duration`, `Char`, a
    /// non-`String`-keyed `Map`, or a nested form of those).
    ///
    /// Such a type has no representable field and no opaque handle either: the emitter fails
    /// generation for it rather than aliasing it (see [`has_no_representable_fields`]). An owning
    /// field of this type is therefore a skippable leaf, not an opaque reference that must pull
    /// the owner back to a `RustBridge.X` typealias.
    fn is_leaf_only_candidate(&self, name: &str) -> bool {
        self.field_types
            .get(name)
            .is_some_and(|fields| !fields.is_empty() && fields.iter().all(intrinsically_unrepresentable))
    }

    /// Whether `ty` reaches `owner` through inline `Named`/`Optional` edges only.
    pub(crate) fn field_is_inline_recursive(&self, ty: &TypeRef, owner: &str) -> bool {
        let mut targets = Vec::new();
        inline_targets(ty, &mut targets);
        targets
            .iter()
            .any(|target| self.reaches(target, owner, &mut HashSet::new()))
    }

    fn reaches(&self, from: &str, owner: &str, visited: &mut HashSet<String>) -> bool {
        if from == owner {
            return true;
        }
        if !visited.insert(from.to_owned()) {
            return false;
        }
        self.edges
            .get(from)
            .is_some_and(|targets| targets.iter().any(|target| self.reaches(target, owner, visited)))
    }
}

fn inline_targets(ty: &TypeRef, out: &mut Vec<String>) {
    match ty {
        TypeRef::Named(name) => out.push(name.clone()),
        TypeRef::Optional(inner) => inline_targets(inner, out),
        // `Vec`/`Map` allocate, so a cycle through either is a finite Swift value; stop here so
        // `Vec<Self>` and `Map<String, Self>` stay representable.
        TypeRef::Vec(_) | TypeRef::Map(_, _) => {}
        _ => {}
    }
}

/// Whether a field type can never be a Swift stored property regardless of the first-class set,
/// *and* references no name that could be an opaque handle.
///
/// `Named` is never intrinsically unrepresentable: its fate depends on the classifier, so it can
/// still become a reachable struct, an enum, or an opaque handle. A `Map<String, Json>` value is
/// representable through the `JSONValue` stand-in, so it is excluded too.
fn intrinsically_unrepresentable(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Named(_) => false,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => intrinsically_unrepresentable(inner),
        TypeRef::Map(_, value) if matches!(value.as_ref(), TypeRef::Json) => false,
        TypeRef::Map(key, value) => !matches!(key.as_ref(), TypeRef::String) || intrinsically_unrepresentable(value),
        _ => true,
    }
}

/// Whether `field` survives into the first-class Swift struct owned by `owner_name`.
///
/// This is the single skip predicate shared by the classifier and every emitter: a field this
/// rejects is omitted from the stored properties, `init`, `CodingKeys` and both FFI directions,
/// and the classifier therefore does not count it when deciding whether any representable field
/// remains. `known_dto_names` is the classifier's fixed point, so a `Named` target is
/// representable only once that fixed point admits it;
/// [`is_self_reference_through_indirection`] bootstraps `Vec<Self>`/`Map<_, Self>` before the
/// owner's own name can be in that set. `recursion` rejects an inline self/cycle independently of
/// that set, because a type admitted by one field would otherwise make `Named(owner)` "supported"
/// for every later field of the same owner.
///
/// This predicate does NOT decide whether the containing type is first-class: an opaque reference
/// ([`field_requires_opaque_bridge`]) answered `false` here does not mean the field may be
/// skipped, only that it cannot be a stored property of a struct that must not exist.
pub(crate) fn first_class_field_emitted(
    field: &FieldDef,
    owner_name: &str,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
) -> bool {
    !recursion.field_is_inline_recursive(&field.ty, owner_name)
        && (first_class_field_supported(&field.ty, known_dto_names)
            || is_self_reference_through_indirection(&field.ty, owner_name))
}

/// The binding-visible fields that become stored properties of the first-class Swift struct.
pub(super) fn first_class_visible_fields<'a>(
    ty: &'a TypeDef,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
) -> Vec<&'a FieldDef> {
    binding_fields(&ty.fields)
        .filter(|field| first_class_field_emitted(field, &ty.name, known_dto_names, recursion))
        .collect()
}

/// Whether a field type references a `Named` type the classifier never admits and that becomes an
/// opaque bridge handle — a trait, an opaque type, an excluded type, a type without serde, or a
/// candidate whose own opaque reference forces its `RustBridge.X` typealias.
///
/// This is a second, distinct reason a field is not emitted, and it must not be conflated with a
/// skippable leaf (`Json`, `Bytes`, `Path`, `Duration`, `Char`, a non-`String`-keyed `Map`, inline
/// recursion): omitting an opaque reference hides the only handle through which the Swift caller
/// can reach that value, so the whole owning type must fall back to `RustBridge.X` instead, as it
/// did before the field-skipping classifier existed.
///
/// A serde candidate that is *only* made of skippable leaves is not opaque: it is never emitted as
/// a struct, and the field may be skipped with it ([`InlineRecursion::is_leaf_only_candidate`]).
///
/// The owner itself is exempt: a self-reference is recursion, not opacity. An inline
/// `Optional<Named(owner)>` is skipped by [`InlineRecursion`], and `Vec<Named(owner)>` /
/// `Map<_, Named(owner)>` is legal Swift indirection, so neither may force the typealias.
pub(crate) fn field_requires_opaque_bridge(
    ty: &TypeRef,
    owner_name: &str,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
) -> bool {
    match ty {
        TypeRef::Named(name) => {
            name != owner_name && !known_dto_names.contains(name) && !recursion.is_leaf_only_candidate(name)
        }
        TypeRef::Optional(inner) => field_requires_opaque_bridge(inner, owner_name, known_dto_names, recursion),
        TypeRef::Vec(inner) => field_requires_opaque_bridge(inner, owner_name, known_dto_names, recursion),
        TypeRef::Map(key, value) => {
            field_requires_opaque_bridge(key, owner_name, known_dto_names, recursion)
                || field_requires_opaque_bridge(value, owner_name, known_dto_names, recursion)
        }
        _ => false,
    }
}

/// Whether any binding-visible field of `ty` is an opaque reference that forces the whole type to
/// stay a `RustBridge.X` typealias.
///
/// A field that [`InlineRecursion`] already skips is not an opaque reference: recursion is a
/// skippable cycle, and the type is admitted by whatever representable field it also has. This is
/// what lets a mutual `A { b: B }` / `B { a: A }` pair stay first-class through their scalar
/// fields instead of deadlocking the fixed point.
pub(crate) fn type_requires_opaque_bridge(
    ty: &TypeDef,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
) -> bool {
    binding_fields(&ty.fields)
        .filter(|field| !recursion.field_is_inline_recursive(&field.ty, &ty.name))
        .any(|field| field_requires_opaque_bridge(&field.ty, &ty.name, known_dto_names, recursion))
}

/// Whether `ty` is a serde struct whose visible fields are all unrepresentable as Swift stored
/// properties *and* none of them is an opaque reference.
///
/// Such a type can never become a first-class struct, but it must not fall through to
/// `typealias` either: that silently replaces the whole type (and every type embedding it) with
/// `RustBridge.X`, dropping its `Codable`/`Hashable`/`Sendable` conformances, stored properties
/// and initializer signature. The emitter fails generation with a diagnostic instead. A type with
/// an opaque reference is deliberately excluded here: its typealias is the reachability path, so
/// it must keep falling through.
pub(super) fn has_no_representable_fields(
    ty: &TypeDef,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
) -> bool {
    !ty.is_opaque
        && ty.has_serde
        && binding_fields(&ty.fields).next().is_some()
        && !type_requires_opaque_bridge(ty, known_dto_names, recursion)
        && first_class_visible_fields(ty, known_dto_names, recursion).is_empty()
}

/// Returns `true` when a field type can be represented as a stored property in a first-class
/// Swift struct and marshaled through the RustBridge FFI layer.
///
/// Accepted:
/// - Primitives and Bool
/// - String
/// - Named(S) where S is a known DTO or enum in the same API
/// - Vec<T> where T is itself accepted (Vec<Primitive>, Vec<String>, Vec<Named(S)>)
/// - Optional<T> (via TypeRef::Optional) where T is accepted — covers Optional<String>,
///   Optional<Primitive>, Optional<Named>, Optional<Vec<T>>
/// - Map<String, V> where V is accepted — a Swift `Dictionary` is `Codable`, `Sendable` and
///   `Hashable`, so it is a valid stored property and a valid Codable enum payload. Accepting it
///   does not change the bridge: `field_needs_json_bridge` already collapses every Map field to
///   one serde_json `String` getter, and `needs_json_bridge_for_swift` already makes the
///   first-class `init(_ rb:)` JSON-decode it, so the wire form is identical either way. The
///   old rejection reasoned about the getter layer, which was never the constraint. ~keep
/// - field.optional = true is handled at the call site; this function only sees the TypeRef
///
/// Rejected (the containing struct omits the field; see [`first_class_field_emitted`]):
/// - Map whose key is not `String` — Swift's `Dictionary: Codable` emits a JSON *object* only
///   when `Key` is `String` or `Int`; any other key type encodes as a flat array of alternating
///   keys and values, which does not match the serde_json object the bridge getter produces, and
///   the mismatch is silent until decode. `Int` is excluded with the rest because it is
///   reachable only from `isize`, which is not a portable serde map key. A `Named` key is
///   excluded for the same reason, `Hashable` or not: a generated enum is not
///   `CodingKeyRepresentable`, so it also lands in the array encoding. ~keep
/// - Map<String, Json> specifically — `Json` (`serde_json::Value`) is otherwise rejected below,
///   but as a Map *value* it renders as the Codable `JSONValue` stand-in (`swift_field_type`),
///   not the `String` leaf-JSON convention `SwiftMapper::json()` uses everywhere else. A bare
///   `Json` field stays rejected: only the Map-value position has a Codable substitute. ~keep
/// - Path, Bytes, Duration, Char, Json (outside a Map value) — not representable as idiomatic
///   Swift stored props without additional infra. A type left with no representable field after
///   this skip fails generation rather than aliasing the whole type, unless one of its fields is
///   an opaque reference ([`field_requires_opaque_bridge`]), which keeps the alias fallback.
pub(crate) fn first_class_field_supported(ty: &TypeRef, known_dto_names: &HashSet<String>) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String => true,
        TypeRef::Named(name) => known_dto_names.contains(name),
        TypeRef::Vec(inner) => first_class_field_supported(inner, known_dto_names),
        TypeRef::Optional(inner) => first_class_field_supported(inner, known_dto_names),
        TypeRef::Map(key, value) => {
            matches!(key.as_ref(), TypeRef::String)
                && (matches!(value.as_ref(), TypeRef::Json) || first_class_field_supported(value, known_dto_names))
        }
        _ => false,
    }
}

/// Swift-side type string for a field, substituting the Codable `JSONValue` stand-in wherever a
/// `Map<String, Json>` value position appears.
///
/// `mapper.map_type` alone renders that value position as `String` (`SwiftMapper::json()`) —
/// correct for a *leaf* `Json` field, which is bridged as a raw, undecoded serde_json string, but
/// wrong here: a `Map<String, Json>` field is JSON-bridged as a whole
/// (`needs_json_bridge_for_swift`), so its value is decoded structurally by the SAME
/// `JSONDecoder().decode(...)` call as the rest of the struct, and `String` throws
/// `DecodingError` on the first non-string JSON value (a number, bool, array, object or null).
/// Everything other than that one shape delegates straight to `mapper.map_type`, so this is a
/// drop-in replacement at every call site that used to read the field's declared Swift type. ~keep
pub(super) fn swift_field_type(mapper: &SwiftMapper, ty: &TypeRef) -> String {
    match ty {
        TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Json) => {
            format!("[{}: JSONValue]", mapper.map_type(key))
        }
        TypeRef::Optional(inner) => format!("{}?", swift_field_type(mapper, inner)),
        TypeRef::Vec(inner) => format!("[{}]", swift_field_type(mapper, inner)),
        other => mapper.map_type(other),
    }
}

/// Whether any first-class-eligible DTO field needs the Codable `JSONValue` support type emitted
/// into the module (see `swift_field_type`). Gated on this rather than emitting `JSONValue`
/// unconditionally: a crate with no `Map<String, Json>` field must stay byte-identical to its
/// pre-existing output, or every crate's snapshot moves for support code nothing calls. ~keep
pub(crate) fn api_needs_json_value_type(api: &ApiSurface, known_dto_names: &HashSet<String>) -> bool {
    fn contains_json_map_value(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Map(_, value) => matches!(value.as_ref(), TypeRef::Json) || contains_json_map_value(value),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => contains_json_map_value(inner),
            _ => false,
        }
    }
    api.types
        .iter()
        .filter(|t| known_dto_names.contains(&t.name))
        .flat_map(|t| binding_fields(&t.fields))
        .any(|field| contains_json_map_value(&field.ty))
}

/// A self-reference to `self_name` reached only through Swift-legal indirection (`Vec<Self>` /
/// `Array`, or a Map value) — the same reasoning `struct Node: Codable { var children: [Node] }`
/// relies on: `Array`/`Dictionary` box their elements, so the enclosing type still has a finite
/// size. A *bare* `Named(self_name)` field (or an `Optional<Named(self_name)>`, which Swift's
/// value-type `Optional` does not indirect) is deliberately NOT accepted here — Swift rejects
/// `struct Foo { var next: Foo? }` outright, and this function must not paper over that (the
/// `InlineRecursion` check rejects it independently of classification). The fixed-point loop in
/// `compute_first_class_dto_names` calls this to bootstrap a type's own eligibility past the
/// "referenced name must already be known" rule that would otherwise make indirection
/// permanently unresolvable.
///
/// `pub(crate)`, not private: the e2e Swift generator's own fixed point
/// (`e2e::codegen::swift::values::build_swift_first_class_map`) must apply the identical
/// bootstrap, or a self-referential DTO (`struct Node { children: Vec<Node> }`) is classified
/// first-class by the binding emitter and opaque by the e2e generator for the exact same IR —
/// the binding emits `public let children: [Node]` while generated e2e assertions still walk it
/// with `.children()` method-call syntax. See
/// `e2e::codegen::swift::self_referential_first_class_tests` for the regression this closes. ~keep
pub(crate) fn is_self_reference_through_indirection(ty: &TypeRef, self_name: &str) -> bool {
    match ty {
        TypeRef::Vec(inner) => {
            matches!(inner.as_ref(), TypeRef::Named(n) if n == self_name)
                || is_self_reference_through_indirection(inner, self_name)
        }
        TypeRef::Map(_, value) => {
            matches!(value.as_ref(), TypeRef::Named(n) if n == self_name)
                || is_self_reference_through_indirection(value, self_name)
        }
        TypeRef::Optional(inner) => is_self_reference_through_indirection(inner, self_name),
        _ => false,
    }
}

/// Compute the set of struct/enum type names that are emitted as first-class Swift Codable
/// values (structs or serde enums), via the same fixed-point iteration used when emitting
/// them in `emit`.
///
/// A type is first-class iff it is non-opaque, has serde, non-trait, non-excluded, has at least
/// one visible field that is first-class-supported given the growing set — OR one that is a
/// self-reference reached only through `Vec<Self>`/Map-value indirection
/// (`is_self_reference_through_indirection`), which the growing-set check alone can never satisfy
/// since a type's own name cannot enter `known` before it does — and NO visible field references
/// a type outside the set ([`field_requires_opaque_bridge`]). Unrepresentable *leaf* fields do
/// not disqualify the type: they are omitted from the emitted struct by the same
/// [`first_class_field_emitted`] predicate, and a type left with no representable field is kept
/// out of `known` so the emitter can fail rather than alias it. An opaque reference, by contrast,
/// is never skipped: it keeps the whole type out of `known`, so the emitter falls through to the
/// `RustBridge.X` typealias that keeps the handle reachable. Unit serde enums and data-variant
/// (tagged/untagged) serde enums seed the set — they are Codable and may appear as fields.
///
/// This is the authoritative classifier shared by the Swift binding emitter (`gen_bindings`) and
/// the swift-bridge Rust-crate getter emitter (`gen_rust_crate`): a `Vec<Named>` getter is
/// JSON-degraded to `Vec<String>` only when the *containing* type is first-class (its Codable
/// wrapper decodes the JSON); an opaque-rendered parent must return a real `Vec<Opaque>` so the
/// opaque element accessors resolve.
pub(crate) fn compute_first_class_dto_names(api: &ApiSurface, exclude_types: &HashSet<String>) -> HashSet<String> {
    let unit_serde_enum_names = api
        .enums
        .iter()
        .filter(|e| !exclude_types.contains(&e.name))
        .filter(|e| e.has_serde && e.variants.iter().all(|v| v.fields.is_empty()))
        .map(|e| e.name.clone());
    let data_variant_serde_enum_names = api
        .enums
        .iter()
        .filter(|e| !exclude_types.contains(&e.name))
        .filter(|e| e.has_serde && e.variants.iter().any(|v| !v.fields.is_empty()))
        .map(|e| e.name.clone());

    let candidate_types: Vec<&TypeDef> = api
        .types
        .iter()
        .filter(|t| !t.is_trait && !t.is_opaque && t.has_serde && !exclude_types.contains(&t.name))
        .filter(|t| !t.fields.is_empty())
        .collect();
    let recursion = InlineRecursion::new(api.types.iter().filter(|t| !exclude_types.contains(&t.name)));

    let mut known: HashSet<String> = unit_serde_enum_names.chain(data_variant_serde_enum_names).collect();
    loop {
        let prev_len = known.len();
        for ty in &candidate_types {
            if known.contains(&ty.name) {
                continue;
            }
            let has_opaque_reference = type_requires_opaque_bridge(ty, &known, &recursion);
            if !has_opaque_reference && !first_class_visible_fields(ty, &known, &recursion).is_empty() {
                known.insert(ty.name.clone());
            }
        }
        if known.len() == prev_len {
            break;
        }
    }
    known
}

pub(super) fn decoder_key_name(api: &ApiSurface, exclude_types: &HashSet<String>, module_name: &str) -> String {
    let public_names = api
        .types
        .iter()
        .map(|ty| &ty.name)
        .chain(api.enums.iter().map(|en| &en.name))
        .filter(|name| !exclude_types.contains(*name))
        .cloned()
        .chain(
            api.errors
                .iter()
                .map(|error| super::errors::swift_error_name(error, module_name)),
        )
        .chain(
            api.services
                .iter()
                .filter(|service| !service.registrations.is_empty())
                .map(|service| service.name.clone()),
        )
        .collect();
    serde_policy::key_name(&public_names)
}

/// Emits a first-class Swift struct (`public struct Foo: Codable, Sendable, Hashable`)
/// for a non-opaque DTO that has serde derives and at least one representable field.
///
/// A field [`first_class_field_emitted`] rejects is omitted from every layer below (stored
/// property, `init`, `CodingKeys`, `init(_ rb:)`, `intoRust()`) and reported with a warning naming
/// the owner type and the field; the type itself stays a struct rather than collapsing into a
/// `RustBridge.X` typealias.
///
/// Layer 1: public struct declaration with `public let` stored properties,
///          memberwise `public init` with default-nil optionals, and `CodingKeys`
///          when field names differ from their wire (serde snake_case) keys.
/// Layer 2: `internal extension Foo` with `init(_ rb: RustBridge.Foo) throws` and
///          `func intoRust() throws -> RustBridge.Foo` for FFI marshaling.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_first_class_struct(
    ty: &TypeDef,
    mapper: &SwiftMapper,
    exclude_fields: &HashSet<String>,
    known_dto_names: &HashSet<String>,
    recursion: &InlineRecursion,
    zero_arg_constructible_names: &HashSet<String>,
    unit_enum_names: &HashSet<String>,
    untagged_enum_names: &HashSet<String>,
    serde_struct_names: &HashSet<String>,
    error_type_name: &str,
    configured_features: &std::collections::HashSet<&str>,
    text_variants: &ffi_initializer::TextVariants,
    wire_key_type: &str,
    out: &mut String,
) -> anyhow::Result<()> {
    serde_policy::validate(ty, exclude_fields)?;
    let type_name = &ty.name;
    let type_snake = AsSnakeCase(type_name.as_str()).to_string();

    let visible_fields = first_class_visible_fields(ty, known_dto_names, recursion);
    let skipped_fields: Vec<&FieldDef> = binding_fields(&ty.fields)
        .filter(|field| !first_class_field_emitted(field, &ty.name, known_dto_names, recursion))
        .collect();
    // A strict decoder rejects every key not in its `CodingKeys`. An omitted field is still
    // serialized by the Rust struct (unless `serde(skip)`), so the valid Rust JSON carries a key
    // the generated decoder would reject. There is no correct Swift decoder for that combination:
    // fail rather than emit one that throws on every valid payload.
    if ty.serde_deserialization.deny_unknown_fields
        && let Some(field) = skipped_fields.iter().find(|field| !field.serde_skip)
    {
        anyhow::bail!(
            "Swift DTO '{}' has serde(deny_unknown_fields) but field '{}' is omitted from the \
             first-class struct because its type cannot be represented; the strict decoder would \
             reject the valid Rust JSON key '{}'",
            ty.name,
            field.name,
            field.name
        );
    }
    for field in skipped_fields {
        tracing::warn!(
            owner = %ty.name,
            field = %field.name,
            field_type = ?field.ty,
            "Swift DTO '{}' field '{}' has no representable Swift stored-property form; \
             omitting it from the generated struct and keeping the type a first-class Codable struct",
            ty.name,
            field.name
        );
    }
    let mut properties = String::new();
    for field in &visible_fields {
        super::client::emit_doc_comment(&field.doc, "    ", &mut properties);
        let camel = swift_case_ident(&field.name.to_lower_camel_case());
        let already_optional = matches!(&field.ty, TypeRef::Optional(_));
        let swift_ty = swift_field_type(mapper, &field.ty);
        let property_type = if field.optional && !already_optional {
            format!("{swift_ty}?")
        } else {
            swift_ty
        };
        properties.push_str(&crate::backends::swift::template_env::render(
            "swift_struct_property.swift.jinja",
            crate::alef_context! {
                name => camel,
                ty => property_type,
            },
        ));
    }
    let params = super::constructors::parameters(ty, mapper, &visible_fields);
    let init_params = params.join(", ");
    let legacy_init = super::constructors::recorded_initializers(ty, &visible_fields, &params)?;
    let mut init_assignments = String::new();
    for field in &visible_fields {
        let camel = swift_case_ident(&field.name.to_lower_camel_case());
        init_assignments.push_str(&crate::backends::swift::template_env::render(
            "swift_self_assignment.swift.jinja",
            crate::alef_context! {
                field => camel,
                expr => camel,
            },
        ));
    }

    let needs_coding_keys = super::decoder_gate::needs_decoder_init(ty)
        || visible_fields.iter().any(|field| {
            let camel = field.name.to_lower_camel_case();
            // `#[serde(rename)]` / `#[serde(rename_all)]`, even if the camelCased identifier matches.
            camel != field.name || field.serde_rename.is_some() || ty.serde_rename_all.is_some()
        });
    let mut coding_keys = String::new();
    if needs_coding_keys {
        for field in visible_fields.iter().filter(|field| !field.serde_skip) {
            let camel = swift_case_ident(&field.name.to_lower_camel_case());
            // `call_type` with `#[serde(rename = "type")]` must decode from `"type"`, not `"call_type"`).
            let wire_key = crate::codegen::naming::wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                ty.serde_rename_all.as_deref(),
            );
            coding_keys.push_str(&crate::backends::swift::template_env::render(
                "swift_coding_key.swift.jinja",
                crate::alef_context! {
                    name => camel,
                    wire_key => wire_key,
                },
            ));
        }
    }

    let decoder_helper =
        if ty.serde_deserialization.deny_unknown_fields || !ty.serde_deserialization.field_aliases.is_empty() {
            serde_policy::key_type(wire_key_type)
        } else {
            String::new()
        };
    let mut decoder_init = String::new();
    if super::decoder_gate::needs_decoder_init(ty) {
        aliases::emit_decoder_init(
            ty,
            mapper,
            &visible_fields,
            zero_arg_constructible_names,
            &mut decoder_init,
            wire_key_type,
        )?;
    }

    let ffi_init_assignments = ffi_initializer::assignments(
        ffi_initializer::Initializer {
            ty,
            mapper,
            exclude_fields,
            known_dto_names,
            unit_enum_names,
            untagged_enum_names,
            serde_struct_names,
            error_type_name,
            text_variants,
        },
        &visible_fields,
    );

    // when the swift-bridge `#[swift_bridge(init)] fn new(...)` extern is emitted for
    let mut into_rust_body = String::new();
    let all_enum_names: HashSet<&str> = unit_enum_names
        .iter()
        .chain(untagged_enum_names.iter())
        .map(String::as_str)
        .collect();
    let unit_enum_names: HashSet<&str> = unit_enum_names.iter().map(String::as_str).collect();
    let direct_call = emit_into_rust_direct_call(
        ty,
        mapper,
        exclude_fields,
        type_name,
        configured_features,
        EnumKinds::new(&all_enum_names, &unit_enum_names),
    );
    match direct_call {
        Some(call) => into_rust_body.push_str(&call),
        None => {
            let from_json_fn = format!("{type_snake}_from_json").to_lower_camel_case();
            into_rust_body.push_str("        let data = try JSONEncoder().encode(self)\n");
            into_rust_body.push_str("        let json = String(data: data, encoding: .utf8) ?? \"{}\"\n");
            into_rust_body.push_str(&crate::backends::swift::template_env::render(
                "swift_into_rust_json_return.swift.jinja",
                crate::alef_context! {
                    from_json_fn => from_json_fn,
                },
            ));
        }
    }

    let property_names: std::collections::HashSet<String> = visible_fields
        .iter()
        .map(|field| swift_case_ident(&field.name.to_lower_camel_case()))
        .collect();

    let (instance_methods, _static_methods) = crate::codegen::shared::partition_methods(&ty.methods);
    let mut methods_source = String::new();
    for method in instance_methods {
        if method.sanitized || method.is_static {
            continue;
        }
        // A stored property and a nullary method with the same name land in the same struct
        // body, and Swift rejects that with `invalid redeclaration of 'name()'`. The property
        // is emitted first and wins. A method taking at least one argument has a distinct
        // selector (`name(arg:)`) and compiles fine, so only nullary methods are dropped. ~keep
        if method.params.is_empty() && property_names.contains(&swift_case_ident(&method.name.to_lower_camel_case())) {
            continue;
        }
        emit_instance_method_for_first_class_struct(method, type_name, mapper, &mut methods_source);
    }

    out.push_str(&crate::backends::swift::template_env::render(
        "first_class_struct.swift.jinja",
        crate::alef_context! {
            type_name => type_name,
            properties => properties,
            init_params => init_params,
            init_assignments => init_assignments,
            legacy_init => legacy_init,
            coding_keys => coding_keys,
            decoder_helper => decoder_helper,
            decoder_init => decoder_init,
            ffi_init_assignments => ffi_init_assignments,
            into_rust_body => into_rust_body,
            methods => methods_source,
        },
    ));
    Ok(())
}

/// Renders a typed `DefaultValue` into a Swift literal expression suitable for use as
/// a `??` fallback. Returns `None` for variants that have no direct Swift literal
/// (`Empty`, `None`, `EnumVariant`, `FunctionCall`, `PublicFunctionCall`).
///
/// A `None` is *not* an invitation to substitute a type-based zero: only `Empty`/`None` mean
/// "the type's own default". The other three mean "there is a default whose value is not in the
/// IR", and the callers in this module keep the field required rather than answering them with a
/// zero — see [`emit_decoder_init`]. ~keep
///
/// `FloatLiteral` values that are NaN or infinite are also rejected so generated code
/// stays parseable — callers handle those by falling back to a type-based default.
///
/// `pub(crate)` rather than `pub(super)` so other backends' tests can use it as the reference
/// rendering of a `DefaultValue` in a cross-language agreement check: it is suffix-free and
/// covers bool, int, float, string and list, which makes it the cheapest oracle in the tree for
/// "did this backend keep the Rust default at all".
pub(crate) fn swift_typed_default_literal(dv: &DefaultValue) -> Option<String> {
    match dv {
        // Every element must render or the whole collection falls back to a type-based default,
        // the same all-or-nothing rule the extractor applies when lowering the literal. ~keep
        DefaultValue::ListLiteral(items) => items
            .iter()
            .map(swift_typed_default_literal)
            .collect::<Option<Vec<String>>>()
            .map(|values| format!("[{}]", values.join(", "))),
        DefaultValue::BoolLiteral(true) => Some("true".to_string()),
        DefaultValue::BoolLiteral(false) => Some("false".to_string()),
        DefaultValue::IntLiteral(n) => Some(n.to_string()),
        // `{f}` on a whole-valued f64 prints `1`, which is an *integer* literal in Swift, and the
        // non-finite values print as `NaN`/`inf`, which name nothing. Both rules live in
        // `float_literal_digits` so the oracle and the Java/Kotlin/C# emitters cannot drift. ~keep
        DefaultValue::FloatLiteral(f) => crate::codegen::shared::float_literal_digits(*f),
        DefaultValue::StringLiteral(s) => {
            let mut escaped = String::with_capacity(s.len() + 2);
            escaped.push('"');
            for ch in s.chars() {
                match ch {
                    '\\' => escaped.push_str("\\\\"),
                    '"' => escaped.push_str("\\\""),
                    '\n' => escaped.push_str("\\n"),
                    '\r' => escaped.push_str("\\r"),
                    '\t' => escaped.push_str("\\t"),
                    c => escaped.push(c),
                }
            }
            escaped.push('"');
            Some(escaped)
        }
        DefaultValue::EnumVariant(_) => None,
        DefaultValue::Empty
        | DefaultValue::Unresolved(_)
        | DefaultValue::TupleVariant(..)
        | DefaultValue::StructVariant(..)
        | DefaultValue::None
        | DefaultValue::FunctionCall(_)
        | DefaultValue::PublicFunctionCall(_) => None,
    }
}

/// Returns a Swift literal expression for the "natural" default of a `TypeRef`, used
/// as a fallback when the field has `typed_default = Empty/None` or no typed default
/// at all.
///
/// Returns `None` for `Named(_)`, `Bytes`, `Path`, `Duration`, `Json`, `Char`, `Unit` —
/// the caller then emits a plain `decode(T.self, ...)` which relies on the nested
/// type's own decoder.
pub(crate) fn swift_type_based_default(ty: &TypeRef) -> Option<String> {
    match ty {
        TypeRef::Primitive(prim) => match prim {
            PrimitiveType::Bool => Some("false".to_string()),
            PrimitiveType::U8
            | PrimitiveType::I8
            | PrimitiveType::U16
            | PrimitiveType::I16
            | PrimitiveType::U32
            | PrimitiveType::I32
            | PrimitiveType::U64
            | PrimitiveType::I64
            | PrimitiveType::Usize
            | PrimitiveType::Isize => Some("0".to_string()),
            PrimitiveType::F32 | PrimitiveType::F64 => Some("0".to_string()),
        },
        TypeRef::String => Some("\"\"".to_string()),
        TypeRef::Vec(_) => Some("[]".to_string()),
        TypeRef::Map(_, _) => Some("[:]".to_string()),
        TypeRef::Optional(_) => Some("nil".to_string()),
        _ => None,
    }
}

/// Returns the Swift body of `intoRust()` as a direct `RustBridge.{Type}(...)` call when
/// every constructor field can be converted without JSON, or `None` when at least one
/// field requires the JSON fallback (e.g. JSON-bridged Map/Json fields, types without a
/// Default impl that prevent the bulk constructor extern from being emitted).
///
/// Conversions supported in this PoC:
/// - Primitive (Int/UInt/Bool/Float/Double): pass `self.{camel}` directly.
/// - String: pass `self.{camel}` (Swift `String` conforms to swift-bridge's `IntoRustString`).
/// - Named(struct): recurse via `try self.{camel}.intoRust()`.
/// - Vec<Primitive | String | Named>: build a `RustVec<T>` and push each converted element.
/// - Optional<Primitive | String>: pass `self.{camel}` (swift-bridge handles native nullable).
///
/// Returns `None` for anything else (Map, Json, Path, Bytes, Duration, Char, Optional<Vec>,
/// Optional<Named>, Vec<Vec<...>>) so the caller can use the JSON fallback.
pub(super) fn emit_into_rust_direct_call(
    ty: &TypeDef,
    _mapper: &SwiftMapper,
    exclude_fields: &HashSet<String>,
    type_name: &str,
    configured_features: &std::collections::HashSet<&str>,
    enum_kinds: EnumKinds<'_, '_>,
) -> Option<String> {
    use crate::backends::swift::gen_rust_crate::extern_block::{constructor_fields, has_lossless_constructor_extern};

    if !has_lossless_constructor_extern(ty, exclude_fields, configured_features, enum_kinds) {
        return None;
    }

    let ctor_fields = constructor_fields(ty, exclude_fields, configured_features);
    let visible_count = ty.fields.iter().filter(|f| !f.binding_excluded).count();
    if ctor_fields.len() != visible_count {
        return None;
    }

    let mut prelude = String::new();
    let mut args: Vec<String> = Vec::with_capacity(ctor_fields.len());
    for field in &ctor_fields {
        let camel = swift_case_ident(&field.name.to_lower_camel_case());
        let local = format!("__{}", field.name.to_lower_camel_case());
        match field_intorust_arg(&field.ty, field.optional, &camel, &local) {
            Some(FieldArg::Direct(expr)) => args.push(expr),
            Some(FieldArg::WithPrelude { prelude: p, arg }) => {
                prelude.push_str(&p);
                args.push(arg);
            }
            None => return None,
        }
    }

    let mut body = String::new();
    body.push_str(&prelude);
    body.push_str(&crate::backends::swift::template_env::render(
        "swift_bridge_constructor_return.swift.jinja",
        crate::alef_context! {
            type_name => type_name,
            constructor_suffix => if ty.legacy_constructor_fields().is_empty() { "" } else { ".new_with_fields" },
            args => args.join(", "),
        },
    ));
    Some(body)
}

/// One field's contribution to the `RustBridge.{Type}(...)` argument list.
pub(super) enum FieldArg {
    /// Inline expression — no temporaries needed (`self.foo`, etc.).
    Direct(String),
    /// Multi-statement prelude that materialises a temporary, plus the argument
    /// referencing that temporary (`__foo`).
    WithPrelude { prelude: String, arg: String },
}

/// Translate a single field into a `RustBridge.{Type}(...)` argument.
///
/// Returns `None` when the field's Swift type cannot yet be passed directly to the
/// swift-bridge convenience init (Map, Json, Path, Bytes, Duration, Char, etc.) — the
/// caller falls back to the JSON roundtrip.
pub(super) fn field_intorust_arg(
    ty: &TypeRef,
    field_optional: bool,
    self_property: &str,
    local: &str,
) -> Option<FieldArg> {
    let (inner_ty, is_optional) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        _ => (ty, field_optional),
    };

    match inner_ty {
        TypeRef::Primitive(_) => Some(FieldArg::Direct(format!("self.{self_property}"))),

        TypeRef::String if !is_optional => Some(FieldArg::Direct(format!("RustString(self.{self_property})"))),
        TypeRef::String => Some(FieldArg::Direct(format!("self.{self_property}.map(RustString.init)"))),

        TypeRef::Named(_) if !is_optional => Some(FieldArg::Direct(format!("try self.{self_property}.intoRust()"))),

        TypeRef::Vec(elem) if !is_optional => emit_vec_arg(elem, self_property, local),

        _ => None,
    }
}

/// Emit a `RustVec<U>` materialisation prelude and the argument referencing it.
///
/// Supports inner types: Primitive (`RustVec<Int>` etc.), String (`RustVec<RustString>`,
/// because swift-bridge's `Vectorizable` is implemented for `RustString` not `String`),
/// and Named (`RustVec<RustBridge.Foo>` via per-element `intoRust()`).
pub(super) fn emit_vec_arg(elem: &TypeRef, self_property: &str, local: &str) -> Option<FieldArg> {
    let (rust_vec_param, elem_expr): (String, String) = match elem {
        TypeRef::Primitive(prim) => {
            let swift_prim = SwiftMapper.primitive(prim).into_owned();
            (swift_prim, "__elem".to_string())
        }
        TypeRef::String => ("RustString".to_string(), "RustString(__elem)".to_string()),
        TypeRef::Named(name) => (format!("RustBridge.{name}"), "try __elem.intoRust()".to_string()),
        _ => return None,
    };

    let prelude = format!(
        "        let {local} = RustVec<{rust_vec_param}>()\n        \
         for __elem in self.{self_property} {{ {local}.push(value: {elem_expr}) }}\n",
    );
    Some(FieldArg::WithPrelude {
        prelude,
        arg: local.to_string(),
    })
}

/// Returns the Swift expression to read a field value from a `RustBridge` accessor call.
///
/// swift-bridge exposes Rust struct fields as method calls: `.field_name()`.
///
/// Type-specific conversions:
/// - `String` → `.toString()` (RustString → Swift String)
/// - `Named(S)` → `try S(rb.field())` (RustBridge.S → first-class Swift struct via init)
/// - `Vec<String>` → `rb.field().map { $0.toString() }` (RustVec<RustString> → [String])
/// - `Vec<Primitive>` → `Array(rb.field())` (RustVec<T> → [T], RustVec is a Collection)
/// - `Vec<Named(S)>` → `try rb.field().map { try S($0) }` (RustVec<RustBridge.S> → [S])
/// - Optional variants use `?` chains accordingly.
///
/// `field_optional` is true when `field.optional == true` (extractor-unwrapped IR form).
/// `TypeRef::Optional(inner)` is the TypeRef-wrapped form — both are handled.
pub(super) fn swift_ffi_read_expr(
    ty: &TypeRef,
    field_optional: bool,
    accessor: &str,
    known_dto_names: &HashSet<String>,
    unit_enum_names: &HashSet<String>,
    untagged_enum_names: &HashSet<String>,
    error_type_name: &str,
) -> String {
    let opt = field_optional && !matches!(ty, TypeRef::Optional(_));

    match ty {
        TypeRef::String if opt => format!("rb.{accessor}()?.toString()"),
        TypeRef::String => format!("rb.{accessor}().toString()"),

        TypeRef::Named(name) if unit_enum_names.contains(name) && opt => {
            format!("rb.{accessor}().flatMap {{ {name}(rawValue: $0.toString()) }}")
        }
        TypeRef::Named(name) if unit_enum_names.contains(name) => {
            format!(
                "try {{ let rawValue = rb.{accessor}().toString(); \
                 guard let value = {name}(rawValue: rawValue) else {{ \
                 throw {error_type_name}.validation(message: \"Unknown {name} variant\", source: rawValue) \
                 }}; return value }}()"
            )
        }

        TypeRef::Named(name) if known_dto_names.contains(name) && !untagged_enum_names.contains(name) && opt => {
            format!("try rb.{accessor}().map {{ try {name}($0) }}")
        }
        TypeRef::Named(name) if known_dto_names.contains(name) && !untagged_enum_names.contains(name) => {
            format!("try {name}(rb.{accessor}())")
        }

        TypeRef::Vec(inner) if opt => match inner.as_ref() {
            TypeRef::Primitive(_) => format!("rb.{accessor}().map {{ Array($0) }}"),
            TypeRef::String => format!("rb.{accessor}()?.map {{ $0.as_str().toString() }}"),
            TypeRef::Named(name) if untagged_enum_names.contains(name) => {
                format!(
                    "try rb.{accessor}()?.map {{ (s: RustStringRef) -> {name} in \
                         let d = s.as_str().toString().data(using: .utf8) ?? Data(); \
                         return try JSONDecoder().decode({name}.self, from: d) }}"
                )
            }
            TypeRef::Named(name) if known_dto_names.contains(name) => {
                format!("try rb.{accessor}()?.map {{ try {name}($0) }}")
            }
            _ => {
                let map_expr = vec_elem_convert_expr(inner, known_dto_names);
                format!("rb.{accessor}()?.map {{ {map_expr} }}")
            }
        },
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Primitive(_) => format!("Array(rb.{accessor}())"),
            TypeRef::String => format!("rb.{accessor}().map {{ $0.as_str().toString() }}"),
            TypeRef::Named(name) if untagged_enum_names.contains(name) => {
                format!(
                    "try rb.{accessor}().map {{ (s: RustStringRef) -> {name} in \
                     let d = s.as_str().toString().data(using: .utf8) ?? Data(); \
                     return try JSONDecoder().decode({name}.self, from: d) }}"
                )
            }
            TypeRef::Named(name) if known_dto_names.contains(name) => {
                format!("try rb.{accessor}().map {{ try {name}($0) }}")
            }
            _ => format!("rb.{accessor}()"),
        },

        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::String => format!("rb.{accessor}()?.toString()"),
            TypeRef::Named(name) if unit_enum_names.contains(name) => {
                format!("rb.{accessor}().flatMap {{ {name}(rawValue: $0.toString()) }}")
            }
            TypeRef::Named(name) if known_dto_names.contains(name) && !untagged_enum_names.contains(name) => {
                format!("try rb.{accessor}().map {{ try {name}($0) }}")
            }
            TypeRef::Vec(elem) => match elem.as_ref() {
                TypeRef::String => format!("rb.{accessor}()?.map {{ $0.as_str().toString() }}"),
                TypeRef::Named(name) if known_dto_names.contains(name) && !untagged_enum_names.contains(name) => {
                    format!("try rb.{accessor}()?.map {{ try {name}($0) }}")
                }
                TypeRef::Primitive(_) => format!("rb.{accessor}().map {{ Array($0) }}"),
                _ => format!("rb.{accessor}()"),
            },
            _ => format!("rb.{accessor}()"),
        },

        _ => format!("rb.{accessor}()"),
    }
}

/// Returns the element-level Swift expression used in a `.map { ... }` closure when
/// converting a `RustVec<T>` element to its first-class Swift equivalent.
pub(super) fn vec_elem_convert_expr(inner: &TypeRef, known_dto_names: &HashSet<String>) -> String {
    match inner {
        TypeRef::String => "$0.as_str().toString()".to_string(),
        TypeRef::Named(name) if known_dto_names.contains(name) => format!("try {name}($0)"),
        TypeRef::Primitive(_) => "$0".to_string(),
        _ => "$0".to_string(),
    }
}

fn is_untagged_enum_type(ty: &TypeRef, untagged_enum_names: &HashSet<String>) -> bool {
    match ty {
        TypeRef::Named(n) => untagged_enum_names.contains(n),
        TypeRef::Optional(inner) => is_untagged_enum_type(inner, untagged_enum_names),
        _ => false,
    }
}

/// Returns true when `ty` is a `Vec<Named(struct)>` or `Option<Vec<Named(struct)>>` where
/// the struct has serde derives. These are JSON-bridged at the Rust boundary and need
/// JSON decoding on the Swift side instead of the `.map { try Struct($0) }` pattern.
fn is_vec_of_serde_struct(ty: &TypeRef, serde_struct_names: &HashSet<String>) -> bool {
    match ty {
        TypeRef::Vec(inner) => {
            if let TypeRef::Named(name) = inner.as_ref() {
                serde_struct_names.contains(name)
            } else {
                false
            }
        }
        TypeRef::Optional(inner) => is_vec_of_serde_struct(inner, serde_struct_names),
        _ => false,
    }
}

pub(crate) fn needs_json_bridge_for_swift(ty: &TypeRef) -> bool {
    fn is_leaf(ty: &TypeRef) -> bool {
        matches!(
            ty,
            TypeRef::Primitive(_)
                | TypeRef::String
                | TypeRef::Char
                | TypeRef::Path
                | TypeRef::Json
                | TypeRef::Unit
                | TypeRef::Duration
                | TypeRef::Bytes
                | TypeRef::Named(_),
        )
    }
    match ty {
        TypeRef::Map(_, _) => true,
        TypeRef::Vec(inner) => !is_leaf(inner),
        TypeRef::Optional(inner) => needs_json_bridge_for_swift(inner),
        _ => false,
    }
}

fn is_field_unbridgeable_for_init(
    ty: &TypeDef,
    field: &FieldDef,
    exclude_fields: &HashSet<String>,
    known_dto_names: &HashSet<String>,
) -> bool {
    let name = field.name.to_snake_case();
    let field_key = format!("{}.{}", ty.name, name);
    if field.binding_excluded || exclude_fields.contains(&field_key) {
        return true;
    }
    if let TypeRef::Vec(inner) = &field.ty
        && field.sanitized
        && !matches!(inner.as_ref(), TypeRef::Primitive(_) | TypeRef::Bytes)
    {
        return true;
    }
    if !ty.has_serde
        && let TypeRef::Vec(inner) = &field.ty
        && !matches!(inner.as_ref(), TypeRef::Primitive(_) | TypeRef::Bytes)
    {
        return true;
    }
    if needs_json_bridge_for_swift(&field.ty) {
        let inner_named = match &field.ty {
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => match inner.as_ref() {
                TypeRef::Named(n) => Some(n.as_str()),
                _ => None,
            },
            TypeRef::Named(n) => Some(n.as_str()),
            _ => None,
        };
        if let Some(n) = inner_named
            && !known_dto_names.contains(n)
        {
            return true;
        }
    }
    false
}

/// Emit a public instance method for a non-opaque first-class struct.
///
/// Calls the Rust bridge extern to invoke the method, converting parameters and return values.
/// The method serializes self to JSON, calls a Rust wrapper extern, and deserializes the result.
fn emit_instance_method_for_first_class_struct(
    method: &MethodDef,
    type_name: &str,
    mapper: &SwiftMapper,
    out: &mut String,
) {
    if method.is_static {
        return;
    }

    let method_swift_name = swift_case_ident(&method.name.to_lower_camel_case());
    let method_snake = method.name.to_snake_case();
    let type_snake = type_name.to_snake_case();
    let extern_fn_name = format!("{type_snake}_{method_snake}_from_json");
    let extern_swift_name = swift_ident(&extern_fn_name.to_lower_camel_case());

    let mut param_decls = Vec::new();
    let mut param_names = Vec::new();
    for param in &method.params {
        let param_swift_type = mapper.map_type(&param.ty);
        let param_swift_name = swift_case_ident(&param.name.to_lower_camel_case());

        let param_type = if param.optional && !matches!(&param.ty, TypeRef::Optional(_)) {
            format!("{param_swift_type}?")
        } else {
            param_swift_type
        };

        param_decls.push(format!("{param_swift_name}: {param_type}"));
        param_names.push(param_swift_name);
    }
    let params_signature = param_decls.join(", ");

    let return_swift_type = if matches!(method.return_type, TypeRef::Unit) {
        "Void".to_string()
    } else {
        mapper.map_type(&method.return_type)
    };

    let return_clause = if return_swift_type == "Void" {
        String::new()
    } else {
        format!(" -> {return_swift_type}")
    };

    let throws_clause = "throws ";

    out.push_str(&format!(
        "    public func {method_swift_name}({params_signature}) {throws_clause}{return_clause} {{\n",
    ));

    out.push_str("        let jsonSelf = try JSONEncoder().encode(self)\n");
    out.push_str("        let selfString = String(data: jsonSelf, encoding: .utf8) ?? \"{}\"\n");

    let call_args = if param_names.is_empty() {
        "selfString".to_string()
    } else {
        format!("selfString, {}", param_names.join(", "))
    };

    if matches!(method.return_type, TypeRef::Unit) {
        out.push_str(&format!(
            "        _ = try alefBridgedCall {{ try RustBridge.{extern_swift_name}({call_args}) }}\n"
        ));
    } else {
        out.push_str(&format!(
            "        let resultJson = try alefBridgedCall {{ try RustBridge.{extern_swift_name}({call_args}) }}.toString()\n"
        ));
        out.push_str("        let data = resultJson.data(using: .utf8) ?? Data()\n");
        out.push_str(&format!(
            "        return try JSONDecoder().decode({}.self, from: data)\n",
            return_swift_type
        ));
    }

    out.push_str("    }\n\n");
}

#[cfg(test)]
#[path = "dto_tests.rs"]
mod tests;
