//! Shared first-class/opaque classifier for generated Swift values.
//!
//! The binding emitter and the e2e generator both call [`FirstClassClassifier`], so they cannot
//! disagree about which serde types become Codable structs and which stay `RustBridge` aliases.

use super::{InlineRecursion, is_self_reference_through_indirection};
use crate::codegen::shared::binding_fields;
use crate::core::ir::{EnumDef, FieldDef, TypeDef, TypeRef};
use std::collections::HashSet;

/// The first-class/opaque classification of a serde type surface, shared by the Swift binding
/// emitter (`gen_bindings`) and the Swift e2e generator (`e2e::codegen::swift::values`).
///
/// A type is a *candidate* when it is a non-trait, non-opaque serde type with visible fields and
/// is not excluded. Candidates fall into three sets:
/// - **value** (first-class): admitted into `known`, emitted as a Codable struct;
/// - **alias**: forced onto `public typealias X = RustBridge.X` because a field reaches a name
///   that is not a value type (a trait, an opaque handle, an excluded or non-serde type, or
///   another alias). Alias resolution is a fixed point and runs before any recursion or emission
///   decision, so an opaque reference reached through `Optional`, `Vec` or `Map` — including one
///   whose element is a non-`String`-keyed map value — never disappears behind a skipped field;
/// - **leaf-only**: neither value nor alias, because every visible field is a skippable leaf
///   (`Json`, `Bytes`, `Path`, `Duration`, `Char`, a non-`String`-keyed `Map`, inline recursion).
///   Such a type fails generation rather than aliasing (see `has_no_representable_fields`), and a
///   field of this type is skipped rather than treated as an opaque reference.
#[derive(Debug, Clone, Default)]
pub(crate) struct FirstClassClassifier {
    known: HashSet<String>,
    enum_names: HashSet<String>,
    candidate_names: HashSet<String>,
    alias_names: HashSet<String>,
}

impl FirstClassClassifier {
    /// Classify `types`/`enums`, applying the backend's exclusion set (an excluded name is opaque
    /// to every type that references it, exactly as in the binding).
    pub(crate) fn classify(types: &[TypeDef], enums: &[EnumDef], exclude_types: &HashSet<String>) -> Self {
        let enum_names: HashSet<String> = enums
            .iter()
            .filter(|e| !exclude_types.contains(&e.name))
            .filter(|e| e.has_serde)
            .map(|e| e.name.clone())
            .collect();
        let candidate_names: HashSet<String> = types
            .iter()
            .filter(|t| !t.is_trait && !t.is_opaque && t.has_serde && !exclude_types.contains(&t.name))
            .filter(|t| !t.fields.is_empty())
            .map(|t| t.name.clone())
            .collect();

        let mut classifier = Self {
            known: HashSet::new(),
            enum_names,
            candidate_names,
            alias_names: HashSet::new(),
        };
        classifier.alias_names = classifier.compute_alias_names(types);
        let recursion = InlineRecursion::new(types.iter().filter(|t| !exclude_types.contains(&t.name)));
        classifier.known = classifier.compute_known(types, &recursion);
        classifier
    }

    /// The types emitted as first-class Codable values: serde enums and admitted structs.
    pub(crate) fn known(&self) -> &HashSet<String> {
        &self.known
    }

    /// Whether `ty` is emitted as a first-class Codable struct.
    pub(crate) fn is_first_class_struct(&self, ty: &TypeDef) -> bool {
        self.candidate_names.contains(&ty.name) && self.known.contains(&ty.name)
    }

    /// Whether `name` may appear as a Codable value type in a first-class struct: a serde enum,
    /// or a candidate that is not forced onto the opaque alias path.
    fn is_value_type_name(&self, name: &str) -> bool {
        self.enum_names.contains(name) || (self.candidate_names.contains(name) && !self.alias_names.contains(name))
    }

    /// Fixed point for the opaque alias path. A candidate aliases when any visible field references
    /// a name that is not a value type, or a candidate that is already an alias. This runs before
    /// recursion is considered: a recursion edge into an alias is an opaque reference, not a
    /// recursive Swift value-storage edge, so it must not be skipped.
    fn compute_alias_names(&self, types: &[TypeDef]) -> HashSet<String> {
        let mut alias = HashSet::new();
        loop {
            let prev = alias.len();
            for ty in types.iter().filter(|ty| self.candidate_names.contains(&ty.name)) {
                if alias.contains(&ty.name) {
                    continue;
                }
                let references_alias = binding_fields(&ty.fields).any(|field| {
                    names_or_alias_reference(&field.ty, &ty.name, &self.enum_names, &self.candidate_names, &alias)
                });
                if references_alias {
                    alias.insert(ty.name.clone());
                }
            }
            if alias.len() == prev {
                break;
            }
        }
        alias
    }

