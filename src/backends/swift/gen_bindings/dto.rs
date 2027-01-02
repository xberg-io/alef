mod aliases;
mod decoder;
mod default_documents;
pub(super) mod ffi_initializer;
mod field_defaults;
#[cfg(test)]
mod flatten_tests;
mod serde_policy;
mod skipped_fields;
#[cfg(test)]
mod strict_codec_tests;
mod untyped;
#[cfg(test)]
pub(crate) use decoder::emit_decoder_init;

use crate::backends::swift::gen_bindings::bytes_wire::{self, WireForm};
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
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
) -> bool {
    classifier.is_first_class_struct(ty)
        && !ty.is_opaque
        && ty.has_serde
        && !ty.fields.is_empty()
        && !classifier.type_requires_opaque_bridge(ty)
        && !first_class_visible_fields(ty, classifier, recursion).is_empty()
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
}

impl InlineRecursion {
    /// Build the inline-edge graph from every type that may be emitted as a Swift value type.
    pub(crate) fn new<'a>(types: impl IntoIterator<Item = &'a TypeDef>) -> Self {
        let mut edges = HashMap::new();
        for ty in types {
            if ty.is_trait || ty.is_opaque || !ty.has_serde {
                continue;
            }
            let mut targets = Vec::new();
            for field in binding_fields(&ty.fields) {
                inline_targets(&field.ty, &mut targets);
            }
            edges.insert(ty.name.clone(), targets);
        }
        Self { edges }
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

mod classifier;
pub(crate) use classifier::FirstClassClassifier;
pub(crate) use classifier::first_class_field_emitted;
#[cfg(test)]
pub(crate) use classifier::{field_requires_opaque_bridge, first_class_field_supported};
pub(super) use classifier::{first_class_visible_fields, has_no_representable_fields};
pub(crate) use untyped::untyped_fields;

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
        TypeRef::Json => "JSONValue".to_string(),
        TypeRef::Optional(inner) => format!("{}?", swift_field_type(mapper, inner)),
        TypeRef::Vec(inner) => format!("[{}]", swift_field_type(mapper, inner)),
        other => mapper.map_type(other),
    }
}

/// Whether any first-class-eligible DTO field needs the Codable `JSONValue` support type emitted
/// into the module (see `swift_field_type`). Gated on this rather than emitting `JSONValue`
/// unconditionally: a crate with no `Map<String, Json>` field must stay byte-identical to its
/// pre-existing output, or every crate's snapshot moves for support code nothing calls. ~keep
pub(crate) fn api_needs_json_value_type(
    api: &ApiSurface,
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
    exclude_fields: &HashSet<String>,
    configured_features: &HashSet<&str>,
) -> bool {
    let known_dto_names = classifier.known();
    fn contains_json_map_value(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Map(_, value) => matches!(value.as_ref(), TypeRef::Json) || contains_json_map_value(value),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => contains_json_map_value(inner),
            _ => false,
        }
    }
    let holds_untyped_field = api
        .types
        .iter()
        .any(|ty| !untyped_fields(ty, classifier, recursion, exclude_fields, configured_features).is_empty());
    holds_untyped_field
        || api
            .types
            .iter()
            .filter(|t| known_dto_names.contains(&t.name))
            .flat_map(|t| binding_fields(&t.fields))
            .any(|field| matches!(field.ty, TypeRef::Json) || contains_json_map_value(&field.ty))
}

