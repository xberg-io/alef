use crate::backends::rustler::template_env;
use crate::codegen::cfg::is_host_owned_rust_path;
use crate::codegen::conversions::{VariantDeclaration, enum_variant_declaration};
use crate::codegen::doc_emission::doc_first_paragraph_joined;
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::codegen::shared::binding_fields;
use crate::core::config::ResolvedCrateConfig;
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{EnumVariant, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};
use heck::ToSnakeCase;
use std::collections::{HashMap, HashSet};

use super::context::{doc_first_with_deprecation, emit_elixir_doc_attr};
use super::json_values::{
    ELIXIR_DEFAULT_MARKER_LITERAL, ElixirEnumDefault, elixir_field_default_with_marker, elixir_field_name_with_type,
    elixir_safe_atom, elixir_safe_attr_name, elixir_safe_param_name, elixir_safe_type_name,
    elixir_struct_field_typespec, elixir_typespec, elixir_variant_atom,
};

/// Rewrite a struct field value into the JSON-compatible value its type needs before Jason
/// encodes it. Non-flat `NifTaggedEnum` values are atoms/tuples in Elixir, so a field referencing
/// one goes through that enum module's generated `to_json/1` helper, recursing through
/// `Option`, `Vec` and map values.
fn elixir_enum_json_transform_expr(
    expr: &str,
    ty: &TypeRef,
    optional: bool,
    app_module: &str,
    json_value_enums: &AHashSet<String>,
) -> Option<String> {
    let wrap_optional = |inner: String, source: &str| {
        if optional {
            format!("case {source} do\n            nil -> nil\n            __alef_value -> {inner}\n          end")
        } else {
            inner
        }
    };
    match ty {
        TypeRef::Named(name) if json_value_enums.contains(name) => {
            let transformed = format!("{app_module}.{name}.to_json({expr})");
            if optional {
                Some(format!(
                    "case {expr} do\n            nil -> nil\n            __alef_value -> {app_module}.{name}.to_json(__alef_value)\n          end"
                ))
            } else {
                Some(transformed)
            }
        }
        TypeRef::Optional(inner) => {
            let transformed =
                elixir_enum_json_transform_expr("__alef_value", inner, false, app_module, json_value_enums)?;
            Some(format!(
                "case {expr} do\n            nil -> nil\n            __alef_value -> {transformed}\n          end"
            ))
        }
        TypeRef::Vec(inner) => {
            let item = elixir_enum_json_transform_expr("__alef_item", inner, false, app_module, json_value_enums)?;
            let mapped = format!("Enum.map({expr}, fn __alef_item -> {item} end)");
            Some(wrap_optional(mapped, expr))
        }
        TypeRef::Map(_, value) => {
            let item = elixir_enum_json_transform_expr("__alef_item", value, false, app_module, json_value_enums)?;
            let mapped = format!("Map.new({expr}, fn {{__alef_key, __alef_item}} -> {{__alef_key, {item}}} end)");
            Some(wrap_optional(mapped, expr))
        }
        _ => None,
    }
}