    /// Fixed point for `known`. A candidate enters when it can store at least one visible field and
    /// none of its fields requires the opaque alias path. The field test also admits a collection
    /// element that is a not-yet-known value candidate, so mutually recursive `Vec`/`Map` DTOs
    /// bootstrap each other exactly as `Vec<Self>` bootstraps a direct self-reference.
    fn compute_known(&self, types: &[TypeDef], recursion: &InlineRecursion) -> HashSet<String> {
        let mut known = self.enum_names.clone();
        loop {
            let prev = known.len();
            for ty in types.iter().filter(|ty| self.candidate_names.contains(&ty.name)) {
                if known.contains(&ty.name) || self.alias_names.contains(&ty.name) {
                    continue;
                }
                if self.type_requires_opaque_bridge(ty) {
                    continue;
                }
                let admits_field =
                    binding_fields(&ty.fields).any(|field| self.field_admits(field, &ty.name, &known, recursion));
                if admits_field {
                    known.insert(ty.name.clone());
                }
            }
            if known.len() == prev {
                break;
            }
        }
        known
    }

    /// Whether any binding-visible field references an opaque handle that forces the whole type to
    /// stay a `RustBridge.X` typealias.
    ///
    /// Recursion is deliberately not excluded here: an inline cycle whose participants remain value
    /// types has no opaque reference at all, while a cycle that reaches an alias has already put
    /// the cycle's other participants on the alias path (see `compute_alias_names`).
    pub(crate) fn type_requires_opaque_bridge(&self, ty: &TypeDef) -> bool {
        binding_fields(&ty.fields).any(|field| self.field_requires_opaque_bridge(&field.ty, &ty.name))
    }

    /// Whether a field type references an opaque handle (a `Named` outside the value-type set),
    /// recursively through `Optional`/`Vec`/`Map`.
    pub(crate) fn field_requires_opaque_bridge(&self, ty: &TypeRef, owner_name: &str) -> bool {
        match ty {
            TypeRef::Named(name) => name != owner_name && !self.is_value_type_name(name),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => self.field_requires_opaque_bridge(inner, owner_name),
            TypeRef::Map(key, value) => {
                self.field_requires_opaque_bridge(key, owner_name)
                    || self.field_requires_opaque_bridge(value, owner_name)
            }
            _ => false,
        }
    }

    /// Whether `field` is stored in the emitted first-class struct: not inline-recursive and
    /// supported by the settled `known` set (or a bootstrap self-reference).
    pub(crate) fn field_emitted(&self, field: &FieldDef, owner_name: &str, recursion: &InlineRecursion) -> bool {
        self.field_emitted_given(field, owner_name, &self.known, recursion)
    }

    fn field_emitted_given(
        &self,
        field: &FieldDef,
        owner_name: &str,
        known: &HashSet<String>,
        recursion: &InlineRecursion,
    ) -> bool {
        !recursion.field_is_inline_recursive(&field.ty, owner_name)
            && (first_class_field_supported(&field.ty, known)
                || is_self_reference_through_indirection(&field.ty, owner_name))
    }

    /// [`Self::field_emitted`] against an externally reconstructed `known` set, for callers that
    /// only carry the first-class type names (the e2e omitted-field map).
    pub(crate) fn field_emitted_in(
        &self,
        field: &FieldDef,
        owner_name: &str,
        known: &HashSet<String>,
        recursion: &InlineRecursion,
    ) -> bool {
        self.field_emitted_given(field, owner_name, known, recursion)
    }

    /// The admission test used by the fixed point: an emitted field, or a `Vec`/`Map` element that
    /// is a value candidate not known yet (the collection-cycle bootstrap).
    fn field_admits(
        &self,
        field: &FieldDef,
        owner_name: &str,
        known: &HashSet<String>,
        recursion: &InlineRecursion,
    ) -> bool {
        if self.field_emitted_given(field, owner_name, known, recursion) {
            return true;
        }
        if recursion.field_is_inline_recursive(&field.ty, owner_name) {
            return false;
        }
        self.indirected_value_reference(&field.ty, owner_name)
    }