/// The `#[serde(flatten)]` field of a struct, if it has one.
///
/// Rust represents the bag as every sibling key the named fields do not claim. Swift's `Codable`
/// has no flatten attribute, so the owning struct decodes the unknown keys into a `JSONValue`
/// dictionary and writes them back at the top level on encode; `known_keys` is what the decoder must
/// leave to the named fields. ~keep
fn flatten_spec(ty: &TypeDef, visible_fields: &[&FieldDef]) -> Option<decoder::FlattenSpec> {
    let field = visible_fields
        .iter()
        .copied()
        .find(|field| field.serde_flatten && !field.serde_skip)?;
    let known_keys = visible_fields
        .iter()
        .filter(|other| other.name != field.name && !other.serde_skip)
        .flat_map(|other| {
            let canonical = crate::codegen::naming::wire_field_name(
                &other.name,
                other.serde_rename.as_deref(),
                ty.serde_rename_all.as_deref(),
            );
            std::iter::once(canonical).chain(
                ty.serde_deserialization
                    .field_aliases
                    .get(&other.name)
                    .into_iter()
                    .flatten()
                    .cloned(),
            )
        })
        .collect();
    Some(decoder::FlattenSpec {
        shape: serde_policy::flatten_shape(field)?,
        field: swift_case_ident(&field.name.to_lower_camel_case()),
        known_keys,
        key_type: "AlefFlattenKey".to_string(),
    })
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
/// values (structs or serde enums).
///
/// This is the same fixed point as [`FirstClassClassifier::classify`]: a candidate is admitted
/// when it has at least one storable visible field and no field references the opaque alias path
/// (see [`FirstClassClassifier`]). An optional or defaulted unrepresentable *leaf* field does not
/// disqualify the type: it is omitted by the classifier's field predicate. A *required*
/// unrepresentable field does: omitting it would leave `intoRust()` encoding without a key the
/// core requires, so the type is pruned back to the `RustBridge.X` typealias. A type left with no
/// representable field keeps that alias too, so it stays reachable. An opaque reference, by
/// contrast, is never skipped: it puts the whole type on the typealias path that keeps the handle
/// reachable.
///
/// This is the authoritative classifier shared by the Swift binding emitter (`gen_bindings`) and
/// the swift-bridge Rust-crate getter emitter (`gen_rust_crate`): a `Vec<Named>` getter is
/// JSON-degraded to `Vec<String>` only when the *containing* type is first-class (its Codable
/// wrapper decodes the JSON); an opaque-rendered parent must return a real `Vec<Opaque>` so the
/// opaque element accessors resolve.
pub(crate) fn compute_first_class_dto_names(api: &ApiSurface, exclude_types: &HashSet<String>) -> HashSet<String> {
    FirstClassClassifier::classify(&api.types, &api.enums, exclude_types)
        .known()
        .clone()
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
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
    zero_arg_constructible_names: &HashSet<String>,
    unit_enum_names: &HashSet<String>,
    untagged_enum_names: &HashSet<String>,
    serde_struct_names: &HashSet<String>,
    error_type_name: &str,
    configured_features: &std::collections::HashSet<&str>,
    text_variants: &ffi_initializer::TextVariants,
    wire_key_type: &str,
    initializer_defaults: bool,
    out: &mut String,
) -> anyhow::Result<()> {
    serde_policy::validate(ty, exclude_fields)?;
    let type_name = &ty.name;
    let type_snake = AsSnakeCase(type_name.as_str()).to_string();
    let known_dto_names = classifier.known();

    let untyped = untyped_fields(ty, classifier, recursion, exclude_fields, configured_features);
    let stand_ins: Vec<FieldDef> = untyped.iter().map(|field| untyped::stand_in(field)).collect();
    let untyped_names: HashSet<&str> = stand_ins.iter().map(|field| field.name.as_str()).collect();
    let typed_fields = first_class_visible_fields(ty, classifier, recursion);
    let visible_fields: Vec<&FieldDef> = binding_fields(&ty.fields)
        .filter_map(|field| {
            stand_ins
                .iter()
                .find(|stand_in| stand_in.name == field.name)
                .or_else(|| typed_fields.iter().copied().find(|typed| typed.name == field.name))
        })
        .collect();
    let has_bytes = visible_fields.iter().any(|field| bytes_wire::contains_bytes(&field.ty));
    let explicit_nulls = serde_policy::explicit_null_fields(ty);
    let flatten = flatten_spec(ty, &visible_fields);
    let skipped_fields: Vec<&FieldDef> = binding_fields(&ty.fields)
        .filter(|field| !first_class_field_emitted(field, &ty.name, classifier, recursion))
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
        let outcome = if untyped_names.contains(field.name.as_str()) {
            "holding it as an untyped JSONValue"
        } else {
            "omitting it from the generated struct"
        };
        tracing::warn!(
            owner = %ty.name,
            field = %field.name,
            field_type = ?field.ty,
            "Swift DTO '{}' field '{}' has no typed Swift stored-property form; {}",
            ty.name,
            field.name,
            outcome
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
    let default_names = initializer_defaults.then_some(super::initializer_defaults::DefaultNames {
        unit_enum_names,
        zero_arg_constructible_names,
    });
    let params = super::constructors::parameters(ty, mapper, &visible_fields, default_names);
    let init_params = params.join(", ");
    // Once every argument can be omitted, the labelled initializer already accepts each recorded
    // signature, and a second all-defaulted overload would make `Type()` ambiguous. ~keep
    let legacy_init = if initializer_defaults && params.iter().all(|param| param.contains(" = ")) {
        Vec::new()
    } else {
        super::constructors::recorded_initializers(ty, &visible_fields, &params, &untyped_names)?
    };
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
        || flatten.is_some()
        || visible_fields.iter().any(|field| {
            let camel = field.name.to_lower_camel_case();
            // `#[serde(rename)]` / `#[serde(rename_all)]`, even if the camelCased identifier matches.
            camel != field.name || field.serde_rename.is_some() || ty.serde_rename_all.is_some()
        });
    let mut coding_keys = String::new();
    if needs_coding_keys {
        for field in visible_fields
            .iter()
            .filter(|field| !field.serde_skip && !field.serde_flatten)
        {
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
            decoder::DecoderSetup {
                wire_key_type,
                flatten: flatten.as_ref(),
                enum_default_cases: classifier.enum_default_cases(),
                default_documents: classifier.default_documents(),
            },
            &mut decoder_init,
        )?;
    }
    let flatten_key = flatten
        .as_ref()
        .map(|spec| {
            crate::backends::swift::template_env::render(
                "swift_strict_wire_key.swift.jinja",
                crate::alef_context! { wire_key_type => &spec.key_type },
            )
        })
        .unwrap_or_default();
    let flatten_encode = flatten
        .as_ref()
        .map(|spec| {
            let mut encoded = String::new();
            for field in visible_fields
                .iter()
                .filter(|field| !field.serde_skip && !field.serde_flatten)
            {
                let camel = swift_case_ident(&field.name.to_lower_camel_case());
                let value = WireForm::new(mapper, &field.ty, field.optional).write(&camel);
                let omits_nil = !explicit_nulls.contains(field.name.as_str())
                    && (untyped_names.contains(field.name.as_str())
                        || (bytes_wire::contains_bytes(&field.ty)
                            && (field.optional || matches!(field.ty, TypeRef::Optional(_)))));
                let method = if omits_nil { "encodeIfPresent" } else { "encode" };
                encoded.push_str(&format!(
                    "        try __alef_named.{method}({value}, forKey: .{camel})\n"
                ));
            }
            crate::backends::swift::template_env::render(
                "swift_structural_flatten_encode.swift.jinja",
                crate::alef_context! {
                    field => &spec.field,
                    key_type => &spec.key_type,
                    shape => spec.shape.template_name(),
                    encoded_fields => encoded,
                },
            )
        })
        .unwrap_or_else(|| {
            if has_bytes
                || visible_fields
                    .iter()
                    .any(|field| explicit_nulls.contains(field.name.as_str()))
            {
                wire_encoder(mapper, &visible_fields, &explicit_nulls)
            } else {
                String::new()
            }
        });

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
            untyped: &untyped_names,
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
    // The constructor extern takes the Rust field types, which an untyped value is not. ~keep
    let direct_call = untyped_names.is_empty().then(|| {
        emit_into_rust_direct_call(
            ty,
            mapper,
            exclude_fields,
            type_name,
            configured_features,
            EnumKinds::new(&all_enum_names, &unit_enum_names),
        )
    });
    match direct_call.flatten() {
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
            flatten_key => flatten_key,
            flatten_encode => flatten_encode,
            ffi_init_assignments => ffi_init_assignments,
            into_rust_body => into_rust_body,
            methods => methods_source,
        },
    ));
    Ok(())
}