/// Generate a `defmodule {AppModule}.{TypeName}` file with a `defstruct` for a non-opaque type.
pub(in crate::backends::rustler::gen_bindings) fn gen_elixir_struct_module(
    typ: &TypeDef,
    app_module: &str,
    enum_defaults: &HashMap<String, ElixirEnumDefault>,
    opaque_types: &AHashSet<String>,
    known_struct_types: &AHashSet<String>,
    json_value_enums: &AHashSet<String>,
) -> String {
    let mut out = String::with_capacity(512);

    out.push_str(&hash::header(CommentStyle::Hash));

    let ctx = crate::alef_context! {
        app_module => app_module,
        type_name => &typ.name,
    };
    out.push_str(&template_env::render("struct_module_header.jinja", ctx));
    if !typ.doc.is_empty() {
        emit_elixir_doc_attr(&mut out, "moduledoc", &typ.doc, "  ");
    } else {
        out.push_str("  @moduledoc false\n");
    }
    out.push('\n');

    let default_types: AHashSet<String> = enum_defaults.keys().cloned().collect();
    let fields: Vec<_> = binding_fields(&typ.fields).collect();
    let marker_fields: Vec<String> = fields
        .iter()
        .filter(|field| elixir_field_default_with_marker(typ, field, app_module, enum_defaults, opaque_types).1)
        .map(|field| field.name.to_snake_case())
        .collect();

    let mut typedoc = String::new();
    if !typ.doc.is_empty() {
        typedoc.push_str(&doc_first_paragraph_joined(&typ.doc));
    }
    if !marker_fields.is_empty() {
        if !typedoc.is_empty() {
            typedoc.push_str("\n\n");
        }
        let names = marker_fields
            .iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ");
        typedoc.push_str(&format!(
            "Fields {names} default to {ELIXIR_DEFAULT_MARKER_LITERAL}, which selects the core Rust default; \
             the decoder maps it to the Rust default and the JSON encoder omits it."
        ));
    }
    if !typedoc.is_empty() {
        emit_elixir_doc_attr(&mut out, "typedoc", &typedoc, "  ");
    }
    out.push_str("  @type t :: %__MODULE__{\n");

    if !fields.is_empty() {
        for (i, field) in fields.iter().enumerate() {
            let field_name = field.name.to_snake_case();
            let field_type =
                elixir_struct_field_typespec(&field.ty, app_module, opaque_types, &default_types, known_struct_types);
            let field_defaults_to_nil = matches!(
                field.ty,
                TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json
            );
            let mut field_type_with_optional =
                if (field.optional || field_defaults_to_nil) && !matches!(field.ty, TypeRef::Optional(_)) {
                    format!("{field_type} | nil")
                } else {
                    field_type
                };
            if marker_fields.contains(&field_name) {
                field_type_with_optional = format!("{field_type_with_optional} | {ELIXIR_DEFAULT_MARKER_LITERAL}");
            }

            out.push_str(&template_env::render(
                "elixir_struct_type_field.ex.jinja",
                crate::alef_context! {
                    field_name => &field_name,
                    field_type => &field_type_with_optional,
                    is_last => i == fields.len() - 1,
                },
            ));
        }
    }
    out.push_str("        }\n\n");

    let mut marker_keys: Vec<String> = Vec::new();
    if fields.is_empty() {
        out.push_str(&template_env::render("struct_empty.jinja", crate::alef_context! {}));
    } else {
        out.push_str("  defstruct ");
        for (i, field) in fields.iter().enumerate() {
            let name = field.name.to_snake_case();
            // `nil` is a real `None` for an option field, so a core-defaulted field this
            // renderer cannot spell carries a private sentinel the decoder maps back to the
            // core default instead of a `nil` that would turn the option off. ~keep
            let (default, uses_default_marker) =
                elixir_field_default_with_marker(typ, field, app_module, enum_defaults, opaque_types);
            if uses_default_marker {
                marker_keys.push(format!(":{}", elixir_safe_atom(&name)));
            }
            if i == 0 {
                out.push_str(&template_env::render(
                    "elixir_enum_field_first.jinja",
                    crate::alef_context! {
                        name => &name,
                        default => &default,
                    },
                ));
            } else {
                out.push_str(&template_env::render(
                    "elixir_enum_field_rest.jinja",
                    crate::alef_context! {
                        name => &name,
                        default => &default,
                    },
                ));
            }
        }
        out.push('\n');
    }

    out.push('\n');
    out.push_str("  defimpl Jason.Encoder do\n");
    out.push_str("    @doc false\n");
    out.push_str("    def encode(value, opts) do\n");
    out.push_str("      value\n");
    out.push_str("      |> Map.from_struct()\n");
    if !marker_keys.is_empty() {
        let keys = marker_keys.join(", ");
        out.push_str(&format!(
            "      |> Enum.reject(fn {{k, v}} -> k in [{keys}] and v == {ELIXIR_DEFAULT_MARKER_LITERAL} end)\n"
        ));
    }
    if crate::codegen::skipped_fields::carried_fields_are_json_roundtrippable(typ) {
        out.push_str("      |> Map.delete(:__alef_carried_state)\n");
    }
    let byte_keys: Vec<_> = fields
        .iter()
        .filter(|field| match &field.ty {
            TypeRef::Bytes => true,
            TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Bytes),
            _ => false,
        })
        .map(|field| format!(":{}", elixir_safe_atom(&field.name.to_snake_case())))
        .collect();
    if !byte_keys.is_empty() {
        let keys = byte_keys.join(", ");
        out.push_str("      |> Enum.map(fn\n");
        out.push_str(&format!(
            "        {{key, bytes}} when key in [{keys}] and is_binary(bytes) ->\n"
        ));
        out.push_str("          {key, :binary.bin_to_list(bytes)}\n\n");
        out.push_str("        field -> field\n");
        out.push_str("      end)\n");
    }
    let json_keys: Vec<_> = fields
        .iter()
        .filter(|field| match &field.ty {
            TypeRef::Json => true,
            TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Json),
            _ => false,
        })
        .map(|field| format!(":{}", elixir_safe_atom(&field.name.to_snake_case())))
        .collect();
    if !json_keys.is_empty() {
        let keys = json_keys.join(", ");
        out.push_str("      |> Enum.map(fn\n");
        out.push_str(&format!(
            "        {{key, json}} when key in [{keys}] and is_binary(json) ->\n"
        ));
        out.push_str("          {key, Jason.decode!(json)}\n\n");
        out.push_str("        field -> field\n");
        out.push_str("      end)\n");
    }
    let enum_transforms: Vec<(String, String)> = fields
        .iter()
        .filter_map(|field| {
            let expr =
                elixir_enum_json_transform_expr("value", &field.ty, field.optional, app_module, json_value_enums)?;
            Some((format!(":{}", elixir_safe_atom(&field.name.to_snake_case())), expr))
        })
        .collect();
    if !enum_transforms.is_empty() {
        out.push_str("      |> Enum.map(fn\n");
        for (key, expr) in enum_transforms {
            out.push_str(&format!(
                "        {{key, value}} when key in [{key}] ->\n          {{key, {expr}}}\n"
            ));
        }
        out.push_str("        field -> field\n");
        out.push_str("      end)\n");
    }
    out.push_str("      |> Enum.into(%{})\n");
    out.push_str("      |> Jason.Encoder.encode(opts)\n");
    out.push_str("    end\n");
    out.push_str("  end\n");

    if typ.name == "HeaderMetadata" {
        out.push('\n');
        out.push_str("  @doc \"Validate that the header level is within valid range (1-6).\"\n");
        out.push_str("  @spec valid?(t()) :: boolean()\n");
        out.push_str("  def valid?(%__MODULE__{level: level}) do\n");
        out.push_str("    level >= 1 and level <= 6\n");
        out.push_str("  end\n");
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    out.push_str(&template_env::render(
        "struct_module_footer.jinja",
        crate::alef_context! {},
    ));
    out
}