    /// Whether `ty` names a value candidate or enum through at least one `Vec`/`Map`, where the
    /// collection allocation makes the cycle a finite Swift value.
    fn indirected_value_reference(&self, ty: &TypeRef, owner_name: &str) -> bool {
        fn walk(classifier: &FirstClassClassifier, ty: &TypeRef, owner_name: &str, indirected: bool) -> bool {
            match ty {
                TypeRef::Named(name) => indirected && name != owner_name && classifier.is_value_type_name(name),
                TypeRef::Optional(inner) => walk(classifier, inner, owner_name, indirected),
                TypeRef::Vec(inner) => walk(classifier, inner, owner_name, true),
                TypeRef::Map(_, value) => walk(classifier, value, owner_name, true),
                _ => false,
            }
        }
        walk(self, ty, owner_name, false)
    }

    /// The binding-visible fields that become stored properties of the first-class Swift struct.
    pub(crate) fn visible_fields<'a>(&self, ty: &'a TypeDef, recursion: &InlineRecursion) -> Vec<&'a FieldDef> {
        binding_fields(&ty.fields)
            .filter(|field| self.field_emitted(field, &ty.name, recursion))
            .collect()
    }

    /// Whether `ty` is a serde struct whose visible fields are all unrepresentable as Swift stored
    /// properties *and* none of them is an opaque reference.
    ///
    /// Such a type can never become a first-class struct, but it must not fall through to
    /// `typealias` either: that silently replaces the whole type (and every type embedding it)
    /// with `RustBridge.X`, dropping its `Codable`/`Hashable`/`Sendable` conformances, stored
    /// properties and initializer signature. The emitter fails generation with a diagnostic
    /// instead. A type with an opaque reference is deliberately excluded here: its typealias is
    /// the reachability path, so it must keep falling through.
    pub(crate) fn has_no_representable_fields(&self, ty: &TypeDef, recursion: &InlineRecursion) -> bool {
        !ty.is_opaque
            && ty.has_serde
            && binding_fields(&ty.fields).next().is_some()
            && !self.type_requires_opaque_bridge(ty)
            && self.visible_fields(ty, recursion).is_empty()
    }
}

/// Whether `ty` contains a `Named` reference that is either outside the value-type names or an
/// already-computed alias. Unlike the emission predicates, this deliberately descends through
/// `Vec`/`Map` too: an opaque handle reached through a collection is still unreachable if the
/// collection is dropped.
fn names_or_alias_reference(
    ty: &TypeRef,
    owner_name: &str,
    enum_names: &HashSet<String>,
    candidate_names: &HashSet<String>,
    alias_names: &HashSet<String>,
) -> bool {
    match ty {
        TypeRef::Named(name) => {
            name != owner_name
                && !enum_names.contains(name)
                && (!candidate_names.contains(name) || alias_names.contains(name))
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => {
            names_or_alias_reference(inner, owner_name, enum_names, candidate_names, alias_names)
        }
        TypeRef::Map(key, value) => {
            names_or_alias_reference(key, owner_name, enum_names, candidate_names, alias_names)
                || names_or_alias_reference(value, owner_name, enum_names, candidate_names, alias_names)
        }
        _ => false,
    }
}

/// Whether `field` survives into the first-class Swift struct owned by `owner_name`.
///
/// This is the single skip predicate shared by the classifier and every emitter: a field this
/// rejects is omitted from the stored properties, `init`, `CodingKeys` and both FFI directions,
/// and the classifier therefore does not count it when deciding whether any representable field
/// remains.
pub(crate) fn first_class_field_emitted(
    field: &FieldDef,
    owner_name: &str,
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
) -> bool {
    classifier.field_emitted(field, owner_name, recursion)
}

/// The binding-visible fields that become stored properties of the first-class Swift struct.
pub(crate) fn first_class_visible_fields<'a>(
    ty: &'a TypeDef,
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
) -> Vec<&'a FieldDef> {
    classifier.visible_fields(ty, recursion)
}

/// Whether a field type references an opaque handle, recursively through `Optional`/`Vec`/`Map`.
#[cfg(test)]
pub(crate) fn field_requires_opaque_bridge(ty: &TypeRef, owner_name: &str, classifier: &FirstClassClassifier) -> bool {
    classifier.field_requires_opaque_bridge(ty, owner_name)
}

/// Whether `ty` has no representable field and no opaque reference, so generation must fail
/// instead of aliasing it.
pub(crate) fn has_no_representable_fields(
    ty: &TypeDef,
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
) -> bool {
    classifier.has_no_representable_fields(ty, recursion)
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
