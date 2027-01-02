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
    // Before `Enum.reject/2`, which turns the map into a keyword list. ~keep
    if crate::codegen::skipped_fields::carried_fields_are_json_roundtrippable(typ) {
        out.push_str("      |> Map.delete(:__alef_carried_state)\n");
    }
    if !marker_keys.is_empty() {
        let keys = marker_keys.join(", ");
        out.push_str(&format!(
            "      |> Enum.reject(fn {{k, v}} -> k in [{keys}] and v == {ELIXIR_DEFAULT_MARKER_LITERAL} end)\n"
        ));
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
            let expr = elixir_enum_json_transform_expr(
                "value",
                &field.ty,
                field.optional,
                app_module,
                json_value_enums,
                false,
            )?;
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
    return_enums: &AHashSet<String>,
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
                pipe => elixir_enum_return_pipe(
                    &method.return_type,
                    !unwrap_deserialization_result && (method.is_async || method.error_type.is_some()),
                    app_module,
                    return_enums,
                ),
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
    gen_elixir_enum_module_with_known_types(enum_def, app_module, &AHashSet::new(), "", None, &AHashSet::new())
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
    json_value_enums: &AHashSet<String>,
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
            // `rustler_variant_atom(variant.name)` -- serde_rename never influences it (serde and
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
        if let SerdeEnumRepr::Internal { tag } = serde_enum_repr(enum_def) {
            out.push_str(&format!(
                "  def wire_value(%{{\"{}\" => wire}}), do: wire\n",
                escape_elixir_string_literal(&tag)
            ));
        }
        // Every data variant of a tagged enum can be compiled out, while struct encoders still
        // call `to_json/1` for fields of its type.
        let has_data_variant = enum_def.variants.iter().any(|variant| !variant.fields.is_empty());
        if (has_data_variant && !is_flat_data_enum(enum_def)) || (!has_data_variant && is_tagged_object(enum_def)) {
            out.push_str(&elixir_nonflat_enum_to_json(
                enum_def,
                &declared_variants,
                app_module,
                json_value_enums,
            ));
        }
    } else {
        if !enum_def.doc.is_empty() {
            let first_para = doc_first_paragraph_joined(&enum_def.doc);
            emit_elixir_doc_attr(&mut out, "typedoc", &first_para, "  ");
        }
        // The flat `NifStruct` reaches Elixir as this module's struct, with string discriminator
        // values; the other data enum shapes have no single Elixir type. ~keep
        let mut struct_fields: Vec<(String, String)> = Vec::new();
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
            let mut typedoc = doc_first_paragraph_joined(&variant.doc);
            if is_flat {
                let wire = crate::codegen::naming::wire_variant_value(
                    &variant.name,
                    variant.serde_rename.as_deref(),
                    enum_def.serde_rename_all.as_deref(),
                );
                let note = format!(
                    "`{struct_type_discriminator}` is `\"{}\"`.",
                    escape_elixir_string_literal(&wire)
                );
                typedoc = format!("{typedoc} {note}").trim_start().to_string();
            }
            if !typedoc.is_empty() {
                emit_elixir_doc_attr(&mut out, "typedoc", &typedoc, "  ");
            }
            if is_flat && variant.fields.is_empty() {
                out.push_str(&format!(
                    "  @type {type_name} :: %__MODULE__{{{struct_type_discriminator}: String.t()}}\n"
                ));
            } else if variant.fields.is_empty() {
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

                        if is_flat && idx == 0 {
                            struct_fields.push((field_name.clone(), field_type.clone()));
                        }
                        format!("{field_name}: {field_type}")
                    })
                    .collect();
                if is_flat {
                    out.push_str(&format!(
                        "  @type {type_name} :: %__MODULE__{{{struct_type_discriminator}: String.t(), {}}}\n",
                        field_types.join(", ")
                    ));
                    continue;
                }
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

        if is_flat {
            let type_fields: String = struct_fields
                .iter()
                .map(|(name, ty)| format!(",\n          {name}: {ty} | nil"))
                .collect();
            let keys: String = struct_fields.iter().map(|(name, _)| format!(", :{name}")).collect();
            out.push_str(&format!(
                "\n  @type t :: %__MODULE__{{\n          {struct_type_discriminator}: String.t(){type_fields}\n        }}\n\n  \
                 defstruct [:{struct_type_discriminator}{keys}]\n"
            ));
        } else {
            out.push_str("\n  @type t :: term()\n");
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
                let atom = elixir_variant_atom(ctor.variant_name);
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
            // `rustler_variant_atom(variant.name)` -- serde_rename never influences it (serde and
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
        if let SerdeEnumRepr::Internal { tag } = serde_enum_repr(enum_def)
            && !is_flat_data_enum(enum_def)
        {
            out.push_str(&format!(
                "  def wire_value(%{{\"{}\" => wire}}), do: wire\n",
                escape_elixir_string_literal(&tag)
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
            out.push_str(&elixir_nonflat_enum_to_json(
                enum_def,
                &declared_variants,
                app_module,
                json_value_enums,
            ));
        }
    }

    out.push_str(&template_env::render(
        "enum_module_footer.jinja",
        crate::alef_context! {},
    ));
    out
}

mod enum_json;
use enum_json::{
    elixir_enum_json_transform_expr, elixir_flat_enum_jason_encoder, elixir_nonflat_enum_to_json, is_tagged_object,
};
pub(crate) use enum_json::{
    elixir_enum_return_pipe, elixir_enum_return_spec, json_value_enum_names, tagged_return_enum_names,
};

#[cfg(test)]
mod enum_module_cfg_tests;