/// Generate an idiomatic Elixir wrapper module for an opaque type.
///
/// The native NIF returns the opaque type as a Rustler resource (passed as
/// `reference()` to Elixir). This wrapper wraps the reference in a struct
/// (`%SampleLanguagePack.Parser{ref: ...}`) and exposes the type's
/// methods as functions that delegate to the corresponding NIF
/// (`{type_lower}_{method_name}`) provided by `{AppModule}.Native`.
///
/// Async methods delegate to the `_async` NIF variant (see
/// `gen_bindings/functions.rs`). Methods that map to a `Streaming` adapter
/// emit a `Stream.unfold/2`-based wrapper that drives the underlying
/// `_start`/`_next` NIF pair instead of attempting a sync call.
#[cfg(test)]
pub(in crate::backends::rustler::gen_bindings) fn gen_elixir_opaque_module(
    typ: &TypeDef,
    app_module: &str,
    config: &ResolvedCrateConfig,
) -> String {
    gen_elixir_opaque_module_with_types(
        typ,
        app_module,
        config,
        &AHashSet::new(),
        &AHashSet::new(),
        &AHashSet::new(),
    )
}

pub(in crate::backends::rustler::gen_bindings) fn gen_elixir_opaque_module_with_types(
    typ: &TypeDef,
    app_module: &str,
    config: &ResolvedCrateConfig,
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
) -> String {
    let mut out = String::with_capacity(512);

    out.push_str(&hash::header(CommentStyle::Hash));

    let ctx = crate::alef_context! {
        app_module => app_module,
        type_name => &typ.name,
    };
    out.push_str(&template_env::render("struct_module_header.jinja", ctx));
    if !typ.doc.is_empty() {
        emit_elixir_doc_attr(&mut out, "moduledoc", &typ.doc, "  ");
    } else {
        out.push_str("  @moduledoc false\n");
    }
    out.push('\n');

    let needs_native_alias = typ.has_default || !typ.methods.is_empty() || typ.is_variant_wrapper;
    if needs_native_alias {
        out.push_str(&template_env::render(
            "elixir_native_alias.ex.jinja",
            crate::alef_context! {
                app_module => app_module,
            },
        ));
    }
    out.push_str("  defstruct [:ref]\n\n");
    if !typ.doc.is_empty() {
        let first_para = doc_first_paragraph_joined(&typ.doc);
        emit_elixir_doc_attr(&mut out, "typedoc", &first_para, "  ");
    }
    out.push_str("  @type t :: %__MODULE__{ref: reference()}\n\n");

    let type_lower = typ.name.to_lowercase();

    let streaming_method_names: AHashSet<String> = config
        .adapters
        .iter()
        .filter(|a| matches!(a.pattern, crate::core::config::AdapterPattern::Streaming))
        .filter(|a| a.owner_type.as_deref() == Some(typ.name.as_str()))
        .map(|a| a.name.clone())
        .collect();

    if typ.has_default {
        out.push_str(&template_env::render(
            "elixir_opaque_new.ex.jinja",
            crate::alef_context! {
                type_lower => &type_lower,
            },
        ));
    }

    for method in &typ.methods {
        let method_name = method.name.to_snake_case();

        if typ.has_default && method.name == "new" && method.receiver.is_none() {
            continue;
        }

        if typ.has_default && method.name == "default" && method.receiver.is_none() {
            continue;
        }

        if streaming_method_names.contains(&method.name) {
            let start_fn = format!("{type_lower}_{}_start", method.name);
            let next_fn = format!("{type_lower}_{}_next", method.name);

            let mut def_args: Vec<String> = Vec::new();
            let mut start_call_args: Vec<String> = Vec::new();
            if method.receiver.is_some() {
                def_args.push("obj".to_string());
                start_call_args.push("obj.ref".to_string());
            }
            let json_encode_params = crate::backends::rustler::gen_bindings::public_api_args::json_encode_param_indices(
                &method.params,
                opaque_types,
                default_types,
                true,
                term_decoded_types,
            );
            let tagged_enum_params = AHashMap::new();
            for (index, p) in method.params.iter().enumerate() {
                let safe = elixir_safe_param_name(&p.name);
                def_args.push(safe.clone());
                start_call_args.push(crate::backends::rustler::gen_bindings::public_api_args::nif_arg(
                    index,
                    &safe,
                    &json_encode_params,
                    &tagged_enum_params,
                ));
            }

            let (doc_first, deprecated) = doc_first_with_deprecation(&method.doc, &method.version);
            out.push_str(&template_env::render(
                "elixir_opaque_stream_method.ex.jinja",
                crate::alef_context! {
                    doc_first => &doc_first,
                    deprecated => &deprecated,
                    method_name => &method_name,
                    def_args => &def_args.join(", "),
                    start_fn => &start_fn,
                    start_call_args => &start_call_args.join(", "),
                    next_fn => &next_fn,
                    exception_module => format!("{app_module}.StreamError"),
                },
            ));
            out.push('\n');
            continue;
        }

        let nif_fn = if method.is_async {
            if method.name.ends_with("_async") {
                format!("{type_lower}_{}", method.name)
            } else {
                format!("{type_lower}_{}_async", method.name)
            }
        } else {
            format!("{type_lower}_{}", method.name)
        };

        let mut call_args: Vec<String> = Vec::new();
        let mut def_args: Vec<String> = Vec::new();
        if method.receiver.is_some() {
            def_args.push("obj".to_string());
            call_args.push("(if is_reference(obj), do: obj, else: obj.ref)".to_string());
        }
        let json_encode_params = crate::backends::rustler::gen_bindings::public_api_args::json_encode_param_indices(
            &method.params,
            opaque_types,
            default_types,
            false,
            term_decoded_types,
        );
        let tagged_enum_params = AHashMap::new();
        for (index, p) in method.params.iter().enumerate() {
            let safe = elixir_safe_param_name(&p.name);
            def_args.push(safe.clone());
            if matches!(&p.ty, TypeRef::Named(name) if opaque_types.contains(name)) {
                call_args.push(format!("(if is_struct({safe}), do: {safe}.ref, else: {safe})"));
                continue;
            }
            call_args.push(crate::backends::rustler::gen_bindings::public_api_args::nif_arg(
                index,
                &safe,
                &json_encode_params,
                &tagged_enum_params,
            ));
        }

        let (doc_first, deprecated) = doc_first_with_deprecation(&method.doc, &method.version);

        // Any method that returns Self — whether a receiver-based chainable
        // builder method (`&mut self -> Self`) or a static alternate
        // constructor — must re-wrap the returned NIF ref in
        // `%__MODULE__{ref: ...}`. Without this, receiver-based builder
        // methods silently degrade the struct to a bare `reference()` after
        // the first chained call (the NIF returns a raw ref, not a struct). ~keep
        let returns_self = matches!(&method.return_type, TypeRef::Named(n) if n == &typ.name);
        let unwrap_deserialization_result =
            crate::backends::rustler::gen_bindings::public_api_args::method_deserialization_introduces_result(
                method,
                true,
                opaque_types,
                default_types,
            );

        if !doc_first.is_empty() && !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }

        out.push_str(&template_env::render(
            "elixir_opaque_method_wrapper.ex.jinja",
            crate::alef_context! {
                doc_first => &doc_first,
                deprecated => &deprecated,
                method_name => &method_name,
                def_args => &def_args.join(", "),
                returns_self => returns_self,
                unwrap_result => unwrap_deserialization_result,
                preserve_result => method.is_async || method.error_type.is_some(),
                nif_fn => &nif_fn,
                call_args => &call_args.join(", "),
            },
        ));
        out.push('\n');
    }

    if typ.has_default {
        out.push_str(&template_env::render(
            "elixir_opaque_default.ex.jinja",
            crate::alef_context! {
                type_lower => &type_lower,
            },
        ));
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    out.push_str(&template_env::render(
        "struct_module_footer.jinja",
        crate::alef_context! {},
    ));
    out
}