/// `encode(to:)` for a struct holding `Data`, which the synthesized conformance would write as
/// base64. Optional values use `encodeIfPresent`, as the synthesized conformance does, except the
/// `explicit_nulls` Rust requires a key for.
fn wire_encoder(mapper: &SwiftMapper, visible_fields: &[&FieldDef], explicit_nulls: &HashSet<&str>) -> String {
    let encoded_fields: String = visible_fields
        .iter()
        .filter(|field| !field.serde_skip)
        .map(|field| {
            let camel = swift_case_ident(&field.name.to_lower_camel_case());
            let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
            let omits_nil = optional && !explicit_nulls.contains(field.name.as_str());
            let method = if omits_nil { "encodeIfPresent" } else { "encode" };
            let value = WireForm::new(mapper, &field.ty, field.optional).write(&format!("self.{camel}"));
            format!("        try container.{method}({value}, forKey: .{camel})\n")
        })
        .collect();
    crate::backends::swift::template_env::render(
        "swift_struct_encode.swift.jinja",
        crate::alef_context! { encoded_fields => encoded_fields },
    )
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
/// Returns `None` for `Named(_)`, `Path`, `Duration`, `Json`, `Char`, `Unit` —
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
        TypeRef::Bytes => Some("Data()".to_string()),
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
    use crate::backends::swift::gen_rust_crate::type_bridge::field_needs_json_bridge;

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
        // The constructor takes these as JSON strings, which only the JSON round trip produces.
        if field_needs_json_bridge(&field.ty, field.optional) {
            return None;
        }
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
    let mut argument_lines = Vec::new();
    for param in &method.params {
        let param_swift_type = mapper.map_type(&param.ty);
        let param_swift_name = swift_case_ident(&param.name.to_lower_camel_case());

        let param_type = if param.optional && !matches!(&param.ty, TypeRef::Optional(_)) {
            format!("{param_swift_type}?")
        } else {
            param_swift_type
        };

        param_decls.push(format!("{param_swift_name}: {param_type}"));
        if matches!(param.ty, TypeRef::Vec(_) | TypeRef::Map(_, _)) {
            // The extern takes the list or map as JSON text. ~keep
            let local = format!("{}Json", param.name.to_lower_camel_case());
            argument_lines.push(format!(
                "        let {local} = String(data: try JSONEncoder().encode({param_swift_name}), encoding: .utf8) ?? \"null\"\n"
            ));
            param_names.push(local);
        } else if matches!(param.ty, TypeRef::Bytes) {
            // The extern takes `RustVec<UInt8>`, which `Data` does not convert to. ~keep
            let local = format!("{param_name}RustBytes", param_name = param.name.to_lower_camel_case());
            argument_lines.push(super::bridged_call::rust_byte_vector(
                &local,
                &param_swift_name,
                param.optional,
            ));
            param_names.push(local);
        } else {
            param_names.push(param_swift_name);
        }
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

    for line in &argument_lines {
        out.push_str(line);
    }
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
        let (decoded, read) = if bytes_wire::needs_wire(&method.return_type) {
            let wire = WireForm::new(mapper, &method.return_type, false);
            let optional = matches!(method.return_type, TypeRef::Optional(_));
            let decoded = if optional {
                format!("{}?", wire.decoded)
            } else {
                wire.decoded
            };
            (decoded, wire.read)
        } else {
            (return_swift_type, String::new())
        };
        out.push_str(&format!(
            "        return try JSONDecoder().decode({decoded}.self, from: data){read}\n"
        ));
    }

    out.push_str("    }\n\n");
}

#[cfg(test)]
#[path = "dto_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dto/opaque_fallback_tests.rs"]
mod opaque_fallback_tests;

#[cfg(test)]
#[path = "dto/recorded_initializer_tests.rs"]
mod recorded_initializer_tests;