/// Generate a `defmodule {AppModule}.{EnumName}` file for an enum.
///
/// Simple enums (all variants have no fields) get a `@type t :: :variant1 | :variant2 | ...`
/// union type using snake_case atoms, mirroring the Rustler `NifUnitEnum` atom encoding.
///
/// Data enums (one or more variants have fields) get a module with per-variant type aliases
/// since Elixir has no single structural type for tagged union variants.
#[allow(dead_code)]
pub(in crate::backends::rustler::gen_bindings) fn gen_elixir_enum_module(
    enum_def: &crate::core::ir::EnumDef,
    app_module: &str,
) -> String {
    // No `core_import`/`configured_features` context here; `""` reads as host-owned (permissive,
    // per `is_host_owned_rust_path`'s own doc) and `None` reads as "unknown", so
    // `enum_variant_declaration` never drops anything -- this test-only wrapper is a pure
    // pass-through of every declared variant, matching its behavior before cfg filtering existed. ~keep
    gen_elixir_enum_module_with_known_types(enum_def, app_module, &AHashSet::new(), "", None)
}

/// Whether `enum_def`'s data variants all carry a single tuple field of a Named type -- the
/// exact gate `gen_rustler_flat_data_enum` (`gen_bindings/types.rs`) uses to choose a flat
/// `NifStruct` (one discriminator field + one optional field per variant) over a
/// `NifTaggedEnum` tuple. The Elixir-side `wire_value/1` dispatch (below) must agree with this
/// gate exactly, so both sides call this single function instead of keeping the condition in
/// sync by hand. ~keep
pub(crate) fn is_flat_data_enum(enum_def: &crate::core::ir::EnumDef) -> bool {
    let has_data = enum_def.variants.iter().any(|v| !v.fields.is_empty());
    has_data
        && enum_def
            .variants
            .iter()
            .filter(|v| !v.fields.is_empty())
            .all(|v| v.is_tuple)
}

/// The discriminator field name a flat data enum carries when the source enum has no explicit
/// `#[serde(tag = "...")]`. `"type"` mirrors the fallback the wasm backend already uses for the
/// same concept (`src/backends/wasm/gen_bindings/enums.rs`) and serde's own `tag = "type"`
/// convention -- not a domain word borrowed from any one consumer crate.
///
/// Every emitter that names this field -- the Rust `NifStruct` field
/// (`gen_rustler_flat_data_enum` and its `From` impls in `gen_bindings/types.rs`), the Elixir
/// `@type` alias, and the Elixir `wire_value/1` map clause (both below) -- must call this
/// function instead of hard-coding the fallback independently, or the emitted sides can disagree
/// on the key like the `@type` alias and `wire_value/1` once did. ~keep
pub(in crate::backends::rustler::gen_bindings) fn flat_data_enum_discriminator(
    enum_def: &crate::core::ir::EnumDef,
) -> &str {
    crate::codegen::serde_enum_repr::tagged_object_tag_key(enum_def)
}

/// Escape a wire value for embedding in a double-quoted Elixir string literal.
///
/// Delegates to the backend's one escaping authority. The inline
/// `replace('\\', ..).replace('"', ..)` this replaced covered the two characters that break the
/// PARSE and neither of the two that do not: `#`, which makes the literal interpolate, and
/// control characters. ~keep
fn escape_elixir_string_literal(value: &str) -> String {
    crate::backends::rustler::elixir_escape::escape_elixir_string_literal(value)
}

/// Emit `defimpl Jason.Encoder` for a flat `NifStruct` enum.
///
/// The flat map exists only at the NIF boundary. A DTO that carries this enum is Jason-encoded
/// into the serde JSON the NIF deserializes. The encoder therefore emits
/// [`serde_enum_repr`]'s shape instead of the flat map. External tagging is the bare wire string
/// or `{"Variant": payload}`. Internal and adjacent tagging key the variant under the tag, and
/// untagged is the payload alone. A variant-level `#[serde(untagged)]` overrides the container
/// representation for that variant only, so each clause selects its own shape.
fn elixir_flat_enum_jason_encoder(
    enum_def: &crate::core::ir::EnumDef,
    app_module: &str,
    declared_variants: &[&EnumVariant],
) -> String {
    let repr = serde_enum_repr(enum_def);
    let discriminator = elixir_safe_atom(flat_data_enum_discriminator(enum_def));
    let mut clauses = String::new();
    let mut needs_merge_payload = false;

    for variant in declared_variants {
        let variant_repr = if variant.serde_untagged {
            SerdeEnumRepr::Untagged
        } else {
            repr.clone()
        };
        let wire = escape_elixir_string_literal(&crate::codegen::naming::wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            enum_def.serde_rename_all.as_deref(),
        ));
        let is_unit = variant.fields.is_empty();
        let json = match &variant_repr {
            SerdeEnumRepr::External if is_unit => format!("\"{wire}\""),
            SerdeEnumRepr::External => format!("%{{\"{wire}\" => payload}}"),
            SerdeEnumRepr::Internal { tag } => {
                let tag = escape_elixir_string_literal(tag);
                let tagged = format!("%{{\"{tag}\" => \"{wire}\"}}");
                if is_unit {
                    tagged
                } else {
                    needs_merge_payload = true;
                    format!("merge_payload({tagged}, payload)")
                }
            }
            SerdeEnumRepr::Adjacent { tag, content } => {
                let tag = escape_elixir_string_literal(tag);
                if is_unit {
                    format!("%{{\"{tag}\" => \"{wire}\"}}")
                } else {
                    let content = escape_elixir_string_literal(content);
                    format!("%{{\"{tag}\" => \"{wire}\", \"{content}\" => payload}}")
                }
            }
            SerdeEnumRepr::Untagged if is_unit => "nil".to_string(),
            SerdeEnumRepr::Untagged => "payload".to_string(),
        };
        if is_unit {
            clauses.push_str(&format!(
                "    def encode(%{{{discriminator}: \"{wire}\"}}, opts) do\n      Jason.Encoder.encode({json}, opts)\n    end\n"
            ));
        } else {
            let payload_key = crate::codegen::naming::pascal_to_snake(&variant.name);
            clauses.push_str(&format!(
                "    def encode(%{{{discriminator}: \"{wire}\", {payload_key}: payload}}, opts) do\n      Jason.Encoder.encode({json}, opts)\n    end\n"
            ));
        }
    }

    template_env::render(
        "elixir_flat_enum_jason_encoder.jinja",
        crate::alef_context! {
            app_module => app_module,
            enum_name => &enum_def.name,
            clauses => &clauses,
            needs_merge_payload => needs_merge_payload,
        },
    )
}

/// Emit the module-local `to_json/1` converter for a non-flat `NifTaggedEnum` (a data enum
/// whose Elixir runtime value is an atom for unit variants and `{:variant, payload}` for data
/// variants). Jason cannot encode tuples and has no context for an atom's containing serde tag,
/// so the parent struct encoder calls this helper on fields of this type. ~keep
fn elixir_nonflat_enum_to_json(enum_def: &crate::core::ir::EnumDef, declared_variants: &[&EnumVariant]) -> String {
    use crate::backends::rustler::elixir_escape::{elixir_atom_body, escape_elixir_string_literal};
    use crate::codegen::naming::{wire_field_name, wire_variant_value};

    let repr = serde_enum_repr(enum_def);
    let mut out = String::from("\n  @doc false\n");
    let mut has_data = false;
    for variant in declared_variants {
        let atom = elixir_variant_atom(&variant.name);
        let wire = escape_elixir_string_literal(&wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            enum_def.serde_rename_all.as_deref(),
        ));
        let variant_repr = if variant.serde_untagged {
            SerdeEnumRepr::Untagged
        } else {
            repr.clone()
        };
        if variant.fields.is_empty() {
            let json = match &variant_repr {
                SerdeEnumRepr::External => format!("\"{wire}\""),
                SerdeEnumRepr::Internal { tag } | SerdeEnumRepr::Adjacent { tag, .. } => {
                    format!("%{{\"{}\" => \"{wire}\"}}", escape_elixir_string_literal(tag))
                }
                SerdeEnumRepr::Untagged => "nil".to_string(),
            };
            out.push_str(&format!("  def to_json(:{atom}), do: {json}\n"));
            continue;
        }
        has_data = true;
        let rename_entries: Vec<String> = variant
            .fields
            .iter()
            .filter_map(|field| {
                let wire_field = wire_field_name(&field.name, field.serde_rename.as_deref(), None);
                (wire_field != field.name).then(|| {
                    format!(
                        ":{} => \"{}\"",
                        elixir_atom_body(&field.name),
                        escape_elixir_string_literal(&wire_field)
                    )
                })
            })
            .collect();
        let renames = if rename_entries.is_empty() {
            "%{}".to_string()
        } else {
            format!("%{{{}}}", rename_entries.join(", "))
        };
        let payload = format!("__alef_wire_payload(payload, {renames})");
        let body = match &variant_repr {
            SerdeEnumRepr::External => format!("%{{\"{wire}\" => {payload}}}"),
            SerdeEnumRepr::Internal { tag } => format!(
                "__alef_merge_tag({payload}, \"{}\", \"{wire}\")",
                escape_elixir_string_literal(tag)
            ),
            SerdeEnumRepr::Adjacent { tag, content } => format!(
                "%{{\"{}\" => \"{wire}\", \"{}\" => {payload}}}",
                escape_elixir_string_literal(tag),
                escape_elixir_string_literal(content)
            ),
            SerdeEnumRepr::Untagged => payload,
        };
        out.push_str(&format!("  def to_json({{:{atom}, payload}}) do\n    {body}\n  end\n"));
    }
    out.push_str("  def to_json(value), do: value\n");
    if has_data {
        out.push_str(
            "\n  defp __alef_wire_payload(%{} = data, renames) do\n    \
             Enum.reduce(data, %{}, fn {key, value}, acc ->\n      \
             wire_key =\n        \
             if is_atom(key), do: Map.get(renames, key, Atom.to_string(key)), else: to_string(key)\n\n      \
             Map.put(acc, wire_key, value)\n    \
             end)\n  \
             end\n\n  \
             defp __alef_wire_payload(value, _renames), do: value\n\n  \
             defp __alef_merge_tag(%{} = payload, tag, wire), do: Map.put(payload, tag, wire)\n\n  \
             defp __alef_merge_tag(_payload, tag, wire), do: %{tag => wire}\n",
        );
    }
    out
}

/// `core_import`/`configured_features` decide which variants this Elixir-facing module
/// documents and exposes, via the same [`enum_variant_declaration`] authority
/// `gen_bindings::types::gen_enum` (this crate's own NIF declaration, `gen_bindings/types.rs`)
/// already consults: a FOREIGN cfg-gated variant this binding's own configured feature set
/// proves unreachable is dropped from the `@type`, the per-atom accessor, and the `wire_value/1`
/// dispatch alike -- never just documented as absent while still being reachable. Before this fix
/// this module always documented and exposed every variant regardless of `configured_features`
/// while the NIF declaration (once fixed) and the conversions already dropped the unreachable
/// ones: an Elixir caller could reference an atom the NIF layer can never actually produce or
/// accept. A host-owned cfg-gated variant is still always kept, matching every other backend's
/// declaration surface. ~keep
pub(crate) fn gen_elixir_enum_module_with_known_types(
    enum_def: &crate::core::ir::EnumDef,
    app_module: &str,
    known_types: &AHashSet<String>,
    core_import: &str,
    configured_features: Option<&[String]>,
) -> String {
    let mut out = String::with_capacity(256);

    out.push_str(&hash::header(CommentStyle::Hash));

    let ctx = crate::alef_context! {
        app_module => app_module,
        enum_name => &enum_def.name,
    };
    out.push_str(&template_env::render("enum_module_header.jinja", ctx));
    if !enum_def.doc.is_empty() {
        emit_elixir_doc_attr(&mut out, "moduledoc", &enum_def.doc, "  ");
    } else {
        out.push_str("  @moduledoc false\n");
    }
    out.push('\n');

    let is_host_enum = is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let configured_features_set: Option<HashSet<&str>> =
        configured_features.map(|features| features.iter().map(String::as_str).collect());
    let declared_variants: Vec<&EnumVariant> = enum_def
        .variants
        .iter()
        .filter(|variant| {
            !matches!(
                enum_variant_declaration(variant, is_host_enum, configured_features_set.as_ref()),
                VariantDeclaration::Drop
            )
        })
        .collect();

    let is_simple = declared_variants.iter().all(|v| v.fields.is_empty());

    if is_simple {
        let atom_arms: Vec<String> = declared_variants
            .iter()
            .map(|v| format!(":{}", elixir_variant_atom(&v.name)))
            .collect();
        if !enum_def.doc.is_empty() {
            let first_para = doc_first_paragraph_joined(&enum_def.doc);
            emit_elixir_doc_attr(&mut out, "typedoc", &first_para, "  ");
        }
        let single_line = format!("  @type t :: {}", atom_arms.join(" | "));
        if single_line.len() <= 120 {
            out.push_str(&template_env::render(
                "elixir_enum_type_single_line.jinja",
                crate::alef_context! {
                    arms => &atom_arms.join(" | "),
                },
            ));
        } else {
            out.push_str("  @type t ::\n");
            for (i, arm) in atom_arms.iter().enumerate() {
                if i == 0 {
                    out.push_str(&template_env::render(
                        "elixir_enum_type_arm_first.jinja",
                        crate::alef_context! {
                            arm => arm,
                        },
                    ));
                } else {
                    out.push_str(&template_env::render(
                        "elixir_enum_type_arm_rest.jinja",
                        crate::alef_context! {
                            arm => arm,
                        },
                    ));
                }
            }
        }
        out.push('\n');

        for variant in &declared_variants {
            let snake_name = crate::codegen::naming::pascal_to_snake(&variant.name);
            let safe_name = elixir_safe_param_name(&snake_name);
            let attr_name = elixir_safe_attr_name(&safe_name);
            let atom_literal = elixir_variant_atom(&variant.name);
            out.push_str(&template_env::render(
                "elixir_enum_attr.jinja",
                crate::alef_context! {
                    attr_name => &attr_name,
                    atom_name => &atom_literal,
                },
            ));
        }
        out.push('\n');
        for variant in &declared_variants {
            let snake_name = crate::codegen::naming::pascal_to_snake(&variant.name);
            let safe_name = elixir_safe_param_name(&snake_name);
            let attr_name = elixir_safe_attr_name(&safe_name);
            if !variant.doc.is_empty() {
                let first_para = doc_first_paragraph_joined(&variant.doc);
                emit_elixir_doc_attr(&mut out, "doc", &first_para, "  ");
            }
            out.push_str(&template_env::render(
                "elixir_enum_accessor.jinja",
                crate::alef_context! {
                    atom_name => &safe_name,
                    attr_name => &attr_name,
                },
            ));
        }

        out.push_str(&template_env::render(
            "elixir_enum_wire_value_header.jinja",
            crate::alef_context! {},
        ));
        for variant in &declared_variants {
            // The runtime atom Rustler actually produces is always
            // `pascal_to_snake(variant.name)` -- serde_rename never influences it (serde and
            // rustler attributes are independent proc macros over the same variant; see
            // `emit_tagged_enum_encoder` in `public_api_args.rs`, which relies on the exact
            // same fact to build its Elixir-input-to-wire-JSON encoder). Matching a
            // serde_rename-derived atom here would leave a variant's true runtime atom with no
            // wire_value/1 clause, raising FunctionClauseError instead of returning the wire
            // string. ~keep
            let atom_literal = elixir_variant_atom(&variant.name);
            let wire = crate::codegen::naming::wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            );
            out.push_str(&template_env::render(
                "elixir_enum_wire_value_atom_clause.jinja",
                crate::alef_context! {
                    atom_literal => &atom_literal,
                    wire => &escape_elixir_string_literal(&wire),
                },
            ));
        }
    } else {
        if !enum_def.doc.is_empty() {
            let first_para = doc_first_paragraph_joined(&enum_def.doc);
            emit_elixir_doc_attr(&mut out, "typedoc", &first_para, "  ");
        }
        out.push_str("  @type t :: term()\n");
        out.push('\n');
        // The discriminator key documented in each variant's `@type` alias below must be the
        // exact same key `wire_value/1`'s map clause reads (see `flat_data_enum_discriminator`)
        // -- both are computed once, here, from the same function so the doc and the runtime
        // dispatch cannot disagree on the key name. ~keep
        let struct_type_discriminator = elixir_safe_atom(flat_data_enum_discriminator(enum_def));
        // Whether `gen_rustler_flat_data_enum` (`gen_bindings/types.rs`) lowered this enum to the
        // flat `NifStruct` -- one discriminator field plus one optional field per variant, each
        // keyed by `pascal_to_snake(variant.name)`. When it did, that snake-cased variant name is
        // the ONLY key the payload is ever reachable under, so the `@type` alias below must use
        // it directly rather than guessing a name from the payload's own type (see
        // `elixir_field_name_with_type`'s doc): that heuristic strips the variant name as a
        // PREFIX of the type name (`Excel` + `ExcelMetadata` -> `metadata`), which is a real name
        // for a `NifTaggedEnum` struct-variant field but not the flat struct's actual key, so it
        // previously documented a `metadata:` key for a payload only reachable
        // as `format.excel`. ~keep
        let is_flat = is_flat_data_enum(enum_def);
        for variant in &declared_variants {
            let snake_name = crate::codegen::naming::pascal_to_snake(&variant.name);
            let variant_atom = format!(":{}", elixir_variant_atom(&variant.name));
            let type_name = elixir_safe_type_name(&elixir_safe_param_name(&snake_name));
            if !variant.doc.is_empty() {
                let first_para = doc_first_paragraph_joined(&variant.doc);
                emit_elixir_doc_attr(&mut out, "typedoc", &first_para, "  ");
            }
            if variant.fields.is_empty() {
                out.push_str(&template_env::render(
                    "elixir_data_enum_unit_type.jinja",
                    crate::alef_context! {
                        type_name => &type_name,
                        variant_atom => &variant_atom,
                    },
                ));
            } else {
                let field_types: Vec<String> = variant
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(idx, f)| {
                        let type_name = match &f.ty {
                            TypeRef::Named(n) => Some(n.as_str()),
                            TypeRef::String => Some("String"),
                            TypeRef::Bytes => Some("bytes"),
                            TypeRef::Char => Some("char"),
                            TypeRef::Path => Some("path"),
                            TypeRef::Json => Some("json"),
                            TypeRef::Primitive(p) => match p {
                                crate::core::ir::PrimitiveType::Bool => Some("bool"),
                                crate::core::ir::PrimitiveType::U8 => Some("u8"),
                                crate::core::ir::PrimitiveType::U16 => Some("u16"),
                                crate::core::ir::PrimitiveType::U32 => Some("u32"),
                                crate::core::ir::PrimitiveType::U64 => Some("u64"),
                                crate::core::ir::PrimitiveType::Usize => Some("usize"),
                                crate::core::ir::PrimitiveType::I8 => Some("i8"),
                                crate::core::ir::PrimitiveType::I16 => Some("i16"),
                                crate::core::ir::PrimitiveType::I32 => Some("i32"),
                                crate::core::ir::PrimitiveType::I64 => Some("i64"),
                                crate::core::ir::PrimitiveType::Isize => Some("isize"),
                                crate::core::ir::PrimitiveType::F32 => Some("f32"),
                                crate::core::ir::PrimitiveType::F64 => Some("f64"),
                            },
                            _ => None,
                        };

                        let field_name = if is_flat {
                            crate::codegen::naming::pascal_to_snake(&variant.name)
                        } else {
                            elixir_field_name_with_type(&f.name, idx, type_name, &variant.name, variant.fields.len())
                        };

                        let field_type = if let TypeRef::Named(n) = &f.ty {
                            if known_types.contains(n) {
                                format!("{app_module}.{}.t()", n)
                            } else {
                                let opaque_types = AHashSet::new();
                                let default_types = AHashSet::new();
                                elixir_typespec(&f.ty, &opaque_types, &default_types)
                            }
                        } else {
                            let opaque_types = AHashSet::new();
                            let default_types = AHashSet::new();
                            elixir_typespec(&f.ty, &opaque_types, &default_types)
                        };

                        format!("{field_name}: {field_type}")
                    })
                    .collect();
                out.push_str(&template_env::render(
                    "elixir_data_enum_struct_type.jinja",
                    crate::alef_context! {
                        type_name => &type_name,
                        discriminator => &struct_type_discriminator,
                        variant_atom => &variant_atom,
                        field_types => field_types.join(", "),
                    },
                ));
            }
        }

        // `collect_all_variant_constructors` is a backend-agnostic helper with no cfg awareness
        // of its own (it filters only on shape: data-carrying, non-tuple, not
        // `binding_excluded`); restrict its output to the names `declared_variants` above
        // already resolved as present, so a dropped foreign cfg-gated variant does not get a
        // constructor function here either. ~keep
        let declared_variant_names: HashSet<&str> = declared_variants.iter().map(|v| v.name.as_str()).collect();
        let constructors: Vec<_> = crate::codegen::generators::collect_all_variant_constructors(enum_def)
            .into_iter()
            .filter(|ctor| declared_variant_names.contains(ctor.variant_name))
            .collect();
        if !constructors.is_empty() {
            out.push('\n');
            for ctor in &constructors {
                let atom = elixir_safe_atom(&ctor.snake_name);
                let fn_name = elixir_safe_param_name(&ctor.snake_name);
                let params: Vec<String> = ctor.params.iter().map(|p| elixir_safe_param_name(&p.name)).collect();
                let map_entries: Vec<String> = ctor
                    .params
                    .iter()
                    .zip(&params)
                    .map(|(p, param_name)| format!("{}: {param_name}", p.name))
                    .collect();
                out.push_str(&template_env::render(
                    "elixir_enum_variant_constructor.jinja",
                    crate::alef_context! {
                        fn_name => &fn_name,
                        params => params.join(", "),
                        atom => &atom,
                        map_entries => map_entries.join(", "),
                    },
                ));
            }
        }

        // `wire_value/1` must dispatch on every runtime shape this enum can arrive in from
        // Rustler: a bare atom (a unit variant, or the discriminator of a `NifTaggedEnum`
        // tuple), a `{atom, ...}` tuple (`NifTaggedEnum`), or a map/struct with a discriminator
        // field (the flat `NifStruct` `is_flat_data_enum` emits) whose value is already the
        // exact `wire_variant_value` string -- see `flat_enum_from_core_variant_*.jinja`. The
        // atom clauses below cover the unit case AND the tuple case (the tuple clause recurses
        // into them via `elem(value, 0)`), so a single function works for both `NifTaggedEnum`
        // shapes without needing a separate branch here. ~keep
        out.push_str(&template_env::render(
            "elixir_enum_wire_value_header.jinja",
            crate::alef_context! {},
        ));
        for variant in &declared_variants {
            // The runtime atom Rustler actually produces is always
            // `pascal_to_snake(variant.name)` -- serde_rename never influences it (serde and
            // rustler attributes are independent proc macros over the same variant; see
            // `emit_tagged_enum_encoder` in `public_api_args.rs`, which relies on the exact
            // same fact to build its Elixir-input-to-wire-JSON encoder). Matching a
            // serde_rename-derived atom here would leave a variant's true runtime atom with no
            // wire_value/1 clause, raising FunctionClauseError instead of returning the wire
            // string. ~keep
            let atom_literal = elixir_variant_atom(&variant.name);
            let wire = crate::codegen::naming::wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            );
            out.push_str(&template_env::render(
                "elixir_enum_wire_value_atom_clause.jinja",
                crate::alef_context! {
                    atom_literal => &atom_literal,
                    wire => &escape_elixir_string_literal(&wire),
                },
            ));
        }
        out.push_str(&template_env::render(
            "elixir_enum_wire_value_tuple_clause.jinja",
            crate::alef_context! {},
        ));
        if is_flat_data_enum(enum_def) {
            let discriminator = elixir_safe_atom(flat_data_enum_discriminator(enum_def));
            out.push_str(&template_env::render(
                "elixir_enum_wire_value_map_clause.jinja",
                crate::alef_context! {
                    discriminator => &discriminator,
                },
            ));

            // Only the flat-struct shape decodes to a real `%Module{}`/map term with a
            // `__struct__` key, so only it can dispatch a `String.Chars` protocol impl.
            // Atoms and tuples have no per-value dispatch target -- `wire_value/1` above is
            // the only mechanism that works for those shapes. ~keep
            out.push_str(&template_env::render(
                "elixir_enum_string_chars_impl.jinja",
                crate::alef_context! {
                    app_module => app_module,
                    enum_name => &enum_def.name,
                },
            ));
            out.push_str(&elixir_flat_enum_jason_encoder(
                enum_def,
                app_module,
                &declared_variants,
            ));
        } else {
            out.push_str(&elixir_nonflat_enum_to_json(enum_def, &declared_variants));
        }
    }

    out.push_str(&template_env::render(
        "enum_module_footer.jinja",
        crate::alef_context! {},
    ));
    out
}

#[cfg(test)]
mod enum_module_cfg_tests;
